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
        let mut command = Command::new(&request.program);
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

        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        let stdout_reader = stdout.map(|mut pipe| thread::spawn(move || read_lossy(&mut pipe)));
        let stderr_reader = stderr.map(|mut pipe| thread::spawn(move || read_lossy(&mut pipe)));

        let deadline = Instant::now() + request.timeout;
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break Ok(status),
                Ok(None) if Instant::now() >= deadline => {
                    let _ = child.kill();
                    let _ = child.wait();
                    break Err(ProviderError::Timeout);
                }
                Ok(None) => thread::sleep(Duration::from_millis(25)),
                Err(error) => {
                    let _ = child.kill();
                    let _ = child.wait();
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
