//! Task Scheduler specification for the closed-window maintenance mode.
//!
//! The module builds the exact `schtasks` argument vectors, parses the task
//! definition, and applies one request through a [`CommandRunner`]. Applying a
//! request changes this machine's scheduled tasks, so the UI asks first and
//! the request is made only for Arca's own task; the live registration itself
//! still needs an authorized Windows VM before it can count as verified.

use std::path::Path;
use std::time::Duration;

use arca_providers::{CommandOutput, CommandRequest, CommandRunner};

/// The executable that owns Task Scheduler tasks on Windows.
pub const SCHTASKS: &str = "schtasks.exe";

/// How long one `schtasks` request may take before it is abandoned.
const SCHTASKS_TIMEOUT: Duration = Duration::from_secs(30);

/// The per-user task Arca owns when the user selects Task Scheduler mode.
pub const TASK_NAME: &str = "Arca\\AutomaticUpdates";

/// The worker flag that runs one maintenance pass without a window.
pub const WORKER_FLAG: &str = "--update-worker";

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum SchedulerError {
    #[error("maintenance start minute {0} is outside a day")]
    InvalidStartMinute(u16),
    #[error("the worker path is empty")]
    EmptyWorkerPath,
    #[error("schtasks could not run: {0}")]
    Unavailable(String),
    #[error("schtasks refused the request: {0}")]
    Refused(String),
    #[error("the registered task does not run this worker")]
    Mismatch,
}

/// One desired registration: which binary runs, and at which local minute.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskRegistration {
    worker: String,
    start_minute: u16,
}

impl TaskRegistration {
    /// Builds a registration, refusing values the scheduler would reject.
    pub fn new(worker: &Path, start_minute: u16) -> Result<Self, SchedulerError> {
        let worker = worker.to_string_lossy().trim().to_owned();
        if start_minute >= 24 * 60 {
            return Err(SchedulerError::InvalidStartMinute(start_minute));
        }
        if worker.is_empty() {
            return Err(SchedulerError::EmptyWorkerPath);
        }
        Ok(Self {
            worker,
            start_minute,
        })
    }

    pub fn worker(&self) -> &str {
        &self.worker
    }

    pub fn start_minute(&self) -> u16 {
        self.start_minute
    }

    /// The exact task-run string, quoted so a path with spaces stays one token.
    pub fn task_run(&self) -> String {
        format!("\"{}\" {WORKER_FLAG}", self.worker)
    }

    /// `HH:MM` in 24-hour form, as `schtasks /ST` expects.
    pub fn start_time(&self) -> String {
        format!(
            "{:02}:{:02}",
            self.start_minute / 60,
            self.start_minute % 60
        )
    }

    /// The task definition, as Task Scheduler's own XML.
    ///
    /// `schtasks /Create` cannot express the settings this task needs, and its
    /// defaults are wrong for a maintenance pass: a missed run never starts and
    /// a laptop on battery never runs it at all. The document states them
    /// instead, so the worker is not silently skipped.
    pub fn xml(&self) -> String {
        let command = escape(&self.worker);
        let arguments = WORKER_FLAG;
        format!(
            r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Author>Arca</Author>
    <Description>Checks for software updates without an open Arca window.</Description>
  </RegistrationInfo>
  <Triggers>
    <CalendarTrigger>
      <StartBoundary>1970-01-01T{start}</StartBoundary>
      <Enabled>true</Enabled>
      <ScheduleByDay>
        <DaysInterval>1</DaysInterval>
      </ScheduleByDay>
    </CalendarTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author">
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>LeastPrivilege</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <AllowHardTerminate>true</AllowHardTerminate>
    <StartWhenAvailable>true</StartWhenAvailable>
    <RunOnlyIfNetworkAvailable>false</RunOnlyIfNetworkAvailable>
    <IdleSettings>
      <StopOnIdleEnd>false</StopOnIdleEnd>
      <RestartOnIdle>false</RestartOnIdle>
    </IdleSettings>
    <AllowStartOnDemand>true</AllowStartOnDemand>
    <Enabled>true</Enabled>
    <Hidden>false</Hidden>
    <RunOnlyIfIdle>false</RunOnlyIfIdle>
    <WakeToRun>false</WakeToRun>
    <ExecutionTimeLimit>PT2H</ExecutionTimeLimit>
    <Priority>7</Priority>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>{command}</Command>
      <Arguments>{arguments}</Arguments>
    </Exec>
  </Actions>
</Task>
"#,
            start = self.start_time_padded(),
        )
    }

    /// Arguments for `schtasks`, passed as an argument vector, never a shell.
    pub fn create_args(&self, xml: &Path) -> Vec<String> {
        vec![
            "/Create".to_owned(),
            "/TN".to_owned(),
            TASK_NAME.to_owned(),
            "/XML".to_owned(),
            xml.display().to_string(),
            "/F".to_owned(),
        ]
    }

    /// `StartBoundary` needs seconds; the date is replaced by the scheduler.
    fn start_time_padded(&self) -> String {
        format!("{}:00", self.start_time())
    }
}

/// Escapes text for an XML text node.
fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Where one create writes its document; unique per call and removed after.
fn document_path() -> std::path::PathBuf {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let serial = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    std::env::temp_dir().join(format!("arca-task-{}-{serial}.xml", std::process::id()))
}

/// Writes the document the way `schtasks /XML` reads it: UTF-16 with a BOM.
fn write_document(path: &Path, xml: &str) -> Result<(), SchedulerError> {
    let mut bytes = Vec::with_capacity(xml.len() * 2 + 2);
    bytes.extend_from_slice(&[0xFF, 0xFE]);
    for unit in xml.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    std::fs::write(path, bytes).map_err(|error| SchedulerError::Unavailable(error.to_string()))
}

/// Arguments that remove Arca's own task.
pub fn delete_args() -> Vec<String> {
    vec![
        "/Delete".to_owned(),
        "/TN".to_owned(),
        TASK_NAME.to_owned(),
        "/F".to_owned(),
    ]
}

/// Arguments that read the task definition as XML rather than localized text.
pub fn query_args() -> Vec<String> {
    vec![
        "/Query".to_owned(),
        "/TN".to_owned(),
        TASK_NAME.to_owned(),
        "/XML".to_owned(),
    ]
}

/// The parts of a registered task Arca is willing to rely on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegisteredTask {
    command: Option<String>,
    arguments: Option<String>,
    start_boundary: Option<String>,
}

impl RegisteredTask {
    pub fn command(&self) -> Option<&str> {
        self.command.as_deref()
    }

    pub fn arguments(&self) -> Option<&str> {
        self.arguments.as_deref()
    }

    pub fn start_boundary(&self) -> Option<&str> {
        self.start_boundary.as_deref()
    }

    /// Whether this definition runs exactly the requested worker and flag.
    pub fn runs(&self, registration: &TaskRegistration) -> bool {
        let command = self.command().unwrap_or_default().trim_matches('"');
        let worker = registration.worker().trim_matches('"');
        command.eq_ignore_ascii_case(worker)
            && self.arguments().unwrap_or_default().trim() == WORKER_FLAG
    }
}

/// What the machine currently says about Arca's task.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TaskQuery {
    /// The task exists and its definition was read.
    Registered(RegisteredTask),
    /// The machine states that no such task exists.
    Missing,
    /// The task could not be read; the message is `schtasks`' own text.
    Unknown(String),
}

/// Reads Arca's task. A message that does not state "not found" stays unknown
/// rather than pretending the task is absent.
pub fn query_task(runner: &dyn CommandRunner) -> TaskQuery {
    let request = CommandRequest::new(SCHTASKS)
        .args(query_args())
        .with_timeout(SCHTASKS_TIMEOUT);
    let output = match runner.run(&request) {
        Ok(output) => output,
        Err(error) => return TaskQuery::Unknown(error.to_string()),
    };
    if let Some(task) = parse_registered_task(&output.stdout) {
        return TaskQuery::Registered(task);
    }
    let text = message(&output);
    if output.code == Some(0) {
        TaskQuery::Unknown(if text.is_empty() {
            "schtasks returned no task definition".to_owned()
        } else {
            text
        })
    } else if looks_missing(&text) {
        TaskQuery::Missing
    } else {
        TaskQuery::Unknown(text)
    }
}

/// Creates or replaces Arca's task, then proves the machine accepted it.
pub fn create_task(
    runner: &dyn CommandRunner,
    registration: &TaskRegistration,
) -> Result<RegisteredTask, SchedulerError> {
    let xml = document_path();
    write_document(&xml, &registration.xml())?;
    let request = CommandRequest::new(SCHTASKS)
        .args(registration.create_args(&xml))
        .with_timeout(SCHTASKS_TIMEOUT);
    let output = runner.run(&request);
    // The document has done its work either way; a leftover would confuse the
    // next comparison against the machine.
    let _ = std::fs::remove_file(&xml);
    let output = output.map_err(|error| SchedulerError::Unavailable(error.to_string()))?;
    if output.code != Some(0) {
        return Err(SchedulerError::Refused(failure_text(&output)));
    }
    match query_task(runner) {
        TaskQuery::Registered(task) if task.runs(registration) => Ok(task),
        TaskQuery::Registered(_) => Err(SchedulerError::Mismatch),
        TaskQuery::Missing => Err(SchedulerError::Refused(
            "the task was not found after it was created".to_owned(),
        )),
        TaskQuery::Unknown(message) => Err(SchedulerError::Refused(message)),
    }
}

/// Removes Arca's task. A task that is already gone counts as removed.
pub fn remove_task(runner: &dyn CommandRunner) -> Result<(), SchedulerError> {
    let request = CommandRequest::new(SCHTASKS)
        .args(delete_args())
        .with_timeout(SCHTASKS_TIMEOUT);
    let output = runner
        .run(&request)
        .map_err(|error| SchedulerError::Unavailable(error.to_string()))?;
    if output.code == Some(0) || looks_missing(&message(&output)) {
        Ok(())
    } else {
        Err(SchedulerError::Refused(failure_text(&output)))
    }
}

fn message(output: &CommandOutput) -> String {
    let stderr = output.stderr.trim();
    if stderr.is_empty() {
        output.stdout.trim().to_owned()
    } else {
        stderr.to_owned()
    }
}

fn failure_text(output: &CommandOutput) -> String {
    let text = message(output);
    if text.is_empty() {
        format!("schtasks exited with {:?}", output.code)
    } else {
        text
    }
}

/// Recognises the documented "no such task" report in English and Chinese.
/// Any other failure stays unknown, because guessing would show the user a
/// task that is missing when it may merely be unreadable.
fn looks_missing(text: &str) -> bool {
    let lower = text.to_lowercase();
    lower.contains("cannot find") || text.contains("找不到")
}

/// Reads the stable fields out of `schtasks /Query /XML`.
pub fn parse_registered_task(xml: &str) -> Option<RegisteredTask> {
    if !xml.contains("<Task ") && !xml.contains("<Task>") {
        return None;
    }
    Some(RegisteredTask {
        command: element_text(xml, "Command"),
        arguments: element_text(xml, "Arguments"),
        start_boundary: element_text(xml, "StartBoundary"),
    })
}

fn element_text(xml: &str, name: &str) -> Option<String> {
    let open = format!("<{name}>");
    let close = format!("</{name}>");
    let start = xml.find(&open)? + open.len();
    let end = xml[start..].find(&close)? + start;
    let value = xml[start..end].trim();
    if value.is_empty() {
        None
    } else {
        Some(value.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn registration() -> TaskRegistration {
        TaskRegistration::new(Path::new(r"C:\Program Files\Arca\arca-app.exe"), 195)
            .expect("valid registration")
    }

    #[test]
    fn create_arguments_are_exact_and_shell_free() {
        let path = Path::new(r"C:\Temp\arca-task-1.xml");
        let args = registration().create_args(path);
        assert_eq!(
            args,
            vec![
                "/Create",
                "/TN",
                TASK_NAME,
                "/XML",
                r"C:\Temp\arca-task-1.xml",
                "/F",
            ]
        );
        for arg in &args {
            assert!(!arg.contains("cmd"), "no shell wrapper: {arg}");
            assert!(!arg.contains("powershell"), "no shell wrapper: {arg}");
        }
    }

    /// The XML is the only place these settings exist, so each one that keeps
    /// the worker from being skipped has to be there.
    #[test]
    fn the_document_asks_for_a_run_that_is_not_skipped() {
        let xml = registration().xml();
        assert!(xml.contains("<StartWhenAvailable>true</StartWhenAvailable>"));
        assert!(xml.contains("<DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>"));
        assert!(xml.contains("<StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>"));
        assert!(xml.contains("<MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>"));
        assert!(xml.contains("<ExecutionTimeLimit>PT2H</ExecutionTimeLimit>"));
        assert!(!xml.contains("<LeastPrivilege>"));
        assert!(xml.contains("<RunLevel>LeastPrivilege</RunLevel>"));
        assert!(xml.contains("<LogonType>InteractiveToken</LogonType>"));
        assert!(xml.contains("<ScheduleByDay>"));
        assert!(xml.contains("<DaysInterval>1</DaysInterval>"));
        assert!(xml.contains("<StartBoundary>1970-01-01T03:15:00</StartBoundary>"));
        assert!(xml.contains(r"<Command>C:\Program Files\Arca\arca-app.exe</Command>"));
        assert!(xml.contains("<Arguments>--update-worker</Arguments>"));
    }

    #[test]
    fn a_worker_path_with_an_ampersand_stays_valid_xml() {
        let registration =
            TaskRegistration::new(Path::new(r"C:\A & B\arca-app.exe"), 0).expect("valid");
        assert!(registration.xml().contains(r"C:\A &amp; B\arca-app.exe"));
    }

    #[test]
    fn the_document_is_written_as_utf16_with_a_bom() {
        let path = document_path();
        write_document(&path, "<Task/>").expect("written");
        let bytes = std::fs::read(&path).expect("read back");
        std::fs::remove_file(&path).expect("removed");
        assert_eq!(&bytes[..2], &[0xFF, 0xFE]);
        let units: Vec<u16> = bytes[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u16::from_le_bytes(*pair))
            .collect();
        assert_eq!(String::from_utf16(&units).expect("utf-16"), "<Task/>");
    }

    #[test]
    fn invalid_start_minutes_and_empty_paths_are_refused() {
        assert_eq!(
            TaskRegistration::new(Path::new("arca.exe"), 1440),
            Err(SchedulerError::InvalidStartMinute(1440))
        );
        assert_eq!(
            TaskRegistration::new(Path::new("   "), 60),
            Err(SchedulerError::EmptyWorkerPath)
        );
    }

    #[test]
    fn query_and_delete_target_only_arcas_own_task() {
        assert_eq!(delete_args(), vec!["/Delete", "/TN", TASK_NAME, "/F"]);
        assert_eq!(query_args(), vec!["/Query", "/TN", TASK_NAME, "/XML"]);
    }

    #[derive(Debug)]
    struct FakeRunner {
        replies: std::sync::Mutex<std::collections::VecDeque<CommandOutput>>,
        requests: std::sync::Mutex<Vec<CommandRequest>>,
    }

    impl FakeRunner {
        fn new(replies: Vec<CommandOutput>) -> Self {
            Self {
                replies: std::sync::Mutex::new(replies.into()),
                requests: std::sync::Mutex::new(Vec::new()),
            }
        }

        fn requests(&self) -> Vec<CommandRequest> {
            self.requests.lock().expect("requests").clone()
        }
    }

    impl CommandRunner for FakeRunner {
        fn run(&self, request: &CommandRequest) -> arca_core::ProviderResult<CommandOutput> {
            self.requests
                .lock()
                .expect("requests")
                .push(request.clone());
            Ok(self
                .replies
                .lock()
                .expect("replies")
                .pop_front()
                .unwrap_or(CommandOutput {
                    code: Some(0),
                    stdout: String::new(),
                    stderr: String::new(),
                }))
        }
    }

    fn reply(code: i32, stdout: &str, stderr: &str) -> CommandOutput {
        CommandOutput {
            code: Some(code),
            stdout: stdout.to_owned(),
            stderr: stderr.to_owned(),
        }
    }

    const ARCA_TASK_XML: &str = r#"<Task version="1.2"><Triggers><CalendarTrigger><StartBoundary>2026-12-17T03:15:00</StartBoundary></CalendarTrigger></Triggers><Actions><Exec><Command>C:\Program Files\Arca\arca-app.exe</Command><Arguments>--update-worker</Arguments></Exec></Actions></Task>"#;

    #[test]
    fn create_sends_the_exact_vector_then_reads_the_task_back() {
        let runner = FakeRunner::new(vec![
            reply(
                0,
                "SUCCESS: The scheduled task was successfully created.",
                "",
            ),
            reply(0, ARCA_TASK_XML, ""),
        ]);
        let task = create_task(&runner, &registration()).expect("created");
        assert_eq!(task.start_boundary(), Some("2026-12-17T03:15:00"));
        let requests = runner.requests();
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[0].program, SCHTASKS);
        assert_eq!(
            requests[0].args,
            registration().create_args(Path::new(&requests[0].args[4]))
        );
        assert!(requests[0].args[4].ends_with(".xml"));
        assert_eq!(requests[1].args, query_args());
        for request in &requests {
            assert_eq!(request.timeout, SCHTASKS_TIMEOUT);
        }
    }

    #[test]
    fn create_refuses_a_task_that_would_run_something_else() {
        let runner = FakeRunner::new(vec![
            reply(0, "", ""),
            reply(
                0,
                r#"<Task><Actions><Exec><Command>C:\Other\app.exe</Command><Arguments>--update-worker</Arguments></Exec></Actions></Task>"#,
                "",
            ),
        ]);
        assert_eq!(
            create_task(&runner, &registration()),
            Err(SchedulerError::Mismatch)
        );
    }

    #[test]
    fn create_reports_schtasks_own_refusal_text() {
        let runner = FakeRunner::new(vec![reply(1, "", "ERROR: Access is denied.")]);
        assert_eq!(
            create_task(&runner, &registration()),
            Err(SchedulerError::Refused(
                "ERROR: Access is denied.".to_owned()
            ))
        );
    }

    #[test]
    fn a_missing_task_is_distinct_from_an_unreadable_one() {
        let missing = FakeRunner::new(vec![reply(
            1,
            "",
            "ERROR: The system cannot find the file specified.",
        )]);
        assert_eq!(query_task(&missing), TaskQuery::Missing);

        let denied = FakeRunner::new(vec![reply(1, "", "ERROR: Access is denied.")]);
        assert_eq!(
            query_task(&denied),
            TaskQuery::Unknown("ERROR: Access is denied.".to_owned())
        );
    }

    #[test]
    fn removal_tolerates_a_task_that_is_already_gone() {
        let runner = FakeRunner::new(vec![reply(
            1,
            "",
            "ERROR: The system cannot find the file specified.",
        )]);
        assert_eq!(remove_task(&runner), Ok(()));
        assert_eq!(runner.requests()[0].args, delete_args());
    }

    #[test]
    fn registered_task_xml_is_read_without_localized_text() {
        let xml = r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo><Description>Arca automatic updates</Description></RegistrationInfo>
  <Triggers><CalendarTrigger><StartBoundary>2026-12-17T03:15:00</StartBoundary></CalendarTrigger></Triggers>
  <Actions Context="Author"><Exec>
    <Command>C:\Program Files\Arca\arca-app.exe</Command>
    <Arguments>--update-worker</Arguments>
  </Exec></Actions>
</Task>"#;
        let task = parse_registered_task(xml).expect("valid task xml");
        assert_eq!(task.command(), Some(r"C:\Program Files\Arca\arca-app.exe"));
        assert_eq!(task.arguments(), Some("--update-worker"));
        assert_eq!(task.start_boundary(), Some("2026-12-17T03:15:00"));
        assert!(parse_registered_task("<html>not a task</html>").is_none());
    }

    #[test]
    fn only_the_requested_worker_counts_as_registered() {
        let xml = ARCA_TASK_XML;
        let task = parse_registered_task(xml).expect("valid task xml");
        assert!(task.runs(&registration()));
        assert!(
            !task.runs(
                &TaskRegistration::new(Path::new(r"C:\Elsewhere\arca-app.exe"), 195)
                    .expect("valid registration")
            )
        );
    }
}
