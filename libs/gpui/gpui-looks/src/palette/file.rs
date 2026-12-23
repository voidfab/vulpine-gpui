//! User-selected palettes. Read only a bounded, regular file. No includes,
//! interpolation, aliases or executable theme configuration.

use super::{hex, lab, nearest, Lut, Sampling};
use crate::lut::CubeError;
use std::{
    fmt, fs,
    io::{self, Read},
    path::Path,
};

/// A Base16 terminal palette, in slot order (base00 through base0F).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Base16([u32; 16]);

/// A file could not supply a usable, complete table. No local path in the diagnostic.
#[derive(Debug)]
pub enum PaletteFileError {
    Read(io::Error),
    NotFile,
    TooLarge,
    InvalidSlot(usize),
    MissingSlot(usize),
    Cube(CubeError),
}

impl fmt::Display for PaletteFileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Read(error) => error.fmt(f),
            Self::NotFile => f.write_str("not a regular file"),
            Self::TooLarge => f.write_str("palette file too large"),
            Self::InvalidSlot(line) => {
                write!(f, "invalid or duplicate Base16 color on line {line}")
            }
            Self::MissingSlot(i) => write!(f, "missing base{i:02X}"),
            Self::Cube(error) => error.fmt(f),
        }
    }
}
impl std::error::Error for PaletteFileError {}

impl Base16 {
    /// Read the literal `base00`..`base0F` entries of a Base16 YAML scheme
    /// (classic or nested under `palette:`). Quoted hex, optional `#`, comments
    /// and TOML `=` assignments are accepted. Metadata is ignored.
    ///
    /// # Errors
    /// Missing, malformed or duplicated colors are refused, never filled in; so is a slot past
    /// `base0F` (a Base24 scheme) or one with a digit too few or too many.
    pub fn parse(text: &str) -> Result<Self, PaletteFileError> {
        let mut colors = [0; 16];
        let mut seen = [false; 16];
        for (i, line) in text.lines().enumerate() {
            let Some((key, value)) = line.trim().split_once([':', '=']) else {
                continue;
            };
            let key = key.trim().trim_matches(['\'', '"']).to_ascii_lowercase();
            let Some(slot) = key.strip_prefix("base") else {
                continue;
            };
            let hex = slot.bytes().all(|b| b.is_ascii_hexdigit());
            if slot.is_empty() || (!hex && slot.chars().count() != 2) {
                continue; // a key that only starts like a slot (`baseline`)
            }
            let err = || PaletteFileError::InvalidSlot(i + 1);
            let digits = slot.len();
            let slot = usize::from_str_radix(slot, 16)
                .ok()
                .filter(|&n| hex && digits == 2 && n < 16)
                .ok_or_else(err)?;
            if seen[slot] {
                return Err(err());
            }
            let value = value.trim();
            let (raw, tail) = if let Some(q @ ('\'' | '"')) = value.chars().next() {
                value[1..].split_once(q).ok_or_else(err)?
            } else {
                value.split_once(char::is_whitespace).unwrap_or((value, ""))
            };
            let digits = raw.strip_prefix('#').unwrap_or(raw);
            if digits.len() != 6
                || !digits.bytes().all(|v| v.is_ascii_hexdigit())
                || (!tail.trim().is_empty() && !tail.trim_start().starts_with('#'))
            {
                return Err(err());
            }
            colors[slot] = u32::from_str_radix(digits, 16).map_err(|_| err())?;
            seen[slot] = true;
        }
        if let Some(i) = seen.iter().position(|b| !b) {
            return Err(PaletteFileError::MissingSlot(i));
        }
        Ok(Self(colors))
    }

    /// The sixteen terminal colors as `0xRRGGBB`.
    pub fn colors(&self) -> &[u32; 16] {
        &self.0
    }

    /// Bake a hard-edged snap using the period palettes' OKLab distance.
    ///
    /// # Panics
    /// As for [`Lut::from_fn`] if the cube side is out of range.
    pub fn bake(&self, side: usize) -> Lut {
        let colors = self.0.map(hex);
        let labs = colors.map(lab);
        Lut::from_fn(side, |rgb| colors[nearest(lab(rgb), &labs)])
    }
}

/// A user-chosen table and the sampling it requires, usable by both panel and scene.
#[derive(Clone, Debug, PartialEq)]
pub struct PaletteFile {
    pub lut: Lut,
    pub sampling: Sampling,
}

impl PaletteFile {
    /// Read a `.cube` grade or a Base16 scheme by path, off the render thread.
    ///
    /// # Errors
    /// Refuses non-files, unreadable files, oversized input (16 MiB for cubes,
    /// 64 KiB for schemes), and incomplete or malformed tables.
    pub fn read(path: &Path) -> Result<Self, PaletteFileError> {
        let cube = path
            .extension()
            .and_then(|s| s.to_str())
            .is_some_and(|s| s.eq_ignore_ascii_case("cube"));
        let limit = if cube { 16 * 1024 * 1024 } else { 64 * 1024 };
        let metadata = fs::metadata(path).map_err(PaletteFileError::Read)?;
        if !metadata.is_file() {
            return Err(PaletteFileError::NotFile);
        }
        if metadata.len() > limit {
            return Err(PaletteFileError::TooLarge);
        }
        let mut text = String::new();
        fs::File::open(path)
            .map_err(PaletteFileError::Read)?
            .take(limit + 1)
            .read_to_string(&mut text)
            .map_err(PaletteFileError::Read)?;
        if text.len() as u64 > limit {
            return Err(PaletteFileError::TooLarge);
        }
        if cube {
            Ok(Self {
                lut: Lut::parse_cube(&text).map_err(PaletteFileError::Cube)?,
                sampling: Sampling::Trilinear,
            })
        } else {
            Ok(Self {
                lut: Base16::parse(&text)?.bake(32),
                sampling: Sampling::Nearest,
            })
        }
    }
}
