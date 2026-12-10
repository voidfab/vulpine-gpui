//! The puppet's rig on the CPU (keyforms, warps, rotations, the fox's meshes) and its pictures off screen on a headless
//! device (it draws the fox, a parameter moves it, it comes to rest, the terminal look wraps it).

use super::fox::{self, ANGLE_X, ANGLE_Z, EYE_OPEN, MOUTH_OPEN};
use super::rig::{area, bracket, lattice, warp_point, Keyed, Posed, RigError, Rotation};
use super::{to_clip, ClearColor, Puppet2d};
use vulpine_gpui_surface::offscreen::{render, Picture};
use vulpine_gpui_surface::{Gpu, Wake, FORMAT};

fn close(a: [f32; 2], b: [f32; 2]) -> bool {
    (a[0] - b[0]).abs() < 1e-5 && (a[1] - b[1]).abs() < 1e-5
}

#[test]
fn a_value_is_bracketed_by_its_keys_and_clamped_at_the_ends() {
    let keys = [-30.0, 0.0, 30.0];
    assert_eq!(bracket(&keys, -45.0), (0, 0.0));
    assert_eq!(bracket(&keys, -15.0), (0, 0.5));
    assert_eq!(bracket(&keys, 0.0), (1, 0.0));
    assert_eq!(bracket(&keys, 30.0), (1, 1.0));
    assert_eq!(bracket(&keys, 99.0), (1, 1.0));
    assert_eq!(bracket(&[1.0], 5.0), (0, 0.0));
}

#[test]
fn a_form_keyed_on_two_parameters_blends_its_four_corners() {
    // params 0 and 1, keys [0, 1] each; forms listed with param 0 varying fastest
    let keyed = Keyed {
        params: vec![0, 1],
        keys: vec![vec![0.0, 1.0], vec![0.0, 1.0]],
        forms: vec![0.0f32, 10.0, 100.0, 110.0],
    };
    assert!((keyed.at(&[0.0, 0.0]) - 0.0).abs() < 1e-5);
    assert!((keyed.at(&[1.0, 0.0]) - 10.0).abs() < 1e-5);
    assert!((keyed.at(&[0.0, 1.0]) - 100.0).abs() < 1e-5);
    assert!((keyed.at(&[0.5, 0.5]) - 55.0).abs() < 1e-4);
    assert!((keyed.at(&[1.0, 0.25]) - 35.0).abs() < 1e-4);
}

#[test]
fn a_regular_warp_places_points_where_they_are_and_extrapolates_past_its_edge() {
    let grid = lattice(4, 4, [-1.0, 1.0], [0.0, 2.0]);
    assert!(close(warp_point(4, 4, &grid, [0.5, 0.5]), [0.0, 1.0]));
    assert!(close(warp_point(4, 4, &grid, [0.0, 0.0]), [-1.0, 0.0]));
    assert!(close(warp_point(4, 4, &grid, [0.3, 0.9]), [-0.4, 1.8]));
    // past the square: the edge cell carried on
    assert!(close(warp_point(4, 4, &grid, [1.25, 0.5]), [1.5, 1.0]));
}

#[test]
fn a_rotation_turns_and_grows_about_its_origin() {
    let turn = Posed::Rotation(Rotation {
        origin: [1.0, 2.0],
        angle: 90.0,
        scale: 2.0,
    });
    assert!(close(turn.place([1.0, 0.0]), [1.0, 4.0]));
    assert!(close(turn.place([0.0, 0.0]), [1.0, 2.0]));
}

#[test]
fn the_fox_rig_is_whole() {
    let rig = fox::fox();
    assert_eq!(rig.validate(), Ok(()));
    assert_eq!(rig.param("angle_x"), Some(ANGLE_X));
    assert_eq!(rig.param("mouth_open"), Some(MOUTH_OPEN));
    assert_eq!(rig.param("tail"), None);
    // a rig whose child names a later parent is refused
    let mut bad = rig.clone();
    bad.deformers.swap(0, 1);
    assert!(matches!(bad.validate(), Err(RigError::Parent(_))));
    // a table one form short is refused
    let mut short = rig;
    if let Some(m) = short.meshes.iter_mut().find(|m| m.name == "mouth") {
        m.points.forms.pop();
    }
    assert!(matches!(short.validate(), Err(RigError::Table(_))));
}

fn mesh_area(rig: &super::rig::Rig, values: &[f32], name: &str) -> f32 {
    let i = rig
        .meshes
        .iter()
        .position(|m| m.name == name)
        .expect("a mesh");
    area(&rig.pose(values)[i].points, &rig.meshes[i].triangles)
}

#[test]
fn the_eyes_close_and_the_mouth_opens_on_their_parameters() {
    let rig = fox::fox();
    let mut values = rig.defaults();
    let open = mesh_area(&rig, &values, "eye left");
    values[EYE_OPEN] = 0.0;
    let shut = mesh_area(&rig, &values, "eye left");
    assert!(shut < open * 0.1, "shut {shut} open {open}");
    let closed = mesh_area(&rig, &values, "mouth");
    values[MOUTH_OPEN] = 1.0;
    let wide = mesh_area(&rig, &values, "mouth");
    assert!(wide > closed * 5.0, "wide {wide} closed {closed}");
}

#[test]
fn a_tilt_turns_the_head_about_the_neck_and_a_turn_moves_the_face_not_its_rim() {
    let rig = fox::fox();
    let rest = rig.pose(&rig.defaults());
    let nose = rig
        .meshes
        .iter()
        .position(|m| m.name == "nose")
        .expect("nose");
    let head = rig
        .meshes
        .iter()
        .position(|m| m.name == "head")
        .expect("head");
    let mut tilted = rig.defaults();
    tilted[ANGLE_Z] = 15.0;
    let after = rig.pose(&tilted);
    // the crown (1.15 above the neck) swings left by sin(15 deg) of that: a positive angle turns counter-clockwise
    let crown_dx = after[head].points[6][0] - rest[head].points[6][0];
    assert!(
        (crown_dx + 1.15 * 15f32.to_radians().sin()).abs() < 1e-3,
        "{crown_dx}"
    );
    let mut turned = rig.defaults();
    turned[ANGLE_X] = 30.0;
    let after = rig.pose(&turned);
    // the nose (the face's middle) moves right; the head's widest point (its cheek, on the warp's rim) barely
    let nose_dx = after[nose].points[2][0] - rest[nose].points[2][0];
    assert!(nose_dx > 0.15, "{nose_dx}");
    let cheek_dx = (after[head].points[3][0] - rest[head].points[3][0]).abs();
    assert!(cheek_dx < nose_dx / 2.0, "cheek {cheek_dx} nose {nose_dx}");
}

#[test]
fn the_canvas_is_fit_to_the_shorter_edge() {
    let p = to_clip(
        (200, 100),
        [super::CENTER[0] + super::EXTENT, super::CENTER[1]],
    );
    assert!(close(p, [0.5, 0.0]));
    let p = to_clip(
        (100, 100),
        [super::CENTER[0], super::CENTER[1] - super::EXTENT],
    );
    assert!(close(p, [0.0, -1.0]));
}

// --- on a headless device ---

fn gpu() -> Gpu {
    Gpu::headless().expect("a Metal device")
}

fn orange(px: [u8; 4]) -> bool {
    px[0] > 200 && (90..150).contains(&px[1]) && px[2] < 80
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

#[test]
fn the_fox_draws_on_its_ground_and_rests_at_once() {
    let gpu = gpu();
    let mut fox = Puppet2d::fox(&gpu, FORMAT).expect("the fox");
    let size = (160, 160);
    let picture = render(&gpu, &mut fox, size, 2.0, 0.0).expect("a picture");
    // nothing was asked of it: one frame, then rest
    assert_eq!(picture.wake, Wake::Idle);
    // the ground in the corner, the head's orange above the eyes (head units (0, 0.92), canvas (0, 0.37))
    let ground = picture.pixel(2, 2);
    assert!(ground[0] < 20 && ground[3] == 255, "{ground:?}");
    let [x, y] = to_clip(size, [0.0, 0.92 - 0.55]);
    let px = ((x + 1.0) / 2.0 * size.0 as f32) as u32;
    let py = ((1.0 - y) / 2.0 * size.1 as f32) as u32;
    assert!(orange(picture.pixel(px, py)), "{:?}", picture.pixel(px, py));
    let fox_px = picture
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| orange([p[0], p[1], p[2], p[3]]))
        .count();
    assert!(fox_px > 2000, "{fox_px} orange pixels");
    assert_eq!(fox.draw_order().first(), Some(&"ear left"));
}

#[test]
fn a_parameter_moves_the_fox_frame_by_frame_and_it_comes_to_rest() {
    let gpu = gpu();
    let mut fox = Puppet2d::fox(&gpu, FORMAT).expect("the fox");
    let link = fox.link();
    let size = (160, 160);
    let rest = render(&gpu, &mut fox, size, 2.0, 0.0).expect("rest");
    assert!(link.set("angle_x", 30.0));
    assert!(link.set("mouth_open", 1.0));
    assert!(!link.set("tail", 1.0));
    let mut now = 0.0;
    let mut frames = 0;
    let last = loop {
        now += 1.0 / 60.0;
        let last = render(&gpu, &mut fox, size, 2.0, now).expect("a frame");
        frames += 1;
        if last.wake == Wake::Idle || frames > 240 {
            break last;
        }
        assert_eq!(last.wake, Wake::Frame);
    };
    assert_eq!(last.wake, Wake::Idle, "came to rest in {frames} frames");
    assert!((20..120).contains(&frames), "{frames} frames to settle");
    assert_eq!(fox.values()[ANGLE_X], 30.0);
    assert!(
        differing(&rest, &last) > 300,
        "{} pixels moved",
        differing(&rest, &last)
    );
    // at rest a frame (a resize) draws the held pose and stays idle
    let again = render(&gpu, &mut fox, size, 2.0, now + 1.0).expect("again");
    assert_eq!(again.wake, Wake::Idle);
    assert_eq!(differing(&last, &again), 0);
    let counts = &link.counts;
    assert_eq!(counts.rests.load(std::sync::atomic::Ordering::Relaxed), 2);
}

#[test]
fn a_transparent_ground_leaves_the_corners_clear() {
    let gpu = gpu();
    let mut fox = Puppet2d::new(
        &gpu,
        FORMAT,
        fox::fox(),
        ClearColor {
            ground: [0.0, 0.0, 0.0, 0.0],
        },
    )
    .expect("the fox");
    let picture = render(&gpu, &mut fox, (96, 96), 2.0, 0.0).expect("a picture");
    assert_eq!(picture.pixel(1, 1)[3], 0);
}

/// The fox's handle is the renderers layer's 2D puppet: its parameters with their ranges and rest values, set in range
/// by id through the trait, a missing id named; no GPU.
#[test]
fn the_fox_link_is_a_2d_puppet_of_the_renderers_layer() {
    use vulpine_gpui_scene3d::puppet::{drive_params, Puppet2d as _};
    let rig = fox::fox();
    let (angle_x, eye_open) = (rig.params[ANGLE_X].id, rig.params[EYE_OPEN].id);
    let link = super::Link::new(&rig);
    let mut handle = &link;
    let params = handle.params();
    assert_eq!(params.len(), rig.params.len());
    let angle = params.iter().find(|p| p.id == angle_x).expect("the angle");
    let set = drive_params(
        &mut handle,
        &[
            (angle_x, angle.max + 100.0),
            (eye_open, f32::NAN),
            ("ParamNone", 1.0),
        ],
    );
    assert_eq!(set.set, 2);
    assert_eq!(set.missing, ["ParamNone"]);
    assert_eq!(handle.param(angle_x), Some(angle.max));
    let eye = params.iter().find(|p| p.id == eye_open).expect("the eye");
    assert_eq!(
        handle.param(eye_open),
        Some(eye.default),
        "a NaN is the rest value"
    );
    assert_eq!(handle.param("ParamNone"), None);
}
