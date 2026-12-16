//! Application asset source for the M0 shell.
//!
//! GPUI Kit's default `Assets` embeds only its 101 component icons. The shell
//! also draws a few Lucide icons (`Compass`, `Library`, `Store`, …) that are
//! not in that default set, so they are selected explicitly with
//! `icon_assets!` and layered over the defaults instead of embedding the
//! complete 1,830-icon catalog.

use std::borrow::Cow;

use gpui_kit::assets::{Assets, icon_assets};
use gpui_kit::{AssetSource, Result as GpuiResult, SharedString};

icon_assets!(
    ExtraIcons,
    [CircleArrowUp, Compass, Library, ListTodo, Package, Store]
);

/// GPUI Kit component assets plus the extra icons drawn by the shell.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct AppAssets;

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> GpuiResult<Option<Cow<'static, [u8]>>> {
        match ExtraIcons.load(path)? {
            Some(bytes) => Ok(Some(bytes)),
            None => Assets.load(path),
        }
    }

    fn list(&self, path: &str) -> GpuiResult<Vec<SharedString>> {
        let mut names = Assets.list(path)?;
        names.extend(ExtraIcons.list(path)?);
        names.sort();
        names.dedup();
        Ok(names)
    }
}
