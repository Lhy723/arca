//! Task Scheduler specification for the closed-window maintenance mode.
//!
//! This module only builds the exact `schtasks` argument vectors and parses
//! the task definition. It never registers, changes or removes a task: that is
//! a machine configuration change which requires explicit user authorization
//! in the UI, and it has not been verified on an authorized Windows VM yet.

use std::path::Path;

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

    /// Arguments for `schtasks`, passed as an argument vector, never a shell.
    pub fn create_args(&self) -> Vec<String> {
        vec![
            "/Create".to_owned(),
            "/TN".to_owned(),
            TASK_NAME.to_owned(),
            "/TR".to_owned(),
            self.task_run(),
            "/SC".to_owned(),
            "DAILY".to_owned(),
            "/ST".to_owned(),
            self.start_time(),
            "/RL".to_owned(),
            "LIMITED".to_owned(),
            "/F".to_owned(),
        ]
    }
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
        let args = registration().create_args();
        assert_eq!(
            args,
            vec![
                "/Create",
                "/TN",
                TASK_NAME,
                "/TR",
                r#""C:\Program Files\Arca\arca-app.exe" --update-worker"#,
                "/SC",
                "DAILY",
                "/ST",
                "03:15",
                "/RL",
                "LIMITED",
                "/F",
            ]
        );
        for arg in &args {
            assert!(!arg.contains("cmd"), "no shell wrapper: {arg}");
            assert!(!arg.contains("powershell"), "no shell wrapper: {arg}");
        }
    }

    #[test]
    fn worker_path_with_spaces_stays_one_task_run_token() {
        let args = registration().create_args();
        let run = args
            .iter()
            .position(|arg| arg == "/TR")
            .and_then(|index| args.get(index + 1))
            .expect("task run");
        assert!(run.starts_with('"'));
        assert!(run.ends_with(WORKER_FLAG));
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
}
