//! Catalog search execution and list geometry for the shell.
//!
//! Provider calls block on a subprocess, so the shell runs them on the
//! background executor and applies results on the UI thread. This module holds
//! no GPUI state; it only builds requests and translates outcomes.

use std::rc::Rc;

use arca_core::{CatalogApp, PackageProvider, ProviderError, ProviderHealth, ProviderResult};
use arca_providers::{SystemCommandRunner, WingetProvider};
use gpui_kit::{Pixels, Size, px, size};

/// Fixed row height for catalog results.
pub(crate) const ROW_HEIGHT: f32 = 56.0;

/// Cap on results requested from the source.
const SEARCH_LIMIT: usize = 200;

/// A completed search, tagged with the query it answered.
#[derive(Debug)]
pub(crate) struct SearchOutcome {
    pub(crate) query: String,
    pub(crate) result: Result<Vec<CatalogApp>, ProviderError>,
}

pub(crate) fn item_sizes(count: usize) -> Rc<Vec<Size<Pixels>>> {
    Rc::new(vec![size(px(0.), px(ROW_HEIGHT)); count])
}

/// Runs one blocking search against the WinGet community source.
pub(crate) fn search(query: String) -> SearchOutcome {
    let provider = WingetProvider::new(SystemCommandRunner);
    let result = provider.search(&query, SEARCH_LIMIT);
    SearchOutcome { query, result }
}

/// Probes the source CLI without touching installed software.
pub(crate) fn probe() -> ProviderResult<ProviderHealth> {
    WingetProvider::new(SystemCommandRunner).health()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn row_geometry_matches_the_requested_count() {
        let sizes = item_sizes(3);
        assert_eq!(sizes.len(), 3);
        assert_eq!(sizes[0].height, px(ROW_HEIGHT));
        assert_eq!(sizes[0].width, px(0.));
    }
}
