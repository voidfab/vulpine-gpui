//! Ours: the styled thinking orbs. The dot matrix never moves a dot; a leg change flows where the classic look cuts;
//! the voice swells the dots and eases; a tool call launches a spark and lands it with a ring; a styled orb folds away
//! and then asks nothing; Reduce Motion is one still; the states have plain names; the palette runs far to near and
//! only hot marks take the accent; the chase has a hot nose and a pale tip.

use super::opts::K;
use super::raster::Canvas;
use super::*;

const DT: f32 = 1.0 / 30.0;
const STYLED: [Stipple; 2] = [Stipple::Matrix, Stipple::Loose];
/// Blue far to near, one orange accent (a host's brand; any four colours would do).
const PALETTE: DepthColors = DepthColors {
    far: [0.04, 0.25, 0.58],
    body: [0.16, 0.81, 0.99],
    near: [0.84, 0.95, 0.99],
    accent: [1.0, 0.48, 0.24],
};

/// Tick `seconds` at 30 frames a second; the frames the orb asked for.
fn run(orb: &mut ThinkingOrb, seconds: f32, scale: f32) -> usize {
    (0..(seconds * 30.0).round() as usize)
        .filter(|_| orb.tick(DT, scale) == Next::Frame)
        .count()
}

fn picture(orb: &ThinkingOrb, size: usize, scale: f32) -> Canvas {
    let px = (size as f32 * scale) as usize;
    let mut canvas = Canvas::new(px, px);
    canvas.draw_marks(orb.marks(), &PALETTE, 0.0, 0.0, scale);
    canvas
}

fn styled(size: f32, look: Stipple, state: ThinkingState) -> ThinkingOrb {
    let mut orb = ThinkingOrb::styled(size, look);
    orb.set_state(Some(state));
    orb
}

/// The first test: in the lattice looks every mark sits on one of the lattice's cells, the cells are on device
/// pixels, and no mark is under the sub-pixel floor, at every size, at 1x and 2x, in motion.
#[test]
fn the_dot_matrix_never_moves_a_dot() {
    for size in [20.0_f32, 32.0, 64.0, 128.0, 130.0] {
        for scale in [1.0_f32, 2.0] {
            let cells = lattice(size, scale);
            assert!(cells.len() >= 12, "{size}@{scale}: {} cells", cells.len());
            for v in cells.iter().flatten() {
                let half_pixels = v * scale * 2.0;
                assert!(
                    (half_pixels - half_pixels.round()).abs() < 1e-3,
                    "{size}@{scale}: a cell off the device grid at {v}"
                );
            }
            // a cell on the centre, and the lattice mirrors about it
            for [x, y] in &cells {
                let mirrored = [size - x, *y];
                assert!(
                    cells
                        .iter()
                        .any(|c| (c[0] - mirrored[0]).abs() < 1e-3
                            && (c[1] - mirrored[1]).abs() < 1e-3),
                    "{size}@{scale}: no mirror of ({x}, {y})"
                );
            }
            assert!(cells.contains(&[size / 2.0, size / 2.0]));
            for state in [
                ThinkingState::Chasing,
                ThinkingState::Working,
                ThinkingState::Searching,
                ThinkingState::Connecting,
                ThinkingState::Speaking,
            ] {
                let mut orb = styled(size, Stipple::Matrix, state);
                let mut lit = 0;
                for _ in 0..60 {
                    orb.tick(DT, scale);
                    assert!(orb.marks().lines.is_empty(), "the lattice draws no edges");
                    for m in &orb.marks().marks {
                        assert!(
                            cells
                                .iter()
                                .any(|c| (c[0] - m.x).abs() < 1e-3 && (c[1] - m.y).abs() < 1e-3),
                            "{} {size}@{scale}: a mark off the lattice at ({}, {})",
                            state.name(),
                            m.x,
                            m.y
                        );
                        assert!(
                            m.r >= MIN_DOT_RADIUS / scale - 1e-4 && m.r.is_finite(),
                            "{} {size}@{scale}: a mark of radius {}",
                            state.name(),
                            m.r
                        );
                        lit += usize::from(m.a > 0.5);
                    }
                }
                assert!(
                    lit > 60,
                    "{} {size}@{scale}: nothing lit ({lit})",
                    state.name()
                );
            }
        }
    }
}

/// The exposure: a sparse state (the chase's one run of dots) lights its cells as well as a dense one (the globe), at
/// the smallest size and the orb window's.
#[test]
fn the_exposure_lights_a_sparse_state_as_well_as_a_dense_one() {
    for size in [20.0_f32, 130.0] {
        let brightest = |state: ThinkingState| {
            let mut orb = styled(size, Stipple::Matrix, state);
            run(&mut orb, 1.5, 2.0);
            let marks = &orb.marks().marks;
            let mut radii: Vec<f32> = marks.iter().filter(|m| m.a > 0.5).map(|m| m.r).collect();
            radii.sort_by(f32::total_cmp);
            // the lit dots' upper quartile, against the largest a dot can be
            let full = lattice(size, 2.0);
            let pitch = full
                .iter()
                .skip(1)
                .map(|c| ((c[0] - full[0][0]).powi(2) + (c[1] - full[0][1]).powi(2)).sqrt())
                .fold(f32::MAX, f32::min);
            radii[radii.len() * 3 / 4] / (pitch * 0.47)
        };
        let (sparse, dense) = (
            brightest(ThinkingState::Chasing),
            brightest(ThinkingState::Searching),
        );
        assert!(
            sparse > 0.4 && dense > 0.4 && sparse < 1.01 && dense < 1.01,
            "{size}: the chase's lit dots reach {sparse} of full, the globe's {dense}"
        );
    }
}

/// A leg change: the classic look cuts (the frame after the change is nothing like the frame before); a styled orb's
/// first frame of a hand-off changes no more than an ordinary frame does, the hand-off runs its half second, and the
/// tail sweeps the other way the next time.
#[test]
fn a_leg_change_flows_and_the_classic_look_cuts() {
    // (an ordinary frame's change, the change across the leg change, the whole picture)
    let step_and_cut = |look: Stipple| {
        let mut orb = styled(64.0, look, ThinkingState::Idle);
        run(&mut orb, 1.5, 2.0);
        let a = picture(&orb, 64, 2.0);
        orb.tick(DT, 2.0);
        let b = picture(&orb, 64, 2.0);
        orb.set_state(Some(ThinkingState::Weaving));
        orb.tick(DT, 2.0);
        let whole = b.distance(&Canvas::new(128, 128));
        (a.distance(&b), b.distance(&picture(&orb, 64, 2.0)), whole)
    };
    let (step, cut, whole) = step_and_cut(Stipple::Classic);
    assert!(
        cut > 2.0 * step && cut > 0.5 * whole,
        "the classic look cuts: {cut} of {whole}, against a frame's {step}"
    );
    for look in STYLED {
        let (step, cut, whole) = step_and_cut(look);
        assert!(
            cut < 3.0 * step + 0.05 * whole,
            "{look:?}: the leg change's first frame moved {cut} of {whole}, an ordinary frame {step}"
        );
    }
    for look in STYLED {
        let mut orb = styled(64.0, look, ThinkingState::Waiting);
        run(&mut orb, 1.0, 2.0);
        assert_eq!(
            orb.hand_off(),
            None,
            "{look:?}: the first leg blooms, it is not wagged in"
        );
        orb.set_state(Some(ThinkingState::Weaving));
        run(&mut orb, HAND_OFF_SECONDS / 2.0, 2.0);
        let (m, dir) = orb.hand_off().expect("mid hand-off");
        assert!(m > 0.3 && m < 0.7, "{look:?}: half way is {m}");
        run(&mut orb, HAND_OFF_SECONDS, 2.0);
        assert_eq!(orb.hand_off(), None, "{look:?}: the hand-off ends");
        orb.set_state(Some(ThinkingState::Speaking));
        orb.tick(DT, 2.0);
        let (_, back) = orb.hand_off().expect("the next hand-off");
        assert_eq!(back, -dir, "{look:?}: the tail wags back the other way");
        assert_eq!(orb.state(), Some(ThinkingState::Speaking));
    }
}

/// The voice: a louder level puts down more ink (the dots swell), and the level eases (fast up, slow down).
#[test]
fn the_voice_swells_the_dots_and_eases() {
    for look in [Stipple::Matrix, Stipple::Loose] {
        let ink_at = |level: f32| {
            let mut orb = styled(64.0, look, ThinkingState::Speaking);
            orb.set_signals(TurnState { level, tool: false });
            run(&mut orb, 1.0, 2.0);
            (0..30)
                .map(|_| {
                    orb.tick(DT, 2.0);
                    picture(&orb, 64, 2.0).ink()
                })
                .sum::<f32>()
                / 30.0
        };
        let (quiet, mid, loud) = (ink_at(0.0), ink_at(0.5), ink_at(1.0));
        assert!(
            quiet < mid && mid < loud && loud > 1.1 * quiet,
            "{look:?}: ink at silence {quiet}, half {mid}, full {loud}"
        );
    }
    let mut orb = styled(64.0, Stipple::Matrix, ThinkingState::Speaking);
    run(&mut orb, 0.5, 2.0);
    assert_eq!(orb.level(), 0.0);
    orb.set_signals(TurnState {
        level: 1.0,
        tool: false,
    });
    orb.tick(DT, 2.0);
    assert!(
        orb.level() > 0.1 && orb.level() < 0.6,
        "one frame up: {}",
        orb.level()
    );
    run(&mut orb, 0.5, 2.0);
    assert!(orb.level() > 0.95);
    orb.set_signals(TurnState::default());
    orb.tick(DT, 2.0);
    assert!(
        orb.level() > 0.8,
        "it falls slower than it rose: {}",
        orb.level()
    );
    run(&mut orb, 2.0, 2.0);
    assert_eq!(orb.level(), 0.0);
    orb.set_signals(TurnState {
        level: f32::NAN,
        tool: false,
    });
    run(&mut orb, 0.2, 2.0);
    assert_eq!(orb.level(), 0.0, "a level that is not a number is silence");
}

/// A tool call: a hot spark leaves the core and holds an orbit just off the sphere; when the call lands it falls back
/// in and a ring of heat leaves the core and runs out to the rim. The ring is a band: the orb never turns hot whole.
#[test]
fn a_tool_call_launches_a_spark_and_lands_it_with_a_ring() {
    let far = |m: &Mark| ((m.x - 32.0).powi(2) + (m.y - 32.0).powi(2)).sqrt();
    for look in [Stipple::Matrix, Stipple::Loose] {
        // shapes is a quiet outline well inside the orbit, with no live part of its own
        let mut orb = styled(64.0, look, ThinkingState::Shaping);
        let seen = |orb: &mut ThinkingOrb, seconds: f32| {
            (0..(seconds * 30.0) as usize)
                .filter(|_| {
                    orb.tick(DT, 2.0);
                    orb.marks()
                        .marks
                        .iter()
                        .any(|m| m.heat > 0.5 && far(m) > 0.4 * 64.0)
                })
                .count()
        };
        assert_eq!(
            seen(&mut orb, 1.0),
            0,
            "{look:?}: no spark before a tool call"
        );
        orb.set_signals(TurnState {
            level: 0.0,
            tool: true,
        });
        assert!(
            seen(&mut orb, 1.0) >= 10,
            "{look:?}: the spark holds its orbit"
        );
        orb.set_signals(TurnState::default());
        run(&mut orb, 3.0, 2.0);
        assert_eq!(seen(&mut orb, 0.5), 0, "{look:?}: the spark is home");

        // the landing on a full shell with nothing live of its own: where the heat is, frame by frame
        let mut orb = styled(64.0, look, ThinkingState::Idle);
        orb.set_signals(TurnState {
            level: 0.0,
            tool: true,
        });
        run(&mut orb, 1.0, 2.0);
        orb.set_signals(TurnState::default());
        let (mut most, mut hottest) = (0.0_f32, 0.0_f32);
        let mut reach = Vec::new();
        for _ in 0..45 {
            orb.tick(DT, 2.0);
            // the shell's own marks (the spark flies outside them)
            let lit: Vec<&Mark> = orb
                .marks()
                .marks
                .iter()
                .filter(|m| m.a > 0.3 && far(m) < 0.4 * 64.0)
                .collect();
            let hot: Vec<&&Mark> = lit.iter().filter(|m| m.heat > 0.3).collect();
            most = most.max(hot.len() as f32 / lit.len().max(1) as f32);
            hottest = lit.iter().fold(hottest, |h, m| h.max(m.heat));
            if hot.len() >= 3 {
                reach.push(hot.iter().map(|m| far(m)).sum::<f32>() / hot.len() as f32);
            }
        }
        assert!(hottest > 0.4, "{look:?}: the landing is seen: {hottest}");
        assert!(
            most > 0.02 && most < 0.6,
            "{look:?}: a ring, never the whole orb: at most {most} of the shell hot at once"
        );
        assert!(
            reach.len() >= 4 && reach.last() > reach.first(),
            "{look:?}: the ring runs out from the core: {reach:?}"
        );
        run(&mut orb, 2.0, 2.0);
        assert!(
            orb.marks().marks.iter().all(|m| m.heat < 0.05),
            "{look:?}: and it has cooled"
        );
    }
}

/// 0 frames at rest, styled: showing nothing an orb asks nothing; a state asks every frame; with the state gone the
/// orb folds away in under a second and then asks nothing and draws nothing; Reduce Motion is one still a state.
#[test]
fn styled_orbs_fold_away_then_ask_nothing() {
    for look in STYLED {
        let mut orb = ThinkingOrb::styled(64.0, look);
        assert!(!orb.animating());
        assert_eq!(run(&mut orb, 10.0, 2.0), 0, "{look:?}: at rest, no frames");
        assert!(orb.marks().is_empty() && orb.draws == 0);

        orb.set_state(Some(ThinkingState::Working));
        assert_eq!(
            run(&mut orb, 2.0, 2.0),
            60,
            "{look:?}: a state asks every frame"
        );
        assert!(!orb.marks().is_empty());

        orb.set_state(None);
        let fold = run(&mut orb, 2.0, 2.0);
        assert!(
            fold >= 3 && fold as f32 * DT <= FOLD_SECONDS,
            "{look:?}: the fold took {fold} frames (not a cut, and inside FOLD_SECONDS)"
        );
        assert!(orb.marks().is_empty() && !orb.animating());
        let drawn = orb.draws;
        assert_eq!(
            run(&mut orb, 10.0, 2.0),
            0,
            "{look:?}: folded away, no frames"
        );
        assert_eq!(orb.draws, drawn, "{look:?}: and nothing drawn");

        orb.set_reduce_motion(true);
        orb.set_state(Some(ThinkingState::Searching));
        assert_eq!(
            run(&mut orb, 3.0, 2.0),
            0,
            "{look:?}: Reduce Motion asks nothing"
        );
        assert_eq!(orb.draws, drawn + 1, "{look:?}: one still");
        let still = orb.marks().marks.clone();
        assert!(!still.is_empty());
        orb.set_signals(TurnState {
            level: 0.9,
            tool: false,
        });
        run(&mut orb, 1.0, 2.0);
        assert_eq!(
            orb.marks().marks,
            still,
            "{look:?}: the still does not move with the voice"
        );
        orb.set_state(Some(ThinkingState::Chasing));
        orb.tick(DT, 2.0);
        assert_eq!(orb.draws, drawn + 2, "{look:?}: a new state, its one still");
        assert_eq!(orb.hand_off(), None, "{look:?}: no wag under Reduce Motion");
        orb.set_state(None);
        assert_eq!(orb.tick(DT, 2.0), Next::Rest);
        assert!(
            orb.marks().is_empty(),
            "{look:?}: under Reduce Motion the last leg goes at once"
        );
    }
}

/// The names a person reads: every state has one, they are plain (what is seen, one short word that fits a tile, no "-ing" verb),
/// no two alike; the picker's list starts with ours and holds none of the look-alikes.
#[test]
fn states_have_plain_names_and_the_picker_offers_no_look_alikes() {
    let mut seen = std::collections::HashSet::new();
    for state in ThinkingState::ALL {
        let name = state.plain();
        assert!(seen.insert(name), "{name} twice");
        assert!(
            !name.is_empty()
                && name.len() <= 8
                && name.chars().all(|c| c.is_ascii_alphabetic() || c == ' ')
                && name.starts_with(|c: char| c.is_ascii_uppercase())
                && !name.ends_with("ing"),
            "{}: {name:?} is not a plain name",
            state.name()
        );
    }
    assert_eq!(ThinkingState::PICKS[0], ThinkingState::Chasing);
    let modes: std::collections::HashSet<_> =
        ThinkingState::PICKS.iter().map(|s| s.mode()).collect();
    assert_eq!(
        modes.len(),
        ThinkingState::PICKS.len(),
        "one painter a pick"
    );
    for alike in [
        ThinkingState::Breathing,
        ThinkingState::Recalling,
        ThinkingState::Cognition,
        ThinkingState::Idle,
        ThinkingState::Presence,
    ] {
        assert!(!ThinkingState::PICKS.contains(&alike), "{}", alike.name());
    }
    for look in Stipple::ALL {
        assert_eq!(Stipple::from_id(look.id()), Some(look));
        assert!(!look.name().is_empty());
    }
    assert_eq!(Stipple::from_id("dots"), None);
    assert_eq!(
        ThinkingOrb::new(64.0).look(),
        Stipple::Classic,
        "new() stays the ported orb"
    );
}

/// The palette: far to near through the body, lighter all the way on a dark ground; only heat takes the accent; a
/// colour past sRGB (a P3 accent) comes through unclipped.
#[test]
fn the_palette_runs_far_to_near_and_only_hot_marks_take_the_accent() {
    let close = |a: [f32; 3], b: [f32; 3]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 0.01);
    assert!(close(PALETTE.color(1.0, 0.0), PALETTE.far));
    assert!(close(PALETTE.color(0.5, 0.0), PALETTE.body));
    assert!(close(PALETTE.color(0.0, 0.0), PALETTE.near));
    let luma = |c: [f32; 3]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
    let mut last = -1.0;
    for k in 0..=10 {
        let l = luma(PALETTE.color(1.0 - k as f32 / 10.0, 0.0));
        assert!(l > last, "nearer is lighter: step {k}");
        last = l;
    }
    for white in [0.0, 0.4, 0.9] {
        let (cold, hot) = (PALETTE.color(white, 0.0), PALETTE.color(white, 1.0));
        assert!(
            cold[2] > cold[0],
            "a cold mark is blue at {white}: {cold:?}"
        );
        assert!(
            hot[0] > hot[2] + 0.4,
            "a hot mark is the accent at {white}: {hot:?}"
        );
    }
    let wide = DepthColors {
        accent: [1.09, 0.45, -0.05],
        ..PALETTE
    };
    let hot = wide.color(0.0, 1.0);
    assert!(
        hot[0] > 1.0 && hot[2] < 0.0,
        "a P3 accent is not clipped: {hot:?}"
    );
    assert_eq!(PALETTE.color(f32::NAN, f32::NAN), PALETTE.color(1.0, 0.0));
    for (substrate, lighter_near) in [(Substrate::Dark, true), (Substrate::Light, false)] {
        let p = DepthColors::from_tint(PALETTE.body, PALETTE.accent, substrate);
        assert_eq!(luma(p.near) > luma(p.far), lighter_near, "{substrate:?}");
        let g = DepthColors::grey(substrate);
        assert_eq!(luma(g.near) > luma(g.far), lighter_near);
    }
}

/// The chase: one hot nose (the largest dot's part of the run), a pale cold tip, and a gap between them that opens
/// and closes.
#[test]
fn the_chase_has_a_hot_nose_a_pale_tip_and_a_gap_that_breathes() {
    let mut frame = Linework::new();
    let resolved = resolve(ThinkingState::Chasing, 64.0);
    let (mut least, mut most) = (f32::MAX, 0.0_f32);
    for k in 0..120 {
        // the engine's own order (the run nose to tip), before the depth sort
        frame.clear();
        tail::tail(64.0, k as f64 * 0.1, &resolved.opts, &mut frame);
        let run = resolved.opts.get(K::DotN, 30.0).round() as usize;
        let (nose, tip) = (frame.dots[0], frame.dots[run - 1]);
        assert!(nose.heat > 0.95 && tip.heat == 0.0);
        assert!(tip.white < 0.12, "the tip is the palest ink: {}", tip.white);
        assert!(frame.dots.iter().filter(|d| d.heat > 0.5).count() <= frame.dots.len() / 4);
        let gap = ((nose.x - tip.x).powi(2) + (nose.y - tip.y).powi(2)).sqrt();
        (least, most) = (least.min(gap), most.max(gap));
    }
    assert!(
        least > 0.5 && most > 2.5 * least,
        "the gap runs {least} to {most}"
    );
}

/// A styled orb allocates nothing once its turn has been drawn: a second pass over the same script (a hand-off, a
/// tool call, the fold) keeps every buffer's capacity.
#[test]
fn a_styled_orb_reuses_its_buffers() {
    for look in STYLED {
        let mut orb = ThinkingOrb::styled(130.0, look);
        let script = |orb: &mut ThinkingOrb| {
            orb.set_state(Some(ThinkingState::Listening));
            run(orb, 0.6, 2.0);
            orb.set_state(Some(ThinkingState::Connecting));
            run(orb, 0.6, 2.0);
            orb.set_signals(TurnState {
                level: 0.7,
                tool: true,
            });
            run(orb, 0.8, 2.0);
            orb.set_signals(TurnState::default());
            orb.set_state(Some(ThinkingState::Speaking));
            run(orb, 0.8, 2.0);
            orb.set_state(None);
            run(orb, 1.2, 2.0);
        };
        script(&mut orb);
        script(&mut orb);
        let caps = |orb: &ThinkingOrb| {
            [
                orb.marks.marks.capacity(),
                orb.marks.lines.capacity(),
                orb.stage.dots.capacity(),
                orb.stage.lines.capacity(),
            ]
        };
        let warm = caps(&orb);
        script(&mut orb);
        assert_eq!(caps(&orb), warm, "{look:?}");
    }
}

/// The cost of a styled frame at the orb window's size (the engine, the stage and the look; the paint is the host's),
/// printed for the receipt and held under 4 ms even unoptimised under load.
#[test]
fn a_styled_frame_costs_well_under_a_frame_budget() {
    for look in STYLED {
        for state in ThinkingState::PICKS {
            let mut orb = styled(130.0, look, state);
            orb.set_signals(TurnState {
                level: 0.6,
                tool: true,
            });
            run(&mut orb, 0.5, 2.0);
            let start = std::time::Instant::now();
            run(&mut orb, 10.0, 2.0);
            let us = start.elapsed().as_secs_f64() * 1e6 / 300.0;
            eprintln!(
                "styled frame cost: {:8} {:10} {:7.1} us ({} marks)",
                look.id(),
                state.name(),
                us,
                orb.marks().marks.len()
            );
            assert!(us < 4000.0, "{look:?} {}: {us} us a frame", state.name());
        }
    }
}

/// What a painter was asked to draw.
#[derive(Default)]
struct Asked {
    discs: Vec<[f32; 3]>,
    strokes: Vec<Line>,
}

impl InkPainter for Asked {
    fn disc(&mut self, x: f32, y: f32, r: f32, _: [f32; 4]) {
        self.discs.push([x, y, r]);
    }

    fn stroke(&mut self, line: &Line, _: [f32; 4]) {
        self.strokes.push(*line);
    }
}

/// An orb past the engine's largest size is the largest orb with its marks drawn enlarged, so a host with a hero orb
/// scales nothing in its own painter.
#[test]
fn an_orb_past_its_largest_size_is_drawn_enlarged_and_a_small_one_as_it_is() {
    for side in [MIN_SIZE, 20.0, 64.0, MAX_SIZE] {
        assert_eq!(
            DrawScale::for_side(side),
            DrawScale {
                size: side,
                zoom: 1.0
            }
        );
    }
    let hero = DrawScale::for_side(400.0);
    assert_eq!(hero.size, MAX_SIZE);
    assert!((hero.size * hero.zoom - 400.0).abs() < 1e-3);
    assert_eq!(
        hero.pixels(2.0),
        2.0 * hero.zoom,
        "the dots are kept whole at the size they land on"
    );
    // under the smallest orb the box is not shrunk into: the smallest orb, as it is
    assert_eq!(DrawScale::for_side(4.0).zoom, 1.0);
    assert_eq!(DrawScale::for_side(f32::NAN).zoom, 1.0);

    let mut marks = Marks::default();
    marks.marks.push(Mark {
        x: 10.0,
        y: 20.0,
        r: 3.0,
        white: 0.2,
        heat: 0.0,
        a: 1.0,
    });
    marks.lines.push(Line {
        x1: 1.0,
        y1: 2.0,
        x2: 3.0,
        y2: 4.0,
        white: 0.5,
        a: 1.0,
        w: 1.5,
    });
    let (mut plain, mut same, mut twice) = (Asked::default(), Asked::default(), Asked::default());
    paint_marks(&marks, &PALETTE, &mut plain);
    paint_marks_zoomed(&marks, &PALETTE, 1.0, &mut same);
    paint_marks_zoomed(&marks, &PALETTE, 2.0, &mut twice);
    assert_eq!(plain.discs, same.discs, "a zoom of 1 is the painter itself");
    assert_eq!(plain.strokes, same.strokes);
    assert_eq!(twice.discs, [[20.0, 40.0, 6.0]]);
    let line = twice.strokes[0];
    assert_eq!(
        (line.x1, line.y1, line.x2, line.y2, line.w),
        (2.0, 4.0, 6.0, 8.0, 3.0)
    );
    assert_eq!((line.white, line.a), (0.5, 1.0), "the ink is left alone");
    // a zoom that is no number draws the marks as they are
    let mut broken = Asked::default();
    paint_marks_zoomed(&marks, &PALETTE, f32::NAN, &mut broken);
    assert_eq!(broken.discs, plain.discs);
}
