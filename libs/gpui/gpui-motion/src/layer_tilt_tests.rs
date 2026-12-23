use super::*;

const W: f32 = 1440.0;
const H: f32 = 900.0;
const GROUND: [u8; 3] = [4, 5, 9];

fn tilt() -> Tilt {
    Tilt::new((W, H))
}

fn view(progress: f32, sway: (f32, f32), focus: f32) -> TiltPose {
    TiltPose {
        progress,
        sway,
        focus,
    }
}

/// A small page: the ground, two panels with outlines and "type", and a live mark inside one of them. Pixels are page
/// units divided by `div` (a 1440 x 900 page at div 8 is 180 x 113 pixels... rounded to whole pixels).
struct Synth {
    w: u32,
    h: u32,
    page: Vec<u8>,
    /// The live marks' boxes in pixels.
    marks: Vec<(f32, f32, f32, f32)>,
}

fn synth() -> Synth {
    let (w, h) = (180u32, 112u32);
    let mut page = vec![0u8; (w * h * 4) as usize];
    let mut put = |x: u32, y: u32, c: [u8; 3]| {
        let i = ((y * w + x) * 4) as usize;
        page[i..i + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
    };
    for y in 0..h {
        for x in 0..w {
            put(x, y, GROUND);
        }
    }
    // panel A: an outline and a few rows of "type"
    for y in 10..60 {
        for x in 8..90 {
            let edge = y == 10 || y == 59 || x == 8 || x == 89;
            let ink = (x * 7 + y * 13) % 5 == 0 && y % 6 < 3;
            if edge {
                put(x, y, [40, 200, 230]);
            } else if ink {
                put(x, y, [200, 190, 170]);
            } else {
                put(x, y, [10, 14, 22]);
            }
        }
    }
    // panel B
    for y in 20..100 {
        for x in 100..170 {
            let edge = y == 20 || y == 99 || x == 100 || x == 169;
            put(x, y, if edge { [240, 120, 40] } else { [12, 10, 16] });
        }
    }
    // a live mark inside panel B: a bright numeral-ish block
    for y in 40..56 {
        for x in 120..150 {
            if (x + y) % 3 != 0 {
                put(x, y, [250, 250, 240]);
            }
        }
    }
    Synth {
        w,
        h,
        page,
        marks: vec![(118.0, 38.0, 34.0, 20.0)],
    }
}

// (1) at progress 0 the three layers composite to the flat page within 1 gray level (the snap test).
#[test]
fn at_progress_zero_the_three_layers_composite_to_the_flat_page_within_one_grey_level() {
    let s = synth();
    let ground = solid(s.w, s.h, GROUND);
    let (panels, marks) = split(&s.page, s.w, s.h, GROUND, 1, &s.marks);
    // the split really parts the page: the mark's ink is on the marks layer, the panel under it shows its own fill
    let at = |px: &[u8], x: u32, y: u32| {
        let i = ((y * s.w + x) * 4) as usize;
        [px[i], px[i + 1], px[i + 2], px[i + 3]]
    };
    assert_eq!(
        at(&marks, 122, 41),
        [250, 250, 240, 255],
        "the mark is on the marks layer"
    );
    assert_eq!(
        at(&panels, 122, 41),
        [12, 10, 16, 255],
        "the panel shows its fill beneath it"
    );
    assert_eq!(
        at(&marks, 121, 41)[3],
        0,
        "the panel's fill inside the box stays on the panels layer"
    );
    assert_eq!(
        at(&marks, 20, 20)[3],
        0,
        "a panel is not on the marks layer"
    );
    assert_eq!(at(&panels, 3, 3)[3], 0, "the ground is on neither");
    let t = tilt();
    for sway in [(0.0, 0.0), (1.0, -1.0), (-0.7, 0.4)] {
        for focus in [t.depths[0], t.depths[1], t.depths[2]] {
            let v = view(0.0, sway, focus);
            for layer in 0..LAYERS {
                assert_eq!(t.blur(&v, layer), 0.0, "nothing is soft while flat");
            }
            let out = composite(&t, &v, [&ground, &panels, &marks], s.w, s.h);
            let worst = s
                .page
                .iter()
                .zip(&out)
                .map(|(a, b)| a.abs_diff(*b))
                .max()
                .unwrap();
            assert!(
                worst <= 1,
                "flat composite off by {worst} grey levels (sway {sway:?})"
            );
        }
    }
    // and tilted it is not the flat page (the test can fail)
    let tilted = composite(
        &t,
        &view(1.0, (0.0, 0.0), t.depths[1]),
        [&ground, &panels, &marks],
        s.w,
        s.h,
    );
    let moved = s
        .page
        .iter()
        .zip(&tilted)
        .filter(|(a, b)| a.abs_diff(**b) > 8)
        .count();
    assert!(
        moved > 500,
        "a full tilt moves the picture ({moved} channels differ)"
    );
}

#[test]
fn flat_is_the_identity_and_project_and_unproject_are_inverse_at_any_tilt() {
    let t = tilt();
    for (x, y) in [(0.0, 0.0), (W, H), (300.0, 700.0), (W * 0.5, 12.0)] {
        for layer in 0..LAYERS {
            let flat = t.project(&view(0.0, (0.8, -0.3), t.depths[1]), layer, (x, y));
            assert!(
                (flat.0 - x).abs() < 1e-3 && (flat.1 - y).abs() < 1e-3,
                "flat is exact: {flat:?}"
            );
            for p in [0.25, 0.6, 1.0] {
                let v = view(p, (0.5, -0.8), t.depths[2]);
                let s = t.project(&v, layer, (x, y));
                let back = t.unproject(&v, layer, s).expect("on the plane");
                assert!(
                    (back.0 - x).abs() < 0.02 && (back.1 - y).abs() < 0.02,
                    "layer {layer} p {p}: {x},{y} -> {s:?} -> {back:?}"
                );
            }
        }
    }
}

// (2) blur level is monotone in distance from the focus plane.
#[test]
fn blur_level_is_monotone_in_distance_from_the_focus_plane() {
    let t = tilt();
    for p in [0.3, 0.7, 1.0] {
        for focus in [t.depths[0], t.depths[1], t.depths[2], 37.0] {
            let mut last = -1.0f32;
            let mut dist: Vec<f32> = (0..=40).map(|i| i as f32 * 6.0).collect();
            dist.sort_by(f32::total_cmp);
            for d in dist {
                // the same distance in front of and behind the plane blurs the same
                let ahead = t.blur_at(p, focus + d, focus);
                let behind = t.blur_at(p, focus - d, focus);
                assert!((ahead - behind).abs() < 1e-6, "symmetric about the plane");
                assert!(
                    ahead >= last,
                    "monotone: {ahead} after {last} at distance {d}"
                );
                assert!(
                    ahead <= (t.blur_levels - 1) as f32,
                    "within the copies made"
                );
                last = ahead;
            }
            assert_eq!(t.blur_at(p, focus, focus), 0.0, "the focus plane is sharp");
        }
        // the layer on the focus plane is the sharpest of the three
        let v = view(p, (0.0, 0.0), t.depths[1]);
        let b: Vec<f32> = (0..LAYERS).map(|l| t.blur(&v, l)).collect();
        assert!(b[1] < b[0] && b[1] < b[2], "{b:?}");
    }
    // a level picks its two copies and the mix between them
    assert_eq!(blur_mix(0.0), (0, 0, 0.0));
    assert_eq!(blur_mix(1.25), (1, 2, 0.25));
    assert_eq!(blur_mix(2.0), (2, 2, 0.0));
}

// (3) a click at tilt 1 lands on the part the projected point predicts.
#[test]
fn a_click_at_full_tilt_lands_on_the_part_the_projected_point_predicts() {
    let t = tilt();
    // parts on the panels layer (index, box), a live mark on the marks layer above part 1
    let panels = [
        (0usize, (32.0, 96.0, 600.0, 200.0)),
        (1, (656.0, 96.0, 752.0, 360.0)),
        (2, (32.0, 392.0, 600.0, 460.0)),
    ];
    let marks = [(10usize, (700.0, 140.0, 200.0, 80.0))];
    let inside = |b: (f32, f32, f32, f32), p: (f32, f32)| {
        p.0 >= b.0 && p.0 < b.0 + b.2 && p.1 >= b.1 && p.1 < b.1 + b.3
    };
    let hit = |layer: usize, p: (f32, f32)| -> Option<usize> {
        match layer {
            2 => marks.iter().find(|(_, b)| inside(*b, p)).map(|(i, _)| *i),
            1 => panels.iter().find(|(_, b)| inside(*b, p)).map(|(i, _)| *i),
            _ => Some(99),
        }
    };
    for sway in [(0.0, 0.0), (1.0, 1.0), (-1.0, -0.5)] {
        let v = view(1.0, sway, t.depths[1]);
        assert!(
            t.pitch(&v) <= MAX_PITCH_DEG.to_radians(),
            "under 25 degrees"
        );
        for (id, b) in panels {
            // the center and points two units in from each corner
            let targets = [
                (b.0 + b.2 * 0.5, b.1 + b.3 * 0.5),
                (b.0 + 2.0, b.1 + 2.0),
                (b.0 + b.2 - 2.0, b.1 + b.3 - 2.0),
            ];
            for at in targets {
                if marks.iter().any(|(_, m)| inside(*m, at)) {
                    continue;
                }
                let screen = t.project(&v, 1, at);
                let got = t
                    .pick(&v, screen, hit)
                    .expect("something is under every point");
                assert_eq!(got.layer, 1, "{at:?} lands on the panels layer");
                assert_eq!(got.hit, id, "{at:?} (screen {screen:?}) lands on part {id}");
                assert!((got.at.0 - at.0).abs() < 0.05 && (got.at.1 - at.1).abs() < 0.05);
            }
        }
        // the mark, nearer the eye, takes a click over the panel beneath it
        let m = t.project(&v, 2, (800.0, 180.0));
        assert_eq!(t.pick(&v, m, hit).map(|p| (p.layer, p.hit)), Some((2, 10)));
        // a point between parts falls through to the ground
        let gap = t.project(&v, 0, (1000.0, 700.0));
        assert_eq!(t.pick(&v, gap, hit).map(|p| p.layer), Some(0));
    }
}

#[test]
fn the_tilt_never_passes_25_degrees_even_with_the_pointer_at_an_edge() {
    let mut t = tilt();
    t.pitch_deg = 40.0;
    t.sway_deg = 10.0;
    for sy in [-1.0, 0.0, 1.0] {
        let v = view(1.0, (0.0, sy), t.depths[1]);
        assert!(
            t.pitch(&v).to_degrees() < MAX_PITCH_DEG,
            "{}",
            t.pitch(&v).to_degrees()
        );
    }
    let d = tilt();
    assert!(
        d.pitch_deg + d.sway_deg < MAX_PITCH_DEG,
        "the defaults leave room"
    );
}

#[test]
fn strips_tile_a_layer_top_to_bottom_without_gaps() {
    let t = tilt();
    let v = view(0.8, (0.4, -0.2), t.depths[1]);
    let strips = t.strips(&v, 1, 24);
    assert_eq!(strips.len(), 24);
    for pair in strips.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        assert!((a.y + a.h - b.y).abs() < 1e-3, "no gap between bands");
        assert!((a.v1 - b.v0).abs() < 1e-6);
    }
    let first = strips[0];
    let top = t.project(&v, 1, (W * 0.5, 0.0));
    assert!((first.y - top.1).abs() < 1e-3);
    // tipped back: the far (top) bands are narrower than the near ones
    assert!(
        strips[0].w < strips[23].w,
        "{} vs {}",
        strips[0].w,
        strips[23].w
    );
    // flat bands are the page's own rows
    let flat = t.strips(&view(0.0, (0.0, 0.0), 0.0), 1, 4);
    assert!(
        (flat[1].y - H * 0.25).abs() < 1e-3
            && (flat[1].w - W).abs() < 1e-3
            && flat[1].x.abs() < 1e-3
    );
}

#[test]
fn the_spring_lifts_sways_and_lies_flat_exactly_then_asks_no_frames() {
    let t = tilt();
    let mut s = TiltSpring::new(&t, 0.0);
    assert!(!s.needs_frame(0.0), "flat at rest asks nothing");
    assert_eq!(s.pose(0.0).progress, 0.0);
    s.lift(true, 1.0);
    assert!(s.needs_frame(1.05));
    let mid = s.pose(1.12).progress;
    assert!(mid > 0.0 && mid < 1.0, "on its way: {mid}");
    s.point((1.0, -1.0), 1.2);
    let late = 6.0;
    assert!(!s.needs_frame(late), "tilted at rest asks nothing");
    let up = s.pose(late);
    assert_eq!(up.progress, 1.0, "settles exactly lifted");
    assert_eq!(up.sway, (1.0, -1.0));
    // a focus pull to the marks
    s.focus(2, 6.5);
    assert!(s.needs_frame(6.6));
    assert_eq!(s.pose(12.0).focus, t.depths[2]);
    // let go: it lies flat exactly
    s.lift(false, 12.0);
    let v = s.pose(12.05);
    assert!(v.progress < 1.0 && v.progress > 0.0);
    assert!(!s.needs_frame(18.0));
    assert_eq!(s.pose(18.0).progress, 0.0, "flat exactly");
    assert!(s.is_flat(18.0));
}

#[test]
fn a_blurred_copy_keeps_its_colour_where_it_is_solid_and_softens_an_edge() {
    let (w, h) = (16u32, 4u32);
    let mut px = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 8..w {
            let i = ((y * w + x) * 4) as usize;
            px[i..i + 4].copy_from_slice(&[200, 100, 50, 255]);
        }
    }
    let b = blur_rgba(&px, w, h, 2);
    let at = |x: u32| &b[((w + x) * 4) as usize..((w + x) * 4 + 4) as usize];
    assert_eq!(at(14), &[200, 100, 50, 255], "solid inside");
    assert_eq!(at(2)[3], 0, "empty far outside");
    // the edge softens in alpha, and its color stays the color (no dark fringe from the transparent side)
    let e = at(7);
    assert!(e[3] > 0 && e[3] < 255, "{e:?}");
    assert!(e[0].abs_diff(200) <= 2 && e[1].abs_diff(100) <= 2, "{e:?}");
    assert_eq!(blur_rgba(&px, w, h, 0), px, "radius 0 is the picture");
}

/// Device pixels per page unit for the magic page's 1280 x 800 window at a 2x display: the finest a host draws it.
const DEVICE_PER_UNIT: f32 = 2.0 * 1280.0 / W;

fn poses() -> Vec<TiltPose> {
    let mut out = Vec::new();
    for progress in [0.0, 0.35, 1.0] {
        for sway in [(0.0, 0.0), (1.0, 1.0), (-1.0, -1.0), (0.6, -0.8)] {
            out.push(view(progress, sway, 70.0));
        }
    }
    out
}

/// Where the straight line through `a` and `b` crosses the row `y`.
fn x_at(a: (f32, f32), b: (f32, f32), y: f32) -> f32 {
    a.0 + (b.0 - a.0) * (y - a.1) / (b.1 - a.1)
}

#[test]
fn a_layer_quad_matches_the_strips_outline_to_a_quarter_pixel() {
    // the strips are the quad sampled at each strip's middle row: there a strip's sides are the quad's sides, and
    // the stack's top and bottom are the quad's; 128 strips as the page draws them
    let t = tilt();
    let tol = 0.25 / DEVICE_PER_UNIT;
    let mut worst = 0.0f32;
    for pose in poses() {
        for layer in 0..LAYERS {
            let [tl, tr, br, bl] = t.corners(&pose, layer);
            let strips = t.strips(&pose, layer, 128);
            let (first, last) = (strips[0], strips[strips.len() - 1]);
            worst = worst
                .max((first.y - tl.1).abs())
                .max((first.y - tr.1).abs())
                .max((last.y + last.h - bl.1).abs())
                .max((last.y + last.h - br.1).abs());
            for s in &strips {
                let mid = s.y + s.h * 0.5;
                worst = worst
                    .max((x_at(tl, bl, mid) - s.x).abs())
                    .max((x_at(tr, br, mid) - (s.x + s.w)).abs());
            }
        }
    }
    assert!(
        worst <= tol,
        "the quad and the strips part by {worst} units ({} device px)",
        worst * DEVICE_PER_UNIT
    );
}

#[test]
fn the_homography_is_project_and_its_inverse_is_unproject() {
    let t = tilt();
    for pose in poses() {
        for layer in 0..LAYERS {
            let m = t.homography(&pose, layer);
            let back = m
                .inverse()
                .expect("a tilt under 25 degrees is never edge-on");
            let corners = t.corners(&pose, layer);
            let page = [(0.0, 0.0), (W, 0.0), (W, H), (0.0, H)];
            for (c, p) in corners.iter().zip(page) {
                let want = t.project(&pose, layer, p);
                assert!((c.0 - want.0).abs() < 1e-3 && (c.1 - want.1).abs() < 1e-3);
            }
            for i in 0..=8 {
                for j in 0..=8 {
                    let p = (W * i as f32 / 8.0, H * j as f32 / 8.0);
                    let want = t.project(&pose, layer, p);
                    let got = m.apply(p).expect("on the page");
                    assert!(
                        (got.0 - want.0).abs() < 2e-3 && (got.1 - want.1).abs() < 2e-3,
                        "{pose:?} layer {layer}: {got:?} not {want:?}"
                    );
                    let un = t.unproject(&pose, layer, want).expect("on screen");
                    let inv = back.apply(want).expect("on screen");
                    assert!(
                        (inv.0 - un.0).abs() < 5e-3 && (inv.1 - un.1).abs() < 5e-3,
                        "{pose:?} layer {layer}: {inv:?} not {un:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn homographies_compose_and_an_affine_one_scales_then_shifts() {
    let a = Homography::affine((2.0, 3.0), (5.0, -1.0));
    assert_eq!(a.apply((1.0, 1.0)), Some((7.0, 2.0)));
    let t = tilt();
    let pose = view(1.0, (0.4, 0.3), 70.0);
    let m = t.homography(&pose, 2);
    let both = m.after(&a);
    let p = (100.0, 40.0);
    let want = m.apply(a.apply(p).expect("finite")).expect("finite");
    let got = both.apply(p).expect("finite");
    assert!((got.0 - want.0).abs() < 1e-2 && (got.1 - want.1).abs() < 1e-2);
    let id = m
        .after(&m.inverse().expect("invertible"))
        .apply(p)
        .expect("finite");
    assert!((id.0 - p.0).abs() < 1e-2 && (id.1 - p.1).abs() < 1e-2);
    assert_eq!(Homography::IDENTITY.apply(p), Some(p));
}

#[test]
fn a_half_size_picture_keeps_the_colour_beside_a_clear_pixel() {
    // two red pixels over two clear ones, then a flat 2 x 2 of gray; an odd last column is left out
    let (red, clear, grey) = ([200, 10, 10, 255], [0, 0, 0, 0], [90, 90, 90, 255]);
    let px = [red, red, grey, grey, red, clear, clear, grey, grey, red].concat();
    let (half, w, h) = half_size(&px, 5, 2);
    assert_eq!((w, h), (2, 1));
    assert_eq!(half, [[200, 10, 10, 128], [90, 90, 90, 255]].concat());
}

#[test]
fn a_map_into_small_units_has_an_inverse_and_a_flattened_one_has_none() {
    // the screen to a share of the page and back: the determinant is near 1e-17
    let m = tilt().homography(&view(1.0, (0.4, 0.3), 70.0), 1);
    let to_share =
        Homography::affine((1.0 / W, 1.0 / H), (0.0, 0.0)).after(&m.inverse().expect("invertible"));
    let back = to_share.inverse().expect("small, not singular");
    let (got, want) = (back.apply((0.25, 0.75)), m.apply((W * 0.25, H * 0.75)));
    let (got, want) = (got.expect("finite"), want.expect("finite"));
    assert!(
        (got.0 - want.0).abs() < 0.05 && (got.1 - want.1).abs() < 0.05,
        "{got:?} {want:?}"
    );
    // a plane seen edge-on: every point on one line
    assert!(Homography::affine((2.0, 0.0), (5.0, 1.0))
        .inverse()
        .is_none());
    let line = Homography([1.0, 2.0, 3.0, 2.0, 4.0, 6.0, 0.0, 0.0, 1.0]);
    assert!(line.inverse().is_none());
}
