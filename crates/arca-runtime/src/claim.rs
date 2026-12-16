//! Single-pass claiming for unattended update runs.
//!
//! A pass claim is a file created with `create_new`: the OS gives exactly one
//! process the right to run a maintenance pass. A claim older than
//! [`STALE_AFTER_SECS`] is assumed to belong to a crashed run and may be taken
//! over once, so a killed worker cannot block maintenance forever.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use arca_storage::StorageError;
use serde::{Deserialize, Serialize};

/// How long a claim is trusted before another process may take it over.
pub const STALE_AFTER_SECS: u64 = 30 * 60;

#[derive(Debug, Deserialize, Serialize)]
struct ClaimFile {
    pid: u32,
    started_at_unix: u64,
}

/// An owned maintenance-pass claim, released on drop.
#[derive(Debug)]
pub struct PassClaim {
    path: PathBuf,
    pid: u32,
    started_at_unix: u64,
}

/// Why a pass did not start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClaimError {
    /// Another live process holds the claim.
    Held,
}

impl PassClaim {
    /// Tries to take the pass claim at `path`.
    ///
    /// Returns `Ok(None)` while another process holds a fresh claim. A stale
    /// claim is removed and acquisition is retried exactly once.
    pub fn acquire(path: &Path, now_unix: u64) -> Result<Option<Self>, StorageError> {
        for _ in 0..2 {
            match Self::create(path, now_unix) {
                Ok(claim) => return Ok(Some(claim)),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                    if Self::remove_if_stale(path, now_unix)? {
                        continue;
                    }
                    return Ok(None);
                }
                Err(error) => return Err(io_error("create pass claim", path, error)),
            }
        }
        Ok(None)
    }

    fn create(path: &Path, now_unix: u64) -> io::Result<Self> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let pid = std::process::id();
        let body = serde_json::to_vec(&ClaimFile {
            pid,
            started_at_unix: now_unix,
        })
        .map_err(io::Error::other)?;
        let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
        file.write_all(&body)?;
        file.sync_all()?;
        Ok(Self {
            path: path.to_path_buf(),
            pid,
            started_at_unix: now_unix,
        })
    }

    fn remove_if_stale(path: &Path, now_unix: u64) -> Result<bool, StorageError> {
        let bytes = match fs::read(path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(true),
            Err(error) => return Err(io_error("read pass claim", path, error)),
        };
        let claim: ClaimFile = match serde_json::from_slice(&bytes) {
            Ok(claim) => claim,
            // An unreadable claim cannot prove a live run: treat it as stale.
            Err(_) => {
                fs::remove_file(path)
                    .map_err(|error| io_error("remove unreadable pass claim", path, error))?;
                return Ok(true);
            }
        };
        if now_unix.saturating_sub(claim.started_at_unix) < STALE_AFTER_SECS {
            return Ok(false);
        }
        match fs::remove_file(path) {
            Ok(()) => Ok(true),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(true),
            Err(error) => Err(io_error("remove stale pass claim", path, error)),
        }
    }

    /// Releases the claim. A foreign claim left by a takeover is never removed.
    pub fn release(self) -> Result<(), StorageError> {
        self.release_inner()
    }

    fn release_inner(&self) -> Result<(), StorageError> {
        let bytes = match fs::read(&self.path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(io_error("read pass claim", &self.path, error)),
        };
        let Ok(claim) = serde_json::from_slice::<ClaimFile>(&bytes) else {
            return Ok(());
        };
        if claim.pid != self.pid || claim.started_at_unix != self.started_at_unix {
            return Ok(());
        }
        match fs::remove_file(&self.path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(io_error("remove pass claim", &self.path, error)),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for PassClaim {
    fn drop(&mut self) {
        let _ = self.release_inner();
    }
}

/// Current unix time in seconds; errors are treated as the epoch.
pub fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0)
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

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(label: &str) -> Self {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|elapsed| elapsed.as_nanos())
                .unwrap_or(0);
            let path = std::env::temp_dir()
                .join(format!("arca-claim-{label}-{}-{nanos}", std::process::id()));
            std::fs::create_dir_all(&path).expect("temp dir");
            Self(path)
        }

        fn file(&self) -> PathBuf {
            self.0.join("update-pass.lock")
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn only_one_live_claim_exists() {
        let dir = TempDir::new("exclusive");
        let first = PassClaim::acquire(&dir.file(), 1_000).expect("acquire first");
        assert!(first.is_some());
        assert!(
            PassClaim::acquire(&dir.file(), 1_001)
                .expect("attempt second")
                .is_none()
        );
    }

    #[test]
    fn a_released_claim_can_be_taken_again() {
        let dir = TempDir::new("release");
        let claim = PassClaim::acquire(&dir.file(), 1_000)
            .expect("acquire")
            .expect("first claim");
        claim.release().expect("release");
        assert!(
            PassClaim::acquire(&dir.file(), 1_001)
                .expect("reacquire")
                .is_some()
        );
    }

    #[test]
    fn a_stale_claim_is_taken_over_once() {
        let dir = TempDir::new("stale");
        let held = PassClaim::acquire(&dir.file(), 1_000)
            .expect("acquire")
            .expect("first claim");
        std::mem::forget(held);
        let late = 1_000 + STALE_AFTER_SECS + 1;
        assert!(
            PassClaim::acquire(&dir.file(), late)
                .expect("takeover")
                .is_some()
        );
    }

    #[test]
    fn unreadable_claims_do_not_block_forever() {
        let dir = TempDir::new("garbage");
        std::fs::write(dir.file(), b"not json").expect("write garbage");
        assert!(
            PassClaim::acquire(&dir.file(), 5)
                .expect("recover")
                .is_some()
        );
    }
}
