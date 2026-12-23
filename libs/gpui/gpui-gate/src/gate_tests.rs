//! The gate's unit tests (beside gate.rs, which they would push past its line cap).

use super::*;

#[test]
fn the_policy_is_check_unless_asked_and_ci_never_writes() {
    let check = BaselinePolicy::Check {
        tolerance: Tolerance::GATE,
    };
    assert_eq!(BaselinePolicy::choose(None, None), Ok(check));
    assert_eq!(BaselinePolicy::choose(Some("check"), Some("1")), Ok(check));
    assert_eq!(
        BaselinePolicy::choose(Some("update"), None),
        Ok(BaselinePolicy::Update)
    );
    assert_eq!(
        BaselinePolicy::choose(Some("ignore"), Some("false")),
        Ok(BaselinePolicy::Ignore)
    );
    assert!(BaselinePolicy::choose(Some("update"), Some("true")).is_err());
    assert!(BaselinePolicy::choose(Some("ignore"), Some("1")).is_err());
    assert!(BaselinePolicy::choose(Some("bless"), None).is_err());
}

fn solid(w: u32, h: u32, c: [u8; 4]) -> RgbaImage {
    RgbaImage::from_pixel(w, h, image::Rgba(c))
}

#[test]
fn bands_cover_the_capture_top_to_bottom() {
    let mut tall = solid(4, 10, [0, 0, 0, 255]);
    tall.put_pixel(0, 9, image::Rgba([9, 9, 9, 255]));
    let b = bands(&tall, 4);
    assert_eq!(b.iter().map(|i| i.height()).collect::<Vec<_>>(), [4, 4, 2]);
    assert_eq!(b[2].get_pixel(0, 1).0[0], 9);
}

#[test]
fn the_compare_counts_moved_pixels_and_refuses_another_size() {
    let a = solid(10, 10, [10, 10, 10, 255]);
    let mut b = a.clone();
    b.put_pixel(3, 4, image::Rgba([10, 30, 10, 255]));
    b.put_pixel(5, 6, image::Rgba([14, 10, 10, 255]));
    let c = compare(&b, &a, 8).unwrap();
    assert_eq!(c.differing, 1);
    assert_eq!(c.max_delta, 20);
    assert_eq!(c.bbox, Some((3, 4, 3, 4)));
    assert!(!c.within(Tolerance::EXACT));
    assert!(c.within(Tolerance {
        per_channel: 8,
        max_ratio: 0.01
    }));
    assert!(compare(&a, &solid(10, 11, [0, 0, 0, 255]), 0).is_err());
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("native-gate-unit-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

#[test]
fn a_check_with_no_set_fails_and_writes_nothing() {
    let dir = scratch("noset");
    let set = dir.join("baselines");
    let mut run = BaselineSet::open(
        &set,
        dir.join("out"),
        "unit",
        BaselinePolicy::Check {
            tolerance: Tolerance::GATE,
        },
    )
    .unwrap();
    let err = run
        .apply("idle@1280", &solid(4, 4, [1, 2, 3, 255]))
        .unwrap_err();
    assert!(err.contains("no baseline set"), "{err}");
    assert!(!set.exists(), "a check wrote a baseline");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn update_then_check_matches_and_a_hand_edit_is_refused() {
    let dir = scratch("roundtrip");
    let set = dir.join("baselines");
    let shot = solid(6, 6, [40, 50, 60, 255]);
    let mut bless =
        BaselineSet::open(&set, dir.join("out"), "unit", BaselinePolicy::Update).unwrap();
    assert!(matches!(
        bless.apply("idle@1280", &shot),
        Ok(Outcome::Written { .. })
    ));
    bless.finish().unwrap();
    // A bless keeps the smallest encoding, byte for byte what it wrote before the check learned to encode
    // fast (a re-bless of an unmoved state changes no file).
    let blessed = std::fs::read(set.join("idle@1280.png")).unwrap();
    assert_eq!(blessed, encode_png(&shot).unwrap());

    let check = BaselinePolicy::Check {
        tolerance: Tolerance::GATE,
    };
    let mut run = BaselineSet::open(&set, dir.join("out"), "unit", check).unwrap();
    assert!(matches!(
        run.apply("idle@1280", &shot),
        Ok(Outcome::Matched(_))
    ));
    run.finish().unwrap();
    // The check's shot is the capture's pixels (its bytes are the fast encoding's, nobody's baseline).
    let left = std::fs::read(dir.join("out/idle@1280.png")).unwrap();
    assert_eq!(decode_png(&left).unwrap(), shot);
    assert_eq!(std::fs::read(set.join("idle@1280.png")).unwrap(), blessed);

    // A state the run never drew is a failure at finish.
    let run = BaselineSet::open(&set, dir.join("out"), "unit", check).unwrap();
    assert!(run.finish().unwrap_err().contains("never drew"));

    // A changed capture fails with the diff written beside it.
    let mut moved = shot.clone();
    for x in 0..6 {
        moved.put_pixel(x, 0, image::Rgba([200, 50, 60, 255]));
    }
    let mut run = BaselineSet::open(&set, dir.join("out"), "unit", check).unwrap();
    let err = run.apply("idle@1280", &moved).unwrap_err();
    assert!(err.contains("6 pixels differ"), "{err}");
    assert!(dir.join("out/idle@1280.diff.png").exists());
    // The failure leaves the moved capture and the baseline's own bytes to look at.
    let left = std::fs::read(dir.join("out/idle@1280.png")).unwrap();
    assert_eq!(decode_png(&left).unwrap(), moved);
    assert_eq!(
        std::fs::read(dir.join("out/idle@1280.expected.png")).unwrap(),
        blessed
    );

    // A baseline edited by hand no longer matches its manifest.
    std::fs::write(
        set.join("idle@1280.png"),
        encode_png(&solid(6, 6, [0, 0, 0, 255])).unwrap(),
    )
    .unwrap();
    let mut run = BaselineSet::open(&set, dir.join("out"), "unit", check).unwrap();
    assert!(run
        .apply("idle@1280", &shot)
        .unwrap_err()
        .contains("changed since the bless"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// The two encodings hold the same pixels, on a picture with edges, noise and transparency (not a flat
/// fill), and a moved pixel is counted the same whichever encoding carried the capture.
#[test]
fn the_fast_encoding_holds_the_same_pixels_as_the_smallest() {
    let mut picture = RgbaImage::new(97, 61);
    let mut seed = 0x9e37_79b9_u32;
    for (x, y, p) in picture.enumerate_pixels_mut() {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let noise = (seed >> 24) as u8;
        *p = image::Rgba([
            (x * 2) as u8 ^ noise,
            (y * 4) as u8,
            if x % 9 == 0 { 255 } else { noise },
            if y % 7 == 0 { 0 } else { 255 },
        ]);
    }
    let fast = encode_png_fast(&picture).unwrap();
    let small = encode_png(&picture).unwrap();
    assert_ne!(fast, small, "two settings, two files");
    assert_eq!(decode_png(&fast).unwrap(), picture);
    assert_eq!(decode_png(&small).unwrap(), picture);
    let mut moved = picture.clone();
    moved.put_pixel(3, 5, image::Rgba([0, 255, 0, 255]));
    let through_fast = decode_png(&encode_png_fast(&moved).unwrap()).unwrap();
    let cmp = compare(&through_fast, &picture, Tolerance::GATE.per_channel).unwrap();
    assert_eq!(cmp.differing, 1);
}

const DUMP: &str = r#"{
  "root": "a", "gpui_focus": "c", "active_descendant_focus": null,
  "frame": {"frame_number": 3, "tab_stop_count": 2, "node_count": 4},
  "nodes": {
    "a": {"accesskit_id": "1", "children": ["b", "d"], "aria": {"role": "Window", "label": "w"}},
    "b": {"accesskit_id": "20", "children": ["c"], "aria": {"role": "Toolbar", "label": "Actions"}},
    "c": {"accesskit_id": "30", "aria": {"role": "Button", "label": "Reset", "on_action": ["Click", "Focus"]}},
    "d": {"accesskit_id": "40", "aria": {"role": "Button", "on_action": ["Click"]}}
  }
}"#;

#[test]
fn the_tree_reads_in_reading_order_and_names_its_unnamed_controls() {
    let t = Tree::parse(DUMP).unwrap();
    let order: Vec<&str> = t.preorder().iter().map(|n| n.key.as_str()).collect();
    assert_eq!(order, ["a", "b", "c", "d"]);
    assert_eq!(t.focused().unwrap().label.as_deref(), Some("Reset"));
    assert_eq!(t.one("Button", "Reset").unwrap().id, "30");
    assert!(t.one("Button", "Add").is_err());
    assert_eq!(t.unnamed_controls(), ["Button (40)"]);
    assert_eq!(t.tab_stop_count, 2);
}

#[test]
fn a_renamed_node_is_a_change_and_a_new_description_is_not() {
    let a = Tree::parse(DUMP).unwrap();
    let mut b = a.clone();
    b.nodes.get_mut("c").unwrap().description = Some("3 turns".into());
    assert!(name_changes(&a, &b).is_empty());
    b.nodes.get_mut("c").unwrap().label = Some("Reset 3".into());
    assert_eq!(name_changes(&a, &b).len(), 1);
}
