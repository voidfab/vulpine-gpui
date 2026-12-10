//! Every style's still (feature `stills`). The shaders are this crate's MIT code, so the stills are redistributable.

/// The still's side, pixels.
pub const STILL_SIDE: u32 = 64;

/// The still of the style with this id (`None` for an id the registry does not hold).
pub fn still_png(id: &str) -> Option<&'static [u8]> {
    Some(match id {
        "classic" => include_bytes!("../stills/classic.png"),
        "iris" => include_bytes!("../stills/iris.png"),
        "orbital" => include_bytes!("../stills/orbital.png"),
        "plasma" => include_bytes!("../stills/plasma.png"),
        "dither" => include_bytes!("../stills/dither.png"),
        "water" => include_bytes!("../stills/water.png"),
        "storm" => include_bytes!("../stills/storm.png"),
        "cloud" => include_bytes!("../stills/cloud.png"),
        "phosphor" => include_bytes!("../stills/phosphor.png"),
        "radar" => include_bytes!("../stills/radar.png"),
        "inkblot" => include_bytes!("../stills/inkblot.png"),
        "galaxy" => include_bytes!("../stills/galaxy.png"),
        "thermal" => include_bytes!("../stills/thermal.png"),
        "signal" => include_bytes!("../stills/signal.png"),
        "scope" => include_bytes!("../stills/scope.png"),
        "sand" => include_bytes!("../stills/sand.png"),
        "ripple" => include_bytes!("../stills/ripple.png"),
        "spectrogram" => include_bytes!("../stills/spectrogram.png"),
        "hypercube" => include_bytes!("../stills/hypercube.png"),
        "orbits" => include_bytes!("../stills/orbits.png"),
        "ribbon" => include_bytes!("../stills/ribbon.png"),
        "web" => include_bytes!("../stills/web.png"),
        "cube" => include_bytes!("../stills/cube.png"),
        "glass" => include_bytes!("../stills/glass.png"),
        "aura" => include_bytes!("../stills/aura.png"),
        "aura-mono" => include_bytes!("../stills/aura-mono.png"),
        "mercury" => include_bytes!("../stills/mercury.png"),
        "swell" => include_bytes!("../stills/swell.png"),
        "mosaic" => include_bytes!("../stills/mosaic.png"),
        "meridian" => include_bytes!("../stills/meridian.png"),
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
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every registry style has its still, a 64 x 64 RGBA PNG (the IHDR read by hand: no image crate here).
    #[test]
    fn every_style_has_a_64_px_still() {
        for style in crate::STYLES {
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
