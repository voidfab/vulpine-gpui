//! The wasm font map: the faces a card's words resolve to where CoreText is absent.
//!
//! On macOS the cards draw in `.AppleSystemUIFont` and `.AppleSystemUIFontMonospaced` (paint.rs), the private names
//! CoreText gives SF, which is what Vigil's `-apple-system` and `ui-monospace` draw. SF cannot ship, and a browser's
//! GPUI (gpui-fast-web) shapes only with the fonts loaded into it. So on wasm32 paint.rs names the first faces of
//! the web panels' own stacks that can ship (their stylesheet's `--panel-sans` lists Inter after
//! the Apple faces, `--panel-mono` lists JetBrains Mono), and [`load`] hands GPUI their files, bundled from
//! libs/gpui/gpui-cards/fonts (SIL OFL 1.1, the licenses beside them). Every face resolves by its family name and
//! weight; nothing asks the system for a font. The static weights are the ones the cards draw: Inter 400, 500 and 600
//! (`FontWeight::MEDIUM` for the big value, `SEMIBOLD` for the title), JetBrains Mono 400 and 600 (the NOW mark); a
//! `MEDIUM` mono word resolves to 400 by CSS's rule. Static files, not Inter's variable one: gpui-fast-web draws a
//! variable font's default instance only (the blocker 7).

/// The cards' sans on wasm (`--panel-sans`'s first face that can ship).
pub const SANS: &str = "Inter";
/// The cards' mono on wasm (`--panel-mono`'s first face that can ship).
pub const MONO: &str = "JetBrains Mono";

/// One bundled face: the family and weight it answers to, and its file.
#[derive(Clone, Copy, Debug)]
pub struct Face {
    pub family: &'static str,
    pub weight: u16,
    pub file: &'static str,
    pub bytes: &'static [u8],
}

#[cfg(any(target_family = "wasm", test))]
macro_rules! face {
    ($family:expr, $weight:expr, $file:literal) => {
        Face {
            family: $family,
            weight: $weight,
            file: $file,
            bytes: include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/fonts/", $file)),
        }
    };
}

/// The faces [`load`] gives GPUI (Inter 4.001 and JetBrains Mono 2.304, their upstream static builds).
#[cfg(any(target_family = "wasm", test))]
pub static FACES: [Face; 5] = [
    face!(SANS, 400, "Inter-Regular.ttf"),
    face!(SANS, 500, "Inter-Medium.ttf"),
    face!(SANS, 600, "Inter-SemiBold.ttf"),
    face!(MONO, 400, "JetBrainsMono-Regular.ttf"),
    face!(MONO, 600, "JetBrainsMono-SemiBold.ttf"),
];

/// What the map adds to a build that loads it, in bytes (the font files, uncompressed).
#[cfg(any(target_family = "wasm", test))]
pub fn bytes() -> usize {
    FACES.iter().map(|f| f.bytes.len()).sum()
}

/// Loads every face into the app's text system. Call once, first, in `application().run(..)` on wasm, before a card
/// lays out (a card whose family is missing panics in the web text system's first layout).
#[cfg(target_family = "wasm")]
pub fn load(cx: &mut crate::gpui::App) -> Result<(), String> {
    let fonts = FACES
        .iter()
        .map(|f| std::borrow::Cow::Borrowed(f.bytes))
        .collect();
    cx.text_system()
        .add_fonts(fonts)
        .map_err(|e| format!("{e:#}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A TrueType file's tables by tag (offset, length).
    fn table<'a>(data: &'a [u8], tag: &[u8; 4]) -> Option<&'a [u8]> {
        let n = u16::from_be_bytes([data[4], data[5]]) as usize;
        (0..n).find_map(|i| {
            let rec = &data[12 + 16 * i..28 + 16 * i];
            (&rec[..4] == tag).then(|| {
                let off = u32::from_be_bytes([rec[8], rec[9], rec[10], rec[11]]) as usize;
                let len = u32::from_be_bytes([rec[12], rec[13], rec[14], rec[15]]) as usize;
                &data[off..off + len]
            })
        })
    }

    /// The Windows-platform English name `id` (UTF-16BE) of a font.
    fn name(data: &[u8], id: u16) -> Option<String> {
        let t = table(data, b"name")?;
        let be = |o: usize| u16::from_be_bytes([t[o], t[o + 1]]);
        let (count, strings) = (be(2) as usize, be(4) as usize);
        (0..count).find_map(|i| {
            let r = 6 + 12 * i;
            let (platform, language, nid, len, off) = (
                be(r),
                be(r + 4),
                be(r + 6),
                be(r + 8) as usize,
                be(r + 10) as usize,
            );
            (platform == 3 && language == 0x409 && nid == id).then(|| {
                let raw = &t[strings + off..strings + off + len];
                let units: Vec<u16> = raw
                    .chunks(2)
                    .map(|c| u16::from_be_bytes([c[0], c[1]]))
                    .collect();
                String::from_utf16_lossy(&units)
            })
        })
    }

    /// Each file answers to the family and weight the map gives it, the way a font database resolves it: the
    /// typographic family (name 16) when the file has one, else the family (name 1), and the OS/2 weight class. The
    /// files are static (no `fvar`), so the web text system draws them at their own weight.
    #[test]
    fn every_face_resolves_by_name_and_weight() {
        for face in &FACES {
            let family = name(face.bytes, 16).or_else(|| name(face.bytes, 1));
            assert_eq!(family.as_deref(), Some(face.family), "{}", face.file);
            let os2 = table(face.bytes, b"OS/2").expect("an OS/2 table");
            assert_eq!(
                u16::from_be_bytes([os2[4], os2[5]]),
                face.weight,
                "{}",
                face.file
            );
            assert!(
                table(face.bytes, b"fvar").is_none(),
                "{} is variable",
                face.file
            );
        }
    }

    /// Both families are in the map at the weights the drawers ask for, and the map's size is what the receipt says.
    #[test]
    fn the_map_covers_the_drawers_weights() {
        for (family, weight) in [
            (SANS, 400),
            (SANS, 500),
            (SANS, 600),
            (MONO, 400),
            (MONO, 600),
        ] {
            assert!(
                FACES
                    .iter()
                    .any(|f| f.family == family && f.weight == weight),
                "{family} {weight}"
            );
        }
        assert_eq!(bytes(), 1_799_676);
    }
}
