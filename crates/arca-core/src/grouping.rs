//! Cross-source identity grouping.
//!
//! Names never group packages. Only a versioned mapping registry that names
//! exact source-qualified identities may merge offerings into one canonical
//! app; everything else stays distinct. User overrides take precedence over
//! the bundled entries.

use std::collections::HashMap;

use crate::{
    mappings::MappingGroup,
    package::{CatalogApp, PackageRef, ProviderKind},
};

const MAX_KEY_LEN: usize = 600;

/// Stable canonical identity chosen by the mapping registry.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CanonicalKey(String);

impl CanonicalKey {
    pub fn new(value: impl Into<String>) -> Result<Self, MappingError> {
        let value = value.into();
        if value.is_empty() {
            return Err(MappingError::InvalidKey("canonical key is empty"));
        }
        if value.len() > MAX_KEY_LEN {
            return Err(MappingError::InvalidKey("canonical key is too long"));
        }
        if value
            .chars()
            .any(|character| character.is_whitespace() || character.is_control())
        {
            return Err(MappingError::InvalidKey(
                "canonical key contains whitespace or control characters",
            ));
        }
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for CanonicalKey {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// A registry validation failure, never a silent partial load.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MappingError {
    InvalidKey(&'static str),
    Conflict {
        provider: ProviderKind,
        source: String,
        id: String,
    },
}

impl std::fmt::Display for MappingError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidKey(reason) => write!(formatter, "invalid mapping key: {reason}"),
            Self::Conflict {
                provider,
                source,
                id,
            } => write!(
                formatter,
                "{provider} package {id} in {source} is mapped to more than one identity"
            ),
        }
    }
}

impl std::error::Error for MappingError {}

#[derive(Clone, Debug, PartialEq, Eq)]
struct MappingEntry {
    canonical: CanonicalKey,
    display_name: Option<String>,
    package: PackageRef,
}

/// Versioned exact-identity mappings with user overrides on top.
#[derive(Clone, Debug, Default)]
pub struct IdentityRegistry {
    version: u32,
    bundled: Vec<MappingEntry>,
    overrides: Vec<MappingEntry>,
}

impl IdentityRegistry {
    pub fn new(version: u32) -> Self {
        Self {
            version,
            bundled: Vec::new(),
            overrides: Vec::new(),
        }
    }

    pub fn version(&self) -> u32 {
        self.version
    }

    /// Adds a bundled mapping. Conflicting duplicates are rejected.
    pub fn add_bundled(
        &mut self,
        canonical: CanonicalKey,
        display_name: Option<String>,
        package: PackageRef,
    ) -> Result<(), MappingError> {
        push_unique(&mut self.bundled, canonical, display_name, package)
    }

    /// Adds a user override. It wins over any bundled mapping for the same
    /// source-qualified package and is consulted first when grouping.
    pub fn add_override(
        &mut self,
        canonical: CanonicalKey,
        display_name: Option<String>,
        package: PackageRef,
    ) -> Result<(), MappingError> {
        self.overrides
            .retain(|entry| !same_package(&entry.package, &package));
        push_unique(&mut self.overrides, canonical, display_name, package)
    }

    pub fn clear_overrides(&mut self) {
        self.overrides.clear();
    }

    fn canonical_for(&self, package: &PackageRef) -> Option<&MappingEntry> {
        self.overrides
            .iter()
            .chain(self.bundled.iter())
            .find(|entry| same_package(&entry.package, package))
    }

    /// Loads validated mapping groups into the registry.
    ///
    /// Each group's first member is its canonical key, so per-app source
    /// overrides stored under that key survive display-label edits. `overrides`
    /// loads the groups as user overrides, which win over bundled entries for
    /// the same source-qualified package.
    pub fn apply_groups(
        &mut self,
        groups: &[MappingGroup],
        overrides: bool,
    ) -> Result<(), MappingError> {
        for group in groups {
            let Some(first) = group.members.first() else {
                continue;
            };
            // Length-prefixed so `("a:b", "c")` and `("a", "b:c")` stay distinct
            // even though identifiers may contain colons.
            let key = CanonicalKey::new(format!(
                "{}:{}:{}:{}",
                first.provider,
                first.source.as_str().len(),
                first.source,
                first.id
            ))?;
            if overrides {
                // A user group replaces every bundled group it touches, so a
                // member left out of the user's group is no longer merged.
                let replaced: Vec<CanonicalKey> = group
                    .members
                    .iter()
                    .filter_map(|member| {
                        self.bundled
                            .iter()
                            .find(|entry| same_package(&entry.package, member))
                            .map(|entry| entry.canonical.clone())
                    })
                    .collect();
                for key in replaced {
                    self.bundled.retain(|entry| entry.canonical != key);
                }
            }
            for member in &group.members {
                let display = Some(group.label.clone());
                if overrides {
                    self.add_override(key.clone(), display, member.clone())?;
                } else {
                    self.add_bundled(key.clone(), display, member.clone())?;
                }
            }
        }
        Ok(())
    }

    /// The mapping key that a per-app override would use for this offering.
    pub fn override_key_for(&self, package: &PackageRef) -> Option<&CanonicalKey> {
        self.canonical_for(package).map(|entry| &entry.canonical)
    }

    /// Merges only registry-approved identities; keeps every other app apart.
    pub fn group(&self, apps: Vec<CatalogApp>) -> Vec<CatalogApp> {
        let mut merged: Vec<CatalogApp> = Vec::new();
        let mut index: HashMap<CanonicalKey, usize> = HashMap::new();

        for app in apps {
            // A user override on any ref outranks a bundled mapping on another
            // ref: the user's grouping decision is the authoritative one.
            let chosen = app
                .refs()
                .iter()
                .find_map(|package| {
                    self.overrides
                        .iter()
                        .find(|entry| same_package(&entry.package, package))
                })
                .or_else(|| {
                    app.refs()
                        .iter()
                        .find_map(|package| self.canonical_for(package))
                });
            let Some(chosen) = chosen else {
                merged.push(app);
                continue;
            };
            let key = chosen.canonical.clone();

            if let Some(&position) = index.get(&key) {
                let group = &mut merged[position];
                for package in app.refs() {
                    if !group.refs().iter().any(|held| same_package(held, package)) {
                        group.push_ref(package.clone());
                    }
                }
                continue;
            }

            let mut group = app;
            if let Some(name) = &chosen.display_name {
                group = group.with_display_name(name.clone());
            }
            index.insert(key, merged.len());
            merged.push(group);
        }
        merged
    }
}

fn push_unique(
    entries: &mut Vec<MappingEntry>,
    canonical: CanonicalKey,
    display_name: Option<String>,
    package: PackageRef,
) -> Result<(), MappingError> {
    if let Some(existing) = entries
        .iter()
        .find(|entry| same_package(&entry.package, &package))
    {
        if existing.canonical == canonical {
            return Ok(());
        }
        return Err(MappingError::Conflict {
            provider: package.provider,
            source: package.source.as_str().to_owned(),
            id: package.id.as_str().to_owned(),
        });
    }
    entries.push(MappingEntry {
        canonical,
        display_name,
        package,
    });
    Ok(())
}

fn same_package(left: &PackageRef, right: &PackageRef) -> bool {
    left.provider == right.provider
        && left.source == right.source
        && left.id == right.id
        && left.architecture == right.architecture
        && left.scope == right.scope
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::package::{CatalogApp, PackageId, SourceId};

    fn package(provider: ProviderKind, source: &str, id: &str) -> PackageRef {
        PackageRef::new(
            provider,
            SourceId::new(source).unwrap(),
            PackageId::new(id).unwrap(),
        )
    }

    fn app(name: &str, packages: Vec<PackageRef>) -> CatalogApp {
        CatalogApp::new(name, packages).unwrap()
    }

    fn key(value: &str) -> CanonicalKey {
        CanonicalKey::new(value).unwrap()
    }

    #[test]
    fn groups_only_registry_approved_identities() {
        let git = package(ProviderKind::Winget, "winget", "Git.Git");
        let store = package(ProviderKind::MsStore, "msstore", "9NKSQGP7F2NH");
        let mut registry = IdentityRegistry::new(1);
        registry
            .add_bundled(key("git"), Some("Git".to_owned()), git.clone())
            .unwrap();
        registry
            .add_bundled(key("git"), Some("Git".to_owned()), store.clone())
            .unwrap();

        let grouped = registry.group(vec![
            app("Git", vec![git]),
            app("WhatsApp", vec![store]),
            app(
                "Git",
                vec![package(ProviderKind::Winget, "winget", "GitHub.Git")],
            ),
        ]);
        assert_eq!(grouped.len(), 2);
        assert_eq!(grouped[0].display_name(), "Git");
        assert_eq!(grouped[0].refs().len(), 2);
        assert_eq!(grouped[1].refs().len(), 1);
    }

    #[test]
    fn names_never_group_without_a_mapping() {
        let first = package(ProviderKind::Winget, "winget", "Acme.Tool");
        let second = package(ProviderKind::Scoop, "main", "acme-tool");
        let grouped = IdentityRegistry::new(1).group(vec![
            app("Acme Tool", vec![first]),
            app("Acme Tool", vec![second]),
        ]);
        assert_eq!(grouped.len(), 2);
    }

    #[test]
    fn conflicting_bundled_entries_are_rejected() {
        let mut registry = IdentityRegistry::new(1);
        registry
            .add_bundled(
                key("one"),
                None,
                package(ProviderKind::Winget, "winget", "A"),
            )
            .unwrap();
        let error = registry
            .add_bundled(
                key("two"),
                None,
                package(ProviderKind::Winget, "winget", "A"),
            )
            .unwrap_err();
        assert!(matches!(error, MappingError::Conflict { .. }));
    }

    #[test]
    fn user_override_replaces_the_bundled_identity() {
        let package = package(ProviderKind::Winget, "winget", "A");
        let mut registry = IdentityRegistry::new(1);
        registry
            .add_bundled(key("bundled"), None, package.clone())
            .unwrap();
        registry
            .add_override(key("user"), Some("User name".to_owned()), package.clone())
            .unwrap();
        let grouped = registry.group(vec![app("A", vec![package])]);
        assert_eq!(grouped.len(), 1);
        assert_eq!(grouped[0].display_name(), "User name");
    }

    #[test]
    fn colon_containing_identifiers_do_not_collide() {
        let mut registry = IdentityRegistry::new(1);
        let source_colon = MappingGroup::new(
            "Source colon",
            "test",
            vec![
                package(ProviderKind::Winget, "a:b", "c"),
                package(ProviderKind::Scoop, "main", "alpha"),
            ],
        )
        .unwrap();
        let id_colon = MappingGroup::new(
            "Id colon",
            "test",
            vec![
                package(ProviderKind::Winget, "a", "b:c"),
                package(ProviderKind::Scoop, "main", "beta"),
            ],
        )
        .unwrap();
        registry.apply_groups(&[source_colon], false).unwrap();
        registry.apply_groups(&[id_colon], false).unwrap();

        let grouped = registry.group(vec![
            app("First", vec![package(ProviderKind::Winget, "a:b", "c")]),
            app("Second", vec![package(ProviderKind::Winget, "a", "b:c")]),
        ]);
        assert_eq!(grouped.len(), 2, "distinct sources must not share a key");
    }

    #[test]
    fn an_override_on_a_later_ref_outranks_a_bundled_mapping() {
        let winget = package(ProviderKind::Winget, "winget", "Acme.Tool");
        let scoop = package(ProviderKind::Scoop, "main", "acme");
        let mut registry = IdentityRegistry::new(1);
        registry
            .add_bundled(key("bundled"), Some("Bundled".to_owned()), winget.clone())
            .unwrap();
        registry
            .add_override(key("user"), Some("User".to_owned()), scoop.clone())
            .unwrap();

        let grouped = registry.group(vec![app("Acme", vec![winget, scoop])]);
        assert_eq!(grouped.len(), 1);
        assert_eq!(grouped[0].display_name(), "User");
    }

    #[test]
    fn duplicate_refs_merge_once_and_order_is_stable() {
        let git = package(ProviderKind::Winget, "winget", "Git.Git");
        let store = package(ProviderKind::MsStore, "msstore", "9NKSQGP7F2NH");
        let mut registry = IdentityRegistry::new(1);
        registry
            .add_bundled(key("git"), Some("Git".to_owned()), git.clone())
            .unwrap();
        registry
            .add_bundled(key("git"), Some("Git".to_owned()), store.clone())
            .unwrap();

        let grouped = registry.group(vec![
            app("Unmapped", vec![package(ProviderKind::Scoop, "main", "z")]),
            app("Git", vec![git.clone(), store]),
            app("Git", vec![git]),
        ]);

        assert_eq!(grouped.len(), 2);
        assert_eq!(grouped[0].display_name(), "Unmapped");
        assert_eq!(grouped[1].refs().len(), 2);
    }

    #[test]
    fn overrides_can_be_reset() {
        let package = package(ProviderKind::Winget, "winget", "A");
        let mut registry = IdentityRegistry::new(1);
        registry
            .add_override(key("user"), None, package.clone())
            .unwrap();
        registry.clear_overrides();
        assert_eq!(registry.group(vec![app("A", vec![package])]).len(), 1);
        assert_eq!(registry.overrides.len(), 0);
    }
}
