//! WGSL every library's shaders share, as text a host puts before its own shader: WGSL has no include, and it reads
//! module-scope declarations in any order. Each text binds nothing and declares functions only.
//!
//! They live in vulpine-gpui-motion because it is the one library every shader's crate reaches: the orb styles draw on
//! no toolkit and are built for the browser too, so they cannot reach vulpine-gpui-looks (which links GPUI), and a
//! library reads nothing outside its own folder. The Bayer rank is
//! vulpine-gpui-looks' (`vulpine_gpui_looks::wgsl::BAYER`), beside its CPU twin: only the looks and the windows above
//! them dither.

/// The integer noise hash: `pcg`, `hash_word`, `hash_unit`, `hash_u2`, `hash`, `hash1`, `hash3` and `hash22`, on u32
/// ops alone, so a picture is the same on every Mac. `vulpine_gpui_orb_styles::hash` is its CPU twin.
pub const NOISE: &str = include_str!("wgsl/noise.wgsl");

/// `sstep(e0, e1, x)`: smoothstep as its formula (Metal leaves the builtin with reversed edges undefined).
/// [`crate::easing::smoothstep`] is its CPU twin.
pub const EASE: &str = include_str!("wgsl/ease.wgsl");

/// Polynomial smooth union shared by the filaments and the pill / card.
pub const SMIN: &str = include_str!("wgsl/smin.wgsl");

#[cfg(test)]
mod tests {
    use super::{EASE, NOISE, SMIN};

    /// The names each text declares, in order.
    fn functions(text: &str) -> Vec<&str> {
        text.lines()
            .filter_map(|line| line.strip_prefix("fn "))
            .map(|rest| &rest[..rest.find('(').unwrap_or(rest.len())])
            .collect()
    }

    #[test]
    fn each_text_declares_its_functions_and_binds_nothing() {
        assert_eq!(
            functions(NOISE),
            [
                "pcg",
                "hash_word",
                "hash_unit",
                "hash_u2",
                "hash",
                "hash1",
                "hash3",
                "hash22"
            ]
        );
        assert_eq!(functions(EASE), ["sstep"]);
        assert_eq!(functions(SMIN), ["smin"]);
        for text in [NOISE, EASE, SMIN] {
            for word in [
                "@group",
                "@binding",
                "var<",
                "@vertex",
                "@fragment",
                "@compute",
                "sin(",
            ] {
                assert!(!text.contains(word), "{word}");
            }
        }
    }
}
