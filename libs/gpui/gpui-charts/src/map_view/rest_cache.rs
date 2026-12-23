//! What a map built while its camera rests, kept until something it was built from changes. A map at rest is still
//! redrawn when anything else on its page is; its lines are stroked (tessellated) once and painted again from here.
//! Generic over what is kept, so it holds a renderer's paths without this module knowing one.

use super::Camera;

/// Everything a resting map's paths are built from: any change drops what was kept.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StrokedView {
    /// The camera (its center, zoom and size).
    pub camera: Camera,
    /// The level of detail drawn.
    pub level: i32,
    /// Where the map sits, window px, and its window px a screen px of the camera.
    pub origin: [f32; 2],
    pub scale: f32,
    /// The pixel grid the lines were snapped to.
    pub snap: Option<f64>,
    /// The caller's mark for its data: another value, other lines.
    pub data: u64,
}

/// Built things by slot, kept while the key holds.
#[derive(Clone, Debug)]
pub struct RestCache<T> {
    key: Option<StrokedView>,
    kept: Vec<(u32, Option<T>)>,
    builds: u64,
}

impl<T> Default for RestCache<T> {
    fn default() -> RestCache<T> {
        RestCache {
            key: None,
            kept: Vec::new(),
            builds: 0,
        }
    }
}

impl<T: Clone> RestCache<T> {
    pub fn new() -> RestCache<T> {
        RestCache::default()
    }

    /// Starts a frame drawn for `key` (none: the map moves, so nothing is kept from it or for it).
    pub fn begin(&mut self, key: Option<StrokedView>) {
        if key.is_none() || key != self.key {
            self.kept.clear();
        }
        self.key = key;
    }

    /// The thing in `slot`: the kept one, or `build`'s (kept if the map rests; that there is nothing to draw is kept
    /// too).
    pub fn get(&mut self, slot: u32, build: impl FnOnce() -> Option<T>) -> Option<T> {
        if let Some((_, kept)) = self.kept.iter().find(|(s, _)| *s == slot) {
            return kept.clone();
        }
        self.builds += 1;
        let built = build();
        if self.key.is_some() {
            self.kept.push((slot, built.clone()));
        }
        built
    }

    /// How many times something was built since the start.
    pub fn builds(&self) -> u64 {
        self.builds
    }

    /// How many slots are kept now.
    pub fn len(&self) -> usize {
        self.kept.len()
    }

    pub fn is_empty(&self) -> bool {
        self.kept.is_empty()
    }
}
