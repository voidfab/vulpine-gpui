//! The picture store: the pixels a card's [`crate::Picture`] block draws, by its key.
//!
//! A card names its picture by a key (the host's content hash) and carries no pixels, so the card never changes when
//! they arrive and the transcript stays plain data. The host fetches the bytes its own way, decodes them with
//! [`decode`] off the UI thread (bounded: the longest edge is cut to [`EDGE_MAX`] and the decode's allocation is
//! capped), then hands the result to [`put`] on the UI thread, which makes the one GPUI image the card draws from then
//! on, and asks its windows to draw again. A picture that cannot be drawn is [`fail`]ed with the words the card shows
//! in its place. The store keeps the newest [`KEEP`] pictures and releases the oldest one's GPU image when it goes.
//!
//! The store is the UI thread's own (GPUI draws on one thread): a host puts, a card reads, and nothing locks.
//!
//! A key may also name a **live** picture, one the host draws itself (a shader on its own GPU surface): [`put_live`]
//! gives the store the height to reserve and a maker of the element that fills the card's box at each render,
//! [`take_live`] takes it back (the card then shows its words again). The store keeps no pixels for it and knows
//! nothing of how it is drawn: live pictures are not counted in [`KEEP`] and [`clear`] leaves them, so a host takes
//! back each one it put.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::io::Cursor;
use std::sync::Arc;

use std::rc::Rc;

use gpui::{AnyElement, App, RenderImage};
use image::{Frame, ImageReader, Limits, RgbaImage};

/// The longest edge a stored picture keeps, in pixels: a phone's card is at most about 400 points wide at 3x, so a
/// 12-megapixel photograph is cut to this before it reaches the GPU.
pub const EDGE_MAX: u32 = 1_280;
/// The most pictures the store keeps; the least recently put goes first.
pub const KEEP: usize = 12;
/// The most bytes a decode may allocate (a 5,000 by 5,000 picture at four bytes a pixel is 100 MB).
pub const DECODE_ALLOC_MAX: u64 = 128 * 1024 * 1024;

/// A decoded picture, ready for [`put`]: its size and its pixels in BGRA order (GPUI's), four bytes a pixel.
#[derive(Clone, PartialEq, Eq)]
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    bgra: Vec<u8>,
}

impl std::fmt::Debug for Pixels {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Pixels({}x{})", self.width, self.height)
    }
}

/// Why bytes did not decode, in closed words a card may show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecodeError {
    /// Not a format this build reads (HEIC, an SVG drawing).
    Unsupported,
    /// The bytes are not a whole picture of their format.
    Broken,
    /// The picture would take more memory to decode than [`DECODE_ALLOC_MAX`].
    TooLarge,
}

impl DecodeError {
    /// The words a card shows in place of the picture.
    pub fn words(self) -> &'static str {
        match self {
            DecodeError::Unsupported => "This kind of picture cannot be drawn here",
            DecodeError::Broken => "The picture arrived damaged",
            DecodeError::TooLarge => "The picture is too large to draw here",
        }
    }
}

/// Decodes a PNG, JPEG, GIF (its first frame) or WebP and cuts its longest edge to `edge_max`. Slow for a large
/// photograph (tens of milliseconds on a phone): call it off the UI thread.
pub fn decode(bytes: &[u8], edge_max: u32) -> Result<Pixels, DecodeError> {
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|_| DecodeError::Broken)?;
    let Some(format) = reader.format() else {
        return Err(DecodeError::Unsupported);
    };
    if !format.reading_enabled() {
        return Err(DecodeError::Unsupported);
    }
    let mut limits = Limits::default();
    limits.max_alloc = Some(DECODE_ALLOC_MAX);
    reader.limits(limits);
    let picture = reader.decode().map_err(|err| match err {
        image::ImageError::Limits(_) => DecodeError::TooLarge,
        image::ImageError::Unsupported(_) => DecodeError::Unsupported,
        _ => DecodeError::Broken,
    })?;
    let edge = edge_max.max(1);
    let picture = if picture.width().max(picture.height()) > edge {
        picture.thumbnail(edge, edge)
    } else {
        picture
    };
    let rgba = picture.into_rgba8();
    let (width, height) = rgba.dimensions();
    let mut bgra = rgba.into_raw();
    for pixel in bgra.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Ok(Pixels {
        width,
        height,
        bgra,
    })
}

impl Pixels {
    /// The pixels' bytes (four a pixel): what the picture costs in memory before it reaches the GPU.
    pub fn bytes(&self) -> usize {
        self.bgra.len()
    }
}

/// The step a drawn edge is rounded up to, in pixels, so a window resized by a few points does
/// not decode again at every size.
pub const EDGE_STEP: u32 = 64;

/// The longest edge, in pixels, a picture drawn `points` long on a display of `scale` needs: rounded up to
/// [`EDGE_STEP`], never past [`EDGE_MAX`].
pub fn drawn_edge(points: f32, scale: f32) -> u32 {
    let px = (points.max(1.0) * scale.max(1.0)).ceil() as u32;
    px.div_ceil(EDGE_STEP)
        .saturating_mul(EDGE_STEP)
        .clamp(1, EDGE_MAX)
}

/// Pictures decoded at the size they are drawn, kept by key. A card that draws a 4,000 px photo
/// 200 points wide on a 2x display decodes it once, its longest edge cut to [`drawn_edge`] (448 px, not
/// [`EDGE_MAX`]), and every later draw at that size or smaller reuses it; a draw larger than the decoded edge decodes
/// once more at the new size. Plain data (no GPUI): a host calls [`CoverCache::get`] off the UI thread with the drawn
/// size and hands the pixels to [`put`]. After unabridged's cover cache (<https://github.com/hk-vk/unabridged>, MIT OR
/// Apache-2.0; cover_cache.rs:43-160: decode at the drawn size, reuse while it fits; the technique, written fresh).
#[derive(Debug)]
pub struct CoverCache {
    /// Oldest first: (key, its decoded edge, the pixels).
    entries: VecDeque<(String, u32, Pixels)>,
    keep: usize,
    decodes: u64,
}

impl CoverCache {
    /// A cache keeping at most `keep` pictures (the least recently used goes first).
    pub fn new(keep: usize) -> CoverCache {
        CoverCache {
            entries: VecDeque::new(),
            keep: keep.max(1),
            decodes: 0,
        }
    }

    /// The pixels for `key` drawn `points` long at `scale`: the kept ones when they were decoded at least that
    /// large, else `bytes()` decoded at [`drawn_edge`] (and kept in their place).
    pub fn get(
        &mut self,
        key: &str,
        points: f32,
        scale: f32,
        bytes: impl FnOnce() -> Vec<u8>,
    ) -> Result<&Pixels, DecodeError> {
        let edge = drawn_edge(points, scale);
        let at = self.entries.iter().position(|(k, ..)| k == key);
        let entry = match at {
            Some(at) if self.entries[at].1 >= edge => self.entries.remove(at).expect("in range"),
            _ => {
                let pixels = decode(&bytes(), edge)?;
                self.decodes += 1;
                if let Some(at) = at {
                    self.entries.remove(at);
                }
                (key.to_string(), edge, pixels)
            }
        };
        self.entries.push_back(entry);
        while self.entries.len() > self.keep {
            self.entries.pop_front();
        }
        Ok(&self.entries.back().expect("just pushed").2)
    }

    /// How many decodes the cache has run.
    pub fn decodes(&self) -> u64 {
        self.decodes
    }

    /// The bytes the kept pixels hold.
    pub fn bytes_held(&self) -> usize {
        self.entries.iter().map(|(.., p)| p.bytes()).sum()
    }
}

/// What the store holds for a key.
#[derive(Clone)]
pub enum Shown {
    /// The picture, and its width and height in pixels.
    Ready(Arc<RenderImage>, u32, u32),
    /// It will not be drawn; the words say why.
    Failed(String),
}

#[derive(Default)]
struct Store {
    /// Oldest first.
    keys: VecDeque<String>,
    shown: Vec<Shown>,
}

impl Store {
    fn at(&self, key: &str) -> Option<usize> {
        self.keys.iter().position(|k| k == key)
    }

    /// Puts `shown` under `key` as the newest; returns what had to go (the replaced entry and the oldest past KEEP).
    fn insert(&mut self, key: &str, shown: Shown) -> Vec<Shown> {
        let mut gone = Vec::new();
        if let Some(at) = self.at(key) {
            self.keys.remove(at);
            gone.push(self.shown.remove(at));
        }
        self.keys.push_back(key.to_string());
        self.shown.push(shown);
        while self.keys.len() > KEEP {
            self.keys.pop_front();
            gone.push(self.shown.remove(0));
        }
        gone
    }
}

thread_local! {
    static STORE: RefCell<Store> = RefCell::new(Store::default());
}

fn release(gone: Vec<Shown>, cx: &mut App) {
    for shown in gone {
        if let Shown::Ready(image, ..) = shown {
            cx.drop_image(image, None);
        }
    }
}

/// Stores `pixels` under `key` and draws every window again, so a card naming it shows it.
pub fn put(key: &str, pixels: Pixels, cx: &mut App) {
    let Pixels {
        width,
        height,
        bgra,
    } = pixels;
    let Some(buffer) = RgbaImage::from_raw(width, height, bgra) else {
        fail(key, DecodeError::Broken.words(), cx);
        return;
    };
    let image = Arc::new(RenderImage::new(vec![Frame::new(buffer)]));
    let gone = STORE.with(|s| {
        s.borrow_mut()
            .insert(key, Shown::Ready(image, width, height))
    });
    release(gone, cx);
    cx.refresh_windows();
}

/// Marks `key` as one that will not be drawn, with the words its card shows instead.
pub fn fail(key: &str, words: impl Into<String>, cx: &mut App) {
    let gone = STORE.with(|s| s.borrow_mut().insert(key, Shown::Failed(words.into())));
    release(gone, cx);
    cx.refresh_windows();
}

/// What the store holds for `key`, if anything.
pub fn shown(key: &str) -> Option<Shown> {
    STORE.with(|s| {
        let store = s.borrow();
        store.at(key).map(|at| store.shown[at].clone())
    })
}

/// Makes the element a live picture's box holds, for one render of its card; `None` draws the card's words.
pub type LiveMaker = Rc<dyn Fn() -> Option<AnyElement>>;

thread_local! {
    static LIVE: RefCell<Vec<(String, f32, LiveMaker)>> = const { RefCell::new(Vec::new()) };
}

/// `key` is drawn by the host from now on, in a box `height` points tall the width of the card; every window draws
/// again.
pub fn put_live(key: &str, height: f32, maker: LiveMaker, cx: &mut App) {
    LIVE.with(|live| {
        let mut live = live.borrow_mut();
        live.retain(|(k, ..)| k != key);
        live.push((key.to_string(), height, maker));
    });
    cx.refresh_windows();
}

/// `key` is no longer drawn live (its card shows its words, or its stored picture); true when it was.
pub fn take_live(key: &str, cx: &mut App) -> bool {
    let had = LIVE.with(|live| {
        let mut live = live.borrow_mut();
        let before = live.len();
        live.retain(|(k, ..)| k != key);
        live.len() != before
    });
    if had {
        cx.refresh_windows();
    }
    had
}

/// The live picture under `key`: its height and its maker.
pub fn live(key: &str) -> Option<(f32, LiveMaker)> {
    LIVE.with(|live| {
        live.borrow()
            .iter()
            .find(|(k, ..)| k == key)
            .map(|(_, height, maker)| (*height, maker.clone()))
    })
}

/// How many pictures the store holds.
pub fn count() -> usize {
    STORE.with(|s| s.borrow().keys.len())
}

/// Empties the store, releasing every GPU image (a live picture stays until [`take_live`]).
pub fn clear(cx: &mut App) {
    let gone = STORE.with(|s| {
        let mut store = s.borrow_mut();
        store.keys.clear();
        std::mem::take(&mut store.shown)
    });
    release(gone, cx);
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{DynamicImage, ImageFormat};

    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        DynamicImage::ImageRgba8(RgbaImage::from_pixel(
            width,
            height,
            image::Rgba([255, 0, 0, 255]),
        ))
        .write_to(&mut out, ImageFormat::Png)
        .unwrap();
        out.into_inner()
    }

    #[test]
    fn a_png_decodes_to_bgra_at_its_size() {
        let pixels = decode(&png(4, 3), EDGE_MAX).unwrap();
        assert_eq!((pixels.width, pixels.height), (4, 3));
        assert_eq!(&pixels.bgra[..4], &[0, 0, 255, 255], "red, in BGRA order");
    }

    #[test]
    fn a_large_picture_is_cut_to_the_edge() {
        let pixels = decode(&png(400, 100), 200).unwrap();
        assert_eq!((pixels.width, pixels.height), (200, 50));
    }

    #[test]
    fn what_is_not_a_picture_is_refused_in_words() {
        assert_eq!(
            decode(b"not a picture", EDGE_MAX),
            Err(DecodeError::Unsupported)
        );
        let mut cut = png(8, 8);
        cut.truncate(cut.len() / 2);
        assert_eq!(decode(&cut, EDGE_MAX), Err(DecodeError::Broken));
    }

    #[test]
    fn a_large_picture_drawn_small_decodes_once_at_the_drawn_size() {
        let photo = png(4000, 1000);
        let mut cache = CoverCache::new(4);
        let mut reads = 0;
        let started = std::time::Instant::now();
        let first = cache
            .get("photo", 200.0, 2.0, || {
                reads += 1;
                photo.clone()
            })
            .unwrap()
            .clone();
        let drawn_ms = started.elapsed().as_secs_f64() * 1e3;
        assert_eq!(first.width, 448, "200 points at 2x, rounded up to the step");
        assert!(first.width < EDGE_MAX);
        for points in [200.0, 190.0, 120.0] {
            cache
                .get("photo", points, 2.0, || {
                    reads += 1;
                    photo.clone()
                })
                .unwrap();
        }
        assert_eq!(
            (cache.decodes(), reads),
            (1, 1),
            "reused at the same size or smaller"
        );
        let at_max = decode(&photo, EDGE_MAX).unwrap();
        // Receipt: the bytes and time the drawn size saves over EDGE_MAX.
        let started = std::time::Instant::now();
        let _ = decode(&photo, EDGE_MAX).unwrap();
        let max_ms = started.elapsed().as_secs_f64() * 1e3;
        println!(
            "receipt cover-cache: drawn {} B ({drawn_ms:.1} ms), EDGE_MAX {} B ({max_ms:.1} ms), 4 draws 1 decode",
            cache.bytes_held(),
            at_max.bytes()
        );
        assert!(cache.bytes_held() * 8 < at_max.bytes(), "an eighth or less");
        // Drawn larger: one more decode, at the new size.
        let larger = cache.get("photo", 400.0, 2.0, || photo.clone()).unwrap();
        assert_eq!(larger.width, 832);
        assert_eq!(cache.decodes(), 2);
    }

    #[test]
    fn the_drawn_edge_is_stepped_and_capped() {
        assert_eq!(drawn_edge(200.0, 2.0), 448);
        assert_eq!(drawn_edge(64.0, 1.0), 64);
        assert_eq!(drawn_edge(0.0, 0.0), 64);
        assert_eq!(drawn_edge(5000.0, 3.0), EDGE_MAX);
    }

    #[test]
    fn the_store_keeps_the_newest_and_replaces_a_key() {
        let mut store = Store::default();
        for n in 0..KEEP + 2 {
            store.insert(&format!("k{n}"), Shown::Failed(String::new()));
        }
        assert_eq!(store.keys.len(), KEEP);
        assert_eq!(store.at("k0"), None);
        assert_eq!(store.at("k1"), None);
        let gone = store.insert("k5", Shown::Failed("again".into()));
        assert_eq!(gone.len(), 1, "the replaced entry goes");
        assert_eq!(store.keys.back().map(String::as_str), Some("k5"));
        assert_eq!(store.keys.len(), KEEP);
    }
}
