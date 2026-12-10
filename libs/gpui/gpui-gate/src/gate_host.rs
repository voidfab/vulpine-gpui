//! Which Mac drew a blessed set: the renderer stamp every `metal-darwin` manifest carries.
//!
//! The headless gate ([`crate::gate`]) never reaches a screen: its windows are never shown, glyphs are rasterized into
//! DeviceRGB / DeviceGray bitmap contexts and the frame into an offscreen Metal texture in Display P3, so the displays
//! attached to the Mac do not enter a capture. What does is the Mac itself: two Apple chips (an M2 Max and an M3, say)
//! draw text edges and particle paths differently, by hundreds of pixels in one frame with no display attached at all,
//! and the fonts installed beside the OS move text (an SF Symbols install puts SF Pro into `/Library/Fonts`). Two
//! machines blessing the same set in turn would re-bless it back and forth, each failing the other's next check.
//!
//! So a set records the [`Renderer`] that drew it: the chip, the OS version and a digest of the local fonts, nothing
//! that names one machine. A check that fails on another renderer says so (a different chip, not a code change), and a
//! bless refuses to overwrite a set another chip drew unless [`REHOST_ENV`]`=1` says the set is moving to this machine on
//! purpose. The tolerance is unchanged: a stamp explains a failure, it never passes one.

use std::path::Path;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// The variable that lets a bless replace a set another machine drew (`1`; anything else is off).
pub const REHOST_ENV: &str = "VULPINE_NATIVE_GATE_REHOST";

/// The folder of fonts installed beside the OS for every user (what SF Symbols' installer writes).
pub const LOCAL_FONTS: &str = "/Library/Fonts";

/// What drew a capture: the chip (its GPU), the OS version and the fonts installed beside it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Renderer {
    /// `machdep.cpu.brand_string`, the chip, e.g. `Apple M2 Max`.
    pub machine: String,
    /// `kern.osproductversion`, e.g. `27.0.1`.
    pub os: String,
    /// The first 12 hex of the sha256 over [`LOCAL_FONTS`]' names and sizes ([`fonts_digest`]).
    pub fonts: String,
}

impl Renderer {
    /// This process's machine, read once.
    pub fn current() -> &'static Renderer {
        static CURRENT: OnceLock<Renderer> = OnceLock::new();
        CURRENT.get_or_init(|| Renderer {
            machine: sysctl("machdep.cpu.brand_string"),
            os: sysctl("kern.osproductversion"),
            fonts: fonts_digest(Path::new(LOCAL_FONTS)),
        })
    }

    /// The parts of `self` that differ from `other`, by name (`machine`, `os`, `fonts`). The machine compares by its
    /// chip and the OS by its version ([`chip`], [`os_version`]), so a stamp in an older, longer form (a model id
    /// before the chip, a build after the version) still matches the machine that wrote it.
    pub fn differences(&self, other: &Renderer) -> Vec<&'static str> {
        let mut out = Vec::new();
        if chip(&self.machine) != chip(&other.machine) {
            out.push("machine");
        }
        if os_version(&self.os) != os_version(&other.os) {
            out.push("os");
        }
        if self.fonts != other.fonts {
            out.push("fonts");
        }
        out
    }
}

impl std::fmt::Display for Renderer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}, macOS {}, fonts {}",
            self.machine, self.os, self.fonts
        )
    }
}

/// A machine stamp's chip: from `Apple ` on when the stamp names one (`Model1,1 Apple M2 Max` is `Apple M2 Max`), else the
/// whole stamp.
pub fn chip(machine: &str) -> &str {
    machine.find("Apple ").map_or(machine, |at| &machine[at..])
}

/// An OS stamp's version, less a build in parentheses (`27.0.1 (build)` is `27.0.1`).
pub fn os_version(os: &str) -> &str {
    os.split(" (").next().unwrap_or(os)
}

/// One `sysctl -n` value, or `unknown` (never a failure: the stamp explains, it does not gate a check).
fn sysctl(name: &str) -> String {
    std::process::Command::new("/usr/sbin/sysctl")
        .args(["-n", name])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "unknown".into())
}

/// The first 12 hex of the sha256 over `dir`'s entries as sorted `name<TAB>bytes` lines (a symlink counts as its
/// target); `none` when the folder cannot be read.
pub fn fonts_digest(dir: &Path) -> String {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return "none".into();
    };
    let mut lines: Vec<String> = entries
        .flatten()
        .map(|e| {
            let size = std::fs::metadata(e.path()).map(|m| m.len()).unwrap_or(0);
            format!("{}\t{size}", e.file_name().to_string_lossy())
        })
        .collect();
    lines.sort();
    let digest = Sha256::digest(lines.join("\n").as_bytes());
    digest.iter().take(6).map(|b| format!("{b:02x}")).collect()
}

/// Whether the environment moves a set to this machine ([`REHOST_ENV`]`=1`).
pub fn rehost_requested() -> bool {
    std::env::var_os(REHOST_ENV).is_some_and(|v| v == "1")
}

/// Why a bless here must not overwrite the set `blessed` describes, if so: another machine drew it and nobody asked
/// to move it. A set with no stamp (blessed before the stamp existed), the same machine on another OS or font set (an
/// update on the machine that owns the set), or `rehost` are all allowed.
pub fn bless_refusal(blessed: Option<&Renderer>, here: &Renderer, rehost: bool) -> Option<String> {
    let blessed = blessed?;
    if rehost || chip(&blessed.machine) == chip(&here.machine) {
        return None;
    }
    Some(format!(
        "bless refused: this set was drawn on {blessed}; this machine is {here}. Another Mac draws text and the \
         filaments differently, so re-blessing here would fail every push from that one. Run the bless \
         on that machine, or move the set here on purpose with {REHOST_ENV}=1"
    ))
}

/// What a failed check adds about who drew the set, if anything: nothing when this machine drew it with the same OS
/// and fonts, else the parts that differ.
pub fn mismatch_note(blessed: Option<&Renderer>, here: &Renderer) -> Option<String> {
    let Some(blessed) = blessed else {
        return Some(
            "the set carries no renderer stamp (blessed before sets carried one): it may be another Mac's render".into(),
        );
    };
    let differs = blessed.differences(here);
    if differs.is_empty() {
        return None;
    }
    let what = if differs.contains(&"machine") {
        "another Mac's render, not a code change: run the gate on that machine"
    } else {
        "this machine since an OS or font update: re-bless here if the diff is only text edges"
    };
    Some(format!(
        "drawn on {blessed}, checked on {here} ({} differ): {what}",
        differs.join(", ")
    ))
}

/// [`bless_refusal`] for this machine and this environment, as the gate's bless step asks it.
pub fn may_bless(blessed: Option<&Renderer>) -> Result<(), String> {
    bless_refusal(blessed, Renderer::current(), rehost_requested()).map_or(Ok(()), Err)
}

/// [`mismatch_note`] for this machine, as a suffix for a failed check's line (`; <note>`, or empty).
pub fn note_here(blessed: Option<&Renderer>) -> String {
    mismatch_note(blessed, Renderer::current())
        .map(|note| format!("; {note}"))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(machine: &str, os: &str, fonts: &str) -> Renderer {
        Renderer {
            machine: machine.into(),
            os: os.into(),
            fonts: fonts.into(),
        }
    }

    #[test]
    fn a_bless_never_overwrites_another_machines_set_unless_asked() {
        let m2 = r("Apple M2 Max", "27.0.1", "aaaaaaaaaaaa");
        let m3 = r("Apple M3", "26.5.1", "bbbbbbbbbbbb");
        assert!(bless_refusal(Some(&m3), &m2, false)
            .is_some_and(|why| why.contains("Apple M3") && why.contains(REHOST_ENV)));
        assert_eq!(bless_refusal(Some(&m3), &m2, true), None);
        assert_eq!(bless_refusal(None, &m2, false), None);
        // the machine that owns the set, after an OS or font update, re-blesses its own
        let updated = r(&m2.machine, "27.1", "cccccccccccc");
        assert_eq!(bless_refusal(Some(&m2), &updated, false), None);
    }

    #[test]
    fn an_older_longer_stamp_matches_the_machine_that_wrote_it() {
        let old = r("Model1,1 Apple M2 Max", "27.0.1 (build)", "aaaaaaaaaaaa");
        let now = r("Apple M2 Max", "27.0.1", "aaaaaaaaaaaa");
        assert!(old.differences(&now).is_empty());
        assert_eq!(bless_refusal(Some(&old), &now, false), None);
        assert_eq!(mismatch_note(Some(&old), &now), None);
        assert_eq!(chip("Intel(R) Core(TM) i9"), "Intel(R) Core(TM) i9");
    }

    #[test]
    fn a_failed_check_names_the_renderer_that_differs() {
        let m2 = r("Apple M2 Max", "27.0.1", "aaaaaaaaaaaa");
        let m3 = r("Apple M3", "26.5.1", "bbbbbbbbbbbb");
        assert_eq!(mismatch_note(Some(&m2), &m2), None);
        let other = mismatch_note(Some(&m3), &m2).expect("another Mac");
        assert!(other.contains("machine, os, fonts differ") && other.contains("another Mac"));
        let fonts = r(&m2.machine, &m2.os, "dddddddddddd");
        let note = mismatch_note(Some(&m2), &fonts).expect("a font update");
        assert!(note.contains("(fonts differ)") && note.contains("re-bless here"));
        assert!(mismatch_note(None, &m2).is_some_and(|n| n.contains("no renderer stamp")));
    }

    #[test]
    fn the_fonts_digest_follows_names_and_sizes_and_this_mac_reads_whole() {
        // the system's temp folder, as the refused-bless test below: the kit reaches nothing outside its folder
        let dir =
            std::env::temp_dir().join(format!("native-gate-host-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a test folder");
        std::fs::write(dir.join("A.otf"), b"12").expect("a font");
        let one = fonts_digest(&dir);
        assert_eq!(one.len(), 12);
        assert_eq!(fonts_digest(&dir), one, "the same folder, the same digest");
        std::fs::write(dir.join("A.otf"), b"123").expect("a bigger font");
        assert_ne!(fonts_digest(&dir), one, "a size change moves it");
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(fonts_digest(&dir), "none");
        let here = Renderer::current();
        assert!(!here.machine.contains("unknown"), "{here}");
        assert!(!here.os.contains("unknown"), "{here}");
    }

    /// A bless on a Mac that did not draw the set refuses each state, and its finish must then leave the set as it was.
    /// The bless on another Mac ended with every Admin baseline deleted: the finish removed each state the refused run
    /// had not written.
    #[test]
    fn a_refused_bless_leaves_every_baseline_in_place() {
        use crate::gate::{BaselinePolicy, BaselineSet};
        if rehost_requested() {
            return; // REHOST moves sets on purpose: the refusal this test needs is off
        }
        let dir =
            std::env::temp_dir().join(format!("native-gate-refused-bless-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let set = dir.join("baselines");
        let shot = image::RgbaImage::from_pixel(6, 6, image::Rgba([40, 50, 60, 255]));
        let mut bless =
            BaselineSet::open(&set, dir.join("out"), "unit", BaselinePolicy::Update).unwrap();
        bless.apply("idle@1280", &shot).unwrap();
        bless.apply("busy@1280", &shot).unwrap();
        bless.finish().unwrap();
        // the set as another Mac drew it
        let manifest_path = set.join("manifest.json");
        let mut manifest: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&manifest_path).unwrap()).unwrap();
        manifest["renderer"]["machine"] = "Apple M0 Another Chip".into();
        std::fs::write(&manifest_path, manifest.to_string()).unwrap();
        let before: Vec<(std::path::PathBuf, Vec<u8>)> =
            ["idle@1280.png", "busy@1280.png", "manifest.json"]
                .iter()
                .map(|f| (set.join(f), std::fs::read(set.join(f)).unwrap()))
                .collect();

        let mut again =
            BaselineSet::open(&set, dir.join("out"), "unit", BaselinePolicy::Update).unwrap();
        let err = again.apply("idle@1280", &shot).unwrap_err();
        assert!(err.contains("bless refused"), "{err}");
        let err = again.finish().unwrap_err();
        assert!(err.contains("bless refused"), "{err}");
        for (path, bytes) in &before {
            assert_eq!(
                std::fs::read(path).ok().as_ref(),
                Some(bytes),
                "{} changed or went missing",
                path.display()
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
