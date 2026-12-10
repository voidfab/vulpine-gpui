//! A Live2D model's own life and what the renderer still lacked, on the CC0 fox ([`FoxModel::alive`]) and small test
//! models invented here: physics3 stepped and settling, the idle motion3's segments looped, blinks of its own, breath,
//! exp3 blends worn by the emotion picks, pose3's cross-fade, the model3/vtube.json readers, the groups, the gaze,
//! one-sided culling, multiply/screen colours and the multiplicative blend, and hit areas. CPU first, then off screen
//! on a headless device.

use serde_json::json;

use super::drive::{emotion_words, Drives, FaceControl};
use super::extras::{self, Exp3, ExpBlend, Extras, Pose3, Sources};
use super::fixture::{FoxModel, HAPPY3, IDLE3, MOON, PART_MOON, PART_STAR, PHYSICS3, POSE3, STAR};
use super::life::{Alive, OwnMotions};
use super::model::{BlendMode, Drawable, MeshPose, Model, Page, Param, Pose};
use super::{Framing, Live2d, Staging};
use crate::puppet2d::{to_clip, CENTER, EXTENT};
use vulpine_gpui_scene3d_gltf_vrm::avatar::gaze::GazePick;
use vulpine_gpui_scene3d_gltf_vrm::avatar::{Command, Ease, Expression, Pick};
use vulpine_gpui_surface::offscreen::{render, Picture};
use vulpine_gpui_surface::{Gpu, Wake, FORMAT};

fn param(id: &str, min: f32, max: f32, default: f32) -> Param {
    Param {
        id: id.into(),
        min,
        max,
        default,
        bound: true,
    }
}

fn json(s: &str) -> serde_json::Value {
    serde_json::from_str(s).expect("CC0 JSON")
}

fn only(f: impl FnOnce(&mut OwnMotions)) -> OwnMotions {
    let mut life = OwnMotions::STILL;
    f(&mut life);
    life
}

/// The alive fox's life with nothing else around it.
fn fox_alive() -> (FoxModel, Alive) {
    let mut fox = FoxModel::alive();
    let extras = fox.extras();
    let eye = fox.param("eye_open").expect("eye_open");
    let alive = Alive::new(
        fox.params(),
        fox.parts(),
        fox.part_defaults(),
        extras,
        &[eye],
    );
    (fox, alive)
}

#[test]
fn the_idle_motion3_plays_bezier_stepped_inverse_stepped_and_linear_segments_looped() {
    let (fox, mut alive) = fox_alive();
    assert!(alive.has_idle());
    let ear = fox.param("ear").expect("ear");
    let life = only(|l| l.motion = true);
    let at = |alive: &mut Alive, t: f64| {
        let mut values = fox.defaults();
        assert!(alive.before_picks(&life, &mut values, t));
        values[ear]
    };
    assert_eq!(at(&mut alive, 0.0), 1.0);
    // the Bezier's controls sit at thirds in time, so 0.375 s is its middle: 1/8 + 3/8 of 1, 3/8 + 1/8 of 0.4
    let cases = [
        (0.375, 0.7),
        (1.0, 0.4),
        (1.75, 0.6),
        (2.5, 0.8),
        (3.375, 0.7),
    ];
    for (t, want) in cases {
        let got = at(&mut alive, t);
        assert!((got - want).abs() < 0.01, "at {t} s: {got}, want {want}");
    }
    // switched off, it leaves the value alone
    let mut values = fox.defaults();
    assert!(!alive.before_picks(&OwnMotions::STILL, &mut values, 0.375));
    assert_eq!(values[ear], 1.0);
}

#[test]
fn an_exp3_adds_multiplies_and_overwrites_at_its_weight() {
    let fox = FoxModel::alive();
    let happy = Exp3::parse("Fox_Happy", &json(HAPPY3), fox.params()).expect("the exp3");
    assert_eq!(happy.params.len(), 3);
    assert!(happy.params.iter().any(|p| p.2 == ExpBlend::Multiply));
    let (eye, mouth, ear) = (
        fox.param("eye_open").expect("eye"),
        fox.param("mouth_open").expect("mouth"),
        fox.param("ear").expect("ear"),
    );
    for (w, want) in [(1.0, [0.5, 0.4, 0.3]), (0.5, [0.75, 0.2, 0.65])] {
        let mut values = fox.defaults();
        happy.apply(fox.params(), &mut values, w);
        let got = [values[eye], values[mouth], values[ear]];
        for (g, x) in got.iter().zip(want) {
            assert!((g - x).abs() < 1e-5, "weight {w}: {got:?}, want {want:?}");
        }
    }
    assert!(Exp3::parse(
        "x",
        &json(r#"{"Type":"Other","Parameters":[]}"#),
        fox.params()
    )
    .is_err());
    let odd =
        r#"{"Type":"Live2D Expression","Parameters":[{"Id":"ear","Value":1,"Blend":"Screen"}]}"#;
    assert!(Exp3::parse("x", &json(odd), fox.params()).is_err());
}

#[test]
fn pose3_shows_one_part_per_group_and_crossfades_on_its_switch() {
    let fox = FoxModel::alive();
    let pose = Pose3::parse(&json(POSE3), fox.parts(), fox.params()).expect("the pose3");
    assert_eq!(pose.groups.len(), 1);
    let mut values = fox.defaults();
    let mut opacity = vec![0.5, 0.5];
    let mut shown = pose.start(&values, &mut opacity);
    assert_eq!(opacity, vec![1.0, 0.0]);
    let (star, moon) = (
        fox.param(PART_STAR).expect("star"),
        fox.param(PART_MOON).expect("moon"),
    );
    values[star] = 0.0;
    values[moon] = 1.0;
    let mut steps = 0;
    while pose.step(&mut shown, &values, &mut opacity, 0.1) {
        steps += 1;
        assert!(opacity[0] + opacity[1] <= 1.0 + 1e-5, "{opacity:?}");
        assert!(steps < 20);
    }
    assert_eq!(opacity, vec![0.0, 1.0]);
    // the 0.5 s fade over 0.1 s steps
    assert!((4..=6).contains(&steps), "{steps}");
}

#[test]
fn breath_rides_param_breath_on_a_sine() {
    let params = vec![param("ParamBreath", 0.0, 1.0, 0.0)];
    let mut alive = Alive::new(&params, &[], Vec::new(), Extras::default(), &[]);
    let life = only(|l| l.breath = true);
    let mut at = |t: f64| {
        let mut values = vec![0.0];
        let beat = alive.after_picks(&life, &params, &mut values, 1.0 / 60.0, t);
        assert!(beat.moving);
        values[0]
    };
    assert!((at(0.0) - 0.5).abs() < 1e-5);
    assert!((at(0.9) - 1.0).abs() < 1e-4);
    assert!((at(2.7) - 0.0).abs() < 1e-4);
}

#[test]
fn the_eyes_blink_on_their_own_and_rest_between_blinks() {
    let (fox, mut alive) = fox_alive();
    let eye = fox.param("eye_open").expect("eye_open");
    let life = only(|l| l.blink = true);
    let (mut shut, mut blinks, mut was_shut) = (0, 0, false);
    let mut resting_frames = 0;
    for n in 0..600 {
        let t = f64::from(n) / 60.0;
        let mut values = fox.defaults();
        let beat = alive.after_picks(&life, fox.params(), &mut values, 1.0 / 60.0, t);
        assert!(beat.next.is_some());
        if values[eye] < 0.05 {
            shut += 1;
            if !was_shut {
                blinks += 1;
            }
        }
        was_shut = values[eye] < 0.05;
        if !beat.moving {
            resting_frames += 1;
            assert_eq!(values[eye], 1.0);
        }
    }
    assert!((2..=4).contains(&blinks), "{blinks} blinks in 10 s");
    assert!(shut >= blinks, "{shut}");
    assert!(resting_frames > 500, "{resting_frames}");
    let mut values = fox.defaults();
    alive.after_picks(
        &OwnMotions::STILL,
        fox.params(),
        &mut values,
        1.0 / 60.0,
        1.55,
    );
    assert_eq!(values[eye], 1.0);
}

#[test]
fn the_model3_groups_route_lip_sync_and_blink() {
    let params = vec![
        param("MouthWide", 0.0, 1.0, 0.0),
        param("LidLeft", 0.0, 1.0, 1.0),
        param("LidRight", 0.0, 1.0, 1.0),
        param("ParamMouthOpenY", 0.0, 1.0, 0.0),
    ];
    let plain = Drives::resolve(&params, &[]);
    assert_eq!(plain.param(FaceControl::MouthOpen), Some(3));
    assert_eq!(plain.param(FaceControl::EyeLOpen), None);
    let grouped = Drives::resolve_grouped(&params, &[], &[1, 2], &[0]);
    assert_eq!(grouped.param(FaceControl::MouthOpen), Some(0));
    assert_eq!(grouped.param(FaceControl::EyeLOpen), Some(1));
    assert_eq!(grouped.param(FaceControl::EyeROpen), Some(2));
}

#[test]
fn an_emotion_pick_wears_the_models_exp3_by_name() {
    let fox = FoxModel::alive();
    let params = fox.params();
    let named = |name: &str| Exp3::parse(name, &json(HAPPY3), params).expect("exp3");
    let exps = vec![named("Emote-ANGERY"), named("F01"), named("Emote-HAPPY")];
    let mut drives = Drives::resolve(params, fox.follows());
    let worn = drives.wear(&exps);
    assert_eq!(
        worn,
        vec![
            ("happy", "Emote-HAPPY".into()),
            ("angry", "Emote-ANGERY".into())
        ]
    );
    assert_eq!(drives.worn(Expression::Happy), Some(2));
    assert!(emotion_words(Expression::Aa).is_empty());
    let mut ease = Ease::default();
    ease.take(
        Command::Pick(Pick {
            expression: Expression::Happy,
            weight: 1.0,
            hold: None,
        }),
        0.0,
    );
    for k in 0..80 {
        ease.step(f64::from(k) * 0.05);
    }
    let mut values = fox.defaults();
    drives.apply_with(params, &ease, &mut values, &exps);
    let ear = fox.param("ear").expect("ear");
    let mouth = fox.param("mouth_open").expect("mouth");
    assert!((values[ear] - 0.3).abs() < 0.02, "{}", values[ear]);
    assert!((values[mouth] - 0.4).abs() < 0.02, "{}", values[mouth]);
}

#[test]
fn a_gaze_pick_turns_the_body_head_and_eyes_toward_it() {
    let params = vec![
        param("ParamAngleX", -30.0, 30.0, 0.0),
        param("ParamEyeBallX", -1.0, 1.0, 0.0),
        param("ParamBodyAngleX", -10.0, 10.0, 0.0),
    ];
    let drives = Drives::resolve(&params, &[]);
    let mut ease = Ease::default();
    ease.take(Command::Gaze(GazePick::Point { x: 0.8, y: 0.0 }), 0.0);
    // the eyes lead and settle back as the head and body take the turn: each reaches right at some point
    let mut most = [0.0f32; 3];
    for k in 0..120 {
        ease.step(f64::from(k) / 30.0);
        let mut values = vec![0.0; 3];
        drives.apply(&params, &ease, &mut values);
        for (m, v) in most.iter_mut().zip(values) {
            *m = m.max(v);
        }
    }
    assert!(most.iter().all(|&v| v > 0.0), "{most:?}");
}

/// A temporary folder with the fox's CC0 files under the names a model3.json gives them.
fn folder(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("live2d-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("motions")).expect("a folder");
    for (name, body) in [
        ("motions/idle.motion3.json", IDLE3),
        ("smile.exp3.json", HAPPY3),
        ("fox.pose3.json", POSE3),
    ] {
        std::fs::write(dir.join(name), body).expect("a file");
    }
    dir
}

#[test]
fn a_model3_or_its_vtube_json_names_the_extras_and_a_bad_file_is_a_note() {
    let fox = FoxModel::alive();
    let meshes: Vec<String> = (0..fox.meshes().len())
        .map(|i| format!("ArtMesh{i}"))
        .collect();
    let dir = folder("named");
    let model3 = json!({
        "Version": 3,
        "FileReferences": {
            "Moc": "fox.moc3", "Textures": [],
            "Motions": { "Idle": [{ "File": "motions/idle.motion3.json" }] },
            "Expressions": [{ "Name": "smile", "File": "smile.exp3.json" }, { "Name": "gone", "File": "gone.exp3.json" }],
            "Pose": "fox.pose3.json"
        },
        "Groups": [
            { "Target": "Parameter", "Name": "EyeBlink", "Ids": ["eye_open"] },
            { "Target": "Parameter", "Name": "LipSync", "Ids": ["mouth_open"] }
        ],
        "HitAreas": [{ "Id": "ArtMesh0", "Name": "Head" }, { "Id": "Nowhere", "Name": "Tail" }]
    });
    let path = dir.join("fox.model3.json");
    let src = Sources {
        model3: &model3,
        path: &path,
        dir: &dir,
        physics: Some(PHYSICS3.as_bytes()),
    };
    let x = extras::read(&src, fox.params(), fox.parts(), &meshes);
    assert!(x.physics.is_some() && x.idle.is_some() && x.pose.is_some());
    assert_eq!(x.expressions.len(), 1);
    assert_eq!(x.notes.len(), 1, "{:?}", x.notes);
    assert_eq!(x.eye_blink, vec![fox.param("eye_open").expect("eye")]);
    assert_eq!(x.lip_sync, vec![fox.param("mouth_open").expect("mouth")]);
    assert_eq!(x.hit_areas, vec![("Head".to_string(), 0)]);
    // a VTube Studio model: nothing named in the model3, the idle and the expression hotkeys in its vtube.json
    let bare = json!({ "Version": 3, "FileReferences": { "Moc": "fox.moc3", "Textures": [] } });
    let vtube = json!({
        "FileReferences": { "Model": "fox.model3.json", "IdleAnimation": "motions/idle.motion3.json" },
        "Hotkeys": [
            { "Action": "ToggleExpression", "File": "smile.exp3.json" },
            { "Action": "ToggleExpression", "File": "smile.exp3.json" },
            { "Action": "TriggerAnimation", "File": "motions/idle.motion3.json" },
            { "Action": "ToggleExpression", "File": "frown.exp3.json" }
        ]
    });
    std::fs::write(dir.join("fox.vtube.json"), vtube.to_string()).expect("vtube.json");
    // a hotkey names a bare file that sits in a subfolder, as VTube Studio models keep `expression/`
    std::fs::create_dir_all(dir.join("expression")).expect("a subfolder");
    std::fs::write(dir.join("expression/frown.exp3.json"), HAPPY3).expect("an exp3");
    let src = Sources {
        model3: &bare,
        path: &path,
        dir: &dir,
        physics: None,
    };
    let x = extras::read(&src, fox.params(), fox.parts(), &meshes);
    assert!(x.idle.is_some() && x.physics.is_none() && x.pose.is_none());
    assert_eq!(x.expressions.len(), 2);
    assert_eq!(x.expressions[0].name, "smile");
    assert_eq!(x.expressions[1].name, "frown");
    assert!(x.notes.is_empty(), "{:?}", x.notes);
    let _ = std::fs::remove_dir_all(&dir);
}

// --- on a headless device ---

fn gpu() -> Gpu {
    Gpu::headless().expect("a Metal device")
}

const SIZE: (u32, u32) = (200, 200);

fn look(life: OwnMotions) -> Staging {
    Staging {
        framing: Framing::Fixed {
            center: CENTER,
            extent: EXTENT,
        },
        life,
        ..Staging::default()
    }
}

fn alive_scene(gpu: &Gpu, life: OwnMotions) -> Live2d {
    Live2d::new(gpu, FORMAT, Box::new(FoxModel::alive()), look(life)).expect("the fox")
}

fn at(picture: &Picture, p: [f32; 2]) -> [u8; 4] {
    let [x, y] = to_clip(SIZE, p);
    let px = ((x + 1.0) / 2.0 * SIZE.0 as f32) as u32;
    let py = ((1.0 - y) / 2.0 * SIZE.1 as f32) as u32;
    picture.pixel(px, py)
}

/// The first test: a step on the head turn moves physics3's output (the tilt), which then settles under the epsilon and
/// the scene rests (0 frames at rest after it).
#[test]
fn a_step_on_the_head_turn_swings_the_tilt_by_physics_and_it_settles() {
    let gpu = gpu();
    let mut scene = alive_scene(&gpu, OwnMotions::REACTIVE);
    assert!(scene.alive().has_physics());
    let link = scene.link();
    let tilt = scene.model().param("angle_z").expect("angle_z");
    let mut now = 0.0;
    let mut frames = 0;
    // physics comes to rest at the rest pose first
    loop {
        let p = render(&gpu, &mut scene, SIZE, 2.0, now).expect("a frame");
        frames += 1;
        now += 1.0 / 60.0;
        if p.wake == Wake::Idle {
            break;
        }
        assert!(frames < 120, "physics never rested at the rest pose");
    }
    assert!(scene.posed_values().expect("posed")[tilt].abs() < 0.05);
    assert!(link.set("angle_x", 30.0));
    let (mut swing, mut frames, mut last) = (0.0f32, 0, Wake::Frame);
    while last != Wake::Idle && frames < 400 {
        last = render(&gpu, &mut scene, SIZE, 2.0, now)
            .expect("a frame")
            .wake;
        now += 1.0 / 60.0;
        frames += 1;
        swing = swing.max(scene.posed_values().expect("posed")[tilt].abs());
    }
    assert!(swing > 2.0, "the tilt swung only {swing} degrees");
    assert_eq!(last, Wake::Idle, "not settled in {frames} frames");
    let settled = scene.posed_values().expect("posed")[tilt];
    assert!(settled.abs() < 0.5, "settled at {settled}");
    let steps = link
        .counts
        .physics_steps
        .load(std::sync::atomic::Ordering::Relaxed);
    let again = render(&gpu, &mut scene, SIZE, 2.0, now + 1.0).expect("again");
    assert_eq!(again.wake, Wake::Idle);
    assert_eq!(
        link.counts
            .physics_steps
            .load(std::sync::atomic::Ordering::Relaxed),
        steps,
        "physics stepped at rest"
    );
}

#[test]
fn the_alive_fox_idles_at_its_own_pace_and_rests_once_still() {
    let gpu = gpu();
    let mut scene = alive_scene(&gpu, OwnMotions::default());
    let link = scene.link();
    let ear = scene.model().param("ear").expect("ear");
    let mut seen = Vec::new();
    let mut now = 0.0;
    for _ in 0..30 {
        let p = render(&gpu, &mut scene, SIZE, 2.0, now).expect("a frame");
        let Wake::At(next) = p.wake else {
            panic!("an idle loop draws At its pace, got {:?}", p.wake);
        };
        assert!((next - now - 1.0 / 30.0).abs() < 1e-6, "{next} after {now}");
        seen.push(scene.posed_values().expect("posed")[ear]);
        now = next;
    }
    let (lo, hi) = seen
        .iter()
        .fold((f32::MAX, f32::MIN), |(a, b), &v| (a.min(v), b.max(v)));
    assert!(hi - lo > 0.3, "the ear did not twitch: {lo}..{hi}");
    link.live(OwnMotions::STILL);
    let mut wake = Wake::Frame;
    for _ in 0..10 {
        wake = render(&gpu, &mut scene, SIZE, 2.0, now)
            .expect("a frame")
            .wake;
        now += 1.0 / 60.0;
    }
    assert_eq!(wake, Wake::Idle);
}

#[test]
fn the_pose3_switch_crossfades_the_badges_on_screen() {
    let gpu = gpu();
    let mut scene = alive_scene(&gpu, OwnMotions::STILL);
    let link = scene.link();
    let badge = [-0.5, 0.1];
    let first = render(&gpu, &mut scene, SIZE, 2.0, 0.0).expect("a frame");
    assert_eq!(first.wake, Wake::Idle);
    let star = at(&first, badge);
    assert!(
        star[0] > 230 && star[1] > 190 && star[2] < 60,
        "{star:?} want {STAR:?}"
    );
    assert!(link.set(PART_STAR, 0.0) && link.set(PART_MOON, 1.0));
    let mut now = 0.0;
    let mut last = first;
    for _ in 0..120 {
        now += 1.0 / 60.0;
        last = render(&gpu, &mut scene, SIZE, 2.0, now).expect("a frame");
        if last.wake == Wake::Idle {
            break;
        }
    }
    assert_eq!(last.wake, Wake::Idle);
    assert_eq!(scene.posed_parts(), &[0.0, 1.0]);
    let moon = at(&last, badge);
    assert!(moon[2] > 230 && moon[0] < 180, "{moon:?} want {MOON:?}");
}

#[test]
fn the_hit_area_answers_under_the_head_and_not_beside_it() {
    let gpu = gpu();
    let mut scene = alive_scene(&gpu, OwnMotions::STILL);
    let link = scene.link();
    assert_eq!(link.hit([0.0, 0.0]), None, "no frame yet");
    render(&gpu, &mut scene, SIZE, 2.0, 0.0).expect("a frame");
    assert_eq!(link.hit(to_clip(SIZE, [0.0, 0.05])), Some("Head".into()));
    assert_eq!(link.hit([0.97, 0.97]), None);
}

/// Quads on one page, as a test model: each (points, uv, blend, two-sided, multiply, screen).
struct Quads {
    y_down: bool,
    meshes: Vec<Drawable>,
    pages: Vec<Page>,
    poses: Vec<MeshPose>,
}

type Quad = ([[f32; 2]; 4], [f32; 2], BlendMode, bool, [f32; 3], [f32; 3]);

impl Quads {
    fn new(y_down: bool, page: Page, quads: &[Quad]) -> Quads {
        let flip = |p: [f32; 2]| if y_down { [p[0], -p[1]] } else { p };
        Quads {
            y_down,
            meshes: quads
                .iter()
                .map(|q| Drawable {
                    page: 0,
                    uvs: vec![q.1; 4],
                    triangles: vec![0, 1, 2, 0, 2, 3],
                    blend: q.2,
                    masks: Vec::new(),
                    inverted: false,
                    double_sided: q.3,
                })
                .collect(),
            pages: vec![page],
            poses: quads
                .iter()
                .map(|q| MeshPose {
                    points: q.0.iter().map(|&p| flip(p)).collect(),
                    opacity: 1.0,
                    multiply: q.4,
                    screen: q.5,
                })
                .collect(),
        }
    }
}

impl Model for Quads {
    fn params(&self) -> &[Param] {
        &[]
    }
    fn meshes(&self) -> &[Drawable] {
        &self.meshes
    }
    fn pages(&self) -> &[Page] {
        &self.pages
    }
    fn y_down(&self) -> bool {
        self.y_down
    }
    fn pose(&mut self, _values: &[f32]) -> Result<Pose, String> {
        Ok(Pose {
            meshes: self.poses.iter().cloned().map(Some).collect(),
            ranks: (0..self.poses.len() as i32).collect(),
        })
    }
}

/// A quad over x in `x`, y in -0.2..0.2, wound counter-clockwise (y up) or clockwise.
fn quad(x: [f32; 2], ccw: bool) -> [[f32; 2]; 4] {
    let (a, b) = (x[0], x[1]);
    if ccw {
        [[a, -0.2], [b, -0.2], [b, 0.2], [a, 0.2]]
    } else {
        [[a, -0.2], [a, 0.2], [b, 0.2], [b, -0.2]]
    }
}

fn still_fixed(center: [f32; 2], extent: f32) -> Staging {
    Staging {
        ground: [0.0, 0.0, 0.0, 1.0],
        framing: Framing::Fixed { center, extent },
        life: OwnMotions::STILL,
    }
}

/// The pixel at model point `p` (y up on screen) of a 200 px view framed on 0,0 with extent 1.
fn at_unit(picture: &Picture, p: [f32; 2]) -> [u8; 4] {
    let px = ((p[0] + 1.0) / 2.0 * 200.0) as u32;
    let py = ((1.0 - p[1]) / 2.0 * 200.0) as u32;
    picture.pixel(px.min(199), py.min(199))
}

#[test]
fn a_one_sided_mesh_facing_away_is_culled_either_way_up() {
    let gpu = gpu();
    let white = Page::solid(2, 2, [255, 255, 255, 255]);
    for y_down in [false, true] {
        let none = [1.0; 3];
        let model = Quads::new(
            y_down,
            white.clone(),
            &[
                // one-sided, facing the viewer: drawn
                (
                    quad([-0.9, -0.4], true),
                    [0.5, 0.5],
                    BlendMode::Normal,
                    false,
                    none,
                    [0.0; 3],
                ),
                // two-sided, facing away: drawn
                (
                    quad([-0.25, 0.25], false),
                    [0.5, 0.5],
                    BlendMode::Normal,
                    true,
                    none,
                    [0.0; 3],
                ),
                // one-sided, facing away: culled
                (
                    quad([0.4, 0.9], false),
                    [0.5, 0.5],
                    BlendMode::Normal,
                    false,
                    none,
                    [0.0; 3],
                ),
            ],
        );
        let mut scene = Live2d::new(&gpu, FORMAT, Box::new(model), still_fixed([0.0, 0.0], 1.0))
            .expect("the quads");
        let p = render(&gpu, &mut scene, SIZE, 2.0, 0.0).expect("a frame");
        let lit = |x: f32| at_unit(&p, [x, 0.0])[0] > 200;
        assert!(
            lit(-0.65),
            "y_down {y_down}: the front-facing one-sided quad is missing"
        );
        assert!(lit(0.0), "y_down {y_down}: the two-sided quad is missing");
        assert!(
            !lit(0.65),
            "y_down {y_down}: the back-facing one-sided quad drew"
        );
    }
}

#[test]
fn multiply_and_screen_colours_and_the_multiplicative_blend_tint_as_live2d_does() {
    let gpu = gpu();
    // texel 0 white, texel 1 black, both opaque
    let mut rgba = vec![255u8, 255, 255, 255];
    rgba.extend([0u8, 0, 0, 255]);
    let page = Page::from_straight(2, 1, rgba);
    let (white, black) = ([0.25, 0.5], [0.75, 0.5]);
    let model = Quads::new(
        false,
        page,
        &[
            (
                quad([-0.9, -0.5], true),
                white,
                BlendMode::Normal,
                true,
                [0.5, 1.0, 1.0],
                [0.0; 3],
            ),
            (
                quad([-0.3, 0.1], true),
                black,
                BlendMode::Normal,
                true,
                [1.0; 3],
                [0.0, 0.0, 1.0],
            ),
            (
                quad([0.3, 0.9], true),
                white,
                BlendMode::Multiplicative,
                true,
                [0.5; 3],
                [0.0; 3],
            ),
        ],
    );
    let mut look = still_fixed([0.0, 0.0], 1.0);
    look.ground = [0.8, 0.8, 0.8, 1.0];
    let mut scene = Live2d::new(&gpu, FORMAT, Box::new(model), look).expect("the quads");
    let p = render(&gpu, &mut scene, SIZE, 2.0, 0.0).expect("a frame");
    let close =
        |got: [u8; 4], want: [u8; 3]| got.iter().zip(want).all(|(&g, w)| g.abs_diff(w) <= 3);
    let a = at_unit(&p, [-0.7, 0.0]);
    assert!(close(a, [128, 255, 255]), "multiply: {a:?}");
    let b = at_unit(&p, [-0.1, 0.0]);
    assert!(close(b, [0, 0, 255]), "screen: {b:?}");
    // multiplicative: the texel (white times 0.5) times what is under it (0.8 grey)
    let c = at_unit(&p, [0.6, 0.0]);
    assert!(close(c, [102, 102, 102]), "multiplicative: {c:?}");
    let ground = at_unit(&p, [0.0, 0.8]);
    assert!(close(ground, [204, 204, 204]), "ground: {ground:?}");
}

/// A model with every mesh drawn from both sides (the culling check's reference).
struct TwoSided {
    inner: super::moc::MocModel,
    meshes: Vec<Drawable>,
}

impl Model for TwoSided {
    fn params(&self) -> &[Param] {
        self.inner.params()
    }
    fn meshes(&self) -> &[Drawable] {
        &self.meshes
    }
    fn pages(&self) -> &[Page] {
        self.inner.pages()
    }
    fn follows(&self) -> &[super::model::Follow] {
        self.inner.follows()
    }
    fn y_down(&self) -> bool {
        self.inner.y_down()
    }
    fn parts(&self) -> &[String] {
        self.inner.parts()
    }
    fn part_defaults(&self) -> Vec<f32> {
        self.inner.part_defaults()
    }
    fn pose(&mut self, values: &[f32]) -> Result<Pose, String> {
        self.inner.pose(values)
    }
    fn pose_with_parts(&mut self, values: &[f32], parts: &[f32]) -> Result<Pose, String> {
        self.inner.pose_with_parts(values, parts)
    }
}

fn differing(a: &Picture, b: &Picture) -> usize {
    a.rgba
        .as_chunks::<4>()
        .0
        .iter()
        .zip(b.rgba.as_chunks::<4>().0)
        .filter(|(p, q)| p.iter().zip(q.iter()).any(|(x, y)| x.abs_diff(*y) > 24))
        .count()
}

/// A user's own model, read in place (never copied, never in git): `VULPINE_LIVE2D_MODEL=<…/x.model3.json> cargo test
/// --manifest-path libs/gpui/gpui-scene3d-live2d/Cargo.toml --lib life_tests -- --ignored --nocapture`. Counts only: culling against every mesh
/// two-sided, its own life over 300 frames (physics steps, frames posed, the CPU draw), and the happy pick.
#[test]
#[ignore = "reads a local Live2D model from VULPINE_LIVE2D_MODEL (never in git); counts only"]
fn a_local_model_culls_like_two_sided_and_lives_on_its_own() {
    use super::moc::{LoadOptions, MocModel};
    let path = std::env::var_os("VULPINE_LIVE2D_MODEL").expect("VULPINE_LIVE2D_MODEL");
    let load =
        || MocModel::load(std::path::Path::new(&path), LoadOptions::default()).expect("reads");
    let gpu = gpu();
    let size = (360, 480);
    let still = Staging {
        life: OwnMotions::STILL,
        ..Staging::default()
    };
    let m = load();
    let one_sided = m.info.one_sided;
    let mut culled = Live2d::new(&gpu, FORMAT, Box::new(m), still).expect("the scene");
    let m = load();
    let meshes = m
        .meshes()
        .iter()
        .cloned()
        .map(|mut x| {
            x.double_sided = true;
            x
        })
        .collect();
    let mut both = Live2d::new(&gpu, FORMAT, Box::new(TwoSided { inner: m, meshes }), still)
        .expect("the scene");
    let a = render(&gpu, &mut culled, size, 2.0, 0.0).expect("culled");
    let b = render(&gpu, &mut both, size, 2.0, 0.0).expect("two-sided");
    let off = differing(&a, &b);
    eprintln!(
        "culling: {one_sided} one-sided meshes; {off} of {} pixels differ from all two-sided",
        size.0 * size.1
    );
    assert!(
        off * 50 < (size.0 * size.1) as usize,
        "culling hid too much: {off} pixels"
    );
    let m = load();
    let mut alive = Live2d::new(&gpu, FORMAT, Box::new(m), Staging::default()).expect("the scene");
    let link = alive.link();
    let rest = render(&gpu, &mut alive, size, 2.0, 0.0).expect("a frame");
    let (mut frame_us, mut kinds) = (Vec::new(), [0usize; 3]);
    let mut now = 0.0;
    let mut last = rest.clone();
    for _ in 0..300 {
        now += 1.0 / 60.0;
        last = render(&gpu, &mut alive, size, 2.0, now).expect("a frame");
        frame_us.push(
            link.counts
                .frame_us
                .load(std::sync::atomic::Ordering::Relaxed),
        );
        kinds[match last.wake {
            Wake::Frame => 0,
            Wake::At(_) => 1,
            _ => 2,
        }] += 1;
    }
    frame_us.sort_unstable();
    eprintln!(
        "alive: physics {} ({} steps), idle {}; {} poses in 300 frames; wake frame/at/idle {:?}; cpu draw p50 {} us, \
         p95 {} us; {} pixels moved",
        alive.alive().has_physics(),
        link.counts
            .physics_steps
            .load(std::sync::atomic::Ordering::Relaxed),
        alive.alive().has_idle(),
        link.counts.poses.load(std::sync::atomic::Ordering::Relaxed),
        kinds,
        frame_us[150],
        frame_us[285],
        differing(&rest, &last)
    );
    let m = load();
    let mut happy = Live2d::new(&gpu, FORMAT, Box::new(m), still).expect("the scene");
    let before = render(&gpu, &mut happy, size, 2.0, 0.0).expect("a frame");
    happy.link().command(Command::Pick(Pick {
        expression: Expression::Happy,
        weight: 1.0,
        hold: None,
    }));
    let mut now = 0.0;
    let mut after = before.clone();
    for _ in 0..90 {
        now += 1.0 / 60.0;
        after = render(&gpu, &mut happy, size, 2.0, now).expect("a frame");
    }
    eprintln!(
        "happy: wears the model's exp3: {}; {} pixels moved",
        happy.drives().worn(Expression::Happy).is_some(),
        differing(&before, &after)
    );
}

/// The idle row's rule (every tile at rest draws 0 frames) with a life of its own: the idle loop, breath and blinks
/// run for the linger after the last input, fade, and the scene rests; a pick brings them back, faded in.
#[test]
fn the_alive_fox_rests_once_its_linger_is_over_and_a_pick_wakes_its_life() {
    let gpu = gpu();
    let life = OwnMotions {
        linger_s: 1.0,
        ..OwnMotions::default()
    };
    let mut scene = alive_scene(&gpu, life);
    let link = scene.link();
    let (mut now, mut frames, mut wake) = (0.0, 0, Wake::Frame);
    while wake != Wake::Idle && frames < 600 {
        wake = render(&gpu, &mut scene, SIZE, 2.0, now)
            .expect("a frame")
            .wake;
        now = match wake {
            Wake::At(t) => t,
            _ => now + 1.0 / 60.0,
        };
        frames += 1;
    }
    assert_eq!(wake, Wake::Idle, "never rested in {frames} frames");
    assert!((1.9..5.0).contains(&now), "rested at {now} s");
    assert_eq!(scene.alive().presence(), 0.0);
    let again = render(&gpu, &mut scene, SIZE, 2.0, now + 2.0).expect("a frame");
    assert_eq!(again.wake, Wake::Idle);
    link.command(Command::Pick(Pick {
        expression: Expression::Happy,
        weight: 0.5,
        hold: None,
    }));
    let mut t = now + 3.0;
    for _ in 0..12 {
        render(&gpu, &mut scene, SIZE, 2.0, t).expect("a frame");
        t += 1.0 / 30.0;
    }
    let p = scene.alive().presence();
    assert!(p > 0.2 && p < 1.0, "the life fades back in: {p}");
}
