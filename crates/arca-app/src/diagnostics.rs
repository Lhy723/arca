//! Opt-in local timing records. Nothing leaves the machine; the file is only
//! written when `ARCA_DIAGNOSTICS=1` is set in the environment.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

fn enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var_os("ARCA_DIAGNOSTICS").is_some_and(|value| value == "1"))
}

fn log_path() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("USERPROFILE")
                .map(|home| PathBuf::from(home).join("AppData").join("Local"))
        })?;
    Some(base.join("Arca").join("logs").join("diagnostics.jsonl"))
}

const MAX_DIAGNOSTIC_BYTES: u64 = 2 * 1024 * 1024;

/// Keeps diagnostics bounded; one previous file is enough for local analysis.
fn rotate_if_needed(path: &std::path::Path) {
    let Ok(metadata) = fs::metadata(path) else {
        return;
    };
    if metadata.len() < MAX_DIAGNOSTIC_BYTES {
        return;
    }
    let rotated = path.with_extension("jsonl.1");
    let _ = fs::remove_file(&rotated);
    let _ = fs::rename(path, rotated);
}

/// Appends one timing record. Failures are ignored: diagnostics must never
/// change the behaviour of the application.
pub(crate) fn record(label: &str, millis: u128) {
    if !enabled() {
        return;
    }
    let Some(path) = log_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or_default();
    rotate_if_needed(&path);
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(
            file,
            r#"{{"at_unix":{at},"label":"{label}","millis":{millis}}}"#
        );
    }
}
