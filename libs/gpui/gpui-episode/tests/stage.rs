//! The stage on a real device: whatever a stage tag says, the stage comes to rest, so a view stops asking for frames.
//! Ignored: it needs Metal, so a build host runs it by name (`--test stage -- --ignored`).
#![cfg(all(target_os = "macos", feature = "three"))]

use std::path::PathBuf;

use vulpine_gpui_episode::{EpisodePackage, EpisodeStage, StoryTag};
use vulpine_gpui_surface::surface3d::Gpu;

/// A package of named empty nodes alone (two shots, a mark, an actor), `extra` one more node's name; the folder goes
/// when it is dropped.
struct Marks(PathBuf);

impl Marks {
    fn new(name: &str, extra: &str) -> Marks {
        let root = std::env::temp_dir().join(format!("marks-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&root).expect("a folder");
        let nodes = ["shot.a", "shot.far", "mark.spot", "actor.fox", extra];
        let names: Vec<String> = nodes
            .iter()
            .enumerate()
            .map(|(i, n)| format!("{{\"name\":\"{n}\",\"translation\":[{i},1,{i}]}}"))
            .collect();
        let gltf = format!(
            "{{\"asset\":{{\"version\":\"2.0\"}},\"scene\":0,\"scenes\":[{{\"nodes\":[0,1,2,3,4]}}],\"nodes\":[{}]}}",
            names.join(",")
        );
        std::fs::write(root.join("a.gltf"), gltf).expect("the scene");
        std::fs::write(root.join("story.ink"), "Hi.\n").expect("the story");
        std::fs::write(
            root.join("episode.toml"),
            "id = \"a\"\ntitle = \"A\"\nversion = \"0.1.0\"\nentry = \"a\"\nstory = \"story.ink\"\n\
             [scenes.a]\nfile = \"a.gltf\"\n[scenes.b]\nfile = \"a.gltf\"\nlook = \"dither\"\n\
             [actors.fox]\nfile = \"a.gltf\"\n",
        )
        .expect("the manifest");
        Marks(root)
    }

    fn package(&self) -> EpisodePackage {
        EpisodePackage::open(&self.0).expect("opens")
    }
}

impl Drop for Marks {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const SIZE: (u32, u32) = (160, 90);

#[test]
#[ignore = "needs a Metal device; run by name"]
fn a_cue_with_seconds_that_are_no_time_still_comes_to_rest() {
    let gpu = Gpu::headless().expect("a Metal device");
    let made = Marks::new("seconds", "lamp.x");
    let mut stage = EpisodeStage::open(&gpu, &made.package()).expect("the stage");
    let mut now = 0.0;
    stage.render(now, SIZE, 1.0);
    let still = stage.pixels().expect("a frame").2;
    for value in ["nan", "inf", "infinity", "-inf", "-4", "1e300"] {
        for cue in [
            format!("shot: far {value}"),
            format!("look: ascii {value}"),
            format!("scene: b {value}"),
            format!("scene: a {value}"),
            format!("place: fox spot {value}"),
        ] {
            stage.cue(&StoryTag::parse(&cue), now);
            stage.render(now + 0.1, SIZE, 1.0);
            // the longest a tag may ask for is an hour
            now += 3601.0;
            stage.render(now, SIZE, 1.0);
            assert!(!stage.moving(now), "{cue:?} is still moving");
        }
    }
    // the camera is where a plain tag puts it: nothing was poisoned on the way
    stage.cue(&StoryTag::parse("look: plain 0"), now);
    stage.cue(&StoryTag::parse("scene: a 0"), now);
    stage.render(now, SIZE, 1.0);
    assert_eq!(stage.pixels().expect("a frame").2, still);
}

#[test]
#[ignore = "needs a Metal device; run by name"]
fn a_wake_moves_a_world_only_when_it_has_something_to_move() {
    let gpu = Gpu::headless().expect("a Metal device");
    for (extra, moves) in [("lamp.x", false), ("sway.1", true)] {
        let made = Marks::new(if moves { "sway" } else { "bare" }, extra);
        let mut stage = EpisodeStage::open(&gpu, &made.package()).expect("the stage");
        stage.cue(&StoryTag::parse("wake"), 0.0);
        stage.render(5.0, SIZE, 1.0);
        assert_eq!(stage.moving(5.0), moves, "{extra}");
    }
}

#[test]
#[ignore = "needs a Metal device; run by name"]
fn a_package_built_by_hand_with_no_entry_scene_is_an_error() {
    let gpu = Gpu::headless().expect("a Metal device");
    let made = Marks::new("entry", "lamp.x");
    let mut package = made.package();
    package.manifest.entry = "attic".into();
    let e = EpisodeStage::open(&gpu, &package).err().expect("refused");
    assert!(e.to_string().contains("attic"), "{e}");
}
