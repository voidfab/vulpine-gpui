//! A glTF model loaded and driven through the core's avatar trait: the Khronos fox's clips played on the CPU, the
//! code-authored tail's morph set over its clip, and the director's frame laid on with what it lacks named.

use vulpine_gpui_scene3d::anim::Pose;
use vulpine_gpui_scene3d::avatar::{drive, Avatar, Gaze, Play};

use crate::avatar::GltfAvatar;
use crate::fixture;

/// Deform 0's posed positions.
fn positions(avatar: &GltfAvatar) -> Vec<[f32; 3]> {
    let mut pose = Pose::default();
    avatar.pose(&mut pose);
    let (mut p, mut n) = (Vec::new(), Vec::new());
    avatar.rig().deform(&pose, 0, &mut p, &mut n);
    p
}

#[test]
fn the_fox_loads_as_an_avatar_and_its_own_clips_move_it() {
    let mut fox = GltfAvatar::load(fixture::FOX, "Fox.glb").expect("the fox loads");
    assert_eq!(fox.name(), "Fox.glb");
    let names: Vec<String> = fox.clips().into_iter().map(|c| c.name).collect();
    assert_eq!(names, ["Survey", "Walk", "Run"]);
    assert!(fox.clips().iter().all(|c| c.seconds > 0.0));
    assert!(fox.morphs().is_empty(), "the fox has no morph targets");
    assert!(!fox.set_gaze(Gaze::default()), "a glTF has no gaze");
    assert!(!fox.play(3, Play::Once), "no fourth clip");

    let rest = positions(&fox);
    assert!(fox.play(1, Play::Loop));
    fox.advance(0.25);
    assert_eq!(fox.time(), 0.25);
    let walking = positions(&fox);
    assert_eq!(rest.len(), walking.len());
    assert_ne!(rest, walking, "the walk moves the fox");

    // a loop wraps, a hold stays, a clip played once stops on its end
    let walk = fox.clips()[1].seconds;
    fox.advance(walk);
    assert!((fox.time() - 0.25).abs() < 1e-4, "{}", fox.time());
    assert!(fox.play(1, Play::Hold));
    fox.advance(1.0);
    assert!((fox.time() - 0.25).abs() < 1e-4);
    assert!(fox.play(0, Play::Once));
    fox.advance(1e6);
    assert_eq!(fox.time(), fox.clips()[0].seconds);
}

#[test]
fn a_clip_on_the_voices_clock_freezes_with_a_pause_and_lands_with_a_seek() {
    // The walk sampled at the played-audio time; frames go on while the reply is paused
    let mut fox = GltfAvatar::load(fixture::FOX, "Fox.glb").expect("the fox loads");
    assert!(fox.play(1, Play::At { seconds: 0.4 }));
    assert_eq!(fox.time(), 0.4);
    let paused = positions(&fox);
    for _ in 0..30 {
        fox.advance(1.0 / 60.0);
    }
    assert_eq!(fox.time(), 0.4);
    assert_eq!(
        positions(&fox),
        paused,
        "the sampled pose is identical before and after a pause"
    );
    // the voice moves on: the pose follows; a seek back lands it exactly
    assert!(fox.play(1, Play::At { seconds: 0.9 }));
    assert_ne!(positions(&fox), paused);
    assert!(fox.play(1, Play::At { seconds: 0.4 }));
    assert_eq!(positions(&fox), paused);
    // past the clip's end the time wraps by its length
    let walk = fox.clips()[1].seconds;
    assert!(fox.play(
        1,
        Play::At {
            seconds: walk + 0.4
        }
    ));
    assert!((fox.time() - 0.4).abs() < 1e-4, "{}", fox.time());
}

#[test]
fn the_tails_morph_is_set_over_its_clip_and_the_director_drives_it() {
    let bytes = fixture::tail();
    let mut tail = GltfAvatar::load(&bytes, "tail.glb").expect("the tail loads");
    assert_eq!(tail.morphs(), ["0:0"]);
    let rest = positions(&tail);

    let driven = drive(
        &mut tail,
        &[("0:0", 1.0), ("happy", 1.0), ("0:9", 1.0), ("bad", 0.5)],
        Some(Gaze::default()),
    );
    assert_eq!(driven.set, 1);
    assert_eq!(driven.missing, ["happy", "0:9", "bad"]);
    assert!(!driven.gazed);
    let puffed = positions(&tail);
    assert_ne!(rest, puffed, "the puff moves the tail's vertices");

    // the weight set holds over the clip's own weights channel
    assert!(tail.play(0, Play::Loop));
    tail.advance(0.3);
    let playing = positions(&tail);
    assert!(tail.set_morph("0:0", 0.0));
    assert_ne!(playing, positions(&tail));
}

#[test]
fn a_file_that_is_not_a_glb_is_refused_with_its_name() {
    let err = GltfAvatar::load(b"not a model", "notes.txt").unwrap_err();
    assert_eq!(err.name, "notes.txt");
    assert!(err.to_string().starts_with("notes.txt: "), "{err}");
    assert!(std::error::Error::source(&err).is_some());
}
