use super::*;

const SIZE: [f64; 2] = [1.6, 1.0];

fn close(a: [f64; 3], b: [f64; 3]) -> bool {
    (0..3).all(|i| (a[i] - b[i]).abs() < 1e-9)
}

#[test]
fn every_form_is_the_flat_page_at_bend_zero() {
    for form in PanelForm::ALL {
        for uv in [[0.0, 0.0], [0.5, 0.5], [1.0, 1.0], [0.25, 0.8]] {
            let p = bent(form, 0.0, 1.0, uv, SIZE);
            let flat = [(uv[0] - 0.5) * SIZE[0], (0.5 - uv[1]) * SIZE[1], 0.0];
            assert!(close(p, flat), "{form:?} at {uv:?}: {p:?}");
        }
    }
}

#[test]
fn the_screen_curves_toward_the_viewer_and_the_column_away_keeping_the_width() {
    let edge = bent(PanelForm::Screen, 1.0, 1.0, [1.0, 0.5], SIZE);
    assert!(edge[2] > 0.2, "the screen's edge comes forward: {edge:?}");
    let back = bent(PanelForm::Column, 1.0, 1.0, [1.0, 0.5], SIZE);
    assert!(back[2] < -0.3, "the column's edge goes back: {back:?}");
    // the arc's length is the page's width: sum the chord lengths along the middle row
    let mut length = 0.0;
    let n = 400;
    for i in 0..n {
        let a = bent(
            PanelForm::Screen,
            1.0,
            1.0,
            [i as f64 / n as f64, 0.5],
            SIZE,
        );
        let b = bent(
            PanelForm::Screen,
            1.0,
            1.0,
            [(i + 1) as f64 / n as f64, 0.5],
            SIZE,
        );
        length += ((b[0] - a[0]).powi(2) + (b[2] - a[2]).powi(2)).sqrt();
    }
    assert!((length - SIZE[0]).abs() < 1e-3, "arc length {length}");
}

#[test]
fn depth_scales_the_form_and_a_blend_runs_between_two() {
    let full = bent(PanelForm::Fold, 1.0, 1.0, [0.0, 0.5], SIZE);
    let half = bent(PanelForm::Fold, 1.0, 0.5, [0.0, 0.5], SIZE);
    assert!(full[2] > half[2] && half[2] > 0.0);
    let a = bent(PanelForm::Wave, 1.0, 1.0, [0.1, 0.4], SIZE);
    let b = bent(PanelForm::Tilt, 1.0, 1.0, [0.1, 0.4], SIZE);
    let m = bent_between(
        PanelForm::Wave,
        PanelForm::Tilt,
        0.5,
        1.0,
        1.0,
        [0.1, 0.4],
        SIZE,
    );
    assert!(close(
        m,
        [
            (a[0] + b[0]) / 2.0,
            (a[1] + b[1]) / 2.0,
            (a[2] + b[2]) / 2.0
        ]
    ));
}

#[test]
fn a_spring_overshoots_then_rests_exactly_on_its_target() {
    let mut s = Damper::new(0.0, Damper::BOUNCY);
    s.target = 1.0;
    let mut peak: f64 = 0.0;
    let mut steps = 0;
    while s.step(1.0 / 60.0) {
        peak = peak.max(s.value);
        steps += 1;
        assert!(steps < 600, "it never rests");
    }
    assert!(peak > 1.02, "a visible overshoot: {peak}");
    assert_eq!(s.value, 1.0);
    assert!(steps > 20 && steps < 120, "{steps} steps");
    assert!(!s.step(1.0 / 60.0), "at rest it stays at rest");
}

#[test]
fn an_orbit_drag_turns_the_camera_and_the_eye_keeps_its_distance() {
    let mut o = Gimbal::new(0.0, 0.0, 2.0, [0.0, 0.0, 0.0]);
    let eye = o.eye();
    assert!(close(eye, [0.0, 0.0, 2.0]));
    o.drag([-400.0, 0.0], 800.0, 0.1);
    while o.step(1.0 / 60.0) {}
    assert!((o.azimuth.value - 1.3).abs() < 1e-9, "{}", o.azimuth.value);
    let e = o.eye();
    assert!(((e[0] * e[0] + e[1] * e[1] + e[2] * e[2]).sqrt() - 2.0).abs() < 1e-9);
    assert!(
        e[0] > 0.0,
        "a drag to the left takes the camera round to the right"
    );
    o.drag([0.0, 10_000.0], 800.0, 0.1);
    assert_eq!(o.elevation.target, Gimbal::ELEVATION.1, "clamped");
}

#[test]
fn the_flat_distance_fits_the_page_by_its_tighter_side() {
    let fov = 40f64.to_radians();
    let d = flat_distance(SIZE, fov, 1.6, 0.75);
    // seen from d, the page's half height spans 0.75 of the half view
    let seen = SIZE[1] / 2.0 / (d * (fov / 2.0).tan());
    assert!((seen - 0.75).abs() < 1e-9);
    // a narrow canvas fits by the width instead
    let narrow = flat_distance(SIZE, fov, 1.0, 0.75);
    assert!(narrow > d);
}

#[test]
fn a_bend_mesh_rewrites_in_place_only_when_the_bend_changes() {
    let mut mesh = BendMesh::page(SIZE, 8, 4);
    let geometry = mesh.geometry();
    let v0 = geometry.get_attribute("position").map(|p| p.version());
    assert!(!mesh.set(&Bend::flat(PanelForm::Screen, 0.5)) || v0.is_some());
    let v1 = geometry.get_attribute("position").map(|p| p.version());
    assert!(
        !mesh.set(&Bend::flat(PanelForm::Screen, 0.5)),
        "unchanged: no write"
    );
    assert_eq!(geometry.get_attribute("position").map(|p| p.version()), v1);
    let mut bend = Bend::flat(PanelForm::Screen, 1.0);
    bend.bend = 1.0;
    assert!(mesh.set(&bend));
    let position = geometry.get_attribute("position").expect("positions");
    assert!(position.version() > v1.unwrap_or(0));
    // the right edge's middle vertex came forward; its uv is still (1, 0.5)
    let row = 2usize;
    let i = row * 9 + 8;
    assert!(position.get_z(i) > 0.2);
    let uv = geometry.get_attribute("uv").expect("uvs");
    assert!((uv.get_x(i) - 1.0).abs() < 1e-6 && (uv.get_y(i) - 0.5).abs() < 1e-6);
    // the top-left vertex's uv is three's top: v = 1
    assert!((uv.get_y(0) - 1.0).abs() < 1e-6);
    // normals face the viewer on the flat page
    let flat = BendMesh::page(SIZE, 2, 2);
    let n = flat.geometry();
    let normal = n.get_attribute("normal").expect("normals");
    assert!((normal.get_z(4) - 1.0).abs() < 1e-6);
}
