use super::*;

const W: f32 = 1440.0;
const H: f32 = 900.0;

fn cam() -> MacroCam {
    MacroCam::new((W, H))
}

/// Boxes all over the page: its corners, its edges, its middle, small and large.
fn targets() -> Vec<[f32; 4]> {
    let mut out = vec![];
    for i in 0..=6 {
        for j in 0..=6 {
            for (w, h) in [(24.0, 16.0), (240.0, 136.0), (600.0, 460.0)] {
                out.push([(W - w) * i as f32 / 6.0, (H - h) * j as f32 / 6.0, w, h]);
            }
        }
    }
    out
}

fn close_on(cam: &MacroCam, t: [f32; 4], drift: f32) -> MacroPose {
    MacroPose {
        progress: 1.0,
        aim: cam.aim(t),
        focus: t[1] + t[3] * 0.5,
        drift,
    }
}

fn near(a: (f32, f32), b: (f32, f32), by: f32) -> bool {
    (a.0 - b.0).abs() <= by && (a.1 - b.1).abs() <= by
}

#[test]
fn at_progress_zero_the_pose_is_the_flat_view_and_every_row_is_sharp() {
    let cam = cam();
    for t in targets() {
        let pose = MacroPose {
            progress: 0.0,
            ..close_on(&cam, t, 1.0)
        };
        for p in [(0.0, 0.0), (W, 0.0), (W, H), (0.0, H), (700.0, 333.0)] {
            assert!(
                near(cam.project(&pose, p), p, 1e-3),
                "{p:?} stays put, target {t:?}"
            );
        }
        for r in cam.rows(&pose, 256) {
            assert_eq!((r.level, r.shade), (0.0, 1.0));
        }
        for row in [0.0, 450.0, 899.0] {
            assert!((cam.zoom(&pose, row) - 1.0).abs() < 1e-6);
        }
    }
}

#[test]
fn blur_never_falls_with_the_distance_from_the_focus_row() {
    let cam = cam();
    for progress in [0.2, 0.7, 1.0] {
        let pose = MacroPose {
            progress,
            ..close_on(&cam, [912.0, 92.0, 240.0, 136.0], 0.0)
        };
        let mut last = [0.0f32; 2];
        for d in 0..1400 {
            let d = d as f32;
            for (side, sign) in [-1.0f32, 1.0].into_iter().enumerate() {
                let level = cam.level(&pose, pose.focus + sign * d);
                assert!(level >= last[side], "{d} units off, {progress}");
                if d <= cam.band {
                    assert_eq!(level, 0.0, "the band is sharp");
                }
                last[side] = level;
            }
            assert_eq!(last[0], last[1], "the same nearer and farther");
        }
        assert!(last[0] <= (SOFT_LEVELS - 1) as f32);
    }
    let pose = close_on(&cam, [912.0, 92.0, 240.0, 136.0], 0.0);
    assert_eq!(cam.level(&pose, pose.focus + 700.0), 5.0, "soft far off");
    // the shader's table is these same numbers
    let rows = cam.rows(&pose, 256);
    for (i, r) in rows.iter().enumerate() {
        let t = i as f32 / 255.0;
        let row = (ROW_SPAN.0 + (ROW_SPAN.1 - ROW_SPAN.0) * t) * H;
        assert_eq!(
            (r.level, r.shade),
            (cam.level(&pose, row), cam.shade(&pose, row))
        );
    }
}

#[test]
fn a_target_anywhere_on_the_page_lands_in_the_middle_third() {
    let cam = cam();
    for t in targets() {
        for drift in [-1.0, 0.0, 1.0] {
            let pose = close_on(&cam, t, drift);
            let at = cam.project(&pose, (t[0] + t[2] * 0.5, t[1] + t[3] * 0.5));
            assert!(
                at.0 > W / 3.0 && at.0 < W * 2.0 / 3.0 && at.1 > H / 3.0 && at.1 < H * 2.0 / 3.0,
                "target {t:?} lands at {at:?}, drift {drift}"
            );
        }
    }
}

/// Steps `s` from `now` until it asks no frame; when that was.
fn rest(s: &MacroSpring, mut now: f64) -> f64 {
    let end = now + 12.0;
    while s.needs_frame(now) {
        now += 1.0 / 120.0;
        assert!(now < end, "comes to rest");
    }
    now
}

#[test]
fn it_rests_flat_and_close_and_asks_no_frame_there() {
    let cam = cam();
    let mut s = MacroSpring::new(&cam, 0.0);
    assert!(!s.needs_frame(0.0) && s.is_flat(0.0));
    let t = [912.0, 92.0, 240.0, 136.0];
    s.go(&cam, t, 160.0, 1.0);
    assert!(s.needs_frame(1.01) && s.is_close());
    let close = rest(&s, 1.0);
    for dt in [0.0, 1.0, 60.0] {
        assert!(!s.needs_frame(close + dt));
        assert_eq!(s.pose(close + dt), close_on(&cam, t, 1.0));
    }
    s.back(close + 60.0);
    let flat = rest(&s, close + 60.0);
    assert!(s.is_flat(flat) && !s.needs_frame(flat + 5.0));
    assert_eq!(s.pose(flat).progress, 0.0);

    // with the drift at 0 it rests as soon as the glide lands
    let still = MacroCam { drift: 0.0, ..cam };
    let mut s = MacroSpring::new(&still, 0.0);
    s.go(&still, t, 160.0, 0.0);
    let early = rest(&s, 0.0);
    assert!(
        early < close - 1.0,
        "no drift: {early:.2} s, with it {:.2}",
        close - 1.0
    );
}

#[test]
fn no_row_in_the_window_is_ever_drawn_past_the_cap() {
    let cam = cam();
    let mut most = 0.0f32;
    for t in targets() {
        for i in 0..=20 {
            let pose = MacroPose {
                progress: i as f32 / 20.0,
                ..close_on(&cam, t, 0.0)
            };
            for at in [(0.0, H), (W, H), (0.0, 0.0), (W, 0.0), (W * 0.5, H)] {
                let row = cam.unproject(&pose, at).expect("the page's plane").1;
                most = most.max(cam.zoom(&pose, row));
            }
        }
    }
    assert!(most <= cam.max_zoom, "a row at {most}x its read size");
    assert!(
        most > cam.max_zoom * 0.95,
        "as close as the cap allows: {most}"
    );
}

#[test]
fn the_matrix_is_project_and_unproject_is_its_inverse() {
    let cam = cam();
    for progress in [0.0, 0.3, 1.0] {
        let pose = MacroPose {
            progress,
            ..close_on(&cam, [32.0, 392.0, 600.0, 460.0], 0.6)
        };
        let m = cam.homography(&pose);
        for p in [(0.0, 0.0), (300.0, 600.0), (1100.0, 200.0), (1440.0, 700.0)] {
            let s = cam.project(&pose, p);
            assert!(
                near(m.apply(p).expect("finite"), s, 0.05),
                "{p:?} at {progress}"
            );
            assert!(near(cam.unproject(&pose, s).expect("on the page"), p, 0.05));
        }
    }
}

#[test]
fn a_second_pick_and_a_change_of_mind_never_jump() {
    let cam = cam();
    let mut s = MacroSpring::new(&cam, 0.0);
    let (a, b) = ([912.0, 92.0, 240.0, 136.0], [32.0, 392.0, 600.0, 460.0]);
    s.go(&cam, a, 160.0, 0.0);
    // mid-glide to another part, mid-way back, and down again
    for (at, act) in [(0.4, 0), (1.1, 1), (1.4, 0), (4.0, 1)] {
        let p = (700.0, 300.0);
        let before = cam.project(&s.pose(at - 1e-4), p);
        match act {
            0 => s.go(&cam, b, 600.0, at),
            _ => s.back(at),
        }
        let after = cam.project(&s.pose(at + 1e-4), p);
        assert!(near(before, after, 1.5), "{before:?} to {after:?} at {at}");
    }
}

#[test]
fn a_cut_lands_at_once() {
    let cam = cam();
    let mut s = MacroSpring::new(&cam, 0.0);
    let t = [656.0, 244.0, 752.0, 232.0];
    s.go(&cam, t, 360.0, 0.0);
    s.cut(0.0);
    assert!(!s.needs_frame(0.0));
    assert_eq!(s.pose(0.0), close_on(&cam, t, 1.0));
    s.back(1.0);
    s.cut(1.0);
    assert!(s.is_flat(1.0) && !s.needs_frame(1.0));
}

#[test]
fn a_bright_dot_goes_soft_as_a_round_spot_that_keeps_its_light() {
    let (w, h) = (64u32, 64u32);
    let mut px = [0u8, 0, 0, 255].repeat((w * h) as usize);
    // a 2 x 2 white dot in the middle
    for (x, y) in [(32, 32), (33, 32), (32, 33), (33, 33)] {
        let i = ((y * w + x) * 4) as usize;
        px[i..i + 3].fill(255);
    }
    let copies = defocus(&px, w, h, &[0.0, 3.0, 10.0]);
    assert_eq!(copies[0].px, px, "radius 0 is the picture");
    assert_eq!(
        (copies[1].w, copies[2].w),
        (32, 16),
        "soft copies are smaller"
    );
    let light = |c: &SoftCopy| -> f64 {
        let area = f64::from(w * h) / f64::from(c.w * c.h);
        c.px.as_chunks::<4>()
            .0
            .iter()
            .map(|p| f64::from(p[0]).powi(2))
            .sum::<f64>()
            * area
    };
    let whole = light(&copies[0]);
    for c in &copies[1..] {
        assert!((light(c) / whole - 1.0).abs() < 0.08, "keeps its light");
        assert!(c.px.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
    }
    // a spot, not a peak: its middle and a point well inside its rim are as bright as each other
    let at = |c: &SoftCopy, x: u32, y: u32| c.px[((y * c.w + x) * 4) as usize];
    assert_eq!(at(&copies[1], 16, 16), at(&copies[1], 17, 16));
    assert!(at(&copies[1], 16, 16) > 0 && at(&copies[1], 20, 16) == 0);
}

#[test]
fn an_even_picture_stays_even() {
    let px = [37u8, 140, 201, 255].repeat(80 * 50);
    for c in defocus(&px, 80, 50, &[0.0, 1.5, 4.0, 11.0]) {
        assert!(c
            .px
            .as_chunks::<4>()
            .0
            .iter()
            .all(|p| *p == [37, 140, 201, 255]));
    }
}
