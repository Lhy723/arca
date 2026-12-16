//! Durable, append-only audit records for unattended maintenance.
//!
//! One JSON object per line makes the log appendable without rewriting history
//! and readable after a crash. Records contain no credentials, no full command
//! lines and no user paths beyond the package identity.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use arca_core::{JobState, OperationKind, PackageRef, ProviderKind, SourceId};

use arca_storage::StorageError;
use serde::{Deserialize, Serialize};

/// One audited decision or outcome.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditRecord {
    /// Stable record id; the operation id when a mutation ran.
    pub id: String,
    /// Mutation kind, or `None` for a decision that ran nothing.
    pub kind: Option<String>,
    pub provider: String,
    pub source: String,
    pub package: String,
    pub version: Option<String>,
    pub state: String,
    /// Human-readable reason for a skip or failure.
    pub message: Option<String>,
    pub at_unix: u64,
}

impl AuditRecord {
    /// Builds a record from typed domain values.
    pub fn for_package(
        id: String,
        kind: Option<OperationKind>,
        package: &PackageRef,
        version: Option<&str>,
        state: JobState,
        message: Option<&str>,
    ) -> Self {
        Self {
            id,
            kind: kind.map(|kind| kind.as_str().to_owned()),
            provider: package.provider.as_str().to_owned(),
            source: package.source.as_str().to_owned(),
            package: package.id.as_str().to_owned(),
            version: version.map(str::to_owned),
            state: state.as_str().to_owned(),
            message: message.map(str::to_owned),
            at_unix: 0,
        }
    }

    pub fn at(mut self, at_unix: u64) -> Self {
        self.at_unix = at_unix;
        self
    }

    pub fn source_id(&self) -> Option<SourceId> {
        SourceId::new(self.source.clone()).ok()
    }

    pub fn provider_kind(&self) -> Option<ProviderKind> {
        match self.provider.as_str() {
            "winget" => Some(ProviderKind::Winget),
            "msstore" => Some(ProviderKind::MsStore),
            "scoop" => Some(ProviderKind::Scoop),
            _ => None,
        }
    }

    fn to_line(&self) -> Result<Vec<u8>, StorageError> {
        let mut line = serde_json::to_vec(self).map_err(|error| StorageError::Corrupt {
            path: PathBuf::new(),
            reason: error.to_string(),
        })?;
        line.push(b'\n');
        Ok(line)
    }
}

/// Append-only audit log file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuditLog {
    path: PathBuf,
}

impl AuditLog {
    pub fn at(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Appends one record, creating the file and its directory when needed.
    pub fn append(&self, record: &AuditRecord) -> Result<(), StorageError> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)
                .map_err(|error| io_error("create audit directory", parent, error))?;
        }
        let mut line = record.to_line()?;
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
            .map_err(|error| io_error("open audit log", &self.path, error))?;
        file.write_all(&line)
            .map_err(|error| io_error("append audit log", &self.path, error))?;
        line.clear();
        file.sync_data()
            .map_err(|error| io_error("flush audit log", &self.path, error))
    }

    /// Reads every record; a malformed line is reported, never guessed around.
    pub fn records(&self) -> Result<Vec<AuditRecord>, StorageError> {
        let bytes = match fs::read(&self.path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(io_error("read audit log", &self.path, error)),
        };
        let mut records = Vec::new();
        for (index, line) in bytes.split(|byte| *byte == b'\n').enumerate() {
            if line.is_empty() {
                continue;
            }
            let record = serde_json::from_slice(line).map_err(|error| StorageError::Corrupt {
                path: self.path.clone(),
                reason: format!("line {}: {error}", index + 1),
            })?;
            records.push(record);
        }
        Ok(records)
    }
}

fn io_error(action: &'static str, path: &Path, source: io::Error) -> StorageError {
    StorageError::Io {
        action,
        path: path.to_path_buf(),
        source,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|elapsed| elapsed.as_nanos())
            .unwrap_or(0);
        let path =
            std::env::temp_dir().join(format!("arca-audit-{label}-{}-{nanos}", std::process::id()));
        std::fs::create_dir_all(&path).expect("temp dir");
        path
    }

    fn record(id: &str, state: String, message: Option<&str>) -> AuditRecord {
        AuditRecord {
            id: id.to_owned(),
            kind: Some("update".to_owned()),
            provider: "winget".to_owned(),
            source: "winget".to_owned(),
            package: "Git.Git".to_owned(),
            version: Some("2.56.1.2".to_owned()),
            state,
            message: message.map(str::to_owned),
            at_unix: 10,
        }
    }

    #[test]
    fn records_append_and_read_back_in_order() {
        let dir = temp_dir("roundtrip");
        let log = AuditLog::at(dir.join("logs/operations.jsonl"));
        let first = record("job-1", JobState::Succeeded.as_str().to_owned(), None);
        let second = record(
            "job-2",
            JobState::Failed.as_str().to_owned(),
            Some("exit code 1"),
        );
        log.append(&first).expect("append first");
        log.append(&second).expect("append second");
        assert_eq!(log.records().expect("read"), vec![first, second]);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_missing_log_reads_as_empty() {
        let dir = temp_dir("missing");
        let log = AuditLog::at(dir.join("logs/operations.jsonl"));
        assert!(log.records().expect("read").is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn malformed_lines_are_reported() {
        let dir = temp_dir("corrupt");
        let path = dir.join("operations.jsonl");
        std::fs::write(&path, b"{\"id\":\"broken\"}\n").expect("write");
        let error = AuditLog::at(path).records().expect_err("must report");
        assert!(matches!(error, StorageError::Corrupt { .. }));
        let _ = std::fs::remove_dir_all(dir);
    }
}
