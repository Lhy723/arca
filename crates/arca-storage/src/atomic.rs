//! Atomic file replacement shared by the storage files.
//!
//! Preferences and cache must never be observed half-written: a crash during
//! `save` leaves either the previous file or the new one, never a mix.

use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

use crate::StorageError;

/// Writes `bytes` through a sibling temporary file, then renames it over `path`.
pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), StorageError> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|source| io_error("create", parent, source))?;
    }

    let temporary = temporary_path(path);
    let write = (|| -> io::Result<()> {
        let mut file = fs::File::create(&temporary)?;
        file.write_all(bytes)?;
        file.sync_all()
    })();
    if let Err(source) = write {
        let _ = fs::remove_file(&temporary);
        return Err(io_error("write", &temporary, source));
    }

    // Keep the permissions of an existing file: a rewrite must not widen access
    // to data the previous file restricted.
    if let Ok(metadata) = fs::metadata(path) {
        let _ = fs::set_permissions(&temporary, metadata.permissions());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let _ = fs::set_permissions(&temporary, fs::Permissions::from_mode(0o600));
    }

    if let Err(source) = fs::rename(&temporary, path) {
        let _ = fs::remove_file(&temporary);
        return Err(io_error("replace", path, source));
    }
    Ok(())
}

/// Reads a storage file, refusing files above `cap` bytes.
///
/// Returns `Ok(None)` when the file does not exist. The size is checked before
/// and after reading so a file that grows in between is still rejected.
pub(crate) fn read_capped(
    path: &Path,
    cap: usize,
    what: &str,
) -> Result<Option<Vec<u8>>, StorageError> {
    match fs::metadata(path) {
        Ok(metadata) if metadata.len() > cap as u64 => {
            return Err(too_large(path, what, metadata.len(), cap));
        }
        Ok(_) | Err(_) => {}
    }
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(source) => return Err(io_error("read", path, source)),
    };
    if bytes.len() > cap {
        return Err(too_large(path, what, bytes.len() as u64, cap));
    }
    Ok(Some(bytes))
}

fn too_large(path: &Path, what: &str, found: u64, cap: usize) -> StorageError {
    StorageError::Corrupt {
        path: path.to_path_buf(),
        reason: format!("{what} is {found} bytes, above the {cap} byte limit"),
    }
}

fn temporary_path(path: &Path) -> PathBuf {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "storage".to_owned());
    path.with_file_name(format!(
        "{name}.tmp-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_nanos())
            .unwrap_or_default()
    ))
}

fn io_error(action: &'static str, path: &Path, source: io::Error) -> StorageError {
    StorageError::Io {
        action,
        path: path.to_path_buf(),
        source,
    }
}
