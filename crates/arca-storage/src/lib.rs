//! Versioned local preferences and bundled identity data.
//!
//! Preferences are user-owned data: a corrupt or unreadable file is reported,
//! never silently replaced. Bundled mappings ship with the application and are
//! only populated with verified, source-qualified references.

mod atomic;
mod catalog_cache;
mod collections;
mod mappings;
mod preferences;

pub use catalog_cache::{
    CATALOG_CACHE_VERSION, CachedInventory, CachedSearch, CatalogCache, CatalogStore,
    MAX_CACHED_SEARCHES,
};
pub use collections::{
    COLLECTIONS_VERSION, Collection, CollectionError, CollectionPackage, bundled_collection_count,
    bundled_collections,
};
pub use mappings::{MAPPINGS_VERSION, MappingStore};
pub use preferences::{
    PREFERENCES_VERSION, PreferenceError, PreferenceStore, Preferences, StorageError,
};
