//! The glass slab's three rules: its glints are a pure function of the seed and the tilt; the page under its face keeps
//! a contrast over [`TEXT_FLOOR`] at every tilt and every moment of the sweep; the sweep runs once and then asks for no
//! frame.

use super::*;

/// A callout card's size, design units.
const CARD: (f32, f32) = (168.0, 44.0);

/// Light bone type on the dark page (the lit skin), and ink on paper (the plain skin), sRGB.
const BONE_ON_DARK: ([f32; 3], [f32; 3]) = ([0.92, 0.90, 0.85], [0.035, 0.04, 0.055]);
const INK_ON_PAPER: ([f32; 3], [f32; 3]) = ([0.11, 0.12, 0.14], [0.96, 0.95, 0.93]);

fn tilts() -> Vec<Facing> {
    let mut out = Vec::new();
    for i in 0..=16 {
        for j in 0..=8 {
            out.push(Facing {
                yaw: -1.6 + 3.2 * i as f32 / 16.0,
                pitch: -0.8 + 1.6 * j as f32 / 8.0,
            });
        }
    }
    out
}

#[test]
fn glints_are_the_same_for_the_same_seed_and_tilt() {
    let spec = GlassSpec::CARD;
    let mut lit_somewhere = 0;
    for t in tilts() {
        let a = glints(CARD.0, CARD.1, t, &spec);
        let b = glints(CARD.0, CARD.1, t, &spec);
        assert_eq!(a, b, "the same seed and tilt give the same glints at {t:?}");
        for g in &a {
            assert!(
                g.at.0 >= 0.0 && g.at.0 <= CARD.0 && g.at.1 >= 0.0 && g.at.1 <= CARD.1,
                "a glint sits on the slab: {g:?}"
            );
            assert!(g.strength > 0.0 && g.strength <= 1.0, "{g:?}");
        }
        lit_somewhere += usize::from(!a.is_empty());
    }
    assert!(
        lit_somewhere * 2 > tilts().len(),
        "most tilts light a glint: {lit_somewhere} of {}",
        tilts().len()
    );
    // they twinkle as the slab turns: a small turn changes which glints are lit or how strongly
    let a = glints(
        CARD.0,
        CARD.1,
        Facing {
            yaw: 0.2,
            pitch: 0.1,
        },
        &spec,
    );
    let b = glints(
        CARD.0,
        CARD.1,
        Facing {
            yaw: 0.28,
            pitch: 0.1,
        },
        &spec,
    );
    assert_ne!(a, b, "a turn of 0.08 rad changes the glints");
    // and another seed puts them elsewhere
    let other = GlassSpec {
        seed: spec.seed ^ 0x9e37_79b9,
        ..spec
    };
    let sites = |s: &GlassSpec| -> Vec<(f32, f32)> {
        tilts()
            .iter()
            .flat_map(|t| glints(CARD.0, CARD.1, *t, s))
            .map(|g| g.at)
            .collect()
    };
    assert_ne!(sites(&spec), sites(&other), "the seed moves the glints");
}

#[test]
fn the_page_under_the_face_keeps_its_contrast_at_every_tilt_and_sweep() {
    let spec = GlassSpec::CARD;
    for (name, (text, ground)) in [
        ("bone on dark", BONE_ON_DARK),
        ("ink on paper", INK_ON_PAPER),
    ] {
        let bare = contrast(text, ground);
        assert!(bare > 9.0, "{name} reads well bare: {bare}");
        let mut worst = f32::MAX;
        for t in tilts() {
            for s in [
                None,
                Some(0.0),
                Some(0.25),
                Some(0.5),
                Some(0.75),
                Some(0.99),
            ] {
                let c = contrast(face_over(text, t, s, &spec), face_over(ground, t, s, &spec));
                worst = worst.min(c);
                assert!(
                    c >= TEXT_FLOOR,
                    "{name} under the glass at {t:?} sweep {s:?}: {c:.2} < {TEXT_FLOOR}"
                );
            }
        }
        // the face is clear glass, not a sheet of white: it shows, but costs less than half the contrast
        assert!(
            worst < bare,
            "{name}: the glass shows on the face ({worst} vs {bare})"
        );
        assert!(
            worst > bare * 0.4,
            "{name}: the face stays clear ({worst} vs {bare})"
        );
    }
    // the face's marks are what face_over composites: the face facet is under the cap at every tilt and sweep
    for t in tilts() {
        for s in [None, Some(0.5)] {
            let m = marks(CARD.0, CARD.1, t, s, &spec);
            assert!(m.face.rgba[3] <= FACE_CAP + 1e-6, "{:?}", m.face);
            let streak: f32 = m.streak.iter().map(|f| f.rgba[3]).sum();
            for b in &m.band {
                assert!(
                    m.face.rgba[3] + streak + b.rgba[3] <= FACE_CAP + 1e-6,
                    "face {:?} band {b:?}",
                    m.face
                );
            }
        }
    }
}

#[test]
fn the_sweep_runs_once_then_asks_for_no_frame() {
    let sweep = LightSweep { start: 10.0 };
    assert!(
        sweep.needs_frame(9.5),
        "waiting to start, it asks for frames"
    );
    assert_eq!(sweep.progress(9.5), None);
    let mut last = -1.0;
    let mut steps = 0;
    let mut t = 10.0;
    while t < 10.0 + SWEEP_SECS {
        let p = sweep.progress(t).expect("running");
        assert!(
            p > last && (0.0..1.0).contains(&p),
            "it moves down once: {p} after {last}"
        );
        assert!(sweep.needs_frame(t));
        last = p;
        steps += 1;
        t += 1.0 / 60.0;
    }
    assert!(steps >= 40, "it takes a moment to cross: {steps} frames");
    for k in 0..600 {
        let t = 10.0 + SWEEP_SECS + k as f64 * 0.5;
        assert_eq!(sweep.progress(t), None, "done at {t}");
        assert!(!sweep.needs_frame(t), "asks for no frame at {t}");
    }
    // the band is drawn only while it runs
    let spec = GlassSpec::CARD;
    assert!(!marks(CARD.0, CARD.1, Facing::FLAT, Some(0.5), &spec)
        .band
        .is_empty());
    assert!(marks(CARD.0, CARD.1, Facing::FLAT, None, &spec)
        .band
        .is_empty());
}

#[test]
fn the_tilt_changes_the_colours_and_the_edges_are_a_spectrum() {
    let spec = GlassSpec::CARD;
    let a = marks(CARD.0, CARD.1, Facing::FLAT, None, &spec);
    let b = marks(
        CARD.0,
        CARD.1,
        Facing {
            yaw: 0.9,
            pitch: -0.3,
        },
        None,
        &spec,
    );
    assert_eq!(a.bevel.len(), b.bevel.len());
    let moved = a
        .bevel
        .iter()
        .zip(&b.bevel)
        .filter(|(x, y)| x.rgba != y.rgba)
        .count();
    assert!(
        moved * 2 > a.bevel.len(),
        "a turn relights most of the bevel: {moved}"
    );
    // the edge carries several hues, not one
    let hues: std::collections::BTreeSet<u32> = a
        .edge
        .iter()
        .map(|e| {
            let [r, g, b, _] = e.rgba;
            ((g - b)
                .atan2(r - 0.5 * (g + b))
                .to_degrees()
                .rem_euclid(360.0)
                / 30.0) as u32
        })
        .collect();
    assert!(hues.len() >= 3, "the edge is a spectrum: {hues:?}");
    // everything sits on the slab
    for f in a.bevel.iter().chain(&a.edge).chain([&a.face]) {
        for (x, y) in f.quad {
            assert!(
                (-1e-3..=CARD.0 + 1e-3).contains(&x) && (-1e-3..=CARD.1 + 1e-3).contains(&y),
                "{f:?}"
            );
        }
    }
}
