//! User-defined local identity mappings at `%APPDATA%\Arca\mappings.json`.
//!
//! Local mappings use the same documented shape as the bundled community
//! registry and only affect catalog grouping. They never imply ownership,
//! trust or permission, and a malformed file is reported instead of being
//! silently replaced. Deleting the file restores the bundled behaviour.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use arca_core::{CommunityMappings, MappingGroup};
use serde::{Deserialize, Serialize};

use crate::{StorageError, atomic::write_atomic};

/// The local mapping file format this build writes.
pub const MAPPINGS_VERSION: u32 = 1;

#[derive(Debug, Serialize, Deserialize)]
struct MappingsFile {
    version: u32,
    #[serde(default)]
    mappings: Vec<GroupFile>,
}

#[derive(Debug, Serialize, Deserialize)]
struct GroupFile {
    label: String,
    provenance: String,
    #[serde(default)]
    members: Vec<MemberFile>,
}

#[derive(Debug, Serialize, Deserialize)]
struct MemberFile {
    provider: String,
    source: String,
    id: String,
}

/// Reads and writes the local mapping file at one path.
#[derive(Clone, Debug)]
pub struct MappingStore {
    path: PathBuf,
}

impl MappingStore {
    pub fn at(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// `%APPDATA%\Arca\mappings.json`, or `None` when no profile directory is known.
    pub fn default_location() -> Option<Self> {
        let base = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("USERPROFILE").map(PathBuf::from))
            .or_else(|| std::env::var_os("HOME").map(PathBuf::from))?;
        Some(Self::at(base.join("Arca").join("mappings.json")))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Loads and validates local groups.
    ///
    /// A missing file means "no local overrides". The returned groups are
    /// validated with the same rules as the bundled registry, so the caller can
    /// hand them to [`arca_core::CommunityMappings::apply`] directly.
    pub fn load(&self) -> Result<Vec<MappingGroup>, StorageError> {
        let bytes = match fs::read(&self.path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(source) => {
                return Err(StorageError::Io {
                    action: "read",
                    path: self.path.clone(),
                    source,
                });
            }
        };
        let text = std::str::from_utf8(&bytes).map_err(|error| StorageError::Corrupt {
            path: self.path.clone(),
            reason: format!("mappings are not valid UTF-8: {error}"),
        })?;
        let mappings =
            CommunityMappings::from_json(text).map_err(|error| StorageError::Corrupt {
                path: self.path.clone(),
                reason: error.to_string(),
            })?;
        Ok(mappings.mappings().to_vec())
    }

    /// Validates and atomically writes the local groups.
    ///
    /// Rejects groups the bundled registry would reject, so a saved file always
    /// loads back through [`MappingStore::load`].
    pub fn save(&self, groups: &[MappingGroup]) -> Result<(), StorageError> {
        if groups.is_empty() {
            return self.reset();
        }
        CommunityMappings::new(MAPPINGS_VERSION, groups.to_vec()).map_err(|error| {
            StorageError::Corrupt {
                path: self.path.clone(),
                reason: error.to_string(),
            }
        })?;

        let file = MappingsFile {
            version: MAPPINGS_VERSION,
            mappings: groups
                .iter()
                .map(|group| GroupFile {
                    label: group.label.clone(),
                    provenance: group.provenance.clone(),
                    members: group
                        .members
                        .iter()
                        .map(|member| MemberFile {
                            provider: member.provider.as_str().to_owned(),
                            source: member.source.as_str().to_owned(),
                            id: member.id.as_str().to_owned(),
                        })
                        .collect(),
                })
                .collect(),
        };
        let bytes = serde_json::to_vec_pretty(&file).map_err(|error| StorageError::Corrupt {
            path: self.path.clone(),
            reason: format!("mappings could not be encoded: {error}"),
        })?;
        write_atomic(&self.path, &bytes)
    }

    /// Removes the local overrides so only bundled mappings apply.
    pub fn reset(&self) -> Result<(), StorageError> {
        match fs::remove_file(&self.path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(source) => Err(StorageError::Io {
                action: "remove",
                path: self.path.clone(),
                source,
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use arca_core::{PackageId, PackageRef, ProviderKind, SourceId};

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "arca-mappings-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn package(provider: ProviderKind, source: &str, id: &str) -> PackageRef {
        PackageRef::new(
            provider,
            SourceId::new(source).unwrap(),
            PackageId::new(id).unwrap(),
        )
    }

    fn group(label: &str) -> MappingGroup {
        MappingGroup::new(
            label,
            "user",
            vec![
                package(ProviderKind::Winget, "winget", "Git.Git"),
                package(ProviderKind::Scoop, "main", "git"),
            ],
        )
        .unwrap()
    }

    #[test]
    fn missing_file_means_no_local_overrides() {
        let dir = temp_dir("missing");
        let store = MappingStore::at(dir.join("mappings.json"));
        assert!(store.load().unwrap().is_empty());
    }

    #[test]
    fn round_trip_preserves_groups() {
        let dir = temp_dir("round-trip");
        let store = MappingStore::at(dir.join("mappings.json"));
        let groups = vec![group("Work Git")];
        store.save(&groups).unwrap();
        assert_eq!(store.load().unwrap(), groups);
        store.reset().unwrap();
        assert!(store.load().unwrap().is_empty());
    }

    #[test]
    fn malformed_file_is_reported_and_kept() {
        let dir = temp_dir("malformed");
        let path = dir.join("mappings.json");
        fs::write(&path, b"{ not json").unwrap();
        let store = MappingStore::at(&path);
        assert!(matches!(store.load(), Err(StorageError::Corrupt { .. })));
        assert_eq!(fs::read(&path).unwrap(), b"{ not json");
    }

    #[test]
    fn invalid_groups_are_rejected_before_writing() {
        let dir = temp_dir("invalid");
        let store = MappingStore::at(dir.join("mappings.json"));
        let single = MappingGroup::new(
            "Solo",
            "user",
            vec![package(ProviderKind::Winget, "winget", "Solo.One")],
        )
        .unwrap_err();
        assert!(single.to_string().contains("fewer than 2"));
        assert!(!store.path().exists());
    }

    #[test]
    fn saved_groups_use_exact_source_qualified_members() {
        let dir = temp_dir("members");
        let store = MappingStore::at(dir.join("mappings.json"));
        store.save(&[group("Git")]).unwrap();
        let text = fs::read_to_string(store.path()).unwrap();
        assert!(text.contains("\"provider\": \"scoop\""));
        assert!(text.contains("\"source\": \"main\""));
        assert!(text.contains("\"id\": \"git\""));
        assert!(text.contains("\"version\": 1"));
    }
}
