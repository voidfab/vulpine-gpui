//! Every style's still (feature `stills`). The shaders are this crate's MIT code, so the stills are redistributable.

/// The still's side, pixels.
pub const STILL_SIDE: u32 = 64;

macro_rules! pictures {
    ($($id:literal),+ $(,)?) => {
        fn orb_png(id: &str) -> Option<&'static [u8]> {
            Some(match id {
                $($id => include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/stills/", $id, ".png")),)+
                _ => return None,
            })
        }

        /// Five 112×64 cells, in order: idle, listening, thinking, speaking, muted.
        pub fn strip_png(id: &str) -> Option<&'static [u8]> {
            Some(match id {
                $($id => include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/stills/", $id, "-strip.png")),)+
                _ => return None,
            })
        }
    };
}

pictures!(
    "classic",
    "iris",
    "signal",
    "orbital",
    "plasma",
    "dither",
    "water",
    "storm",
    "cloud",
    "phosphor",
    "radar",
    "inkblot",
    "galaxy",
    "thermal",
    "scope",
    "sand",
    "ripple",
    "spectrogram",
    "hypercube",
    "orbits",
    "ribbon",
    "web",
    "cube",
    "glass",
    "aura",
    "aura-mono",
    "mercury",
    "swell",
    "mosaic",
    "meridian",
    "petal-halo",
    "liquid",
    "wave-silk",
);

/// The still of the style with this id (`None` for an id the registry does not hold).
pub fn still_png(id: &str) -> Option<&'static [u8]> {
    Some(match id {
        // The faces that are not orbs (`crate::faces`), awake (their listening look), for the Admin's face picker.
        "scanner/scanner" => include_bytes!("../stills/faces/scanner-scanner.png"),
        "scanner/led" => include_bytes!("../stills/faces/scanner-led.png"),
        "phonogram/line" => include_bytes!("../stills/faces/phonogram-line.png"),
        "phonogram/bloom" => include_bytes!("../stills/faces/phonogram-bloom.png"),
        "cast/seal" => include_bytes!("../stills/faces/cast-seal.png"),
        "cast/sigil" => include_bytes!("../stills/faces/cast-sigil.png"),
        "cast/corona" => include_bytes!("../stills/faces/cast-corona.png"),
        "cast/hyphae" => include_bytes!("../stills/faces/cast-hyphae.png"),
        "cast/ascii" => include_bytes!("../stills/faces/cast-ascii.png"),
        _ => return orb_png(id),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every registry style has its still, a 64 x 64 RGBA PNG (the IHDR read by hand: no image crate here).
    #[test]
    fn every_style_has_a_64_px_still() {
        for style in crate::STYLES {
            let strip = strip_png(style.id).unwrap_or_else(|| panic!("{} has no strip", style.id));
            assert_eq!(&strip[16..24], &[0, 0, 2, 48, 0, 0, 0, 64], "{}", style.id);
            let png = still_png(style.id).unwrap_or_else(|| panic!("{} has no still", style.id));
            assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n", "{}", style.id);
            assert_eq!(&png[12..16], b"IHDR", "{}", style.id);
            let side = |at: usize| u32::from_be_bytes(png[at..at + 4].try_into().unwrap());
            assert_eq!(
                (side(16), side(20)),
                (STILL_SIDE, STILL_SIDE),
                "{}",
                style.id
            );
            assert_eq!((png[24], png[25]), (8, 6), "{}: 8-bit RGBA", style.id);
        }
        assert!(still_png("shdr-01").is_none());
    }

    /// Every face of the library has its 64 px still too (the Admin's face picker).
    #[test]
    fn every_face_has_a_64_px_still() {
        for face in crate::faces::FACES {
            let id = face.style.id;
            let png = still_png(id).unwrap_or_else(|| panic!("{id} has no still"));
            assert_eq!(&png[12..16], b"IHDR", "{id}");
            let side = |at: usize| u32::from_be_bytes(png[at..at + 4].try_into().unwrap());
            assert_eq!((side(16), side(20)), (STILL_SIDE, STILL_SIDE), "{id}");
        }
    }
}
