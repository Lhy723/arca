//! Versioned offline cache for observed catalog data.
//!
//! The cache is rebuildable: it never overrides live provider data, it only
//! keeps the last observed results usable when a source is offline. Each entry
//! carries the time it was observed so the UI can show its freshness. A corrupt
//! or newer file is reported and left untouched; the caller then starts empty.

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

use arca_core::{
    CatalogApp, InstallScope, InstalledInstance, Ownership, PackageId, PackageRef, ProviderKind,
    SourceId,
};
use serde::{Deserialize, Serialize};

use crate::{StorageError, atomic::write_atomic};

/// Schema version of the on-disk catalog cache.
pub const CATALOG_CACHE_VERSION: u32 = 1;

/// Number of searches retained; the least recently observed one is evicted.
pub const MAX_CACHED_SEARCHES: usize = 10;

/// Searches and inventory observed during earlier runs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CatalogCache {
    searches: BTreeMap<String, CachedSearchEntry>,
    inventory: Option<CachedInventoryEntry>,
}

impl CatalogCache {
    /// Records a successful search under its normalized query.
    pub fn record_search(&mut self, query: &str, observed_at_unix: u64, apps: &[CatalogApp]) {
        let key = normalize_query(query);
        if key.is_empty() {
            return;
        }
        self.searches.insert(
            key,
            CachedSearchEntry {
                observed_at_unix,
                apps: apps.iter().map(CachedApp::from_app).collect(),
            },
        );
        while self.searches.len() > MAX_CACHED_SEARCHES {
            let oldest = self
                .searches
                .iter()
                .min_by_key(|(_, entry)| entry.observed_at_unix)
                .map(|(key, _)| key.clone());
            match oldest {
                Some(key) => {
                    self.searches.remove(&key);
                }
                None => break,
            }
        }
    }

    /// Returns the cached apps for `query` and when they were observed.
    pub fn cached_search(&self, query: &str) -> Option<CachedSearch> {
        let entry = self.searches.get(&normalize_query(query))?;
        Some(CachedSearch {
            observed_at_unix: entry.observed_at_unix,
            apps: entry.apps.iter().filter_map(CachedApp::to_app).collect(),
        })
    }

    /// Records the last successfully observed installed inventory.
    pub fn record_inventory(&mut self, observed_at_unix: u64, instances: &[InstalledInstance]) {
        self.inventory = Some(CachedInventoryEntry {
            observed_at_unix,
            instances: instances
                .iter()
                .map(CachedInstance::from_instance)
                .collect(),
        });
    }

    /// Returns the last observed inventory and its observation time.
    pub fn cached_inventory(&self) -> Option<CachedInventory> {
        let entry = self.inventory.as_ref()?;
        Some(CachedInventory {
            observed_at_unix: entry.observed_at_unix,
            instances: entry
                .instances
                .iter()
                .filter_map(CachedInstance::to_instance)
                .collect(),
        })
    }

    /// Number of retained searches, for diagnostics and tests.
    pub fn search_count(&self) -> usize {
        self.searches.len()
    }
}

/// One cached search result set.
#[derive(Clone, Debug, PartialEq)]
pub struct CachedSearch {
    pub observed_at_unix: u64,
    pub apps: Vec<CatalogApp>,
}

/// Last cached inventory snapshot.
#[derive(Clone, Debug, PartialEq)]
pub struct CachedInventory {
    pub observed_at_unix: u64,
    pub instances: Vec<InstalledInstance>,
}

/// Versioned JSON file holding [`CatalogCache`].
#[derive(Clone, Debug)]
pub struct CatalogStore {
    path: PathBuf,
}

impl CatalogStore {
    pub fn at(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// `%LOCALAPPDATA%\Arca\cache\catalog.json`, when the variable is available.
    pub fn default_location() -> Option<Self> {
        let base = std::env::var_os("LOCALAPPDATA")
            .filter(|value| !value.is_empty())
            .or_else(|| {
                std::env::var_os("USERPROFILE").map(|profile| {
                    let mut path = PathBuf::from(profile);
                    path.push("AppData");
                    path.push("Local");
                    path.into_os_string()
                })
            })
            .map(PathBuf::from)?;
        Some(Self::at(
            base.join("Arca").join("cache").join("catalog.json"),
        ))
    }

    /// Loads the cache; a missing file is an empty cache, a broken one is an error.
    pub fn load(&self) -> Result<CatalogCache, StorageError> {
        let text = match fs::read_to_string(&self.path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(CatalogCache::default());
            }
            Err(source) => {
                return Err(StorageError::Io {
                    action: "read",
                    path: self.path.clone(),
                    source,
                });
            }
        };
        let file: CatalogCacheFile =
            serde_json::from_str(&text).map_err(|error| StorageError::Corrupt {
                path: self.path.clone(),
                reason: error.to_string(),
            })?;
        file.into_cache().map_err(|reason| StorageError::Corrupt {
            path: self.path.clone(),
            reason,
        })
    }

    /// Replaces the cache file atomically.
    pub fn save(&self, cache: &CatalogCache) -> Result<(), StorageError> {
        let file = CatalogCacheFile::from_cache(cache);
        let text = serde_json::to_string_pretty(&file).map_err(|error| StorageError::Corrupt {
            path: self.path.clone(),
            reason: format!("could not serialize catalog cache: {error}"),
        })?;
        write_atomic(&self.path, text.as_bytes())
    }
}

fn normalize_query(query: &str) -> String {
    query.trim().to_lowercase()
}

#[derive(Debug, Serialize, Deserialize)]
struct CatalogCacheFile {
    version: u32,
    #[serde(default)]
    searches: BTreeMap<String, CachedSearchEntry>,
    #[serde(default)]
    inventory: Option<CachedInventoryEntry>,
}

impl CatalogCacheFile {
    fn from_cache(cache: &CatalogCache) -> Self {
        Self {
            version: CATALOG_CACHE_VERSION,
            searches: cache.searches.clone(),
            inventory: cache.inventory.clone(),
        }
    }

    fn into_cache(self) -> Result<CatalogCache, String> {
        if self.version > CATALOG_CACHE_VERSION {
            return Err(format!(
                "cache schema {} is newer than supported {CATALOG_CACHE_VERSION}",
                self.version
            ));
        }
        if self.version == 0 {
            return Err("cache schema 0 is not valid".to_owned());
        }
        Ok(CatalogCache {
            searches: self.searches,
            inventory: self.inventory,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct CachedSearchEntry {
    observed_at_unix: u64,
    #[serde(default)]
    apps: Vec<CachedApp>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct CachedInventoryEntry {
    observed_at_unix: u64,
    #[serde(default)]
    instances: Vec<CachedInstance>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct CachedApp {
    display_name: String,
    #[serde(default)]
    version: Option<String>,
    refs: Vec<CachedRef>,
}

impl CachedApp {
    fn from_app(app: &CatalogApp) -> Self {
        Self {
            display_name: app.display_name().to_owned(),
            version: app.version().map(str::to_owned),
            refs: app.refs().iter().map(CachedRef::from_ref).collect(),
        }
    }

    fn to_app(&self) -> Option<CatalogApp> {
        let refs: Vec<PackageRef> = self.refs.iter().filter_map(CachedRef::to_ref).collect();
        let app = CatalogApp::new(self.display_name.clone(), refs).ok()?;
        Some(match &self.version {
            Some(version) => app.with_version(version.clone()),
            None => app,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct CachedRef {
    provider: String,
    source: String,
    id: String,
}

impl CachedRef {
    fn from_ref(package: &PackageRef) -> Self {
        Self {
            provider: package.provider.as_str().to_owned(),
            source: package.source.as_str().to_owned(),
            id: package.id.as_str().to_owned(),
        }
    }

    fn to_ref(&self) -> Option<PackageRef> {
        let provider = match self.provider.to_ascii_lowercase().as_str() {
            "winget" => ProviderKind::Winget,
            "msstore" | "store" => ProviderKind::MsStore,
            "scoop" => ProviderKind::Scoop,
            _ => return None,
        };
        Some(PackageRef::new(
            provider,
            SourceId::new(&self.source).ok()?,
            PackageId::new(&self.id).ok()?,
        ))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct CachedInstance {
    #[serde(flatten)]
    package: CachedRef,
    installed_version: String,
    scope: String,
    #[serde(default)]
    owner: Option<String>,
}

impl CachedInstance {
    fn from_instance(instance: &InstalledInstance) -> Self {
        let (scope, owner) = match instance.scope {
            InstallScope::User => ("user", None),
            InstallScope::Machine => ("machine", None),
            InstallScope::Unknown => ("unknown", None),
        };
        let owner = match instance.ownership {
            Ownership::Observed { provider } => Some(provider.as_str().to_owned()),
            Ownership::Unknown => owner,
        };
        Self {
            package: CachedRef::from_ref(&instance.package),
            installed_version: instance.installed_version.clone(),
            scope: scope.to_owned(),
            owner,
        }
    }

    fn to_instance(&self) -> Option<InstalledInstance> {
        let scope = match self.scope.as_str() {
            "user" => InstallScope::User,
            "machine" => InstallScope::Machine,
            _ => InstallScope::Unknown,
        };
        let ownership = match self.owner.as_deref() {
            Some("winget") => Ownership::Observed {
                provider: ProviderKind::Winget,
            },
            Some("msstore") | Some("store") => Ownership::Observed {
                provider: ProviderKind::MsStore,
            },
            Some("scoop") => Ownership::Observed {
                provider: ProviderKind::Scoop,
            },
            _ => Ownership::Unknown,
        };
        Some(InstalledInstance {
            package: self.package.to_ref()?,
            installed_version: self.installed_version.clone(),
            scope,
            ownership,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use arca_core::{InstallScope, Ownership, ProviderKind};
    use std::path::PathBuf;

    fn temp_dir(label: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "arca-storage-cache-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    fn package(id: &str) -> PackageRef {
        PackageRef::new(
            ProviderKind::Winget,
            SourceId::new("winget").unwrap(),
            PackageId::new(id).unwrap(),
        )
    }

    fn app(id: &str, version: &str) -> CatalogApp {
        CatalogApp::new(format!("App {id}"), vec![package(id)])
            .expect("app has a ref")
            .with_version(version.to_owned())
    }

    #[test]
    fn searches_and_inventory_round_trip() {
        let dir = temp_dir("round-trip");
        let path = dir.join("nested").join("catalog.json");
        let store = CatalogStore::at(&path);

        let mut cache = CatalogCache::default();
        cache.record_search(" Git ", 100, &[app("Git.Git", "2.56.1.2")]);
        cache.record_inventory(
            200,
            &[InstalledInstance {
                package: package("Git.Git"),
                installed_version: "2.56.1.2".to_owned(),
                scope: InstallScope::User,
                ownership: Ownership::Observed {
                    provider: ProviderKind::Winget,
                },
            }],
        );
        store.save(&cache).unwrap();

        let loaded = store.load().unwrap();
        let search = loaded.cached_search("git").unwrap();
        assert_eq!(search.observed_at_unix, 100);
        assert_eq!(search.apps.len(), 1);
        assert_eq!(search.apps[0].version(), Some("2.56.1.2"));
        let inventory = loaded.cached_inventory().unwrap();
        assert_eq!(inventory.observed_at_unix, 200);
        assert_eq!(inventory.instances[0].installed_version, "2.56.1.2");
        assert_eq!(inventory.instances[0].scope, InstallScope::User);

        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn missing_file_loads_empty() {
        let dir = temp_dir("missing");
        let cache = CatalogStore::at(dir.join("catalog.json")).load().unwrap();
        assert_eq!(cache.search_count(), 0);
        assert!(cache.cached_inventory().is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn searches_are_bounded_and_oldest_is_evicted() {
        let mut cache = CatalogCache::default();
        for second in 0..(MAX_CACHED_SEARCHES as u64 + 3) {
            cache.record_search(&format!("query-{second}"), second, &[app("Git.Git", "1")]);
        }
        assert_eq!(cache.search_count(), MAX_CACHED_SEARCHES);
        assert!(cache.cached_search("query-0").is_none());
        assert!(
            cache
                .cached_search(&format!("query-{}", MAX_CACHED_SEARCHES + 2))
                .is_some()
        );
    }

    #[test]
    fn newer_schema_is_rejected_and_file_is_preserved() {
        let dir = temp_dir("newer");
        let path = dir.join("catalog.json");
        std::fs::write(&path, r#"{"version": 99}"#).unwrap();
        let error = CatalogStore::at(&path).load().unwrap_err();
        assert!(matches!(error, StorageError::Corrupt { .. }));
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            r#"{"version": 99}"#
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn corrupt_json_is_reported() {
        let dir = temp_dir("corrupt");
        let path = dir.join("catalog.json");
        std::fs::write(&path, "{not json").unwrap();
        let error = CatalogStore::at(&path).load().unwrap_err();
        assert!(matches!(error, StorageError::Corrupt { .. }));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn invalid_package_refs_are_skipped_not_trusted() {
        let dir = temp_dir("invalid-ref");
        let path = dir.join("catalog.json");
        std::fs::write(
            &path,
            r#"{"version":1,"searches":{"git":{"observed_at_unix":5,"apps":[{"display_name":"Bad","refs":[{"provider":"unknown","source":"winget","id":"Bad"}]}]}}}"#,
        )
        .unwrap();
        let cache = CatalogStore::at(&path).load().unwrap();
        let search = cache.cached_search("git").unwrap();
        assert!(search.apps.is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
