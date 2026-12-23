//! The episode package's manifest: an episode is a folder of data, `episode.toml` naming its id,
//! title, version, entry scene, story file, scenes, actors and the hooks it uses. Loaded at run time; every rule a
//! broken package breaks is refused by name, before anything is drawn.

use std::path::{Path, PathBuf};

use vulpine_gpui_episode::{
    ChoicePlace, EpisodeError, EpisodeManifest, EpisodePackage, FrameStyle, StoryFormat,
};

fn tiny() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tiny")
}

const GOOD: &str = r#"
id = "tiny"
title = "Tiny"
version = "0.1.0"
entry = "room"
story = "story.ink"
[scenes.room]
file = "scenes/room.glb"
"#;

fn refused(text: &str) -> String {
    match EpisodeManifest::parse(text).and_then(|m| m.check(&tiny()).map(|()| m)) {
        Ok(_) => panic!("accepted:\n{text}"),
        Err(e) => e.to_string(),
    }
}

#[test]
fn the_tiny_package_opens_with_everything_it_names() {
    let package = EpisodePackage::open(&tiny()).expect("the tiny package");
    let m = &package.manifest;
    assert_eq!(m.id, "tiny");
    assert_eq!(m.title, "Tiny");
    assert_eq!(m.version, "0.1.0");
    assert_eq!(m.entry, "room");
    assert_eq!(m.story_format(), StoryFormat::InkSource);
    assert_eq!(m.scenes.len(), 2);
    assert_eq!(m.scenes["room"].look, FrameStyle::Dither);
    assert_eq!(m.scenes["den"].look, FrameStyle::Plain);
    let light = m.scenes["room"].light.as_ref().expect("room's light");
    assert_eq!(light.sun_intensity, 2.0);
    assert_eq!(light.sky_rgb(), Some([0x9f, 0xb7, 0xd9]));
    assert_eq!(m.actors["fox"].scale, 0.5);
    assert_eq!(m.hooks.len(), 5);
    assert_eq!(package.path(&m.story), tiny().join("story.ink"));
}

#[test]
fn a_minimal_manifest_is_enough() {
    let m = EpisodeManifest::parse(GOOD).expect("parses");
    m.check(&tiny()).expect("checks");
    assert!(m.actors.is_empty());
    assert!(m.hooks.is_empty());
}

#[test]
fn every_broken_rule_is_refused_by_name() {
    let cases: &[(&str, &str, &str)] = &[
        ("an unknown key", "colour = \"red\"\n", "unknown field"),
        ("an entry with no scene", "", "entry"),
        ("a bad id", "", "id"),
        ("a bad version", "", "version"),
        ("an unknown hook", "hooks = [\"teleport\"]\n", "teleport"),
        ("an unknown look", "", "look"),
    ];
    for (what, extra, needle) in cases {
        let text = match *what {
            "an entry with no scene" => GOOD.replace("entry = \"room\"", "entry = \"attic\""),
            "a bad id" => GOOD.replace("id = \"tiny\"", "id = \"Tiny Episode!\""),
            "a bad version" => GOOD.replace("version = \"0.1.0\"", "version = \"one\""),
            "an unknown look" => format!("{GOOD}look = \"sepia\"\n"),
            _ => format!("{extra}{GOOD}"),
        };
        let e = refused(&text);
        assert!(e.contains(needle), "{what}: {e}");
    }
}

#[test]
fn paths_stay_inside_the_package() {
    for (file, needle) in [
        ("scenes/../../outside.glb", "inside the package"),
        ("/etc/hosts", "inside the package"),
        ("scenes/missing.glb", "missing"),
    ] {
        let e = refused(&GOOD.replace("scenes/room.glb", file));
        assert!(e.contains(needle), "{file}: {e}");
    }
    let e = refused(&GOOD.replace("story.ink", "story.txt"));
    assert!(e.contains(".ink"), "{e}");
}

#[test]
fn a_missing_folder_says_where_it_looked() {
    let e = EpisodePackage::open(Path::new("/nonexistent/episode")).unwrap_err();
    assert!(matches!(e, EpisodeError::Io { .. }), "{e:?}");
    assert!(e.to_string().contains("/nonexistent/episode"), "{e}");
}

#[test]
fn a_board_stands_in_a_scene_and_its_choices_show_in_the_world_unless_the_episode_says_overlay() {
    let m = EpisodeManifest::parse(GOOD).expect("parses");
    assert_eq!(m.choices, ChoicePlace::InScene);
    assert!(m.boards.is_empty());

    let text = format!(
        "choices = \"overlay\"\n{GOOD}[boards.sign]\nscene = \"room\"\nat = [0.0, 0.0, -2.0]\nsize = [1.2, 0.8]\n"
    );
    let m = EpisodeManifest::parse(&text).expect("parses");
    m.check(&tiny()).expect("checks");
    assert_eq!(m.choices, ChoicePlace::Overlay);
    let sign = &m.boards["sign"];
    assert_eq!(sign.scene, "room");
    assert_eq!(sign.title, None);
    assert_eq!((sign.rise, sign.turn), (0.0, [0.0; 3]));
    assert_eq!(sign.points, [480.0, 320.0]);

    let board = |extra: &str| {
        format!("{GOOD}[boards.sign]\nscene = \"room\"\nat = [0.0, 0.0, -2.0]\nsize = [1.2, 0.8]\n{extra}")
    };
    let e = refused(&board("").replace("scene = \"room\"\nat", "scene = \"attic\"\nat"));
    assert!(e.contains("boards.sign.scene"), "{e}");
    let e = refused(&board("points = [8.0, 8.0]\n"));
    assert!(e.contains("board \"sign\""), "{e}");
    let e = refused(&board("").replace("size = [1.2, 0.8]", "size = [0.0, 0.8]"));
    assert!(e.contains("board \"sign\""), "{e}");
    let e = refused(&board("tilt = 3.0\n"));
    assert!(e.contains("unknown field"), "{e}");
}

#[test]
fn a_board_may_name_a_page_for_a_host_face_which_must_stay_inside_the_package_and_exist() {
    let board = |html: &str| {
        format!("{GOOD}[boards.sign]\nscene = \"room\"\nat = [0.0, 0.0, -2.0]\nsize = [1.2, 0.8]\nhtml = \"{html}\"\n")
    };
    // the player never reads the page; any file in the package will do for the rule
    let m = EpisodeManifest::parse(&board("story.ink")).expect("parses");
    m.check(&tiny()).expect("checks");
    assert_eq!(m.boards["sign"].html.as_deref(), Some("story.ink"));
    let e = refused(&board("cards/../../outside.html"));
    assert!(e.contains("board page file"), "{e}");
    let e = refused(&board("cards/missing.html"));
    assert!(e.contains("missing"), "{e}");
}

/// A copy of the tiny package in a folder of its own, removed when dropped.
struct Copied(PathBuf);

impl Copied {
    fn new(name: &str) -> Copied {
        let root = std::env::temp_dir().join(format!("episode-{name}-{}", std::process::id()));
        std::fs::create_dir_all(root.join("scenes")).expect("a folder");
        for file in ["episode.toml", "story.ink", "scenes/room.glb"] {
            std::fs::copy(tiny().join(file), root.join(file)).expect("copied");
        }
        Copied(root)
    }
}

impl Drop for Copied {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(unix)]
#[test]
fn a_link_that_leaves_the_package_is_refused_and_one_that_stays_is_not() {
    let package = Copied::new("links");
    let room = package.0.join("scenes/room.glb");
    std::fs::rename(&room, package.0.join("scenes/kept.glb")).unwrap();
    std::os::unix::fs::symlink("kept.glb", &room).unwrap();
    EpisodePackage::open(&package.0).expect("a link inside the package");
    std::fs::remove_file(&room).unwrap();
    std::os::unix::fs::symlink(tiny().join("scenes/room.glb"), &room).unwrap();
    let e = EpisodePackage::open(&package.0).unwrap_err().to_string();
    assert!(e.contains("inside the package"), "{e}");
}

#[test]
fn a_light_with_a_number_that_is_not_finite_is_refused_by_name() {
    for (line, needle) in [
        ("sun_intensity = nan", "sun_intensity"),
        ("hemisphere_intensity = inf", "hemisphere_intensity"),
        ("sun_direction = [0.0, -inf, 0.0]", "sun_direction"),
        ("fog = [1.0, nan]", "fog"),
    ] {
        let e = refused(&format!(
            "{GOOD}[scenes.room.light]\nsky = \"#9fb7d9\"\nground = \"#2a2238\"\n{line}\n"
        ));
        assert!(e.contains(needle) && e.contains("finite"), "{line}: {e}");
    }
}

#[test]
fn a_board_may_not_be_named_off_the_word_that_lays_every_board_down() {
    let e = refused(&format!(
        "{GOOD}[boards.off]\nscene = \"room\"\nat = [0.0, 0.0, -2.0]\nsize = [1.2, 0.8]\n"
    ));
    assert!(e.contains("\"off\""), "{e}");
}
