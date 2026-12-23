//! The golden sheet of every spring, easing and character preset matches its committed copy, so a change
//! to a preset shows in review as the lines that moved. On a mismatch the sheet as it is now is written beside the
//! test binary (`CARGO_TARGET_TMPDIR/motion-golden.txt`): copy it over the fixture when the change is meant.

use vulpine_gpui_motion::golden;

const FIXTURE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/motion-golden.txt"
);

#[test]
fn the_sheet_names_every_preset() {
    let sheet = golden::sheet();
    for name in ["default", "gentle", "wobbly", "stiff", "snappy"] {
        assert!(
            sheet.contains(name),
            "the springs table names {name}:\n{sheet}"
        );
    }
    for name in [
        "linear",
        "ease",
        "ease-in",
        "ease-out",
        "ease-in-out",
        "step-start",
        "step-end",
    ] {
        assert!(
            sheet.contains(name),
            "the easings table names {name}:\n{sheet}"
        );
    }
    for name in ["calm", "snappy", "playful"] {
        assert!(
            sheet.contains(name),
            "the characters table names {name}:\n{sheet}"
        );
    }
    // A spring's first row is its start (0.000) and its settle row says when each preset came to rest.
    assert!(sheet.contains("settles"), "{sheet}");
}

#[test]
fn the_sheet_matches_its_golden() {
    let sheet = golden::sheet();
    // A missing copy fails as a changed one does, and prints the sheet to commit.
    let golden = std::fs::read_to_string(FIXTURE).ok();
    if golden.as_deref() != Some(sheet.as_str()) {
        let now = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("motion-golden.txt");
        let _ = std::fs::write(&now, &sheet);
        panic!(
            "the motion presets moved from {FIXTURE}; the sheet now is at {} (copy it over the fixture if the change is \
             meant):\n{sheet}",
            now.display()
        );
    }
}

#[test]
fn the_sheet_is_the_same_every_time() {
    assert_eq!(golden::sheet(), golden::sheet());
}
