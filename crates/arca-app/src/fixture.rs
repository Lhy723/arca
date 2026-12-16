//! Synthetic rows for the M0 virtual-list feasibility check.
//!
//! None of this is catalog data or package metadata. Rows exist only to give
//! the virtual list a large, deterministic workload while the project has no
//! provider layer yet; the UI labels them as fixtures.

use std::rc::Rc;

use gpui_kit::{Pixels, Size, px, size};

/// Fixed row height; every synthetic row renders at exactly this height.
pub(crate) const ROW_HEIGHT: f32 = 48.0;

const FIXTURE_ROW_COUNT: usize = 5_000;

const SET_NAMES: [&str; 5] = ["Amber", "Beryl", "Cinder", "Draco", "Ember"];

/// One synthetic list row.
#[derive(Debug)]
pub(crate) struct FixtureRow {
    pub(crate) title: String,
    pub(crate) detail: String,
}

/// Build the deterministic synthetic row set.
pub(crate) fn rows() -> Vec<FixtureRow> {
    (1..=FIXTURE_ROW_COUNT)
        .map(|n| {
            let set = SET_NAMES[(n - 1) % SET_NAMES.len()];
            FixtureRow {
                title: format!("Feasibility fixture {n:04}"),
                detail: format!("Synthetic virtual-list row · set {set} · not a package"),
            }
        })
        .collect()
}

/// Per-row sizes expected by `v_virtual_list`; only the height is read.
pub(crate) fn item_sizes(count: usize) -> Rc<Vec<Size<Pixels>>> {
    Rc::new(vec![size(px(0.), px(ROW_HEIGHT)); count])
}

/// Indices of rows matching `query`, case-insensitively, in display order.
/// An empty query matches every row.
pub(crate) fn filter_indices(rows: &[FixtureRow], query: &str) -> Vec<usize> {
    let needle = query.to_lowercase();
    rows.iter()
        .enumerate()
        .filter(|(_, row)| {
            needle.is_empty()
                || row.title.to_lowercase().contains(&needle)
                || row.detail.to_lowercase().contains(&needle)
        })
        .map(|(index, _)| index)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_are_unique_and_deterministic() {
        let first = rows();
        let second = rows();
        assert_eq!(first.len(), FIXTURE_ROW_COUNT);
        assert_eq!(first.len(), second.len());
        for (a, b) in first.iter().zip(&second) {
            assert_eq!(a.title, b.title);
            assert_eq!(a.detail, b.detail);
        }
        for pair in first.windows(2) {
            assert_ne!(pair[0].title, pair[1].title);
        }
    }

    #[test]
    fn empty_query_matches_every_row() {
        let rows = rows();
        assert_eq!(
            filter_indices(&rows, ""),
            (0..rows.len()).collect::<Vec<_>>()
        );
    }

    #[test]
    fn query_matches_title_and_detail_case_insensitively() {
        let rows = rows();
        let by_title = filter_indices(&rows, "FIXTURE 0007");
        assert_eq!(by_title.len(), 1);
        assert_eq!(rows[by_title[0]].title, "Feasibility fixture 0007");

        let beryl_rows = (1..=FIXTURE_ROW_COUNT).filter(|n| (n - 1) % 5 == 1).count();
        assert_eq!(filter_indices(&rows, "beryl").len(), beryl_rows);
    }

    #[test]
    fn unmatched_query_returns_no_indices() {
        let rows = rows();
        assert!(filter_indices(&rows, "no-such-fixture-row").is_empty());
    }
}
