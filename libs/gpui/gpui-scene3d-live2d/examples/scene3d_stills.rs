//! The 3D models drawn off screen on a headless Metal device, one line per still with its size and an FNV-1a 64 digest
//! of its bytes, so a build before the rig, the camera's framing and the GLB reader moved into the renderers layer
//! (libs/gpui/gpui-scene3d, libs/gpui/gpui-scene3d-gltf-vrm) and one after compare byte for byte on one Mac. It was the
//! kit's and is vulpine-gpui-scene3d-live2d's since, naming each scene by its owning crate:
//!
//! ```text
//! cargo run --release --manifest-path libs/gpui/gpui-scene3d-live2d/Cargo.toml --example scene3d_stills
//! ```
//!
//! The stills: the Meshy tile's code-authored spheres (the file's ior and specular, then core glTF's look), single
//! spheres of a few materials, the Khronos fox's first clip on load and each of its clips looped at a few times, the
//! code-authored tail's clips (every interpolation and its morph) at a few times, the puppet2d fox at rest and aimed,
//! and the camera's framing numbers (the field and the pan) as one-pixel stills. Nothing on screen, nothing audible, no
//! file written.
//!
//! The Live2D fixtures join them (the textured fixture fox and the built-in vulpi face, at rest and under the avatar
//! contract's picks, gaze and parameters, over the clock), so the move of
//! `surface3d::{meshy, avatar, live2d, puppet2d}` out of the kit is held byte for byte too (the run before it was the
//! kit's, `--features meshy,live2d`).

use std::sync::Arc;

use vulpine_gpui_scene3d::camera::{centering_pan, vertical_fov};
use vulpine_gpui_scene3d_gltf_vrm::avatar::gaze::GazePick;
use vulpine_gpui_scene3d_gltf_vrm::avatar::instinct::face_named;
use vulpine_gpui_scene3d_gltf_vrm::avatar::{Command, Expression, Pick};
use vulpine_gpui_scene3d_gltf_vrm::fixture::{self, SphereSpec};
use vulpine_gpui_scene3d_gltf_vrm::meshy::{
    Control, Materials, MeshyScene, Playback, Source, TextureBudget,
};
use vulpine_gpui_scene3d_live2d::fixture::FoxModel;
use vulpine_gpui_scene3d_live2d::life::OwnMotions;
use vulpine_gpui_scene3d_live2d::model::Model;
use vulpine_gpui_scene3d_live2d::puppet2d::Puppet2d;
use vulpine_gpui_scene3d_live2d::vulpi::{FaceColors, VulpiFace, THINK};
use vulpine_gpui_scene3d_live2d::{Framing, Live2d, Staging};
use vulpine_gpui_surface::offscreen::render;
use vulpine_gpui_surface::{Gpu, Scene3d, FORMAT};

const SIZE: (u32, u32) = (256, 192);

/// The built-in face's colours for its stills (a fox's coat, accent and pale fur).
const FACE: FaceColors = FaceColors {
    coat: [0xd9, 0x6a, 0x2b],
    coat_shade: [0x9c, 0x3f, 0x16],
    accent: [0xf2, 0xa0, 0x6b],
    accent_shade: [0xb8, 0x62, 0x3a],
    pale: [0xf6, 0xee, 0xe3],
    pale_shade: [0xcf, 0xc2, 0xb2],
    dark: [0x2a, 0x1e, 0x1a],
    dark_shade: [0x14, 0x0e, 0x0c],
    mouth: [0x6b, 0x23, 0x22],
    outline: [0x3a, 0x22, 0x18],
};

/// FNV-1a, 64 bits: a stable digest with no dependency.
fn fnv(bytes: impl IntoIterator<Item = u8>) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

fn line(name: &str, size: (u32, u32), digest: u64) {
    println!("still {name} {}x{} fnv1a64={digest:016x}", size.0, size.1);
}

/// One frame of `scene` at clock `now`, seconds.
fn still(gpu: &Gpu, name: &str, scene: &mut dyn Scene3d, now: f64) {
    let pic = render(gpu, scene, SIZE, 1.0, now).unwrap_or_else(|e| panic!("{name}: {e}"));
    line(name, (pic.width, pic.height), fnv(pic.rgba.iter().copied()));
}

fn meshy(gpu: &Gpu, bytes: Vec<u8>, control: &Arc<Control>) -> MeshyScene {
    MeshyScene::new(
        gpu,
        FORMAT,
        Source::Bytes(bytes.into()),
        TextureBudget::default(),
        control.clone(),
    )
}

/// The frames of one model at the clock times given, on one scene (its clip's clock runs between them).
fn frames(gpu: &Gpu, name: &str, bytes: Vec<u8>, setup: impl Fn(&Control), times: &[f64]) {
    let control = Arc::new(Control::default());
    setup(&control);
    let mut scene = meshy(gpu, bytes, &control);
    for (i, &now) in times.iter().enumerate() {
        still(gpu, &format!("{name}@{i}"), &mut scene, now);
    }
}

fn main() {
    let gpu = Gpu::headless().expect("a Metal device");

    // the Meshy tile's spheres, the file's look and core glTF's
    frames(&gpu, "showcase-file", fixture::showcase(), |_| {}, &[0.0]);
    frames(
        &gpu,
        "showcase-core",
        fixture::showcase(),
        |c| c.set_look(Materials::Core),
        &[0.0],
    );
    let specs = [
        ("sphere-default", SphereSpec::default()),
        (
            "sphere-ior",
            SphereSpec {
                ior: Some(2.4),
                ..SphereSpec::default()
            },
        ),
        (
            "sphere-specular",
            SphereSpec {
                specular: Some((0.4, [0.9, 0.5, 0.2])),
                ..SphereSpec::default()
            },
        ),
        (
            "sphere-checker",
            SphereSpec {
                checker: Some(64),
                metallic: 1.0,
                roughness: 0.3,
                ..SphereSpec::default()
            },
        ),
    ];
    for (name, spec) in specs {
        frames(&gpu, name, fixture::sphere(&spec), |_| {}, &[0.0]);
    }

    // the Khronos fox: its first clip plays once on load; each clip looped
    frames(
        &gpu,
        "fox-load",
        fixture::FOX.to_vec(),
        |_| {},
        &[0.0, 0.5, 1.7, 9.0],
    );
    for clip in 0..3 {
        frames(
            &gpu,
            &format!("fox-clip{clip}"),
            fixture::FOX.to_vec(),
            |c| {
                c.set_clip(clip);
                c.play(Playback::Loop);
            },
            &[0.0, 0.3, 0.9, 2.2],
        );
    }

    // the tail: every interpolation, its morph and its scale
    frames(
        &gpu,
        "tail",
        fixture::tail(),
        |c| c.play(Playback::Loop),
        &[0.0, 0.2, 0.55, 1.1, 1.9],
    );

    // the puppet2d fox at rest, then aimed (eased toward its targets over the clock)
    let mut puppet = Puppet2d::fox(&gpu, FORMAT).expect("the 2D fox");
    still(&gpu, "puppet-rest", &mut puppet, 0.0);
    let link = puppet.link();
    link.set("angle_x", 20.0);
    link.set("mouth_open", 1.0);
    still(&gpu, "puppet-aimed@0", &mut puppet, 0.1);
    still(&gpu, "puppet-aimed@1", &mut puppet, 2.0);

    // the Live2D fixtures: the textured fox and the built-in face, at rest, then under picks, gaze and parameters
    live2d(&gpu, "live2d-fox", || Box::new(FoxModel::new()));
    live2d(&gpu, "live2d-vulpi", || Box::new(VulpiFace::new(FACE)));

    // the camera's framing, as numbers
    for (i, aspect) in [0.3f32, 0.75, 1.0, 1.6, f32::NAN].into_iter().enumerate() {
        let fov = vertical_fov(26f32.to_radians(), aspect);
        line(
            &format!("framing-fov{i}"),
            (1, 1),
            fnv(fov.to_bits().to_le_bytes()),
        );
    }
    let points = [[-0.4, 0.2, 0.0], [1.3, 0.1, -0.5], [0.2, 1.1, 0.3]];
    let pan = centering_pan(&points, [0.0, 1.0, 5.0], [0.0, 0.0, -1.0], [1.0, 0.0, 0.0]);
    line("framing-pan", (1, 1), fnv(pan.to_bits().to_le_bytes()));
}

/// A Live2D model's stills: at rest, then each state (the avatar contract's commands and the model's parameters)
/// eased in over the clock on a scene of its own.
fn live2d(gpu: &Gpu, name: &str, model: impl Fn() -> Box<dyn Model>) {
    let staging = Staging {
        ground: [0.0; 4],
        framing: Framing::Whole,
        life: OwnMotions::STILL,
    };
    let pick = |e: Expression| {
        Command::Pick(Pick {
            expression: e,
            weight: 1.0,
            hold: None,
        })
    };
    /// A still's state: its name, the contract's commands, and the parameters set by hand.
    type State<'a> = (&'a str, Vec<Command>, Vec<(&'a str, f32)>);
    let states: Vec<State> = vec![
        ("rest", vec![], vec![]),
        ("happy", vec![pick(Expression::Happy)], vec![]),
        ("mouth-aa", vec![pick(Expression::Aa)], vec![]),
        (
            "thinking",
            vec![
                Command::Face(face_named("thinking").expect("a face").pick(1.0)),
                Command::Gaze(GazePick::Up),
            ],
            vec![(THINK, 1.0)],
        ),
        ("turn-left", vec![], vec![("ParamAngleX", -30.0)]),
    ];
    for (state, commands, params) in states {
        let mut scene = Live2d::new(gpu, FORMAT, model(), staging).expect("the scene");
        let link = scene.link();
        for command in commands {
            link.command(command);
        }
        for (id, value) in params {
            link.set(id, value);
        }
        for (i, now) in [0.0, 0.25, 2.0].into_iter().enumerate() {
            still(gpu, &format!("{name}-{state}@{i}"), &mut scene, now);
        }
    }
}
