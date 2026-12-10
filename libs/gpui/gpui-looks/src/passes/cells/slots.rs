//! Where each character's bitmap sits in the glyph atlas. Printable ASCII has fixed slots (0 to 94, never cached, never
//! evicted: a transcript is mostly ASCII and costs nothing to place); every other character takes a slot in a
//! least-recently-used region above them, and when the region is full the slot used longest ago is given up and drawn
//! again with the new character, never one the frame being packed already uses ([`Slots::begin_frame`]): a frame with
//! more new characters than the region holds draws the rest as [`FALLBACK`]. After beamterm's `glyph_cache.rs` (MIT,
//! Copyright (c) 2025 Adrian Papari): the ASCII fast path and the LRU region; re-derived over `char` with a use clock
//! (no `lru` crate), one region (no double-width or emoji region: a cell is one column here).

use std::collections::{BTreeMap, HashMap};

use super::instance::MAX_SLOTS;

/// Slots held by printable ASCII (`' '` to `'~'`).
pub const ASCII_SLOTS: u16 = 95;
/// What a cell draws when the region has no slot it may give up this frame (printable ASCII: always in the atlas).
pub const FALLBACK: char = '?';

/// Where a character went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placed {
    /// Printable ASCII: its fixed slot.
    Ascii(u16),
    /// Already in the region, at this slot.
    Held(u16),
    /// New in the region: its bitmap must be drawn into `slot`, which `evicted` held until now.
    Fresh { slot: u16, evicted: Option<char> },
    /// The region is full of characters this frame already shows: none is given up (a cell drawn earlier in the
    /// frame would draw the newcomer), and the cell draws [`FALLBACK`] at its fixed slot.
    Overflow(u16),
}

impl Placed {
    pub fn slot(self) -> u16 {
        match self {
            Placed::Ascii(s)
            | Placed::Held(s)
            | Placed::Fresh { slot: s, .. }
            | Placed::Overflow(s) => s,
        }
    }
}

/// The atlas's slots.
#[derive(Clone, Debug)]
pub struct Slots {
    capacity: u16,
    next: u16,
    clock: u64,
    /// The use clock at the start of the frame being packed ([`Slots::begin_frame`]): a slot used at or after it is
    /// never given up. None: no frame begun, any slot may go.
    frame_start: Option<u64>,
    held: HashMap<char, (u16, u64)>,
    order: BTreeMap<u64, char>,
}

impl Slots {
    /// Slots for `capacity` glyphs, ASCII included (kept between one past ASCII and [`MAX_SLOTS`]).
    pub fn new(capacity: u16) -> Slots {
        Slots {
            capacity: capacity.clamp(ASCII_SLOTS + 1, MAX_SLOTS),
            next: ASCII_SLOTS,
            clock: 0,
            frame_start: None,
            held: HashMap::new(),
            order: BTreeMap::new(),
        }
    }

    pub fn capacity(&self) -> u16 {
        self.capacity
    }

    /// Characters held in the region (ASCII not counted).
    pub fn held(&self) -> usize {
        self.held.len()
    }

    /// The fixed slot of printable ASCII.
    pub fn ascii(ch: char) -> Option<u16> {
        (' '..='~').contains(&ch).then(|| ch as u16 - 0x20)
    }

    /// A new frame's cells are about to be placed: from now on no slot a cell of this frame uses is given up.
    pub fn begin_frame(&mut self) {
        self.frame_start = Some(self.clock + 1);
    }

    /// The slot holding `ch`, if any; counts as a use.
    pub fn get(&mut self, ch: char) -> Option<u16> {
        if let Some(slot) = Slots::ascii(ch) {
            return Some(slot);
        }
        let (slot, used) = self.held.get(&ch).copied()?;
        self.touch(ch, slot, used);
        Some(slot)
    }

    fn touch(&mut self, ch: char, slot: u16, used: u64) {
        self.order.remove(&used);
        self.clock += 1;
        self.order.insert(self.clock, ch);
        self.held.insert(ch, (slot, self.clock));
    }

    /// `ch`'s slot, placing it if it has none (counts as a use).
    pub fn place(&mut self, ch: char) -> Placed {
        if let Some(slot) = Slots::ascii(ch) {
            return Placed::Ascii(slot);
        }
        if let Some(slot) = self.get(ch) {
            return Placed::Held(slot);
        }
        let (slot, evicted) = if self.next < self.capacity {
            self.next += 1;
            (self.next - 1, None)
        } else {
            // full: the least recently used gives its slot up (the region is never empty here: capacity > ASCII),
            // unless this frame already uses it
            let fallback = Placed::Overflow(Slots::ascii(FALLBACK).unwrap_or(0));
            let Some((&used, _)) = self.order.first_key_value() else {
                return fallback;
            };
            if self.frame_start.is_some_and(|start| used >= start) {
                return fallback;
            }
            let Some((_, oldest)) = self.order.pop_first() else {
                return fallback;
            };
            let (slot, _) = self.held.remove(&oldest).unwrap_or((ASCII_SLOTS, 0));
            (slot, Some(oldest))
        };
        self.clock += 1;
        self.order.insert(self.clock, ch);
        self.held.insert(ch, (slot, self.clock));
        Placed::Fresh { slot, evicted }
    }

    /// Every character in the region and its slot.
    pub fn entries(&self) -> impl Iterator<Item = (char, u16)> + '_ {
        self.held.iter().map(|(c, (s, _))| (*c, *s))
    }

    /// Gives every region slot up.
    pub fn clear(&mut self) {
        self.frame_start = None;
        self.held.clear();
        self.order.clear();
        self.next = ASCII_SLOTS;
    }
}

#[cfg(test)]
#[path = "slots_tests.rs"]
mod tests;
