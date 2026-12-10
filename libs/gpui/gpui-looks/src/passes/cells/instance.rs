//! One cell as the GPU reads it: 8 bytes, two little-endian `u32` words, the shape of beamterm's packed cell instance
//! (MIT, Copyright (c) 2025 Adrian Papari; `cell.vert`: a 16-bit glyph index and the colours as bytes, unpacked in the
//! vertex stage). Re-derived for this grid: beamterm's second colour is a fill here (5:6:5, none by default), and the
//! byte it frees carries the cell's light, so a cellfx reveal travels in the same upload as the text it reveals.
//!
//! - word 0: the glyph's atlas slot (bits 0..13), underline (bit 13), strikethrough (bit 14), the ink's red
//!   (bits 16..24) and green (bits 24..32), sRGB bytes;
//! - word 1: the ink's blue (bits 0..8), the cell's light (bits 8..16, [`light_byte`]: 128 is the cell at its own
//!   level, under it a reveal part-way, over it a front burning past it, up to 255/128), the cell's fill (bits
//!   16..32, 5:6:5 sRGB; 0 is no fill, the grid's ground shows).

/// The bits of word 0 that name the glyph's slot.
pub const SLOT_BITS: u32 = 13;
/// How many slots an instance can name.
pub const MAX_SLOTS: u16 = 1 << SLOT_BITS;
const SLOT_MASK: u32 = (1 << SLOT_BITS) - 1;
const UNDERLINE: u32 = 1 << 13;
const STRIKE: u32 = 1 << 14;
/// The light byte of a cell at its own level.
pub const FULL: u8 = 128;

/// One cell, packed: what the instance buffer holds, 8 bytes a cell.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Instance {
    pub words: [u32; 2],
}

/// A cell's fields before packing (and after unpacking).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Fields {
    /// The glyph's atlas slot (below [`MAX_SLOTS`]; a larger one is clamped to the last).
    pub slot: u16,
    pub underline: bool,
    pub strike: bool,
    /// The glyph's ink, sRGB bytes.
    pub ink: [u8; 3],
    /// The cell's light ([`light_byte`]).
    pub light: u8,
    /// The cell's fill, 5:6:5 ([`fill565`]; 0 is none).
    pub fill: u16,
}

impl Instance {
    /// The bytes an instance takes in the buffer.
    pub const BYTES: usize = 8;

    pub fn pack(f: Fields) -> Instance {
        let slot = u32::from(f.slot.min(MAX_SLOTS - 1)) & SLOT_MASK;
        let lines = if f.underline { UNDERLINE } else { 0 } | if f.strike { STRIKE } else { 0 };
        let [r, g, b] = f.ink.map(u32::from);
        Instance {
            words: [
                slot | lines | r << 16 | g << 24,
                b | u32::from(f.light) << 8 | u32::from(f.fill) << 16,
            ],
        }
    }

    pub fn fields(self) -> Fields {
        let [w0, w1] = self.words;
        Fields {
            slot: (w0 & SLOT_MASK) as u16,
            underline: w0 & UNDERLINE != 0,
            strike: w0 & STRIKE != 0,
            ink: [(w0 >> 16) as u8, (w0 >> 24) as u8, w1 as u8],
            light: (w1 >> 8) as u8,
            fill: (w1 >> 16) as u16,
        }
    }

    /// The instance as the buffer holds it (little-endian words).
    pub fn bytes(self) -> [u8; 8] {
        let [a, b] = self.words.map(u32::to_le_bytes);
        [a[0], a[1], a[2], a[3], b[0], b[1], b[2], b[3]]
    }
}

/// A cell's light (0 dark, 1 its own level, above 1 a front past it) as its byte: 1 is [`FULL`], clamped to
/// 0..=255/128; not a number is dark.
pub fn light_byte(level: f32) -> u8 {
    if level.is_nan() {
        return 0;
    }
    (level.clamp(0.0, 255.0 / 128.0) * 128.0).round() as u8
}

/// The light a byte stands for.
pub fn light_of(byte: u8) -> f32 {
    f32::from(byte) / 128.0
}

/// An sRGB fill as 5:6:5. Black is 0x0001 (a blue of 1/31, the same to the eye), so a fill is never "none".
pub fn fill565(rgb: [u8; 3]) -> u16 {
    let [r, g, b] = rgb.map(u16::from);
    ((r >> 3) << 11 | (g >> 2) << 5 | b >> 3).max(1)
}

/// A 5:6:5 fill as sRGB bytes (each channel widened by repeating its top bits).
pub fn rgb_of565(v: u16) -> [u8; 3] {
    let (r, g, b) = ((v >> 11) & 0x1f, (v >> 5) & 0x3f, v & 0x1f);
    [
        (r << 3 | r >> 2) as u8,
        (g << 2 | g >> 4) as u8,
        (b << 3 | b >> 2) as u8,
    ]
}

#[cfg(test)]
#[path = "instance_tests.rs"]
mod tests;
