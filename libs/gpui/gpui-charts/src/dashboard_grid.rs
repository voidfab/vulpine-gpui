//! The dashboard grid: cards in an order the user chooses. In its Rearrange mode a card is lifted by its grip and
//! dropped on another card's place; the cards between glide to their new places (FLIP: each starts drawn at its old
//! place and springs home), the dropped card flies from where it was let go and its new place glows once
//! (`vulpine_gpui_motion::flight`), and the host keeps the new [`DashboardLayout`]. Each card also has Move earlier and
//! Move later buttons, so the order is reachable from the keyboard and VoiceOver. A host's cards enter in its
//! `vulpine_gpui_motion::character::Character` (staggered, risen, faded), and under Reduce Motion everything lands at
//! once but the entrance's plain fade. 0 frames at rest: [`GridMotion::needs_frame`] is false once nothing moves.
//!
//! The packer is ported from polterware-ui's dashboard grid (the module doc and `pack_cards` / `first_free` /
//! `packed_rows`; Apache-2.0, Copyright 2026 Erick Barcelos): cards are whole cells, anchored ones keep their cell
//! while it is free, every other card takes the first free spot left to right, then top to bottom. The layout's version
//! and its by-name registration (an unknown or unregistered card drops out silently, a new one joins at its default
//! place) are re-derived from isonomic-ui's dock registry (GPL-3.0: the idea only, no code). Nothing here names a
//! vulpine type.

use std::collections::{BTreeMap, HashMap};
use std::hash::Hash;

use vulpine_gpui_motion::flight::{Flight, Rect as Box2};
use vulpine_gpui_motion::Spring;

#[path = "dashboard_grid_view.rs"]
mod view;
pub use view::{dashboard_grid, grip_seat, GridCard, GridInk, GridOptions, GridState, OnChange};
use vulpine_gpui_motion::character::Character;

/// A card's place, in cells.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Cell {
    pub x: u16,
    pub y: u16,
}

/// A card's cells: its corner and its size.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Rect {
    pub x: u16,
    pub y: u16,
    pub w: u16,
    pub h: u16,
}

impl Rect {
    fn overlaps(&self, other: &Rect) -> bool {
        self.x < other.x + other.w
            && other.x < self.x + self.w
            && self.y < other.y + other.h
            && other.y < self.y + self.h
    }

    /// Whether the cell at `x`, `y` is one of this card's.
    pub fn contains(&self, x: u16, y: u16) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
}

/// Packs `cards` (a key and its size in cells; the width clamped to the columns) in order: anchored cards first, each
/// at its anchor (clamped into the columns) while that spot is free, then the rest in the first free spot scanning left
/// to right, top to bottom.
pub fn pack<K: Clone + Eq + Hash>(
    cards: &[(K, u16, u16)],
    columns: u16,
    anchors: &HashMap<K, Cell>,
) -> HashMap<K, Rect> {
    let columns = columns.max(1);
    let mut placed: Vec<Rect> = Vec::new();
    let mut out = HashMap::new();
    let mut flowing = Vec::new();
    for (key, w, h) in cards {
        let (w, h) = ((*w).clamp(1, columns), (*h).max(1));
        let Some(anchor) = anchors.get(key) else {
            flowing.push((key.clone(), w, h));
            continue;
        };
        let rect = Rect {
            x: anchor.x.min(columns - w),
            y: anchor.y,
            w,
            h,
        };
        if placed.iter().any(|other| other.overlaps(&rect)) {
            flowing.push((key.clone(), w, h));
            continue;
        }
        placed.push(rect);
        out.insert(key.clone(), rect);
    }
    for (key, w, h) in flowing {
        let rect = first_free(&placed, w, h, columns);
        placed.push(rect);
        out.insert(key, rect);
    }
    out
}

fn first_free(placed: &[Rect], w: u16, h: u16, columns: u16) -> Rect {
    let mut y = 0;
    loop {
        let free = (0..=columns.saturating_sub(w))
            .map(|x| Rect { x, y, w, h })
            .find(|candidate| !placed.iter().any(|other| other.overlaps(candidate)));
        if let Some(rect) = free {
            return rect;
        }
        y += 1;
    }
}

/// The rows a packing takes.
pub fn packed_rows<K>(rects: &HashMap<K, Rect>) -> u16 {
    rects.values().map(|r| r.y + r.h).max().unwrap_or(0)
}

/// The version a kept layout is written at; a kept layout of another version is not read (the default order stands).
pub const LAYOUT_VERSION: u32 = 1;

/// A dashboard's layout as a host keeps it: the order the cards flow in, by each card's persisted name (a name chosen
/// once and never changed), and the cells cards were dropped on, which they keep instead of flowing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DashboardLayout {
    pub order: Vec<String>,
    pub cells: BTreeMap<String, Cell>,
}

/// Whether `name` can be kept in the layout's text (no separator in it).
fn keepable(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '/'))
}

impl DashboardLayout {
    /// `order`, with no kept cells.
    pub fn new<S: Into<String>>(order: impl IntoIterator<Item = S>) -> DashboardLayout {
        DashboardLayout {
            order: order.into_iter().map(Into::into).collect(),
            cells: BTreeMap::new(),
        }
    }

    /// The layout as a kept file holds it: `version=1`, `order=a,b,c`, then `cell=<name>:<x>,<y>` per kept cell.
    pub fn encode(&self) -> String {
        let order: Vec<&str> = self
            .order
            .iter()
            .map(String::as_str)
            .filter(|n| keepable(n))
            .collect();
        let mut text = format!("version={LAYOUT_VERSION}\norder={}\n", order.join(","));
        for (name, cell) in &self.cells {
            if keepable(name) {
                text.push_str(&format!("cell={name}:{},{}\n", cell.x, cell.y));
            }
        }
        text
    }

    /// A kept file's layout, or `None` when it names no version or another one. Names that cannot be kept, repeats and
    /// malformed lines are skipped.
    pub fn decode(text: &str) -> Option<DashboardLayout> {
        let mut version = None;
        let mut out = DashboardLayout::default();
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            match key.trim() {
                "version" => version = value.trim().parse::<u32>().ok(),
                "order" => {
                    for name in value.split(',').map(str::trim) {
                        if keepable(name) && !out.order.iter().any(|n| n == name) {
                            out.order.push(name.to_string());
                        }
                    }
                }
                "cell" => {
                    let Some((name, at)) = value.trim().split_once(':') else {
                        continue;
                    };
                    let Some((x, y)) = at.split_once(',') else {
                        continue;
                    };
                    if let (true, Ok(x), Ok(y)) =
                        (keepable(name), x.trim().parse(), y.trim().parse())
                    {
                        out.cells.insert(name.to_string(), Cell { x, y });
                    }
                }
                _ => {}
            }
        }
        (version == Some(LAYOUT_VERSION)).then_some(out)
    }

    /// The order the registered cards draw in: the kept order's registered names, then every registered card the kept
    /// order does not name, in its registered (default) place. A kept name no card registers drops out silently.
    pub fn resolve<'a>(&self, registered: &[&'a str]) -> Vec<&'a str> {
        let mut out: Vec<&'a str> = self
            .order
            .iter()
            .filter_map(|name| registered.iter().copied().find(|r| r == name))
            .collect();
        for (i, name) in registered.iter().enumerate() {
            if out.contains(name) {
                continue;
            }
            // A new card joins after the registered card before it, or first.
            let after = registered[..i]
                .iter()
                .rev()
                .find_map(|prev| out.iter().position(|o| o == prev));
            out.insert(after.map_or(0, |p| p + 1), name);
        }
        out
    }

    /// The layout with the drawn cards in `order`; a kept name that is not drawn now (its card's data has not arrived)
    /// keeps its place among them, so it comes back where the user put it.
    fn with_order(&self, registered: &[&str], order: Vec<&str>) -> DashboardLayout {
        // Every name: the kept order, with each drawn name it lacks after the drawn name before it.
        let mut full: Vec<String> = self.order.iter().filter(|n| keepable(n)).cloned().collect();
        let drawn_before = self.resolve(registered);
        for (i, name) in drawn_before.iter().enumerate() {
            if full.iter().any(|n| n.as_str() == *name) {
                continue;
            }
            let after = drawn_before[..i]
                .iter()
                .rev()
                .find_map(|prev| full.iter().position(|n| n.as_str() == *prev));
            full.insert(after.map_or(0, |p| p + 1), (*name).to_string());
        }
        // The drawn names' places, filled in the new order; the others stay where they are.
        let mut next = order.into_iter();
        let order = full
            .into_iter()
            .map(|name| {
                if drawn_before.contains(&name.as_str()) {
                    next.next().map_or(name, str::to_string)
                } else {
                    name
                }
            })
            .collect();
        DashboardLayout {
            order,
            cells: self.cells.clone(),
        }
    }

    /// The layout with `key` moved to `index` of the resolved order (clamped); unchanged when `key` is not drawn.
    pub fn moved(&self, registered: &[&str], key: &str, index: usize) -> DashboardLayout {
        let mut order = self.resolve(registered);
        let Some(from) = order.iter().position(|n| *n == key) else {
            return self.clone();
        };
        let name = order.remove(from);
        order.insert(index.min(order.len()), name);
        self.with_order(registered, order)
    }

    /// The layout with `key` one place earlier (`delta` -1) or later (+1), held at the ends.
    pub fn step(&self, registered: &[&str], key: &str, delta: isize) -> DashboardLayout {
        let order = self.resolve(registered);
        let Some(from) = order.iter().position(|n| *n == key) else {
            return self.clone();
        };
        let to = from
            .saturating_add_signed(delta)
            .min(order.len().saturating_sub(1));
        self.moved(registered, key, to)
    }

    /// The layout with `key` dropped on `target`'s place: it takes that place, and the cards between shift by one.
    pub fn dropped_on(&self, registered: &[&str], key: &str, target: &str) -> DashboardLayout {
        let order = self.resolve(registered);
        match order.iter().position(|n| *n == target) {
            Some(to) if key != target => self.moved(registered, key, to),
            _ => self.clone(),
        }
    }
}

/// How a card is drawn this frame: its opacity, its offset from its place in the layout (points), how much of a lifted
/// card's chrome (its shadow) shows, and its landing glow.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub opacity: f64,
    pub dx: f64,
    pub dy: f64,
    pub chrome: f64,
    pub glow: f64,
}

impl Pose {
    pub const REST: Pose = Pose {
        opacity: 1.0,
        dx: 0.0,
        dy: 0.0,
        chrome: 0.0,
        glow: 0.0,
    };
}

/// One card's glide home: two springs from its old place's offset to 0.
#[derive(Clone, Copy, Debug)]
struct Glide {
    x: Spring,
    y: Spring,
}

/// A grid's motion: the cards' entrance, the glides of a reorder and the dropped card's flight, on the host's clock.
#[derive(Clone, Debug)]
pub struct GridMotion {
    character: Character,
    reduced: bool,
    entered_at: Option<f64>,
    /// Cards whose data arrived after the run entered, each entering alone from its time.
    late: HashMap<String, f64>,
    /// How long one card's entrance takes (the character's rise; cached).
    one: f64,
    glides: HashMap<String, Glide>,
    flight: Option<(String, Flight)>,
}

impl Default for GridMotion {
    fn default() -> GridMotion {
        GridMotion::new(Character::CALM, false)
    }
}

impl GridMotion {
    pub fn new(character: Character, reduced: bool) -> GridMotion {
        GridMotion {
            character,
            reduced,
            entered_at: None,
            late: HashMap::new(),
            one: character.entrance_ends(1),
            glides: HashMap::new(),
            flight: None,
        }
    }

    /// When a run of `n` has entered, `secs` after it began.
    fn entrance_secs(&self, n: usize) -> f64 {
        if self.reduced {
            self.character.entrance_ends_reduced(n)
        } else {
            self.character.stagger(n.saturating_sub(1), n) + self.one
        }
    }

    /// One card enters on its own from `at` (its data arrived after the run entered).
    pub fn enter_one(&mut self, key: &str, at: f64) {
        self.late.insert(key.to_string(), at);
    }

    /// The new place of `key` measured other than `predicted` (the slot its glide or flight was aimed at; a row
    /// changed height): the motion re-aims at `measured` from where the card is drawn now, so nothing jumps.
    pub fn correct(&mut self, key: &str, predicted: Box2, measured: Box2, now: f64) {
        let (dx, dy) = (predicted.x - measured.x, predicted.y - measured.y);
        if dx.abs() < 0.5 && dy.abs() < 0.5 {
            return;
        }
        if let Some(g) = self.glides.get_mut(key) {
            let config = g.x.config();
            let shift = |s: &Spring, d: f64| {
                let (at, v) = if s.is_settled(now) {
                    (0.0, 0.0)
                } else {
                    (s.position(now), s.velocity(now))
                };
                Spring::new(at + d, 0.0, v, config, now)
            };
            *g = Glide {
                x: shift(&g.x, dx),
                y: shift(&g.y, dy),
            };
        } else if self.flight.as_ref().is_none_or(|(k, _)| k.as_str() != key) && !self.reduced {
            let config = self.character.glide().with_rest(0.5, 5.0);
            self.glides.insert(
                key.to_string(),
                Glide {
                    x: Spring::new(dx, 0.0, 0.0, config, now),
                    y: Spring::new(dy, 0.0, 0.0, config, now),
                },
            );
        }
        if let Some((_, flight)) = self.flight.as_mut().filter(|(k, _)| k.as_str() == key) {
            flight.reland(measured);
        }
    }

    pub fn character(&self) -> Character {
        self.character
    }

    /// A new character or Reduce Motion answer; Reduce Motion turned on lands whatever moves.
    pub fn set(&mut self, character: Character, reduced: bool) {
        if character != self.character {
            self.one = character.entrance_ends(1);
        }
        self.character = character;
        if reduced && !self.reduced {
            self.glides.clear();
            self.flight = None;
        }
        self.reduced = reduced;
    }

    /// The cards enter from `now` (a page just opened).
    pub fn enter(&mut self, now: f64) {
        self.entered_at = Some(now);
    }

    /// The cards were in `before` and are now in `after`; `seats` are the boxes they were drawn in before. A card's new
    /// place is the box of the slot it now holds (the slot's geometry is the card's that held it), so every moved card
    /// starts drawn exactly where it was and glides home on the character's glide spring.
    pub fn reorder(
        &mut self,
        before: &[&str],
        after: &[&str],
        seats: &HashMap<String, Box2>,
        now: f64,
    ) {
        if self.reduced {
            return;
        }
        let config = self.character.glide().with_rest(0.5, 5.0);
        for (index, key) in after.iter().enumerate() {
            let (Some(slot), Some(was)) = (
                before.get(index).and_then(|holder| seats.get(*holder)),
                seats.get(*key),
            ) else {
                continue;
            };
            // Where it is drawn now (a glide still running), else where it sat, and how fast it moves.
            let (cx, cy) = self.offset(key, now);
            let (vx, vy) = self.speed(key, now);
            let (dx, dy) = (was.x + cx - slot.x, was.y + cy - slot.y);
            if dx.abs() < 0.5 && dy.abs() < 0.5 {
                continue;
            }
            self.glides.insert(
                (*key).to_string(),
                Glide {
                    x: Spring::new(dx, 0.0, vx, config, now),
                    y: Spring::new(dy, 0.0, vy, config, now),
                },
            );
        }
    }

    /// The dropped card `key` flies from `from` (where it was let go, window points) to `to` (its new place), then its
    /// place glows once.
    pub fn land(&mut self, key: &str, from: Box2, to: Box2, now: f64) {
        self.glides.remove(key);
        let flight = Flight::new(from, to, now)
            .with_secs(self.character.enter_secs * 2.0)
            .reduced(self.reduced);
        self.flight = Some((key.to_string(), flight));
    }

    fn offset(&self, key: &str, now: f64) -> (f64, f64) {
        match self.glides.get(key) {
            Some(g) if !(g.x.is_settled(now) && g.y.is_settled(now)) => {
                (g.x.position(now), g.y.position(now))
            }
            _ => (0.0, 0.0),
        }
    }

    fn speed(&self, key: &str, now: f64) -> (f64, f64) {
        match self.glides.get(key) {
            Some(g) if !(g.x.is_settled(now) && g.y.is_settled(now)) => {
                (g.x.velocity(now), g.y.velocity(now))
            }
            _ => (0.0, 0.0),
        }
    }

    /// How card `index` of `n` (named `key`) is drawn at `now`.
    pub fn pose(&self, key: &str, index: usize, n: usize, now: f64) -> Pose {
        let enter = match (self.late.get(key), self.entered_at) {
            (Some(at), _) => self.character.enter(0, 1, now - at, self.reduced),
            (None, Some(at)) => self.character.enter(index, n, now - at, self.reduced),
            (None, None) => vulpine_gpui_motion::character::Entrance::LANDED,
        };
        let (mut dx, mut dy) = self.offset(key, now);
        let (mut chrome, mut glow) = (0.0, 0.0);
        if let Some((_, flight)) = self.flight.as_ref().filter(|(flying, _)| flying == key) {
            let at = flight.at(now);
            let to = flight.to();
            dx = at.x - to.x;
            dy = at.y - to.y;
            chrome = flight.chrome(now);
            glow = flight.glow(now);
        }
        Pose {
            opacity: enter.opacity,
            dx,
            dy: dy + enter.offset,
            chrome,
            glow,
        }
    }

    /// Whether anything still moves: the host asks for a frame only while this is true.
    pub fn needs_frame(&self, n: usize, now: f64) -> bool {
        // A nanosecond of slack, so a host reading at exactly the end rests however the sum rounds.
        let entering = self
            .entered_at
            .is_some_and(|at| now - at + 1e-9 < self.entrance_secs(n))
            || self
                .late
                .values()
                .any(|at| now - at + 1e-9 < self.entrance_secs(1));
        let gliding = self
            .glides
            .values()
            .any(|g| !(g.x.is_settled(now) && g.y.is_settled(now)));
        let flying = self
            .flight
            .as_ref()
            .is_some_and(|(_, f)| f.needs_frame(now));
        entering || gliding || flying
    }

    /// Drops what has settled, so a resting grid holds nothing (called by the host after a frame at rest).
    pub fn settle(&mut self, n: usize, now: f64) {
        self.glides
            .retain(|_, g| !(g.x.is_settled(now) && g.y.is_settled(now)));
        if self
            .flight
            .as_ref()
            .is_some_and(|(_, f)| !f.needs_frame(now))
        {
            self.flight = None;
        }
        let one = self.entrance_secs(1);
        self.late.retain(|_, at| now - *at + 1e-9 < one);
        if !self.needs_frame(n, now) {
            self.entered_at = None;
        }
    }
}

#[cfg(test)]
#[path = "dashboard_grid_tests.rs"]
mod tests;
