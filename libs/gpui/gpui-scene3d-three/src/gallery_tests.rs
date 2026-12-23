//! The gallery table's tests, beside `gallery.rs`.

use super::*;
use std::time::Duration;

/// The fork's own scenes: features three.js has no page for.
const OWN_SCENES: &[&str] = &[
    "gltf_authored_shot",
    "gltf_pointer_dusk",
    "video_curved_screen",
    "basic_env_glass",
    "glass_panes_overlap",
    "msaa_pass_panels",
    "dashed_fat_lines",
    "hairline_dashes",
    "hud_chrome",
];

#[test]
fn every_entry_is_a_webgpu_page_or_own_scene_once_and_found_by_its_name() {
    assert!(!ENTRIES.is_empty());
    for (i, entry) in ENTRIES.iter().enumerate() {
        // A `webgl_*` page is one three draws only with WebGLRenderer, graded in the fork's WebGL column
        // (three-rs docs/grader.md, "WebGL pages graded on Metal"), never in its headline.
        let webgl = entry.page.starts_with("webgl_");
        let ported = entry.page.starts_with("webgpu_") || webgl;
        assert!(
            ported || OWN_SCENES.contains(&entry.page),
            "{}: neither a webgpu or webgl page nor one of the fork's own scenes",
            entry.page
        );
        if webgl {
            assert!(
                entry.grade.contains("WebGL column"),
                "{}: a webgl page's grade says it is the WebGL column's",
                entry.page
            );
        }
        assert_eq!(find(entry.page), Some(entry));
        assert!(
            ENTRIES[..i]
                .iter()
                .all(|e| e.page != entry.page && e.title != entry.title),
            "{} twice",
            entry.page
        );
        if ported {
            assert!(
                entry.grade.contains("of 100000"),
                "{}: a grade names its pixels",
                entry.page
            );
        } else {
            assert!(
                entry.grade.starts_with("no three.js page: "),
                "{}: the fork's own scene says three.js has no page for it",
                entry.page
            );
        }
        if let Some(path) = entry.camera_path {
            assert!(
                path.starts_with("film only: "),
                "{}: a camera path says it is the film's alone",
                entry.page
            );
        }
    }
    assert_eq!(find("webgpu_not_a_page"), None);
}

/// Every entry is a page the pinned fork's pages crate can build, and reads three.js's examples exactly
/// when the crate says the page does: an entry for a page the pin does not carry fails here, not in a picker.
#[cfg(feature = "gallery")]
#[test]
fn every_entry_is_a_page_the_pinned_pages_crate_builds() {
    for entry in ENTRIES {
        assert_eq!(
            three_rs_pages::needs_assets(entry.page),
            Some(entry.assets),
            "{}: not in three-rs-pages at the pin, or its assets flag differs",
            entry.page
        );
    }
}

/// The host's wish carries what three-rs's renderer and its KTX2 loader ask the device for: without the
/// compressed families a KTX2 page's stored BCn, ETC2 and ASTC textures cannot upload.
#[cfg(feature = "gallery")]
#[test]
fn the_wish_carries_three_rs_compressed_texture_families() {
    assert!(
        PARITY_FEATURES.contains(three_rs::renderer::COMPRESSION_FEATURES),
        "{PARITY_FEATURES:?} lacks {:?}",
        three_rs::renderer::COMPRESSION_FEATURES
    );
}

/// The host's wish carries three-rs's subgroup feature: without it `webgpu_compute_reduce`'s subgroup kernels
/// (Reduce 3 and Reduce 4, the right half's) are skipped and its right half shows an unreduced buffer.
#[cfg(feature = "gallery")]
#[test]
fn the_wish_carries_three_rs_subgroups() {
    assert!(
        PARITY_FEATURES.contains(three_rs::renderer::SUBGROUP_FEATURES),
        "{PARITY_FEATURES:?} lacks {:?}",
        three_rs::renderer::SUBGROUP_FEATURES
    );
}

#[test]
fn a_run_plays_for_its_length_then_rests_until_restarted() {
    let t0 = Instant::now();
    let mut play = PlaySpan::new(t0);
    assert!(play.playing(t0));
    assert!(play.playing(t0 + Duration::from_secs_f64(PLAY_S - 0.01)));
    assert!(!play.playing(t0 + Duration::from_secs_f64(PLAY_S)));
    let later = t0 + Duration::from_secs(60);
    assert!(!play.playing(later));
    play.restart(later);
    assert!(play.playing(later + Duration::from_secs(1)));
}
