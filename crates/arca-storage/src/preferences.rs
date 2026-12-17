//! Versioned local preferences: global source ranking and per-app overrides.

use std::collections::{BTreeMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};

use arca_core::Appearance;
use arca_core::{
    ClosedWindowMode, Language, MaintenanceWindow, PackageId, ProviderKind, SourceId, SourceKey,
    UpdatePolicy, UpdateTarget,
};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::atomic::{read_capped, write_atomic};

/// Current on-disk preferences schema version.
/// Largest preferences file accepted; a normal file is a few kilobytes.
pub const MAX_PREFERENCES_BYTES: usize = 64 * 1024;

/// Longest accepted per-app override key.
///
/// Canonical keys are built from a provider, a source and a package id, each
/// capped at 256 bytes, so they legitimately exceed the identifier limit.
pub const MAX_APP_KEY_BYTES: usize = 1024;

pub const PREFERENCES_VERSION: u32 = 6;
/// Version of the bundled community mapping registry shipped with this build.
///
/// The registry is intentionally empty: no community-maintained mapping data has
/// been verified and licensed yet, so Arca must not merge identities on guesses.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
pub enum PreferenceError {
    #[error("the source priority must contain at least one source")]
    EmptyPriority,
    #[error("a source priority entry is duplicated")]
    DuplicateSource,
    #[error("an app override key must not be empty")]
    EmptyAppKey,
    #[error("an app override key must not exceed 256 bytes")]
    AppKeyTooLong,
    #[error("an app override key must not contain control characters")]
    AppKeyInvalid,
}

#[derive(Debug, Error)]
pub enum StorageError {
    #[error("could not {action} {path}: {source}")]
    Io {
        action: &'static str,
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("preferences at {path} are corrupt and were left untouched: {reason}")]
    Corrupt { path: PathBuf, reason: String },
    #[error(
        "preferences at {path} use version {found}, but this build supports version {supported}"
    )]
    UnsupportedVersion {
        path: PathBuf,
        found: u32,
        supported: u32,
    },
}

/// Persisted source policy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preferences {
    source_priority: Vec<SourceKey>,
    per_app: BTreeMap<String, SourceKey>,
    update_policy: UpdatePolicy,
    advanced: bool,
    language: Language,
    appearance: Appearance,
    closed_window: ClosedWindowMode,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            source_priority: vec![
                SourceKey::new(
                    ProviderKind::Winget,
                    SourceId::new("winget").expect("static source id is valid"),
                ),
                SourceKey::new(
                    ProviderKind::MsStore,
                    SourceId::new("msstore").expect("static source id is valid"),
                ),
                SourceKey::new(
                    ProviderKind::Scoop,
                    SourceId::new("scoop").expect("static source id is valid"),
                ),
            ],
            per_app: BTreeMap::new(),
            update_policy: UpdatePolicy::default(),
            advanced: false,
            language: Language::default(),
            appearance: Appearance::default(),
            closed_window: ClosedWindowMode::default(),
        }
    }
}

impl Preferences {
    /// Factory ranking: WinGet community, then Microsoft Store, then Scoop.
    pub fn source_priority(&self) -> &[SourceKey] {
        &self.source_priority
    }

    pub fn set_source_priority(&mut self, priority: Vec<SourceKey>) -> Result<(), PreferenceError> {
        if priority.is_empty() {
            return Err(PreferenceError::EmptyPriority);
        }
        let mut seen = HashSet::with_capacity(priority.len());
        for source in &priority {
            if !seen.insert(source.clone()) {
                return Err(PreferenceError::DuplicateSource);
            }
        }
        self.source_priority = priority;
        Ok(())
    }

    /// Whether the shell shows package ids, providers and other expert detail.
    pub fn advanced(&self) -> bool {
        self.advanced
    }

    pub fn set_advanced(&mut self, advanced: bool) {
        self.advanced = advanced;
    }

    /// The preferred interface language.
    pub fn language(&self) -> Language {
        self.language
    }

    pub fn set_language(&mut self, language: Language) {
        self.language = language;
    }

    /// How the interface picks light or dark colors.
    pub fn appearance(&self) -> Appearance {
        self.appearance
    }

    /// What happens to Arca when its last window closes.
    pub fn closed_window(&self) -> ClosedWindowMode {
        self.closed_window
    }

    pub fn set_closed_window(&mut self, mode: ClosedWindowMode) {
        self.closed_window = mode;
    }

    pub fn set_appearance(&mut self, appearance: Appearance) {
        self.appearance = appearance;
    }

    pub fn per_app_override(&self, key: &str) -> Option<&SourceKey> {
        self.per_app.get(key)
    }

    pub fn set_per_app_override(
        &mut self,
        key: &str,
        source: SourceKey,
    ) -> Result<(), PreferenceError> {
        validate_app_key(key)?;
        self.per_app.insert(key.to_owned(), source);
        Ok(())
    }

    /// Returns whether an override existed.
    pub fn clear_per_app_override(&mut self, key: &str) -> bool {
        self.per_app.remove(key).is_some()
    }

    pub fn update_policy(&self) -> &UpdatePolicy {
        &self.update_policy
    }

    pub fn update_policy_mut(&mut self) -> &mut UpdatePolicy {
        &mut self.update_policy
    }
}

fn validate_app_key(key: &str) -> Result<(), PreferenceError> {
    if key.is_empty() {
        return Err(PreferenceError::EmptyAppKey);
    }
    if key.len() > MAX_APP_KEY_BYTES {
        return Err(PreferenceError::AppKeyTooLong);
    }
    if key.chars().any(char::is_control) {
        return Err(PreferenceError::AppKeyInvalid);
    }
    Ok(())
}

#[derive(Serialize, Deserialize)]
struct PreferencesFile {
    version: u32,
    source_priority: Vec<SourceChoice>,
    #[serde(default)]
    per_app: BTreeMap<String, SourceChoice>,
    #[serde(default)]
    update_policy: Option<PolicyFile>,
    #[serde(default)]
    advanced: bool,
    #[serde(default)]
    language: Option<String>,
    appearance: Option<String>,
    #[serde(default)]
    closed_window: Option<String>,
}

/// Automatic-update policy as stored on disk.
#[derive(Serialize, Deserialize)]
struct PolicyFile {
    automatic_install: bool,
    window_start_minute: u16,
    window_end_minute: u16,
    #[serde(default)]
    exclusions: Vec<UpdateChoice>,
}

#[derive(Serialize, Deserialize)]
struct UpdateChoice {
    provider: String,
    source: String,
    id: String,
}

#[derive(Serialize, Deserialize)]
struct SourceChoice {
    provider: String,
    source: String,
}

impl SourceChoice {
    fn from_key(key: &SourceKey) -> Self {
        Self {
            provider: key.provider().as_str().to_ascii_lowercase(),
            source: key.source().as_str().to_owned(),
        }
    }

    fn into_key(self) -> Result<SourceKey, String> {
        let provider = provider_kind(&self.provider)
            .ok_or_else(|| format!("unknown provider {}", self.provider))?;
        let source =
            SourceId::new(self.source).map_err(|error| format!("invalid source id: {error}"))?;
        Ok(SourceKey::new(provider, source))
    }
}

fn provider_kind(raw: &str) -> Option<ProviderKind> {
    match raw.to_ascii_lowercase().as_str() {
        "winget" => Some(ProviderKind::Winget),
        "msstore" | "store" => Some(ProviderKind::MsStore),
        "scoop" => Some(ProviderKind::Scoop),
        _ => None,
    }
}

/// Reads and writes the preferences file at one path.
#[derive(Clone, Debug)]
pub struct PreferenceStore {
    path: PathBuf,
}

impl PreferenceStore {
    pub fn at(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// `%APPDATA%\Arca\preferences.json`, or `None` when no profile directory is known.
    pub fn default_location() -> Option<Self> {
        let base = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("USERPROFILE").map(PathBuf::from))
            .or_else(|| std::env::var_os("HOME").map(PathBuf::from))?;
        Some(Self::at(base.join("Arca").join("preferences.json")))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Loads preferences, returning factory defaults when the file does not exist.
    ///
    /// Corrupt or newer files are errors and are never rewritten here.
    pub fn load(&self) -> Result<Preferences, StorageError> {
        let Some(bytes) = read_capped(&self.path, MAX_PREFERENCES_BYTES, "preferences")? else {
            return Ok(Preferences::default());
        };
        let file: PreferencesFile =
            serde_json::from_slice(&bytes).map_err(|error| StorageError::Corrupt {
                path: self.path.clone(),
                reason: error.to_string(),
            })?;
        if file.version > PREFERENCES_VERSION {
            return Err(StorageError::UnsupportedVersion {
                path: self.path.clone(),
                found: file.version,
                supported: PREFERENCES_VERSION,
            });
        }
        if file.version == 0 {
            return Err(StorageError::Corrupt {
                path: self.path.clone(),
                reason: "version 0 is not a valid preferences version".to_owned(),
            });
        }

        let mut priority = Vec::with_capacity(file.source_priority.len());
        for choice in file.source_priority {
            priority.push(choice.into_key().map_err(|reason| StorageError::Corrupt {
                path: self.path.clone(),
                reason,
            })?);
        }
        let mut preferences = Preferences::default();
        preferences
            .set_source_priority(priority)
            .map_err(|error| StorageError::Corrupt {
                path: self.path.clone(),
                reason: error.to_string(),
            })?;

        for (key, choice) in file.per_app {
            let source = choice.into_key().map_err(|reason| StorageError::Corrupt {
                path: self.path.clone(),
                reason,
            })?;
            preferences
                .set_per_app_override(&key, source)
                .map_err(|error| StorageError::Corrupt {
                    path: self.path.clone(),
                    reason: error.to_string(),
                })?;
        }
        let advanced = file.advanced;
        if let Some(policy) = file.update_policy {
            let window =
                MaintenanceWindow::new(policy.window_start_minute, policy.window_end_minute)
                    .ok_or_else(|| StorageError::Corrupt {
                        path: self.path.clone(),
                        reason: "automatic-update window is invalid".to_owned(),
                    })?;
            let policy_ref = preferences.update_policy_mut();
            policy_ref.set_automatic_install(policy.automatic_install);
            policy_ref.set_window(window);
            for exclusion in policy.exclusions {
                let provider =
                    provider_kind(&exclusion.provider).ok_or_else(|| StorageError::Corrupt {
                        path: self.path.clone(),
                        reason: format!("unknown provider {}", exclusion.provider),
                    })?;
                let source =
                    SourceId::new(exclusion.source).map_err(|error| StorageError::Corrupt {
                        path: self.path.clone(),
                        reason: format!("invalid exclusion source: {error}"),
                    })?;
                let id = PackageId::new(exclusion.id).map_err(|error| StorageError::Corrupt {
                    path: self.path.clone(),
                    reason: format!("invalid exclusion package id: {error}"),
                })?;
                policy_ref.exclude(UpdateTarget {
                    provider,
                    source,
                    id,
                });
            }
        }
        preferences.set_advanced(advanced);
        if let Some(code) = file.language {
            let language = Language::from_code(&code).ok_or_else(|| StorageError::Corrupt {
                path: self.path.clone(),
                reason: format!("unknown language {code}"),
            })?;
            preferences.set_language(language);
        }
        if let Some(code) = file.appearance {
            let appearance = Appearance::from_code(&code).ok_or_else(|| StorageError::Corrupt {
                path: self.path.clone(),
                reason: format!("unknown appearance {code}"),
            })?;
            preferences.set_appearance(appearance);
        }
        if let Some(code) = file.closed_window {
            let mode = ClosedWindowMode::from_code(&code).ok_or_else(|| StorageError::Corrupt {
                path: self.path.clone(),
                reason: format!("unknown closed-window mode {code}"),
            })?;
            preferences.set_closed_window(mode);
        }
        Ok(preferences)
    }

    /// Writes the file atomically through a temporary sibling file.
    pub fn save(&self, preferences: &Preferences) -> Result<(), StorageError> {
        let file = PreferencesFile {
            version: PREFERENCES_VERSION,
            source_priority: preferences
                .source_priority()
                .iter()
                .map(SourceChoice::from_key)
                .collect(),
            per_app: preferences
                .per_app
                .iter()
                .map(|(key, source)| (key.clone(), SourceChoice::from_key(source)))
                .collect(),
            advanced: preferences.advanced(),
            language: Some(preferences.language().code().to_owned()),
            appearance: Some(preferences.appearance().code().to_owned()),
            closed_window: Some(preferences.closed_window().code().to_owned()),
            update_policy: Some(PolicyFile {
                automatic_install: preferences.update_policy().automatic_install(),
                window_start_minute: preferences.update_policy().window().start_minute(),
                window_end_minute: preferences.update_policy().window().end_minute(),
                exclusions: preferences
                    .update_policy()
                    .exclusions()
                    .map(|target| UpdateChoice {
                        provider: target.provider.as_str().to_ascii_lowercase(),
                        source: target.source.as_str().to_owned(),
                        id: target.id.as_str().to_owned(),
                    })
                    .collect(),
            }),
        };
        let json = serde_json::to_vec_pretty(&file).map_err(|error| StorageError::Corrupt {
            path: self.path.clone(),
            reason: error.to_string(),
        })?;
        write_atomic(&self.path, &json)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(label: &str) -> Self {
            let unique = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|elapsed| elapsed.as_nanos())
                .unwrap_or_default();
            let path = std::env::temp_dir().join(format!(
                "arca-storage-{label}-{}-{unique}",
                std::process::id()
            ));
            fs::create_dir_all(&path).expect("create temp dir");
            Self(path)
        }

        fn file(&self) -> PathBuf {
            self.0.join("preferences.json")
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn store(dir: &TempDir) -> PreferenceStore {
        PreferenceStore::at(dir.file())
    }

    #[test]
    fn factory_priority_is_winget_store_scoop() {
        let preferences = Preferences::default();
        let labels: Vec<&str> = preferences
            .source_priority()
            .iter()
            .map(|source| source.provider().as_str())
            .collect();
        assert_eq!(labels, ["winget", "msstore", "scoop"]);
    }

    #[test]
    fn missing_file_loads_factory_defaults() {
        let dir = TempDir::new("missing");
        let loaded = store(&dir).load().expect("load defaults");
        assert_eq!(loaded, Preferences::default());
    }

    #[test]
    fn save_and_load_round_trip() {
        let dir = TempDir::new("roundtrip");
        let mut preferences = Preferences::default();
        let scoop = SourceKey::new(
            ProviderKind::Scoop,
            SourceId::new("scoop").expect("valid source"),
        );
        preferences
            .set_source_priority(vec![scoop.clone()])
            .expect("valid priority");
        preferences
            .set_per_app_override("Git", scoop)
            .expect("valid key");
        store(&dir).save(&preferences).expect("save");
        assert_eq!(store(&dir).load().expect("load"), preferences);
    }

    #[test]
    fn automatic_update_policy_round_trips() {
        let dir = TempDir::new("policy");
        let mut preferences = Preferences::default();
        let policy = preferences.update_policy_mut();
        policy.set_automatic_install(true);
        policy.set_window(MaintenanceWindow::new(60, 120).expect("valid window"));
        policy.exclude(UpdateTarget {
            provider: ProviderKind::Winget,
            source: SourceId::new("winget").expect("valid source"),
            id: PackageId::new("Git.Git").expect("valid id"),
        });
        store(&dir).save(&preferences).expect("save");
        assert_eq!(store(&dir).load().expect("load"), preferences);
    }

    #[test]
    fn version_one_preferences_still_load_with_factory_policy() {
        let dir = TempDir::new("v1");
        fs::write(
            dir.file(),
            br#"{"version":1,"source_priority":[{"provider":"winget","source":"winget"}]}"#,
        )
        .expect("write");
        let loaded = store(&dir).load().expect("load v1");
        assert_eq!(loaded.update_policy(), &UpdatePolicy::default());
        assert!(!loaded.update_policy().automatic_install());
    }

    #[test]
    fn version_two_preferences_load_with_advanced_off() {
        let dir = TempDir::new("v2");
        fs::write(
            dir.file(),
            br#"{"version":2,"source_priority":[{"provider":"winget","source":"winget"}]}"#,
        )
        .expect("write");
        let loaded = store(&dir).load().expect("load v2");
        assert!(!loaded.advanced());
    }

    #[test]
    fn advanced_mode_round_trips() {
        let dir = TempDir::new("advanced");
        let mut preferences = Preferences::default();
        preferences.set_advanced(true);
        store(&dir).save(&preferences).expect("save");
        assert!(store(&dir).load().expect("load").advanced());
    }

    #[test]
    fn appearance_round_trips_and_rejects_unknown_codes() {
        let dir = TempDir::new("appearance");
        let mut preferences = Preferences::default();
        assert_eq!(preferences.appearance(), Appearance::System);
        preferences.set_appearance(Appearance::Dark);
        store(&dir).save(&preferences).expect("save");
        assert_eq!(
            store(&dir).load().expect("load").appearance(),
            Appearance::Dark
        );

        fs::write(
            dir.file(),
            br#"{"version":5,"source_priority":[{"provider":"winget","source":"winget"}],"appearance":"sepia"}"#,
        )
        .expect("write");
        assert!(matches!(
            store(&dir).load(),
            Err(StorageError::Corrupt { .. })
        ));
    }

    #[test]
    fn closed_window_mode_round_trips_and_rejects_unknown_codes() {
        let dir = TempDir::new("closed-window");
        let mut preferences = Preferences::default();
        assert_eq!(preferences.closed_window(), ClosedWindowMode::Foreground);
        preferences.set_closed_window(ClosedWindowMode::Tray);
        store(&dir).save(&preferences).expect("save");
        assert_eq!(
            store(&dir).load().expect("load").closed_window(),
            ClosedWindowMode::Tray
        );

        fs::write(
            dir.file(),
            br#"{"version":6,"source_priority":[{"provider":"winget","source":"winget"}],"closed_window":"daemon"}"#,
        )
        .expect("write");
        assert!(matches!(
            store(&dir).load(),
            Err(StorageError::Corrupt { .. })
        ));
    }

    #[test]
    fn invalid_update_window_is_reported_as_corrupt() {
        let dir = TempDir::new("badwindow");
        fs::write(
            dir.file(),
            br#"{"version":2,"source_priority":[],"update_policy":{"automatic_install":true,"window_start_minute":600,"window_end_minute":600}}"#,
        )
        .expect("write");
        assert!(matches!(
            store(&dir).load(),
            Err(StorageError::Corrupt { .. })
        ));
    }

    #[test]
    fn newer_version_is_rejected_without_rewriting() {
        let dir = TempDir::new("version");
        let path = dir.file();
        let original = br#"{"version": 99, "source_priority": []}"#;
        fs::write(&path, original).expect("write");
        assert!(matches!(
            store(&dir).load(),
            Err(StorageError::UnsupportedVersion { found: 99, .. })
        ));
        assert_eq!(fs::read(&path).expect("read"), original);
    }

    #[test]
    fn corrupt_file_is_reported_and_left_intact() {
        let dir = TempDir::new("corrupt");
        let path = dir.file();
        fs::write(&path, b"{not json").expect("write");
        assert!(matches!(
            store(&dir).load(),
            Err(StorageError::Corrupt { .. })
        ));
        assert_eq!(fs::read(&path).expect("read"), b"{not json");
    }

    #[test]
    fn an_oversized_preferences_file_is_refused_without_being_read() {
        let dir = TempDir::new("oversized");
        let path = dir.file();
        // One byte over the cap is enough: the reader must refuse on size, not
        // after parsing something that was never meant to be a preferences file.
        let bytes = vec![b' '; MAX_PREFERENCES_BYTES + 1];
        fs::write(&path, &bytes).expect("write");
        match store(&dir).load() {
            Err(StorageError::Corrupt { reason, .. }) => {
                assert!(reason.contains("above the"), "reason: {reason}");
            }
            other => panic!("expected a size refusal, got {other:?}"),
        }
        assert_eq!(fs::read(&path).expect("read").len(), bytes.len());
    }

    #[test]
    fn empty_priority_is_rejected() {
        let mut preferences = Preferences::default();
        assert_eq!(
            preferences.set_source_priority(Vec::new()),
            Err(PreferenceError::EmptyPriority)
        );
    }

    #[test]
    fn duplicate_priority_entries_are_rejected() {
        let mut preferences = Preferences::default();
        let winget = preferences.source_priority()[0].clone();
        assert_eq!(
            preferences.set_source_priority(vec![winget.clone(), winget]),
            Err(PreferenceError::DuplicateSource)
        );
    }

    #[test]
    fn app_override_keys_are_validated() {
        let mut preferences = Preferences::default();
        let source = preferences.source_priority()[0].clone();
        assert_eq!(
            preferences.set_per_app_override("", source.clone()),
            Err(PreferenceError::EmptyAppKey)
        );
        assert_eq!(
            preferences.set_per_app_override(&"x".repeat(MAX_APP_KEY_BYTES + 1), source.clone()),
            Err(PreferenceError::AppKeyTooLong)
        );
        // Canonical keys combine provider, source and id, each up to 256 bytes.
        assert_eq!(
            preferences.set_per_app_override(&"x".repeat(600), source.clone()),
            Ok(())
        );
        assert_eq!(
            preferences.set_per_app_override("bad\nkey", source),
            Err(PreferenceError::AppKeyInvalid)
        );
    }
}
