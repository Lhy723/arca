//! Versioned, locally bundled curated collections.
//!
//! A collection only references exact source-qualified package ids that were
//! verified against the upstream source. It never claims measured popularity,
//! and names are editorial labels until the source itself is queried.

use serde::Deserialize;

use arca_core::{Language, PackageId, PackageRef, ProviderKind, SourceId};

/// The bundled data format version.
pub const COLLECTIONS_VERSION: u32 = 1;

/// The collection data shipped with this build.
const BUNDLED: &str = include_str!("../data/collections.json");

#[derive(Debug, thiserror::Error)]
pub enum CollectionError {
    #[error("bundled collections are not valid JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("bundled collections use unsupported version {found} (this build reads {supported})")]
    Version { found: u32, supported: u32 },
    #[error("collection '{collection}' is invalid: {reason}")]
    Entry { collection: String, reason: String },
}

/// One verified package reference inside a collection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CollectionPackage {
    package: PackageRef,
    name: String,
}

impl CollectionPackage {
    pub fn package(&self) -> &PackageRef {
        &self.package
    }

    pub fn name(&self) -> &str {
        &self.name
    }
}

/// A curated, editorial selection. Never presented as popularity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Collection {
    id: String,
    title: String,
    title_zh: Option<String>,
    description: String,
    description_zh: Option<String>,
    packages: Vec<CollectionPackage>,
}

impl Collection {
    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn description(&self) -> &str {
        &self.description
    }

    /// The editorial title in the requested release language.
    pub fn localized_title(&self, language: Language) -> &str {
        match (language, &self.title_zh) {
            (Language::ZhCn, Some(title)) => title,
            _ => &self.title,
        }
    }

    /// The editorial description in the requested release language.
    pub fn localized_description(&self, language: Language) -> &str {
        match (language, &self.description_zh) {
            (Language::ZhCn, Some(description)) => description,
            _ => &self.description,
        }
    }

    pub fn packages(&self) -> &[CollectionPackage] {
        &self.packages
    }
}

/// Unknown fields are refused on purpose: a curated list must not gain a rating,
/// a download count or any other unverifiable signal by a silent schema drift.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CollectionsFile {
    version: u32,
    /// Provenance prose that travels with the data; it is never shown as a rank.
    #[serde(default)]
    #[allow(dead_code)]
    note: Option<String>,
    collections: Vec<CollectionFile>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CollectionFile {
    id: String,
    title: String,
    #[serde(default)]
    title_zh: Option<String>,
    description: String,
    #[serde(default)]
    description_zh: Option<String>,
    packages: Vec<PackageFile>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PackageFile {
    provider: String,
    source: String,
    id: String,
    name: String,
}

/// Parses and validates the shipped collections.
pub fn bundled_collections() -> Result<Vec<Collection>, CollectionError> {
    let file: CollectionsFile = serde_json::from_str(BUNDLED)?;
    if file.version != COLLECTIONS_VERSION {
        return Err(CollectionError::Version {
            found: file.version,
            supported: COLLECTIONS_VERSION,
        });
    }

    let mut collections = Vec::with_capacity(file.collections.len());
    for entry in file.collections {
        let collection_id = entry.id.clone();
        let mut packages = Vec::with_capacity(entry.packages.len());
        for package in entry.packages {
            let provider = match package.provider.as_str() {
                "winget" => ProviderKind::Winget,
                "msstore" | "store" => ProviderKind::MsStore,
                "scoop" => ProviderKind::Scoop,
                other => {
                    return Err(CollectionError::Entry {
                        collection: collection_id,
                        reason: format!("unknown provider {other}"),
                    });
                }
            };
            let source = SourceId::new(package.source).map_err(|error| CollectionError::Entry {
                collection: collection_id.clone(),
                reason: error.to_string(),
            })?;
            let id = PackageId::new(package.id).map_err(|error| CollectionError::Entry {
                collection: collection_id.clone(),
                reason: error.to_string(),
            })?;
            if package.name.trim().is_empty() {
                return Err(CollectionError::Entry {
                    collection: collection_id,
                    reason: format!("package {id} has no display name"),
                });
            }
            packages.push(CollectionPackage {
                package: PackageRef::new(provider, source, id),
                name: package.name,
            });
        }
        if packages.is_empty() {
            return Err(CollectionError::Entry {
                collection: collection_id,
                reason: "a collection must reference at least one package".to_owned(),
            });
        }
        if entry.title.trim().is_empty() || entry.description.trim().is_empty() {
            return Err(CollectionError::Entry {
                collection: entry.id,
                reason: "title and description must not be empty".to_owned(),
            });
        }
        collections.push(Collection {
            id: entry.id,
            title: entry.title,
            title_zh: entry.title_zh,
            description: entry.description,
            description_zh: entry.description_zh,
            packages,
        });
    }
    Ok(collections)
}

/// The number of collections shipped with this build, for diagnostics.
pub fn bundled_collection_count() -> Result<usize, CollectionError> {
    Ok(bundled_collections()?.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_collections_are_valid_and_versioned() {
        let collections = bundled_collections().expect("bundled data parses");
        assert_eq!(collections.len(), 3);
        assert!(
            collections
                .iter()
                .any(|collection| collection.id() == "developer")
        );
        for collection in &collections {
            assert!(!collection.packages().is_empty());
            for package in collection.packages() {
                assert_eq!(package.package().provider, ProviderKind::Winget);
                assert_eq!(package.package().source.as_str(), "winget");
                assert!(!package.name().is_empty());
            }
        }
    }

    #[test]
    fn a_collection_cannot_carry_an_invented_popularity_signal() {
        let with_rating = r#"{
            "version": 1,
            "collections": [{
                "id": "essentials",
                "title": "Everyday essentials",
                "description": "A starting set.",
                "popularity": 9241,
                "packages": [{
                    "provider": "winget",
                    "source": "winget",
                    "id": "7zip.7zip",
                    "name": "7-Zip",
                    "downloads": 1200000
                }]
            }]
        }"#;
        let error = match serde_json::from_str::<CollectionsFile>(with_rating) {
            Ok(_) => panic!("an unverifiable signal must not parse"),
            Err(error) => error,
        };
        assert!(
            error.to_string().contains("unknown field"),
            "expected a schema refusal, got {error}"
        );
    }

    #[test]
    fn bundled_collections_carry_chinese_copy() {
        let collections = bundled_collections().expect("bundled data parses");
        let developer = collections
            .iter()
            .find(|collection| collection.id() == "developer")
            .expect("developer collection");
        assert_eq!(developer.localized_title(Language::En), "Developer toolkit");
        assert_eq!(developer.localized_title(Language::ZhCn), "开发者工具");
        assert_eq!(
            developer.localized_description(Language::En),
            "Version control, editors, terminal, shell and containers."
        );
        assert_eq!(
            developer.localized_description(Language::ZhCn),
            "版本控制、编辑器、终端、Shell 与容器。"
        );
    }
}
