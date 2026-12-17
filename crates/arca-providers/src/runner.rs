//! Bounded, non-interactive process execution.
//!
//! Providers receive a [`CommandRunner`] so tests can replay captured output
//! without launching anything. The system runner never opens a console window
//! and enforces a deadline, because a hung source CLI must not block forever.

use std::io::Read;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use arca_core::{ProviderError, ProviderResult};

/// Captured process outcome. A non-zero exit code is data, not an error.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandOutput {
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

/// One non-interactive invocation with an explicit argument vector.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandRequest {
    pub program: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub timeout: Duration,
}

impl CommandRequest {
    pub fn new(program: impl Into<String>) -> Self {
        Self {
            program: program.into(),
            args: Vec::new(),
            env: Vec::new(),
            timeout: Duration::from_secs(30),
        }
    }

    pub fn arg(mut self, arg: impl Into<String>) -> Self {
        self.args.push(arg.into());
        self
    }

    pub fn args<I, S>(mut self, args: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.args.extend(args.into_iter().map(Into::into));
        self
    }

    pub fn with_env(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.env.push((key.into(), value.into()));
        self
    }

    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }
}

/// Executes a [`CommandRequest`]. Implementations must be cheap to share.
pub trait CommandRunner: std::fmt::Debug {
    fn run(&self, request: &CommandRequest) -> ProviderResult<CommandOutput>;
}

/// Launches the real program on this machine.
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemCommandRunner;

impl CommandRunner for SystemCommandRunner {
    fn run(&self, request: &CommandRequest) -> ProviderResult<CommandOutput> {
        let program = resolve_program(&request.program)?;
        let mut command = Command::new(&program);
        command
            .args(&request.args)
            .envs(request.env.iter().map(|(key, value)| (key, value)))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // Do not flash a console window for a background query.
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }

        let mut child = command
            .spawn()
            .map_err(|error| spawn_error(&request.program, &error))?;

        // A manager may start an installer that outlives it. Killing only the
        // manager on a deadline would leave that installer running with no one
        // watching, so the whole tree is put in a job this call can end.
        #[cfg(windows)]
        let tree = ProcessTree::of(&child);

        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        let stdout_reader = stdout.map(|mut pipe| thread::spawn(move || read_lossy(&mut pipe)));
        let stderr_reader = stderr.map(|mut pipe| thread::spawn(move || read_lossy(&mut pipe)));

        let deadline = Instant::now() + request.timeout;
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break Ok(status),
                Ok(None) if Instant::now() >= deadline => {
                    #[cfg(windows)]
                    tree.kill(&mut child);
                    #[cfg(not(windows))]
                    {
                        let _ = child.kill();
                        let _ = child.wait();
                    }
                    break Err(ProviderError::Timeout);
                }
                Ok(None) => thread::sleep(Duration::from_millis(25)),
                Err(error) => {
                    #[cfg(windows)]
                    tree.kill(&mut child);
                    #[cfg(not(windows))]
                    {
                        let _ = child.kill();
                        let _ = child.wait();
                    }
                    break Err(ProviderError::Unavailable {
                        reason: format!("cannot wait for {}: {error}", request.program),
                    });
                }
            }
        };

        // Join the readers before deciding, so both pipes are drained even on
        // timeout and no thread outlives this call.
        let stdout = join_reader(stdout_reader)?;
        let stderr = join_reader(stderr_reader)?;
        let status = status?;

        Ok(CommandOutput {
            code: status.code(),
            stdout,
            stderr,
        })
    }
}

/// The child and everything it starts, in one job object.
///
/// Windows has no process-tree kill outside a job: `Child::kill` ends the manager
/// and leaves an installer it started running unattended. Assigning the child to
/// a job lets the timeout end the whole tree. A job cannot always be created (a
/// process already inside a job without breakaway), in which case this degrades
/// to killing the manager alone rather than failing the operation.
#[cfg(windows)]
#[derive(Debug)]
struct ProcessTree(Option<windows::Win32::Foundation::HANDLE>);

#[cfg(windows)]
impl ProcessTree {
    fn of(child: &std::process::Child) -> Self {
        use std::os::windows::io::AsRawHandle;

        use windows::Win32::Foundation::HANDLE;
        use windows::Win32::System::JobObjects::{AssignProcessToJobObject, CreateJobObjectW};

        // SAFETY: both calls take plain handles; the job handle is closed in
        // `Drop`, and the child handle stays owned by `child`.
        #[allow(unsafe_code)]
        unsafe {
            let Ok(job) = CreateJobObjectW(None, None) else {
                return Self(None);
            };
            if AssignProcessToJobObject(job, HANDLE(child.as_raw_handle())).is_err() {
                // Not fatal: the manager alone will be killed instead, which is
                // exactly what happened before the tree was tracked.
                let _ = windows::Win32::Foundation::CloseHandle(job);
                return Self(None);
            }
            Self(Some(job))
        }
    }

    fn kill(&self, child: &mut std::process::Child) {
        if let Some(job) = self.0 {
            // SAFETY: `job` was created by `CreateJobObjectW` and is still open.
            #[allow(unsafe_code)]
            unsafe {
                let _ = windows::Win32::System::JobObjects::TerminateJobObject(job, 1);
            }
        }
        let _ = child.kill();
        let _ = child.wait();
    }
}

#[cfg(windows)]
impl Drop for ProcessTree {
    fn drop(&mut self) {
        if let Some(job) = self.0.take() {
            // SAFETY: the handle came from `CreateJobObjectW` and is closed once.
            #[allow(unsafe_code)]
            unsafe {
                let _ = windows::Win32::Foundation::CloseHandle(job);
            }
        }
    }
}

/// Resolves a program the way this application is willing to trust it.
///
/// Windows searches the application's own directory and the current directory
/// before `System32` and `PATH`, so a bare `winget` can be intercepted by
/// anyone able to write next to this executable. A configured path is used as
/// it is; a bare name is looked up only in the trusted directories.
fn resolve_program(program: &str) -> ProviderResult<std::path::PathBuf> {
    if program.contains(['/', '\\']) {
        return Ok(std::path::PathBuf::from(program));
    }
    let roots = trusted_roots();
    resolve_in(program, &roots)
}

/// Where a manager may legitimately live.
///
/// `WindowsApps` holds the per-user application execution aliases (WinGet's own
/// alias is one), `System32` holds Windows' own tools such as `schtasks.exe`.
fn trusted_roots() -> Vec<std::path::PathBuf> {
    let mut roots = Vec::new();
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        roots.push(
            std::path::Path::new(&local)
                .join("Microsoft")
                .join("WindowsApps"),
        );
    }
    if let Ok(system) = std::env::var("SystemRoot") {
        roots.push(std::path::Path::new(&system).join("System32"));
    }
    roots
}

fn resolve_in(program: &str, roots: &[std::path::PathBuf]) -> ProviderResult<std::path::PathBuf> {
    let mut looked = Vec::with_capacity(roots.len());
    for root in roots {
        for candidate in [root.join(format!("{program}.exe")), root.join(program)] {
            if candidate.is_file() {
                return Ok(candidate);
            }
            looked.push(candidate.display().to_string());
        }
    }
    Err(ProviderError::Unavailable {
        reason: format!(
            "{program} is not in any directory this application trusts ({}); install it or put it there rather than relying on PATH",
            if looked.is_empty() {
                "no trusted directory is known".to_owned()
            } else {
                looked.join(", ")
            }
        ),
    })
}

fn read_lossy(pipe: &mut impl Read) -> String {
    let mut bytes = Vec::new();
    // A read failure leaves the bytes gathered so far; the exit status and
    // stderr still describe the outcome.
    let _ = pipe.read_to_end(&mut bytes);
    decode_output(&bytes)
}

/// Decodes a console program's output.
///
/// Windows programs write their console output in the OEM code page, not
/// UTF-8, so a strict UTF-8 read would replace every non-ASCII character with
/// U+FFFD and lose the text (`schtasks` in Chinese reports "找不到" for a
/// missing task). UTF-8 is tried first because some sources emit it.
fn decode_output(bytes: &[u8]) -> String {
    if let Ok(text) = std::str::from_utf8(bytes) {
        return text.to_owned();
    }
    decode_oem(bytes)
}

#[cfg(windows)]
fn decode_oem(bytes: &[u8]) -> String {
    // SAFETY: `GetOEMCP` takes no arguments and returns a code page number.
    #[allow(unsafe_code)]
    let code_page = unsafe { GetOEMCP() };
    let length = bytes.len().min(i32::MAX as usize) as i32;
    // SAFETY: the pointer and length describe the live `bytes` slice, the
    // source is a `&[u8]` (so `*const i8` aliases it), and a null destination
    // with zero width asks only for the required length.
    #[allow(unsafe_code)]
    let wide_length = unsafe {
        MultiByteToWideChar(
            code_page,
            0,
            bytes.as_ptr().cast(),
            length,
            std::ptr::null_mut(),
            0,
        )
    };
    if wide_length <= 0 {
        return String::from_utf8_lossy(bytes).into_owned();
    }
    let mut wide = vec![0u16; wide_length as usize];
    // SAFETY: `wide` has exactly the capacity the previous call reported, and
    // the source slice is unchanged.
    #[allow(unsafe_code)]
    let written = unsafe {
        MultiByteToWideChar(
            code_page,
            0,
            bytes.as_ptr().cast(),
            length,
            wide.as_mut_ptr(),
            wide_length,
        )
    };
    if written <= 0 {
        return String::from_utf8_lossy(bytes).into_owned();
    }
    String::from_utf16_lossy(&wide[..written as usize])
}

#[cfg(not(windows))]
fn decode_oem(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[cfg(windows)]
#[allow(unsafe_code)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetOEMCP() -> u32;
    fn MultiByteToWideChar(
        code_page: u32,
        flags: u32,
        bytes: *const i8,
        length: i32,
        wide: *mut u16,
        wide_length: i32,
    ) -> i32;
}

fn join_reader(handle: Option<thread::JoinHandle<String>>) -> ProviderResult<String> {
    match handle {
        Some(handle) => handle.join().map_err(|_| ProviderError::InvalidOutput {
            reason: "output reader panicked".to_owned(),
        }),
        None => Ok(String::new()),
    }
}

fn spawn_error(program: &str, error: &std::io::Error) -> ProviderError {
    match error.kind() {
        std::io::ErrorKind::NotFound => ProviderError::Unavailable {
            reason: format!("{program} was not found on PATH"),
        },
        std::io::ErrorKind::PermissionDenied => ProviderError::PermissionDenied {
            reason: format!("cannot execute {program}: {error}"),
        },
        _ => ProviderError::Unavailable {
            reason: format!("cannot execute {program}: {error}"),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_program_is_reported_as_unavailable() {
        let runner = SystemCommandRunner;
        let request = CommandRequest::new("arca-test-definitely-missing-binary");
        assert!(matches!(
            runner.run(&request),
            Err(ProviderError::Unavailable { .. })
        ));
    }

    #[test]
    fn a_configured_path_is_used_as_it_is() {
        let looked = resolve_program("C:\\Tools\\winget.exe");
        assert_eq!(looked.ok(), Some("C:\\Tools\\winget.exe".into()));
    }

    #[cfg(windows)]
    #[test]
    fn a_bare_name_is_resolved_only_from_a_trusted_directory() {
        let winget = resolve_program("winget").expect("winget is installed on this machine");
        assert!(winget.is_absolute());
        assert!(
            winget
                .to_string_lossy()
                .to_lowercase()
                .contains("windowsapps"),
            "resolved to {}",
            winget.display()
        );
    }

    #[test]
    fn a_name_absent_from_every_trusted_directory_is_refused() {
        let empty = std::env::temp_dir().join("arca-runner-empty-root");
        let error = resolve_in("arca-test-definitely-missing-binary", &[empty]).unwrap_err();
        let ProviderError::Unavailable { reason } = error else {
            panic!("expected an unavailable error");
        };
        assert!(reason.contains("does not trust") || reason.contains("not in any directory"));
    }

    #[test]
    fn utf8_output_is_kept_as_written() {
        assert_eq!(decode_output("找不到".as_bytes()), "找不到");
        assert_eq!(decode_output(b"plain ascii"), "plain ascii");
    }

    #[cfg(windows)]
    #[test]
    fn oem_code_page_output_is_not_replaced_with_garbage() {
        // "找不到" in code page 936 (Simplified Chinese OEM).
        let bytes = [0xD5, 0xD2, 0xB2, 0xBB, 0xB5, 0xBD];
        let decoded = decode_output(&bytes);
        // SAFETY: `GetOEMCP` takes no arguments and returns a code page number.
        #[allow(unsafe_code)]
        let code_page = unsafe { GetOEMCP() };
        if code_page == 936 {
            assert_eq!(decoded, "找不到");
        }
        // Either way the bytes must not become replacement characters.
        assert!(!decoded.contains('\u{FFFD}'));
    }

    #[cfg(windows)]
    #[test]
    fn a_deadline_ends_the_installer_the_manager_started() {
        let root = std::env::var("SystemRoot").expect("SystemRoot");
        let powershell = std::path::Path::new(&root)
            .join("System32")
            .join("WindowsPowerShell")
            .join("v1.0")
            .join("powershell.exe");
        let ping = std::path::Path::new(&root)
            .join("System32")
            .join("ping.exe");
        let tasklist = std::path::Path::new(&root)
            .join("System32")
            .join("tasklist.exe");
        let pid_file = std::env::temp_dir().join(format!("arca-tree-{}.txt", std::process::id()));
        let _ = std::fs::remove_file(&pid_file);

        // The manager starts a long-running grandchild, records its pid and then
        // hangs past the deadline: exactly the shape a hung installer has.
        let script = format!(
            "$p = Start-Process -FilePath '{}' -ArgumentList '-n','120','127.0.0.1' -PassThru -WindowStyle Hidden; \
             Set-Content -Path '{}' -Value $p.Id; Start-Sleep -Seconds 120",
            ping.display(),
            pid_file.display()
        );
        let request = CommandRequest::new(powershell.display().to_string())
            .args(["-NoProfile", "-Command", script.as_str()])
            .with_timeout(Duration::from_secs(8));

        let outcome = SystemCommandRunner.run(&request);
        assert!(
            matches!(outcome, Err(ProviderError::Timeout)),
            "expected a deadline, got {outcome:?}"
        );

        let mut pid = None;
        for _ in 0..100 {
            if let Ok(text) = std::fs::read_to_string(&pid_file)
                && let Ok(parsed) = text.trim().parse::<u32>()
            {
                pid = Some(parsed);
                break;
            }
            thread::sleep(Duration::from_millis(50));
        }
        let pid = pid.expect("the manager never reported the pid it started");
        let _ = std::fs::remove_file(&pid_file);

        // The grandchild must be gone with the manager, not left unsupervised.
        let mut alive = true;
        for _ in 0..40 {
            let listing = std::process::Command::new(&tasklist)
                .args(["/FI", &format!("PID eq {pid}"), "/NH"])
                .output()
                .expect("tasklist runs");
            let text = String::from_utf8_lossy(&listing.stdout);
            alive = text.contains(&pid.to_string()) && !text.contains("No tasks");
            if !alive {
                break;
            }
            thread::sleep(Duration::from_millis(100));
        }
        assert!(!alive, "the installer {pid} outlived its manager");
    }

    #[test]
    fn request_keeps_arguments_verbatim() {
        let request = CommandRequest::new("winget")
            .arg("search")
            .args(["--source", "winget"])
            .with_timeout(Duration::from_secs(5));
        assert_eq!(request.program, "winget");
        assert_eq!(request.args, ["search", "--source", "winget"]);
        assert_eq!(request.timeout, Duration::from_secs(5));
    }
}
