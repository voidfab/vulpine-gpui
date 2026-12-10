//! A Lottie's colours bound to a look's tones at load, so a community asset follows every look and light and dark
//! scheme by binding its colours, never by editing the asset.
//!
//! Written from the public Lottie property layout (clean-room; tayf, GPL-3.0-or-later, was read as a technique only):
//!
//! - a shape fill (`"ty": "fl"`) or stroke (`"ty": "st"`) keeps its colour in `c`: `{"a": 0, "k": [r, g, b, a]}`, or
//!   animated, `{"a": 1, "k": [{"s": [r, g, b, a], "e": [...]}, ...]}` (`e` in older exports), channels 0 to 1;
//! - a gradient fill or stroke (`"ty": "gf"` / `"gs"`) keeps `p` colour stops in `g`: `{"p": n, "k": {"k": [o, r,
//!   g, b, ...]}}` (or its keyframes' `s`), the first `4 n` numbers, then the alpha stops, which stay;
//! - a solid layer (`"ty": 1`) keeps `"sc": "#rrggbb"`.
//!
//! [`colours`] lists the distinct colours in the order a walk of the document meets them; [`from_tokens`] maps the
//! n-th of them to the n-th tone (modulo the tones), [`recolour`] rewrites them in place and counts the values it
//! changed. [`Recoloured`] keeps the original beside the map, so a recolour is lossless and resettable. Text layers'
//! colours (`t.d.k[].s.fc`) and expressions are left as they are. One JSON walk at load; nothing at draw time.
//!
//! Library-shaped: tones are plain sRGB triples; the look that names them is the host's.

use std::collections::{HashMap, HashSet};

use serde_json::Value;

/// An sRGB colour, each channel 0 to 1.
pub type Rgb = [f32; 3];

/// The most distinct colours [`colours`] lists (and [`from_tokens`] maps); a document with more keeps the rest.
pub const MAX_COLOURS: usize = 256;

/// The most bytes a document may hold before it is parsed (a hostile asset is refused before it is read).
pub const MAX_BYTES: usize = 32 * 1024 * 1024;

/// Why a document is not a Lottie this module reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PaletteError {
    /// More bytes than [`MAX_BYTES`] (or the cap given).
    TooLarge(usize),
    /// Not JSON.
    NotJson(String),
    /// JSON, but not a Lottie document: what it lacks.
    NotLottie(&'static str),
}

impl std::fmt::Display for PaletteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PaletteError::TooLarge(cap) => write!(f, "the document is over {cap} bytes"),
            PaletteError::NotJson(e) => write!(f, "not JSON: {e}"),
            PaletteError::NotLottie(what) => write!(f, "not a Lottie document: {what}"),
        }
    }
}

impl std::error::Error for PaletteError {}

/// Parses `data` as a Lottie document within `max_bytes` and checks its shape ([`validate`]).
pub fn parse(data: &[u8], max_bytes: usize) -> Result<Value, PaletteError> {
    if data.len() > max_bytes {
        return Err(PaletteError::TooLarge(max_bytes));
    }
    let doc: Value =
        serde_json::from_slice(data).map_err(|e| PaletteError::NotJson(e.to_string()))?;
    validate(&doc)?;
    Ok(doc)
}

/// Whether `doc` is shaped like a Lottie document: an object with a version `v`, a `layers` list, and its timing
/// (`ip` and `op`), frame rate (`fr`) or dimensions (`w` and `h`) or `assets`.
pub fn validate(doc: &Value) -> Result<(), PaletteError> {
    let Some(root) = doc.as_object() else {
        return Err(PaletteError::NotLottie("an object at the root"));
    };
    if !root.get("v").is_some_and(Value::is_string) {
        return Err(PaletteError::NotLottie("a version (\"v\")"));
    }
    if !root.get("layers").is_some_and(Value::is_array) {
        return Err(PaletteError::NotLottie("a layers list"));
    }
    let timed = root.contains_key("ip") && root.contains_key("op");
    let sized =
        root.get("w").is_some_and(Value::is_number) && root.get("h").is_some_and(Value::is_number);
    if !(timed || sized || root.contains_key("fr") || root.contains_key("assets")) {
        return Err(PaletteError::NotLottie("timing, dimensions or assets"));
    }
    Ok(())
}

/// The distinct colours of `doc` (the same 8-bit colour once), in the order a walk of it meets them, at most
/// [`MAX_COLOURS`]. One pass over the document, a hash lookup per colour value.
pub fn colours(doc: &Value) -> Vec<Rgb> {
    let mut seen: HashSet<Key> = HashSet::new();
    let mut out: Vec<Rgb> = Vec::new();
    walk_read(doc, &mut |c| {
        if out.len() < MAX_COLOURS && seen.insert(key(c)) {
            out.push(c);
        }
    });
    out
}

/// Rewrites every colour of `doc` that `map` names (`from`, `to`) in place; returns how many values it changed.
pub fn recolour(doc: &mut Value, map: &[(Rgb, Rgb)]) -> usize {
    let map: HashMap<Key, Rgb> = map.iter().map(|(from, to)| (key(*from), *to)).collect();
    let mut count = 0;
    walk_write(doc, &mut |c| {
        let to = *map.get(&key(c))?;
        count += 1;
        Some(to)
    });
    count
}

/// Maps the n-th colour of `doc` to `tones[n % tones.len()]` (empty `tones`: no map).
pub fn from_tokens(doc: &Value, tones: &[Rgb]) -> Vec<(Rgb, Rgb)> {
    if tones.is_empty() {
        return Vec::new();
    }
    colours(doc)
        .into_iter()
        .enumerate()
        .map(|(n, c)| (c, tones[n % tones.len()]))
        .collect()
}

/// A Lottie document kept as it came, with the colour map laid over it: lossless and resettable.
#[derive(Clone, Debug)]
pub struct Recoloured {
    original: Value,
    map: Vec<(Rgb, Rgb)>,
}

impl Recoloured {
    /// Keeps `doc` (checked by [`validate`]) with no map.
    pub fn new(doc: Value) -> Result<Self, PaletteError> {
        validate(&doc)?;
        Ok(Recoloured {
            original: doc,
            map: Vec::new(),
        })
    }

    /// Parses `data` within `max_bytes` and keeps it.
    pub fn parse(data: &[u8], max_bytes: usize) -> Result<Self, PaletteError> {
        Self::new(parse(data, max_bytes)?)
    }

    /// Binds the document's colours to `tones` ([`from_tokens`]); returns how many colours the map holds.
    pub fn set_tones(&mut self, tones: &[Rgb]) -> usize {
        self.map = from_tokens(&self.original, tones);
        self.map.len()
    }

    /// Lays `map` over the document instead.
    pub fn set_map(&mut self, map: Vec<(Rgb, Rgb)>) {
        self.map = map;
    }

    /// Drops the map: the document draws its own colours again.
    pub fn reset(&mut self) {
        self.map.clear();
    }

    /// The map laid over the document.
    pub fn map(&self) -> &[(Rgb, Rgb)] {
        &self.map
    }

    /// The document as it came.
    pub fn original(&self) -> &Value {
        &self.original
    }

    /// The document as it came with its colours bound to `tones` ([`from_tokens`]): one copy, the kept map untouched.
    pub fn with_tones(&self, tones: &[Rgb]) -> Value {
        let map = from_tokens(&self.original, tones);
        let mut doc = self.original.clone();
        recolour(&mut doc, &map);
        doc
    }

    /// The document with the map applied (a copy; the original stays).
    pub fn document(&self) -> Value {
        let mut doc = self.original.clone();
        if !self.map.is_empty() {
            recolour(&mut doc, &self.map);
        }
        doc
    }
}

/// A colour on the 8-bit grid: colours within half an 8-bit step of each other are the same colour.
type Key = [i32; 3];

fn key(c: Rgb) -> Key {
    c.map(|v| (v * 255.0).round() as i32)
}

fn rgb_of(values: &[Value]) -> Option<Rgb> {
    let mut c = [0.0_f32; 3];
    for (slot, v) in c.iter_mut().zip(values) {
        *slot = v.as_f64()? as f32;
    }
    (values.len() >= 3).then_some(c)
}

fn write_rgb(values: &mut [Value], c: Rgb) {
    for (slot, v) in values.iter_mut().zip(c) {
        *slot = Value::from(f64::from(v));
    }
}

fn hex_of(s: &str) -> Option<Rgb> {
    let s = s.strip_prefix('#')?;
    if s.len() != 6 || !s.is_ascii() {
        return None;
    }
    let ch = |i: usize| {
        u8::from_str_radix(&s[i..i + 2], 16)
            .ok()
            .map(|v| f32::from(v) / 255.0)
    };
    Some([ch(0)?, ch(2)?, ch(4)?])
}

fn hex(c: Rgb) -> String {
    let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", b(c[0]), b(c[1]), b(c[2]))
}

/// The colour arrays of a colour property `c`: its static value, or each keyframe's `s` and `e`.
fn colour_slots(prop: &Value) -> Vec<&Value> {
    let Some(k) = prop.get("k") else {
        return Vec::new();
    };
    match k.as_array() {
        Some(list) if list.first().is_some_and(Value::is_number) => vec![k],
        Some(list) => list
            .iter()
            .flat_map(|key| [key.get("s"), key.get("e")])
            .flatten()
            .collect(),
        None => Vec::new(),
    }
}

fn colour_slots_mut(prop: &mut Value) -> Vec<&mut Value> {
    let Some(k) = prop.get_mut("k") else {
        return Vec::new();
    };
    let is_static = k
        .as_array()
        .is_some_and(|list| list.first().is_some_and(Value::is_number));
    if is_static {
        return vec![k];
    }
    match k.as_array_mut() {
        Some(list) => list
            .iter_mut()
            .filter_map(Value::as_object_mut)
            .flat_map(|key| {
                key.iter_mut()
                    .filter(|(name, _)| *name == "s" || *name == "e")
                    .map(|(_, v)| v)
            })
            .collect(),
        None => Vec::new(),
    }
}

/// The gradient stops' number arrays of a gradient property `g` (static or each keyframe's), with the stop count.
fn gradient_slots(g: &Value) -> (usize, Vec<&Value>) {
    let stops = g.get("p").and_then(Value::as_u64).unwrap_or(0) as usize;
    let slots = g.get("k").map(colour_slots).unwrap_or_default();
    (stops, slots)
}

fn walk_read(v: &Value, seen: &mut dyn FnMut(Rgb)) {
    match v {
        Value::Object(map) => {
            match map.get("ty") {
                Some(Value::String(ty)) if ty == "fl" || ty == "st" => {
                    for slot in map.get("c").map(colour_slots).unwrap_or_default() {
                        if let Some(c) = slot.as_array().and_then(|a| rgb_of(a)) {
                            seen(c);
                        }
                    }
                }
                Some(Value::String(ty)) if ty == "gf" || ty == "gs" => {
                    if let Some(g) = map.get("g") {
                        let (stops, slots) = gradient_slots(g);
                        for slot in slots {
                            let Some(a) = slot.as_array() else { continue };
                            for stop in a.as_chunks::<4>().0.iter().take(stops) {
                                if let Some(c) = rgb_of(&stop[1..]) {
                                    seen(c);
                                }
                            }
                        }
                    }
                }
                Some(Value::Number(n)) if n.as_u64() == Some(1) => {
                    if let Some(c) = map.get("sc").and_then(Value::as_str).and_then(hex_of) {
                        seen(c);
                    }
                }
                _ => {}
            }
            for child in map.values() {
                walk_read(child, seen);
            }
        }
        Value::Array(list) => {
            for child in list {
                walk_read(child, seen);
            }
        }
        _ => {}
    }
}

fn walk_write(v: &mut Value, change: &mut dyn FnMut(Rgb) -> Option<Rgb>) {
    match v {
        Value::Object(map) => {
            let ty = map.get("ty").cloned();
            match &ty {
                Some(Value::String(ty)) if ty == "fl" || ty == "st" => {
                    if let Some(prop) = map.get_mut("c") {
                        for slot in colour_slots_mut(prop) {
                            let Some(a) = slot.as_array_mut() else {
                                continue;
                            };
                            if let Some(to) = rgb_of(a).and_then(&mut *change) {
                                write_rgb(a, to);
                            }
                        }
                    }
                }
                Some(Value::String(ty)) if ty == "gf" || ty == "gs" => {
                    if let Some(g) = map.get_mut("g") {
                        let stops = g.get("p").and_then(Value::as_u64).unwrap_or(0) as usize;
                        if let Some(k) = g.get_mut("k") {
                            for slot in colour_slots_mut(k) {
                                let Some(a) = slot.as_array_mut() else {
                                    continue;
                                };
                                for stop in a.as_chunks_mut::<4>().0.iter_mut().take(stops) {
                                    if let Some(to) = rgb_of(&stop[1..]).and_then(&mut *change) {
                                        write_rgb(&mut stop[1..], to);
                                    }
                                }
                            }
                        }
                    }
                }
                Some(Value::Number(n)) if n.as_u64() == Some(1) => {
                    if let Some(Value::String(sc)) = map.get_mut("sc")
                        && let Some(to) = hex_of(sc).and_then(&mut *change)
                    {
                        *sc = hex(to);
                    }
                }
                _ => {}
            }
            for child in map.values_mut() {
                walk_write(child, change);
            }
        }
        Value::Array(list) => {
            for child in list {
                walk_write(child, change);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
#[path = "palette_tests.rs"]
mod tests;
