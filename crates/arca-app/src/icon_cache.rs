//! Decoded application icons for installed software.
//!
//! Extraction runs on the background executor, once per name per session, and the result is
//! kept as a renderable image so a repaint never reopens the file.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use gpui_kit::RenderImage;
use image::{Frame, RgbaImage};

use crate::icons::{IconPixels, IconSource, icon_pixels, installed_icons};

/// The size icons are extracted at. Rows draw them at 20 points, so 32 covers 175% scaling
/// without keeping a 256px bitmap per package.
const ICON_PIXELS: u32 = 32;

/// One background icon lookup: the uninstall-key index (only the first time) and whatever pixels
/// the requested names produced.
pub(crate) struct IconBatch {
    /// The registry index, when this batch is the one that built it.
    pub sources: Option<HashMap<String, IconSource>>,
    pub icons: Vec<(String, IconPixels)>,
}

/// Looks up the icons for `names` off the UI thread.
///
/// `sources` is the index the caller already holds; passing `None` builds it, which costs one
/// registry walk.
pub(crate) fn load(names: &[String], sources: Option<&HashMap<String, IconSource>>) -> IconBatch {
    let owned;
    let built = sources.is_none();
    let sources = match sources {
        Some(sources) => sources,
        None => {
            owned = installed_icons();
            &owned
        }
    };
    let icons = names
        .iter()
        .filter_map(|name| {
            let key = cache_key(name);
            let source = sources.get(&key)?;
            let pixels = icon_pixels(source, ICON_PIXELS)?;
            Some((key, pixels))
        })
        .collect();
    IconBatch {
        sources: built.then(|| sources.clone()),
        icons,
    }
}

/// The name a row is looked up by: the same folded form the uninstall keys are indexed under.
pub(crate) fn cache_key(name: &str) -> String {
    name.trim().to_lowercase()
}

#[derive(Default)]
pub(crate) struct IconCache {
    /// Uninstall-entry icon per folded display name, built once per session.
    sources: Option<HashMap<String, IconSource>>,
    /// Decoded icons, keyed by folded name: `Some` when the app has one, `None` when it was
    /// looked up and has nothing drawable. Either way the name is not asked for again.
    images: HashMap<String, Option<Arc<RenderImage>>>,
    /// Names already handed to the background executor.
    requested: HashSet<String>,
    /// Whether the registry index has been built, so an empty index is not rebuilt per batch.
    indexed: bool,
}

impl IconCache {
    pub(crate) fn image(&self, name: &str) -> Option<Arc<RenderImage>> {
        let key = cache_key(name);
        self.images.get(&key).cloned().flatten()
    }

    /// The names among `names` that have neither an icon nor a pending lookup.
    pub(crate) fn take_pending(&mut self, names: impl IntoIterator<Item = String>) -> Vec<String> {
        let mut pending = Vec::new();
        for name in names {
            let key = cache_key(&name);
            if key.is_empty() || self.images.contains_key(&key) || !self.requested.insert(key) {
                continue;
            }
            pending.push(name);
        }
        pending
    }

    /// The index held so far, so a batch does not rebuild it.
    pub(crate) fn sources(&self) -> Option<&HashMap<String, IconSource>> {
        if self.indexed {
            self.sources.as_ref()
        } else {
            None
        }
    }

    /// Stores a finished batch. Names without pixels are remembered as having none, so a
    /// package without an icon is asked for once and then never again.
    pub(crate) fn insert(&mut self, batch: IconBatch, requested: &[String]) {
        if let Some(sources) = batch.sources {
            self.sources = Some(sources);
            self.indexed = true;
        }
        let mut produced: HashSet<String> = HashSet::new();
        for (key, pixels) in batch.icons {
            if let Some(image) = render_image(pixels) {
                self.images.insert(key.clone(), Some(image));
                produced.insert(key);
            }
        }
        for name in requested {
            let key = cache_key(name);
            if !produced.contains(&key) {
                self.images.insert(key, None);
            }
        }
    }
}

fn render_image(pixels: IconPixels) -> Option<Arc<RenderImage>> {
    let buffer = RgbaImage::from_raw(pixels.width, pixels.height, pixels.rgba)?;
    Some(Arc::new(RenderImage::new(vec![Frame::new(buffer)])))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cache_with(image_names: &[&str]) -> IconCache {
        let mut cache = IconCache {
            indexed: true,
            sources: Some(HashMap::new()),
            ..IconCache::default()
        };
        for name in image_names {
            cache.images.insert(cache_key(name), None);
        }
        cache
    }

    #[test]
    fn a_name_is_folded_the_same_way_the_keys_are() {
        assert_eq!(cache_key("  7-Zip 24.09 (x64) "), "7-zip 24.09 (x64)");
    }

    #[test]
    fn a_known_name_is_not_asked_for_twice() {
        let mut cache = cache_with(&[]);
        let first = cache.take_pending(vec!["Git".to_owned()]);
        assert_eq!(first, vec!["Git".to_owned()]);
        assert!(cache.take_pending(vec!["Git".to_owned()]).is_empty());
    }

    #[test]
    fn a_name_with_an_answer_is_not_asked_again() {
        let mut cache = cache_with(&["Git"]);
        assert!(cache.take_pending(vec!["git".to_owned()]).is_empty());
    }

    #[test]
    fn an_empty_name_is_skipped() {
        let mut cache = cache_with(&[]);
        assert!(cache.take_pending(vec!["   ".to_owned()]).is_empty());
    }

    #[test]
    fn a_batch_that_produced_nothing_marks_the_names_answered() {
        let mut cache = cache_with(&[]);
        let requested = vec!["Nothing".to_owned()];
        cache.insert(
            IconBatch {
                sources: None,
                icons: Vec::new(),
            },
            &requested,
        );
        assert!(cache.image("nothing").is_none());
        assert!(cache.take_pending(requested).is_empty());
    }
}
