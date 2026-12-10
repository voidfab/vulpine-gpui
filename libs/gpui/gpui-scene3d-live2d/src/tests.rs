//! The Live2D scene on the CC0 fox (pages, masks, blends, followers, the picks' recipes, the framing) on the CPU and
//! off screen on a headless device, and a user's own model in one `#[ignore]` local test that reads it in place from
//! `VULPINE_LIVE2D_MODEL` and reports counts only.

use std::time::Duration;

use serde_json::json;

use super::drive::{offset, recipe, Drives, FaceControl};
use super::fixture::{FoxModel, LOOK_X};
use super::life::OwnMotions;
use super::moc::{follows_from_physics, physics_path};
use super::model::{
    follow_value, mask_coverage, opaque_bounds, with_follows, BlendMode, Drawable, Follow,
    MeshPose, Model, Page, Param, Pose,
};
use super::{clip_of, Framing, Live2d, Staging};
use crate::puppet2d::{fox, to_clip, CENTER, EXTENT};
use vulpine_gpui_scene3d_gltf_vrm::avatar::{Command, Ease, Expression, Pick};
use vulpine_gpui_surface::offscreen::{render, Picture};
use vulpine_gpui_surface::{Gpu, Wake, FORMAT};

fn param(id: &str, min: f32, max: f32, default: f32, bound: bool) -> Param {
    Param {
        id: id.into(),
        min,
        max,
        default,
        bound,
    }
}

#[test]
fn a_page_is_premultiplied_halved_to_fit_and_mipped_to_one_texel() {
    let page = Page::from_straight(8, 4, [200u8, 100, 50, 128].repeat(32));
    assert_eq!(&page.rgba[..4], &[100, 50, 25, 128]);
    let fit = page.clone().fit(4);
    assert_eq!((fit.width, fit.height), (4, 2));
    let mips = fit.mips();
    let sizes: Vec<(u32, u32)> = mips.iter().map(|p| (p.width, p.height)).collect();
    assert_eq!(sizes, vec![(4, 2), (2, 1), (1, 1)]);
    // a transparent half darkens nothing: premultiplied texels average to half the alpha, the same hue
    let mut half = [255u8, 0, 0, 255].repeat(2);
    half.extend([0u8, 0, 0, 0].repeat(2));
    let halved = Page::from_straight(2, 2, half).halved();
    assert_eq!(halved.rgba, vec![128, 0, 0, 128]);
}

#[test]
fn a_follower_takes_the_same_share_of_its_own_range() {
    let from = param("ParamAngleX", -30.0, 30.0, 0.0, false);
    let to = param("ParamAngleXAug", -10.0, 10.0, 0.0, true);
    assert_eq!(follow_value(&from, &to, 15.0), 5.0);
    assert_eq!(follow_value(&from, &to, -30.0), -10.0);
    let lopsided = param("open", 0.0, 1.5, 1.0, true);
    assert!((follow_value(&from, &lopsided, 30.0) - 1.5).abs() < 1e-6);
    assert!((follow_value(&from, &lopsided, -15.0) - 0.5).abs() < 1e-6);
    let params = vec![from, to];
    let mut values = vec![30.0, 0.0];
    with_follows(&params, &[Follow { from: 0, to: 1 }], &mut values);
    assert_eq!(values, vec![30.0, 10.0]);
}

#[test]
fn a_physics_file_gives_followers_only_for_unbound_heaviest_inputs() {
    let params = vec![
        param("ParamAngleX", -30.0, 30.0, 0.0, false),
        param("ParamAngleXAug", -30.0, 30.0, 0.0, true),
        param("ParamEyeLOpen", 0.0, 1.0, 1.0, true),
        param("PhysicsLeye", -1.0, 1.0, 0.0, true),
        param("Toggle", 0.0, 1.0, 0.0, false),
        param("HairSway", -1.0, 1.0, 0.0, true),
    ];
    let physics = json!({ "PhysicsSettings": [
        { "Input": [{ "Source": { "Id": "ParamAngleX" }, "Weight": 100 }],
          "Output": [{ "Destination": { "Id": "ParamAngleXAug" } }, { "Destination": { "Id": "Missing" } }] },
        { "Input": [{ "Source": { "Id": "ParamEyeLOpen" }, "Weight": 100 }],
          "Output": [{ "Destination": { "Id": "PhysicsLeye" } }] },
        { "Input": [{ "Source": { "Id": "Toggle" }, "Weight": 10 }, { "Source": { "Id": "ParamAngleXAug" }, "Weight": 90 }],
          "Output": [{ "Destination": { "Id": "HairSway" } }] }
    ]});
    assert_eq!(
        follows_from_physics(&physics, &params),
        vec![Follow { from: 0, to: 1 }]
    );
    assert!(follows_from_physics(&json!({}), &params).is_empty());
}

/// Follow-up (a run on a real model found 0 followers): a `.model3.json` that names no physics file, as
/// VTube Studio models often do, still finds its `<name>.physics3.json` beside it. A CC0 fixture in a temporary folder:
/// two small JSON files, no model.
#[test]
fn a_model_that_names_no_physics_file_finds_the_one_beside_it() {
    let dir = std::env::temp_dir().join(format!("live2d-physics-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a folder");
    let model3 = dir.join("fox.model3.json");
    let named = json!({ "FileReferences": { "Moc": "fox.moc3", "Textures": [], "Physics": "rig/fox.physics3.json" } });
    let unnamed = json!({ "FileReferences": { "Moc": "fox.moc3", "Textures": [] } });
    // named: the named path, whether or not it exists
    assert_eq!(
        physics_path(&named, &dir, &model3),
        Some(dir.join("rig/fox.physics3.json"))
    );
    // unnamed and nothing beside it: none
    assert_eq!(physics_path(&unnamed, &dir, &model3), None);
    // unnamed with <name>.physics3.json beside it: that file
    let beside = dir.join("fox.physics3.json");
    std::fs::write(&beside, "{}").expect("a physics file");
    assert_eq!(physics_path(&unnamed, &dir, &model3), Some(beside));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_face_channels_resolve_once_each_and_skip_what_moves_nothing() {
    let model = FoxModel::new();
    let drives = Drives::resolve(model.params(), model.follows());
    let eye = model.param("eye_open");
    assert_eq!(drives.param(FaceControl::EyeLOpen), eye);
    // the fox has one eye_open: the right eye does not claim it again
    assert_eq!(drives.param(FaceControl::EyeROpen), None);
    assert_eq!(
        drives.param(FaceControl::MouthOpen),
        model.param("mouth_open")
    );
    assert_eq!(drives.param(FaceControl::AngleX), model.param("angle_x"));
    assert!(drives.missing().contains(&"eye_l_smile"));
    // a name the model has but nothing keys on (and nothing follows) drives nothing
    let params = vec![
        param("ParamMouthOpenY", 0.0, 1.0, 0.0, false),
        param("MouthOpen", -1.0, 1.0, 0.0, true),
        param("ParamAngleX", -30.0, 30.0, 0.0, false),
        param("ParamAngleXAug", -30.0, 30.0, 0.0, true),
        param("parammouthform", -1.0, 1.0, 0.0, true),
    ];
    let drives = Drives::resolve(&params, &[Follow { from: 2, to: 3 }]);
    assert_eq!(drives.param(FaceControl::MouthOpen), Some(1));
    assert_eq!(drives.param(FaceControl::AngleX), Some(2));
    assert_eq!(drives.param(FaceControl::MouthForm), Some(4));
}

#[test]
fn a_full_pick_moves_its_channels_by_recipe_and_picks_add_up_clamped() {
    let model = FoxModel::new();
    let params = model.params();
    let drives = Drives::resolve(params, model.follows());
    let eye = model.param("eye_open").expect("eye_open");
    let mouth = model.param("mouth_open").expect("mouth_open");
    let mut ease = Ease::default();
    for e in [Expression::Blink, Expression::Aa, Expression::Oh] {
        ease.take(
            Command::Pick(Pick {
                expression: e,
                weight: 1.0,
                hold: None,
            }),
            0.0,
        );
    }
    // eased to the targets
    ease.step(0.0);
    for k in 1..60 {
        ease.step(f64::from(k) * 0.05);
    }
    let mut values = model.defaults();
    drives.apply(params, &ease, &mut values);
    assert_eq!(values[eye], 0.0);
    // aa (1.0) and oh (0.8) add past the top: clamped
    assert_eq!(values[mouth], 1.0);
    assert_eq!(offset(&params[eye], -0.5), -0.5);
    assert!(recipe(Expression::Happy).contains(&(FaceControl::MouthForm, 1.0)));
}

#[test]
fn coverage_lays_masks_over_one_another_and_inverts() {
    assert_eq!(mask_coverage(&[], false), 0.0);
    assert!((mask_coverage(&[0.5, 0.5], false) - 0.75).abs() < 1e-6);
    assert!((mask_coverage(&[1.0], true)).abs() < 1e-6);
}

/// Two quads: a small opaque one and a big one that samples only transparent texels (an atlas margin).
struct Margin;

impl Model for Margin {
    fn params(&self) -> &[Param] {
        &[]
    }
    fn meshes(&self) -> &[Drawable] {
        static MESHES: std::sync::OnceLock<Vec<Drawable>> = std::sync::OnceLock::new();
        MESHES.get_or_init(|| {
            let quad = |uv: [f32; 2]| Drawable {
                page: 0,
                uvs: vec![uv; 4],
                triangles: vec![0, 1, 2, 0, 2, 3],
                blend: BlendMode::Normal,
                masks: Vec::new(),
                inverted: false,
                double_sided: true,
            };
            vec![quad([0.25, 0.5]), quad([0.75, 0.5])]
        })
    }
    fn pages(&self) -> &[Page] {
        static PAGES: std::sync::OnceLock<Vec<Page>> = std::sync::OnceLock::new();
        PAGES.get_or_init(|| {
            let mut rgba = vec![255u8, 255, 255, 255];
            rgba.extend([0u8, 0, 0, 0]);
            vec![Page::from_straight(2, 1, rgba)]
        })
    }
    fn pose(&mut self, _values: &[f32]) -> Result<Pose, String> {
        let quad = |lo: f32, hi: f32| {
            Some(MeshPose {
                points: vec![[lo, lo], [hi, lo], [hi, hi], [lo, hi]],
                opacity: 1.0,
                multiply: [1.0; 3],
                screen: [0.0; 3],
            })
        };
        Ok(Pose {
            meshes: vec![quad(0.0, 1.0), quad(-10.0, 10.0)],
            ranks: vec![1, 0],
        })
    }
}

#[test]
fn the_figure_is_where_texels_show_not_where_the_points_reach() {
    let mut m = Margin;
    let pose = m.pose(&[]).expect("a pose");
    let (lo, hi) = opaque_bounds(&m, &pose, 160).expect("bounds");
    assert!(lo[0] > -0.2 && lo[1] > -0.2, "{lo:?}");
    assert!(hi[0] < 1.2 && hi[1] < 1.2, "{hi:?}");
    assert!(hi[0] > 0.8, "{hi:?}");
    assert_eq!(pose.draw_order(), vec![1, 0]);
}

#[test]
fn the_framings_fit_the_figure_and_turn_a_y_down_model_up() {
    let figure = ([-1.0, 0.0], [1.0, 4.0]);
    // whole: the 4-unit height fills the square view's height, less the margin
    let (scale, offset) = clip_of(Framing::Whole, figure, false, (100, 100));
    let top = 4.0 * scale[1] + offset[1];
    let bottom = offset[1];
    assert!((top - 1.0 / 1.08).abs() < 1e-4, "{top}");
    assert!((bottom + 1.0 / 1.08).abs() < 1e-4, "{bottom}");
    // y down: the low y is at the top
    let (scale, offset) = clip_of(Framing::Whole, figure, true, (100, 100));
    assert!(offset[1] > 0.0 && scale[1] < 0.0);
    // portrait: the top 30 % (y from 2.8 to 4 when y grows up) fills the height
    let (scale, offset) = clip_of(Framing::Portrait, figure, false, (100, 100));
    let at = |y: f32| y * scale[1] + offset[1];
    assert!(at(4.0) > 0.0 && at(2.8) < 0.0 && at(2.0) < -1.0);
    // fixed: puppet2d's framing
    let fixed = Framing::Fixed {
        center: CENTER,
        extent: EXTENT,
    };
    let (scale, offset) = clip_of(fixed, figure, false, (200, 100));
    let p = [0.4, 0.9];
    let want = to_clip((200, 100), p);
    let got = [p[0] * scale[0] + offset[0], p[1] * scale[1] + offset[1]];
    assert!((got[0] - want[0]).abs() < 1e-5 && (got[1] - want[1]).abs() < 1e-5);
}

// --- on a headless device ---

fn gpu() -> Gpu {
    Gpu::headless().expect("a Metal device")
}

const SIZE: (u32, u32) = (200, 200);

/// Still (no blink of its own): these tests hold the rest-at-once behaviour; `life_tests` covers the life.
fn fixed() -> Staging {
    Staging {
        framing: Framing::Fixed {
            center: CENTER,
            extent: EXTENT,
        },
        life: OwnMotions::STILL,
        ..Staging::default()
    }
}

fn fox_scene(gpu: &Gpu) -> Live2d {
    Live2d::new(gpu, FORMAT, Box::new(FoxModel::new()), fixed()).expect("the fox")
}

/// The pixel at canvas point `p` (the fox's head units less 0.55 in y at rest).
fn at(picture: &Picture, p: [f32; 2]) -> [u8; 4] {
    let [x, y] = to_clip(SIZE, p);
    let px = ((x + 1.0) / 2.0 * SIZE.0 as f32) as u32;
    let py = ((1.0 - y) / 2.0 * SIZE.1 as f32) as u32;
    picture.pixel(px, py)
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

/// Draws frames at 60 fps from `now` until the scene rests or answers `At`; the last picture, its time, frames.
fn settle(gpu: &Gpu, scene: &mut Live2d, mut now: f64) -> (Picture, f64, usize) {
    let mut frames = 0;
    loop {
        now += 1.0 / 60.0;
        let p = render(gpu, scene, SIZE, 2.0, now).expect("a frame");
        frames += 1;
        if p.wake != Wake::Frame || frames > 400 {
            return (p, now, frames);
        }
    }
}

#[test]
fn the_textured_fox_draws_its_pages_masks_and_blends_and_rests_at_once() {
    let gpu = gpu();
    let mut scene = fox_scene(&gpu);
    let picture = render(&gpu, &mut scene, SIZE, 2.0, 0.0).expect("a picture");
    assert_eq!(picture.wake, Wake::Idle);
    let ground = picture.pixel(2, 2);
    assert!(ground[0] < 20 && ground[3] == 255, "{ground:?}");
    // the head's orange from its page cell (head units (0.5, 0.6))
    let head = at(&picture, [0.5, 0.05]);
    assert!(
        head[0] > 200 && (90..150).contains(&head[1]) && head[2] < 80,
        "{head:?}"
    );
    // the blaze is white on the forehead and clipped to the head beside it
    let blaze = at(&picture, [0.0, 0.35]);
    assert!(blaze.iter().take(3).all(|&c| c > 240), "{blaze:?}");
    let beside = at(&picture, [0.85, 0.35]);
    assert!(
        beside[0] < 200,
        "the blaze leaked past the head: {beside:?}"
    );
    // the shade band shows only outside the head (an inverted mask)
    let shade_out = at(&picture, [0.85, -0.2]);
    assert!(shade_out[2] > 200 && shade_out[0] < 80, "{shade_out:?}");
    let shade_in = at(&picture, [0.0, -0.2]);
    assert!(
        shade_in[0] > 200,
        "the shade drew inside the head: {shade_in:?}"
    );
    // the glint adds blue to the muzzle's cream (209 + 38)
    assert!(shade_in[2] >= 235, "{shade_in:?}");
    let counts = &scene.link().counts;
    assert_eq!(
        counts
            .mask_layers
            .load(std::sync::atomic::Ordering::Relaxed),
        2
    );
    assert_eq!(counts.meshes.load(std::sync::atomic::Ordering::Relaxed), 13);
}

#[test]
fn a_parameter_and_its_follower_move_the_fox_and_it_comes_to_rest() {
    let gpu = gpu();
    let mut scene = fox_scene(&gpu);
    let link = scene.link();
    let rest = render(&gpu, &mut scene, SIZE, 2.0, 0.0).expect("rest");
    assert!(link.set(LOOK_X, 1.0));
    assert!(!link.set("tail", 1.0));
    let (last, now, frames) = settle(&gpu, &mut scene, 0.0);
    assert_eq!(last.wake, Wake::Idle, "rested in {frames} frames");
    assert!((10..200).contains(&frames), "{frames}");
    let angle = scene.model().param("angle_x").expect("angle_x");
    assert_eq!(scene.posed_values().expect("posed")[angle], 30.0);
    assert!(differing(&rest, &last) > 200, "{}", differing(&rest, &last));
    let again = render(&gpu, &mut scene, SIZE, 2.0, now + 1.0).expect("again");
    assert_eq!(again.wake, Wake::Idle);
    assert_eq!(differing(&last, &again), 0);
    assert_eq!(
        link.counts.rests.load(std::sync::atomic::Ordering::Relaxed),
        2
    );
}

#[test]
fn a_held_blink_pick_closes_the_eye_wakes_at_its_release_and_eases_out() {
    let gpu = gpu();
    let mut scene = fox_scene(&gpu);
    let link = scene.link();
    let eye = scene.model().param("eye_open").expect("eye_open");
    render(&gpu, &mut scene, SIZE, 2.0, 0.0).expect("rest");
    link.command(Command::Pick(Pick {
        expression: Expression::Blink,
        weight: 1.0,
        hold: Some(Duration::from_secs(2)),
    }));
    let (held, now, _) = settle(&gpu, &mut scene, 0.0);
    assert!(
        matches!(held.wake, Wake::At(t) if (t - 2.0).abs() < 0.05),
        "{:?}",
        held.wake
    );
    assert!(scene.posed_values().expect("posed")[eye] < 0.01);
    assert!(now < 2.0);
    let (open, _, _) = settle(&gpu, &mut scene, 2.0);
    assert_eq!(open.wake, Wake::Idle);
    assert_eq!(scene.posed_values().expect("posed")[eye], 1.0);
}

/// A user's own model, read in place (never copied, never in git): `VULPINE_LIVE2D_MODEL=<…/x.model3.json> cargo test
/// --manifest-path libs/gpui/gpui-scene3d-live2d/Cargo.toml --lib -- --ignored`. Counts only.
#[test]
#[ignore = "reads a local Live2D model from VULPINE_LIVE2D_MODEL (never in git); counts only"]
fn a_local_model_reads_poses_turns_its_head_and_opens_its_mouth() {
    use super::moc::{LoadOptions, MocModel};
    let path = std::env::var_os("VULPINE_LIVE2D_MODEL").expect("VULPINE_LIVE2D_MODEL");
    let model = MocModel::load(std::path::Path::new(&path), LoadOptions::default())
        .expect("the model reads");
    let info = model.info.clone();
    eprintln!(
        "moc3 v{}: {} meshes, {} params ({} bound), {} pages at {} px, {} masked in {} sets, {} followers, {:.0} ms",
        info.version,
        info.meshes,
        info.params,
        info.bound_params,
        info.pages,
        info.page_edge,
        info.masked,
        info.mask_sets,
        info.follows,
        info.load_ms
    );
    eprintln!(
        "extras: {} parts, {} physics outputs, idle motion {}, {} expressions, {} pose groups, {} hit areas, {} \
         one-sided meshes",
        info.parts,
        info.physics_outputs,
        info.idle,
        info.expressions,
        info.pose_groups,
        info.hit_areas,
        info.one_sided
    );
    assert!(info.meshes > 0 && info.pages > 0);
    let gpu = gpu();
    let still = Staging {
        life: OwnMotions::STILL,
        ..Staging::default()
    };
    let mut scene = Live2d::new(&gpu, FORMAT, Box::new(model), still).expect("the scene");
    eprintln!(
        "emotions wearing the model's exp3: {}; notes: {}",
        scene.drives().worn_count(),
        scene.alive().extras.notes.len()
    );
    eprintln!(
        "channels reached: {}; missing: {}",
        scene.drives().reached().join(" "),
        scene.drives().missing().join(" ")
    );
    let link = scene.link();
    let rest = render(&gpu, &mut scene, (360, 480), 2.0, 0.0).expect("rest");
    assert_eq!(rest.wake, Wake::Idle);
    let angle = scene
        .drives()
        .param(FaceControl::AngleX)
        .expect("an angle_x channel");
    let id = scene.model().params()[angle].id.clone();
    assert!(link.set(&id, scene.model().params()[angle].max));
    let mut now = 0.0;
    let turned = loop {
        now += 1.0 / 60.0;
        let p = render(&gpu, &mut scene, (360, 480), 2.0, now).expect("a frame");
        if p.wake != Wake::Frame || now > 5.0 {
            break p;
        }
    };
    let moved = differing(&rest, &turned);
    eprintln!("turned: {moved} pixels differ from rest");
    assert!(moved > 500, "{moved}");
    link.command(Command::Pick(Pick {
        expression: Expression::Aa,
        weight: 1.0,
        hold: None,
    }));
    let open = loop {
        now += 1.0 / 60.0;
        let p = render(&gpu, &mut scene, (360, 480), 2.0, now).expect("a frame");
        if p.wake != Wake::Frame || now > 10.0 {
            break p;
        }
    };
    let mouth = differing(&turned, &open);
    eprintln!(
        "mouth: {mouth} pixels; last pose {} us, {} mask layers, {} meshes",
        link.counts
            .pose_us
            .load(std::sync::atomic::Ordering::Relaxed),
        link.counts
            .mask_layers
            .load(std::sync::atomic::Ordering::Relaxed),
        link.counts
            .meshes
            .load(std::sync::atomic::Ordering::Relaxed)
    );
    assert!(mouth > 0, "the mouth did not move");
}

#[test]
fn the_fox_rig_still_has_the_parameters_the_fixture_names() {
    assert_eq!(fox::fox().param("angle_x"), Some(fox::ANGLE_X));
}
