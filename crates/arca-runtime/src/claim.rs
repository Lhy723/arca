//! Single-pass claiming for unattended update runs.
//!
//! On Windows the claim is an exclusively opened file: the OS refuses every
//! second handle (`share_mode(0)`), so two processes cannot both believe they
//! own a pass, and a crashed process releases the claim when its handle dies.
//! Metadata inside the file is informational, and its modification time is the
//! liveness heartbeat a long pass refreshes before each mutation.
//!
//! Other platforms fall back to `create_new` plus an atomic rename takeover of
//! a stale file, because this application only ships on Windows.

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use arca_storage::StorageError;
use serde::{Deserialize, Serialize};

/// How long a claim without a heartbeat is trusted before another process may
/// take it over. A running pass refreshes the claim before each mutation.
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
    file: Option<File>,
    started_at_unix: u64,
}

impl PassClaim {
    /// Tries to take the pass claim at `path`.
    ///
    /// Returns `Ok(None)` while another process holds a claim or a fresh
    /// unreadable claim exists. A claim whose heartbeat is older than
    /// [`STALE_AFTER_SECS`] is taken over.
    pub fn acquire(path: &Path, now_unix: u64) -> Result<Option<Self>, StorageError> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|error| io_error("create claim directory", path, error))?;
        }
        #[cfg(windows)]
        {
            Self::acquire_exclusive(path, now_unix)
        }
        #[cfg(not(windows))]
        {
            Self::acquire_with_rename(path, now_unix)
        }
    }

    /// Windows: the open handle itself is the lock.
    #[cfg(windows)]
    fn acquire_exclusive(path: &Path, now_unix: u64) -> Result<Option<Self>, StorageError> {
        use std::os::windows::fs::OpenOptionsExt as _;

        const ERROR_SHARING_VIOLATION: i32 = 32;
        const FILE_SHARE_NONE: u32 = 0;

        let mut file = match OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .share_mode(FILE_SHARE_NONE)
            .open(path)
        {
            Ok(file) => file,
            Err(error) if error.raw_os_error() == Some(ERROR_SHARING_VIOLATION) => {
                return Ok(None);
            }
            Err(error) => return Err(io_error("open pass claim", path, error)),
        };

        let mut existing = Vec::new();
        file.read_to_end(&mut existing)
            .map_err(|error| io_error("read pass claim", path, error))?;
        let fresh = match file.metadata() {
            Ok(metadata) => {
                let modified = metadata
                    .modified()
                    .ok()
                    .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                    .map(|elapsed| elapsed.as_secs())
                    .unwrap_or(0);
                now_unix.saturating_sub(modified) < STALE_AFTER_SECS
            }
            Err(error) => return Err(io_error("stat pass claim", path, error)),
        };
        if fresh {
            match serde_json::from_slice::<ClaimFile>(&existing) {
                // A live handle cannot be held by another process, so a fresh
                // claim here belongs to a run that died moments ago or to a
                // previous Arca build: wait rather than take over.
                Ok(_) | Err(_) if !existing.is_empty() => return Ok(None),
                _ => {}
            }
        }

        Self::write_body(&mut file, path, now_unix)?;
        Ok(Some(Self {
            path: path.to_path_buf(),
            file: Some(file),
            started_at_unix: now_unix,
        }))
    }

    /// Other platforms: exclusive creation, with an atomic rename takeover.
    #[cfg(not(windows))]
    fn acquire_with_rename(path: &Path, now_unix: u64) -> Result<Option<Self>, StorageError> {
        use std::io::ErrorKind;

        for _ in 0..2 {
            match OpenOptions::new().write(true).create_new(true).open(path) {
                Ok(mut file) => {
                    Self::write_body(&mut file, path, now_unix)?;
                    return Ok(Some(Self {
                        path: path.to_path_buf(),
                        file: Some(file),
                        started_at_unix: now_unix,
                    }));
                }
                Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                    if !Self::take_over_stale(path, now_unix)? {
                        return Ok(None);
                    }
                }
                Err(error) => return Err(io_error("create pass claim", path, error)),
            }
        }
        Ok(None)
    }

    fn write_body(file: &mut File, path: &Path, now_unix: u64) -> Result<(), StorageError> {
        let body = serde_json::to_vec(&ClaimFile {
            pid: std::process::id(),
            started_at_unix: now_unix,
        })
        .map_err(|error| StorageError::Io {
            action: "encode pass claim",
            path: path.to_path_buf(),
            source: std::io::Error::other(error),
        })?;
        file.set_len(0)
            .and_then(|()| file.seek(SeekFrom::Start(0)))
            .and_then(|_| file.write_all(&body))
            .and_then(|()| file.sync_all())
            .map_err(|error| io_error("write pass claim", path, error))
    }

    #[cfg(not(windows))]
    fn take_over_stale(path: &Path, now_unix: u64) -> Result<bool, StorageError> {
        use std::io::ErrorKind;

        let modified = match fs::metadata(path) {
            Ok(metadata) => metadata
                .modified()
                .ok()
                .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                .map(|elapsed| elapsed.as_secs())
                .unwrap_or(u64::MAX),
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(true),
            Err(error) => return Err(io_error("stat pass claim", path, error)),
        };
        if now_unix.saturating_sub(modified) < STALE_AFTER_SECS {
            return Ok(false);
        }
        // Renaming is atomic: exactly one contender moves the stale file away.
        let tombstone = path.with_extension(format!("stale-{}-{}", std::process::id(), now_unix));
        match fs::rename(path, &tombstone) {
            Ok(()) => {
                let _ = fs::remove_file(&tombstone);
                Ok(true)
            }
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(true),
            // A concurrent takeover won the rename; retrying creation is fine.
            Err(_) => Ok(true),
        }
    }

    /// Refreshes the heartbeat so a long pass is not mistaken for a crash.
    ///
    /// The metadata timestamp stays the pass start; rewriting the body updates
    /// the file modification time, which is the liveness signal.
    pub fn refresh(&mut self) -> Result<(), StorageError> {
        match self.file.as_mut() {
            Some(file) => Self::write_body(file, &self.path, self.started_at_unix),
            None => Ok(()),
        }
    }

    /// Releases the claim. A foreign claim left by a takeover is never removed.
    pub fn release(mut self) -> Result<(), StorageError> {
        self.release_inner()
    }

    fn release_inner(&mut self) -> Result<(), StorageError> {
        let Some(file) = self.file.take() else {
            return Ok(());
        };
        // Empty the file while the exclusive handle still holds it. A process
        // that opens it in the instant between the drop below and the removal
        // then finds an empty claim instead of a fresh one, and becomes the new
        // owner rather than blocking every caller for the staleness window.
        let _ = file.set_len(0);
        // Close our exclusive handle; from this moment another process may
        // legitimately take the claim over.
        drop(file);
        // Best effort: if another process already took the claim over, its
        // handle makes the removal fail with a sharing violation and the file
        // is that process's to manage.
        match fs::remove_file(&self.path) {
            Ok(()) | Err(_) => Ok(()),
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

fn io_error(action: &'static str, path: &Path, source: std::io::Error) -> StorageError {
    StorageError::Io {
        action,
        path: path.to_path_buf(),
        source,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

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
    fn concurrent_contenders_produce_exactly_one_owner() {
        let dir = TempDir::new("concurrent");
        let path = dir.file();
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(8));
        let (sender, receiver) = std::sync::mpsc::channel();
        for _ in 0..8 {
            let path = path.clone();
            let barrier = barrier.clone();
            let sender = sender.clone();
            std::thread::spawn(move || {
                barrier.wait();
                let claim = PassClaim::acquire(&path, 5_000).expect("acquire");
                sender.send(claim).expect("send claim");
            });
        }
        drop(sender);
        // Keep every winner alive until all contenders have finished.
        let claims: Vec<PassClaim> = receiver.iter().flatten().collect();
        assert_eq!(claims.len(), 1, "exactly one contender may own the pass");
        drop(claims);
    }

    #[test]
    fn a_released_claim_can_be_taken_again() {
        let dir = TempDir::new("release");
        let claim = PassClaim::acquire(&dir.file(), 1_000)
            .expect("acquire")
            .expect("owned");
        claim.release().expect("release");
        let again = PassClaim::acquire(&dir.file(), 1_001)
            .expect("second acquire")
            .expect("owned again");
        again.release().expect("release again");
    }

    #[test]
    fn an_emptied_claim_is_taken_over_at_once() {
        // Releasing truncates the body while the handle is still held, so a
        // process that opens the file in the gap sees an empty claim rather
        // than a fresh one and must become the owner instead of waiting out the
        // staleness window.
        let dir = TempDir::new("emptied");
        std::fs::write(dir.file(), b"").expect("write empty claim");
        let taken = PassClaim::acquire(&dir.file(), now_unix())
            .expect("acquire")
            .expect("an empty claim is free");
        taken.release().expect("release");
    }

    #[test]
    fn a_stale_claim_is_taken_over_once() {
        let dir = TempDir::new("stale");
        std::fs::write(dir.file(), br#"{"pid":1,"started_at_unix":1}"#).expect("write claim");
        File::options()
            .write(true)
            .open(dir.file())
            .expect("open claim")
            .set_modified(SystemTime::now() - Duration::from_secs(STALE_AFTER_SECS + 60))
            .expect("age claim");
        let taken = PassClaim::acquire(&dir.file(), now_unix())
            .expect("takeover")
            .expect("stale claim is taken over");
        taken.release().expect("release");
    }

    #[test]
    fn a_fresh_claim_without_owner_waits() {
        let dir = TempDir::new("fresh");
        let claim = PassClaim::acquire(&dir.file(), 1_000)
            .expect("acquire")
            .expect("owned");
        claim.release().expect("release");
        // A leftover file with a fresh heartbeat is not implicitly stale.
        std::fs::write(dir.file(), br#"{"pid":1,"started_at_unix":1}"#).expect("write");
        assert!(
            PassClaim::acquire(&dir.file(), now_unix())
                .expect("attempt")
                .is_none()
        );
    }

    #[test]
    fn refresh_keeps_a_long_pass_fresh() {
        let dir = TempDir::new("refresh");
        let mut claim = PassClaim::acquire(&dir.file(), 1_000)
            .expect("acquire")
            .expect("owned");
        claim.refresh().expect("refresh");
        let modified = std::fs::metadata(dir.file())
            .expect("metadata")
            .modified()
            .expect("mtime");
        let age = SystemTime::now()
            .duration_since(modified)
            .unwrap_or_default()
            .as_secs();
        assert!(age < 5, "refresh must touch the heartbeat");
        claim.release().expect("release");
    }
}
