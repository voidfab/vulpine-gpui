//! The lift's rules: flat it is the map, at the terraces every vertex is on its level, smooth it is the height field; the
//! height and the pitch only grow; a reverse in mid-flight has no jump; a surface point lies on the drawn triangles;
//! no frame is asked at rest.

use super::*;
use crate::map_view::island::Island;

/// The page's map card, px.
const CARD: P2 = [912.0, 272.0];
const LADDER: LevelLadder = LevelLadder {
    base: 0.0,
    step: 0.1,
    heavy_every: 5,
};

fn spec() -> LiftSpec {
    LiftSpec {
        z_scale: 130.0,
        focus: Some([900.0, 300.0, 40.0]),
        ..LiftSpec::DEFAULT
    }
}

/// The island's own field, every second sample.
struct Field {
    w: usize,
    h: usize,
    cell: f64,
    values: Vec<f32>,
}

impl Field {
    fn island() -> Field {
        let t = Island::generate(23).height;
        let (w, h) = (t.nx.div_ceil(2), t.ny.div_ceil(2));
        let values = (0..h)
            .flat_map(|j| (0..w).map(move |i| (i, j)))
            .map(|(i, j)| t.at(i * 2, j * 2))
            .collect();
        Field {
            w,
            h,
            cell: t.cell * 2.0,
            values,
        }
    }

    fn grid(&self) -> HeightGrid<'_> {
        HeightGrid::new(self.w, self.h, &self.values, self.cell).expect("a grid")
    }

    fn mesh(&self) -> LiftMesh {
        LiftMesh::build(&self.grid(), LADDER)
    }
}

fn world(m: &LiftMesh, v: &LiftVertex, p: f64) -> LiftPoint {
    [
        f64::from(v.at[0]),
        f64::from(v.at[1]),
        f64::from(m.z(v, p)) * spec().z_scale,
    ]
}

/// (1) Flat, every vertex lands where the 2D map puts its point, within half a pixel, at any zoom and place, however
/// far the hand had turned the land.
#[test]
fn flat_every_vertex_is_where_the_map_draws_it() {
    let mesh = Field::island().mesh();
    let whole = Camera::fit(Island::world(), CARD, 8.0);
    for (centre, steps) in [
        (whole.centre, 0.0),
        ([900.0, 250.0], 2.0),
        ([300.0, 420.0], 4.5),
    ] {
        let map = Camera::new(centre, whole.zoom + steps, CARD);
        let cam = spec().camera(&map, 0.0, [1.3, 0.2]);
        let mut worst: f64 = 0.0;
        for v in &mesh.vertices {
            let p = cam.project(world(&mesh, v, 0.0)).expect("before the eye");
            let q = map.to_screen([f64::from(v.at[0]), f64::from(v.at[1])]);
            worst = worst.max((p[0] - q[0]).hypot(p[1] - q[1]));
        }
        assert!(worst < 0.5, "{worst} px off at zoom +{steps}");
    }
}

/// (2) At the terraces every vertex sits exactly on its band's level, and every band's level is the ladder's.
#[test]
fn terraced_every_vertex_is_exactly_on_its_level() {
    let mesh = Field::island().mesh();
    let mut bands = std::collections::BTreeSet::new();
    for v in &mesh.vertices {
        assert_eq!(mesh.z(v, TERRACED), v.level);
        assert_eq!(v.level, LADDER.level(i64::from(v.band.max(0))));
        bands.insert(v.band);
    }
    assert!(bands.len() > 8 && bands.contains(&-1), "{bands:?}");
    // a wall stands from one level to the next, and its top edge is a height line
    for t in &mesh.walls {
        let mut b: Vec<i32> = t.iter().map(|i| mesh.vertices[*i as usize].band).collect();
        b.sort_unstable();
        b.dedup();
        assert_eq!(b.len(), 2);
        assert_eq!(b[1], b[0] + 1);
    }
    assert!(mesh.edges.len() > 500);
    for i in mesh.edges.iter().flatten() {
        let v = &mesh.vertices[*i as usize];
        assert_eq!(v.height, v.level, "an edge runs along its level");
    }
}

/// (3) Smooth, every vertex is on the height field (the sea held at the base), so the walls have closed.
#[test]
fn smooth_every_vertex_is_on_the_height_field() {
    let field = Field::island();
    let (mesh, grid) = (field.mesh(), field.grid());
    let mut checked = 0;
    for v in &mesh.vertices {
        assert_eq!(mesh.z(v, 1.0), v.height);
        let at = [f64::from(v.at[0]), f64::from(v.at[1])];
        // on a grid line the field is linear, read by the grid itself (the cut diagonal inside a cell is the mesh's)
        let on_line = at.iter().any(|x| {
            let f = x / field.cell;
            (f - f.round()).abs() < 1e-6
        });
        if on_line {
            let h = grid.sample(at).expect("on the grid").max(0.0);
            assert!((h - v.height).abs() < 1e-3, "{h} vs {}", v.height);
            checked += 1;
        }
    }
    assert!(checked * 2 > mesh.vertices.len());
    for t in &mesh.walls {
        let z: Vec<f32> = t
            .iter()
            .map(|i| mesh.z(&mesh.vertices[*i as usize], 1.0))
            .collect();
        assert!(z.iter().all(|a| (a - z[0]).abs() < 1e-6), "{z:?}");
    }
}

/// (4) No point ever sinks as the progress grows and the pitch only tips further; on the way up no slab overtakes a
/// higher one, and the lowest arrive first.
#[test]
fn height_and_pitch_only_grow() {
    let s = spec();
    let top = 1.1_f32;
    let ps: Vec<f64> = (0..=1000).map(|i| f64::from(i) / 1000.0).collect();
    for w in ps.windows(2) {
        assert!(s.pitch_at(w[1]) > s.pitch_at(w[0]));
        for k in 0..=11 {
            let level = k as f32 * 0.1;
            for over in [0.0, 0.05, 0.1] {
                let (a, b) = (
                    rise(level, level + over, top, w[0]),
                    rise(level, level + over, top, w[1]),
                );
                assert!(b >= a, "level {level} sinks at {}", w[0]);
                assert!((b - a).abs() < 0.02, "level {level} jumps at {}", w[0]);
            }
            if k > 0 && w[0] < TERRACED {
                assert!(rise(level, level, top, w[0]) >= rise(level - 0.1, level - 0.1, top, w[0]));
            }
        }
    }
    let arrives = |level: f32| {
        ps.iter()
            .position(|p| rise(level, level, top, *p) >= level)
            .expect("arrives")
    };
    assert!(arrives(0.1) < arrives(0.5) && arrives(0.5) < arrives(1.1));
    assert!(arrives(1.1) <= 500);
}

/// (5) Reversed in mid-flight, at many moments and between any stops, the progress, a slab's height and the pitch keep
/// their value and their speed.
#[test]
fn a_reverse_in_mid_flight_has_no_jump() {
    let s = spec();
    for (from, to, back) in [
        (LiftStop::Flat, LiftStop::Terraced, LiftStop::Flat),
        (LiftStop::Terraced, LiftStop::Smooth, LiftStop::Flat),
        (LiftStop::Smooth, LiftStop::Flat, LiftStop::Terraced),
    ] {
        for at in [0.05, 0.2, 0.37, 0.6, 1.1] {
            let mut lift = TerrainLift::new(s);
            lift.go(from, 0.0);
            lift.go(to, 20.0);
            let t = 20.0 + at;
            let (p, v) = (lift.progress(t), lift.speed(t));
            let before = lift.clone();
            lift.go(back, t);
            assert!((lift.progress(t) - p).abs() < 1e-12);
            assert!((lift.speed(t) - v).abs() < 1e-9);
            // read across the turn, one side from each spring
            let d = 1e-4;
            let reads: [fn(&LiftSpec, f64) -> f64; 3] = [
                |_, p| f64::from(rise(0.6, 0.67, 1.1, p)),
                |s, p| s.pitch_at(p),
                |s, p| {
                    s.camera(&Camera::new([800.0, 320.0], -1.0, CARD), p, [0.4, 0.1])
                        .distance
                },
            ];
            for (i, f) in reads.iter().enumerate() {
                let (a, b, c) = (
                    f(&s, before.progress(t - d)),
                    f(&s, lift.progress(t)),
                    f(&s, lift.progress(t + d)),
                );
                let (va, vc) = ((b - a) / d, (c - b) / d);
                let span = 1.0 + va.abs();
                assert!(
                    (va - vc).abs() < 0.02 * span,
                    "read {i} at {at}: {va} then {vc}"
                );
            }
            // and it never leaves the ends
            for i in 0..600 {
                let p = lift.progress(t + f64::from(i) / 60.0);
                assert!((-1e-9..=1.0 + 1e-9).contains(&p), "{p}");
            }
        }
    }
}

/// (6) A surface point lies on the drawn triangle under it at every progress, and a draped line does too.
#[test]
fn a_surface_point_lies_on_the_drawn_ground() {
    let mesh = Field::island().mesh();
    let z_scale = spec().z_scale;
    for p in [0.0, 0.13, 0.31, 0.5, 0.62, 0.85, 1.0] {
        for t in mesh.tops.iter().step_by(17) {
            let c = t.map(|i| mesh.vertices[i as usize]);
            let area = (c[1].at[0] - c[0].at[0]) * (c[2].at[1] - c[0].at[1])
                - (c[2].at[0] - c[0].at[0]) * (c[1].at[1] - c[0].at[1]);
            if area.abs() < 0.05 {
                continue;
            }
            let mean = |f: &dyn Fn(&LiftVertex) -> f64| c.iter().map(f).sum::<f64>() / 3.0;
            let at = [mean(&|v| f64::from(v.at[0])), mean(&|v| f64::from(v.at[1]))];
            let z = mean(&|v| f64::from(mesh.z(v, p)) * z_scale);
            let s = mesh.surface_point(at, p, z_scale).expect("on the grid");
            assert_eq!([s[0], s[1]], at);
            assert!((s[2] - z).abs() < 0.01, "{} vs {z} at {p}", s[2]);
        }
    }
    assert!(mesh.surface_point([-1.0, 5.0], 0.5, z_scale).is_none());
    let line = mesh.drape(&[[300.0, 320.0], [1300.0, 300.0]], 4.0);
    let mut walls = 0;
    for w in line.windows(2) {
        let gap = f64::from((w[1].at[0] - w[0].at[0]).hypot(w[1].at[1] - w[0].at[1]));
        assert!(gap <= 4.01);
        if w[0].band.max(0) != w[1].band.max(0) {
            walls += 1;
            assert!(gap < 0.02, "a wall is climbed straight up, over {gap}");
        }
    }
    assert!(walls >= 6, "{walls} walls crossed");
}

/// (7) At each stop it settles exactly and asks no frame; a turn by hand glides, settles and asks no frame; and back
/// flat the turn is gone, so the camera is the map's.
#[test]
fn at_rest_it_asks_no_frame() {
    let map = Camera::fit(Island::world(), CARD, 8.0);
    let mut lift = TerrainLift::new(spec());
    assert!(!lift.needs_frame(0.0) && lift.is_flat(0.0));
    let mut t = 0.0;
    for want in [LiftStop::Terraced, LiftStop::Smooth, LiftStop::Flat] {
        lift.go(lift.stop().next(), t);
        assert_eq!(lift.stop(), want);
        assert!(lift.needs_frame(t));
        t += 5.0;
        assert!(!lift.needs_frame(t), "{want:?} settles in 5 s");
        assert_eq!(lift.progress(t), want.progress());
        assert_eq!(lift.speed(t), 0.0);
        assert_eq!(lift.is_flat(t), want == LiftStop::Flat);
        if want != LiftStop::Flat {
            let before = lift.orbit(t);
            lift.grab([400.0, 100.0], t);
            for i in 1..=10 {
                t += 1.0 / 60.0;
                lift.drag_to([400.0 + 6.0 * f64::from(i), 100.0], t);
            }
            assert!(!lift.needs_frame(t), "a held hand's events draw it");
            assert!(lift.release(t));
            let let_go = lift.orbit(t);
            assert!(let_go != before);
            assert!(lift.needs_frame(t));
            t += 6.0;
            assert!(!lift.needs_frame(t));
            assert!(lift.orbit(t) != let_go, "it glided on");
        }
    }
    let cam = lift.camera(&map, t);
    assert_eq!((cam.pitch, cam.yaw), (0.0, 0.0));
    assert_eq!([cam.focus[0], cam.focus[1]], map.centre);
}

/// (8) A long land turned side-on is given room: with `turn_out` the camera backs off by that many zoom steps at a
/// quarter turn, by none facing the land, steadily between, and never on the flat map.
#[test]
fn a_side_on_turn_is_given_room() {
    let map = Camera::fit(Island::world(), CARD, 8.0);
    let near = spec();
    let room = LiftSpec {
        turn_out: 0.5,
        ..near
    };
    let quarter = std::f64::consts::FRAC_PI_2;
    let ratio = |p: f64, yaw: f64| {
        room.camera(&map, p, [yaw, 0.0]).distance / near.camera(&map, p, [yaw, 0.0]).distance
    };
    for p in [TERRACED, 1.0] {
        assert_eq!(ratio(p, 0.0), 1.0);
        for yaw in [quarter, -quarter, 3.0 * quarter] {
            assert!((ratio(p, yaw) - 0.5_f64.exp2()).abs() < 1e-9, "{yaw}");
        }
        let turned: Vec<f64> = (0..=90)
            .map(|d| ratio(p, f64::from(d).to_radians()))
            .collect();
        assert!(turned.is_sorted(), "{turned:?}");
    }
    assert_eq!(ratio(0.0, quarter), 1.0);
}

#[test]
fn a_ladder_the_heights_cannot_climb_still_makes_a_mesh() {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let values = [0.0, 1e30, 2e30, 3e30];
        let grid = HeightGrid::new(2, 2, &values, 1.0).expect("a grid");
        let ladder = LevelLadder {
            base: 0.0,
            step: 1.0,
            heavy_every: 5,
        };
        let _ = tx.send(LiftMesh::build(&grid, ladder).tops.len());
    });
    rx.recv_timeout(std::time::Duration::from_secs(30))
        .expect("it returned");
}

/// A line's points on the ground are never without end: no step, no points; a place out of the world, none there.
#[test]
fn a_drape_with_no_step_or_no_end_is_empty() {
    let mesh = Field::island().mesh();
    let short = [[800.0, 320.0], [800.01, 320.0]];
    for step in [0.0, -1.0, f64::NAN] {
        assert!(mesh.drape(&short, step).is_empty(), "{step}");
    }
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let far = [[800.0, 320.0], [f64::INFINITY, 320.0]];
        let _ = tx.send(mesh.drape(&far, 4.0).len());
    });
    let points = rx
        .recv_timeout(std::time::Duration::from_secs(5))
        .expect("the drape ends");
    assert!(points <= 1, "{points}");
}
