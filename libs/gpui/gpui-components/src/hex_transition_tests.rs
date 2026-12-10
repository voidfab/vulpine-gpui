use super::*;
use crate::hex_grit::{self, Grain, Livery, EMBER, INDUSTRIAL};

fn layout() -> Layout {
    Layout::new(Orientation::Pointy, 20.0, (0.0, 0.0))
}

fn plan(algorithm: Algorithm) -> Plan {
    Plan::for_pane(layout(), 640.0, 400.0, algorithm, &Params::default())
}

fn style(look: Grain) -> Livery {
    Livery {
        look,
        palette: INDUSTRIAL,
        font: "Menlo",
    }
}

/// Runs `t` toward `dir` in 60 fps steps for `frames` frames.
fn run(t: &mut Transition, dir: Direction, frames: usize) {
    t.run(dir);
    for _ in 0..frames {
        t.step(1.0 / 60.0);
    }
}

#[test]
fn every_word_reads_back() {
    for d in Direction::ALL {
        assert_eq!(Direction::from_key(d.key()), Some(d));
        assert_eq!(d.flip().flip(), d);
    }
    for e in Ease::ALL {
        assert_eq!(Ease::from_key(e.key()), Some(e));
        assert_eq!(e.apply(0.0), 0.0, "{e:?}");
        assert!((e.apply(1.0) - 1.0).abs() < 1e-6, "{e:?}");
    }
    for l in Grain::ALL {
        assert_eq!(Grain::from_key(l.key()), Some(l));
    }
    for p in hex_grit::PALETTES {
        assert_eq!(hex_grit::palette(p.key), Some(p));
    }
}

#[test]
fn a_reveal_runs_its_duration_at_60_fps_and_then_rests() {
    let mut t = Transition::new(DURATION_S, Ease::InOutCubic, false);
    assert!(!t.moving(), "a new transition rests");
    t.run(Direction::Reveal);
    let mut frames = 0;
    while t.step(1.0 / 60.0) {
        frames += 1;
        assert!(frames < 100, "never stops");
    }
    // 0.8 s at 60 fps: 48 steps (the last one lands and rests).
    assert_eq!(frames + 1, 48);
    assert_eq!(t.progress(), 1.0);
    assert!(!t.step(1.0 / 60.0), "at rest it asks for nothing");
}

#[test]
fn a_hide_mid_flight_runs_the_same_cells_back() {
    let p = plan(Algorithm::Eikonal);
    let mut t = Transition::new(DURATION_S, Ease::InOutCubic, false);
    run(&mut t, Direction::Reveal, 20);
    let at_20 = p.frame(&t, None);
    let clock = t.clock();
    run(&mut t, Direction::Hide, 5);
    assert!(t.clock() < clock, "the clock turned back");
    run(&mut t, Direction::Reveal, 5);
    // Back where it was: the same cells in the same stages.
    assert!((t.clock() - clock).abs() < 1e-5);
    let again = p.frame(&t, None);
    assert_eq!(at_20.incoming, again.incoming);
    assert_eq!(at_20.boundary, again.boundary);
    t.reverse();
    assert_eq!(t.direction(), Direction::Hide);
}

#[test]
fn cells_pass_through_every_stage_in_order_without_popping() {
    let p = plan(Algorithm::Flow);
    let mut t = Transition::new(DURATION_S, Ease::Linear, false);
    t.run(Direction::Reveal);
    let rank = |s: Stage| match s {
        Stage::Out => 0,
        Stage::Lattice(_) => 1,
        Stage::Hatch(_) => 2,
        Stage::Lock(_) => 3,
        Stage::In => 4,
    };
    let mut last = vec![0; p.cells().len()];
    let mut seen = vec![[false; 5]; p.cells().len()];
    // Fine steps (240 fps) so a cell's 200 ms passage is sampled in every stage.
    for _ in 0..=200 {
        let progress = t.progress();
        for i in 0..p.cells().len() {
            let r = rank(Stage::of(p.phase(i, progress)));
            assert!(r >= last[i], "a cell went back during a reveal");
            last[i] = r;
            seen[i][r] = true;
        }
        t.step(1.0 / 240.0);
    }
    assert!(
        seen.iter().all(|s| s.iter().all(|v| *v)),
        "every cell passes every stage"
    );
}

#[test]
fn the_rest_frames_are_one_layer_and_mid_flight_has_a_boundary() {
    let p = plan(Algorithm::Infection);
    let mut t = Transition::new(DURATION_S, Ease::InOutCubic, false);
    let out = p.frame(&t, None);
    assert!(out.all_out() && !out.moving && out.runs.is_empty());
    run(&mut t, Direction::Reveal, 21);
    let mid = p.frame(&t, None);
    assert!(!mid.all_in() && !mid.all_out());
    assert!(!mid.boundary.is_empty() && !mid.runs.is_empty() && mid.front.is_some());
    run(&mut t, Direction::Reveal, 60);
    let done = p.frame(&t, None);
    assert!(done.all_in() && !done.moving);
}

#[test]
fn runs_cover_exactly_the_incoming_cells_row_by_row() {
    let p = plan(Algorithm::Percolation);
    let mut t = Transition::new(DURATION_S, Ease::InOutCubic, false);
    run(&mut t, Direction::Reveal, 24);
    let f = p.frame(&t, None);
    let l = p.layout();
    // Every incoming cell's center is inside exactly one run; no outgoing cell's center is inside any.
    let inside = |(x, y): (f32, f32)| {
        f.runs
            .iter()
            .filter(|(rx, ry, rw, rh)| x > *rx && x < rx + rw && y > *ry && y < ry + rh)
            .count()
    };
    for c in p.cells() {
        let n = inside(l.center(*c));
        if f.incoming.contains(c) {
            assert_eq!(n, 1, "{c:?}");
        } else {
            assert_eq!(n, 0, "{c:?}");
        }
    }
    // One run per row run: fewer runs than cells once cells cluster.
    assert!(f.runs.len() < f.incoming.len());
}

#[test]
fn the_front_readout_holds_its_cell_while_it_stays_on_the_boundary() {
    let p = plan(Algorithm::Eikonal);
    let mut t = Transition::new(DURATION_S, Ease::InOutCubic, false);
    run(&mut t, Direction::Reveal, 18);
    let f1 = p.frame(&t, None);
    let anchor = f1.front.expect("an anchor");
    t.step(1.0 / 240.0);
    let f2 = p.frame(&t, Some(anchor));
    if f2.boundary.iter().any(|b| b.hex == anchor) {
        assert_eq!(f2.front, Some(anchor));
    }
}

#[test]
fn reduce_motion_is_a_short_crossfade_with_no_cells() {
    let p = plan(Algorithm::Eikonal);
    let mut t = Transition::new(DURATION_S, Ease::InOutCubic, true);
    t.run(Direction::Reveal);
    let mut frames = 1;
    while t.step(1.0 / 60.0) {
        frames += 1;
    }
    assert!(frames <= 8, "the crossfade is {frames} frames");
    let f = p.frame(&t, None);
    assert_eq!(f.mode, Rendition::Crossfade(1.0));
    assert!(f.boundary.is_empty() && f.incoming.is_empty());
    assert!(hex_grit::boundary(&f, p.layout(), &style(Grain::Grit))
        .fills
        .is_empty());
}

#[test]
fn the_nanoswarm_flickers_early_and_settles_late() {
    let mut differs = 0;
    for h in 0..200u32 {
        for k in 1..10 {
            let phase = k as f32 * 0.07;
            if flicker(phase, h) != Stage::of(phase) {
                differs += 1;
            }
        }
        assert_eq!(flicker(0.9, h), Stage::of(0.9));
        assert_eq!(flicker(0.0, h), Stage::Out);
    }
    assert!(differs > 100, "only {differs} flickers");
}

#[test]
fn grit_marks_sit_on_the_boundary_only_and_cost_more_than_plain() {
    let p = plan(Algorithm::Eikonal);
    let mut t = Transition::new(DURATION_S, Ease::InOutCubic, false);
    run(&mut t, Direction::Reveal, 21);
    let f = p.frame(&t, None);
    let grit = hex_grit::boundary(&f, p.layout(), &style(Grain::Grit));
    let plain = hex_grit::boundary(&f, p.layout(), &style(Grain::Plain));
    assert!(grit.triangles() > plain.triangles());
    // Every grit mark lies within a boundary cell's reach (no effect on settled or untouched cells).
    let l = p.layout();
    let reach = l.size.0 * 1.2;
    for (_, tris) in grit.fills.values() {
        for tri in tris {
            let (x, y) = tri[0];
            let near = f.boundary.iter().any(|b| {
                let (cx, cy) = l.center(b.hex);
                (x - cx).hypot(y - cy) <= reach
            });
            assert!(near, "a mark at {x},{y} sits off the boundary");
        }
    }
    // At rest there is nothing on the cells.
    run(&mut t, Direction::Reveal, 60);
    let rest = p.frame(&t, None);
    assert!(hex_grit::boundary(&rest, l, &style(Grain::Grit))
        .fills
        .is_empty());
}

#[test]
fn the_overlay_shows_chevrons_and_the_readout_only_while_moving() {
    let p = plan(Algorithm::Scan);
    let size = (640.0, 400.0);
    let mut t = Transition::new(DURATION_S, Ease::InOutCubic, false);
    let rest = p.frame(&t, None);
    let still = hex_grit::overlay(&rest, p.layout(), size, &style(Grain::Grit), "HX");
    assert_eq!(still.readouts.len(), 1, "only the plate at rest");
    assert!(still.readouts[0].text.ends_with("STANDBY"));
    run(&mut t, Direction::Reveal, 21);
    let moving = p.frame(&t, None);
    let o = hex_grit::overlay(&moving, p.layout(), size, &style(Grain::Grit), "HX");
    assert_eq!(o.readouts.len(), 3, "the plate and the two readout lines");
    assert!(o.readouts.iter().any(|r| r.text.starts_with("GRD Q")));
    assert!(
        o.readouts.iter().any(|r| r.text.contains("REVEAL")),
        "the plate says where it is going"
    );
    assert!(o.tris.triangles() > still.tris.triangles());
    let plain = hex_grit::overlay(&moving, p.layout(), size, &style(Grain::Plain), "HX");
    assert!(plain.readouts.is_empty() && plain.tris.fills.is_empty());
    assert_ne!(EMBER, INDUSTRIAL);
}

#[test]
fn hatch_stripes_stay_inside_their_cell() {
    let l = layout();
    let mut tris = Tris::default();
    hex_grit::hatch(&mut tris, &l, Hex::new(2, 1), 8.0, 3.0, 0.4, EMBER.edge);
    assert!(tris.triangles() > 4);
    let (cx, cy) = l.center(Hex::new(2, 1));
    for (_, ts) in tris.fills.values() {
        for t in ts {
            for (x, y) in t {
                assert!((x - cx).hypot(y - cy) <= l.size.0 + 1e-3);
            }
        }
    }
}
