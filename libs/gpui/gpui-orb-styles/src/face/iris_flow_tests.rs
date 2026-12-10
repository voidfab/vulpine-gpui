//! The Iris alive in every state: the Reticulating splines glide, the state flow never pops, nothing stays lit after
//! its state, and no element flashes more than three times a second (WCAG 2.3.1).

use super::*;
use crate::face::{FaceInputs, OrbFace, Phase};
use crate::IRIS;

const DT: f64 = 1.0 / 60.0;
const RES: [f32; 2] = [260.0, 260.0];

fn inputs(phase: Phase) -> FaceInputs {
    FaceInputs {
        phase,
        style: IRIS,
        ..FaceInputs::default()
    }
}

fn param(u: &Uniforms, key: &str) -> f32 {
    u.param(IRIS.param_index(key).expect(key))
}

/// Where the splines' lit head is, in fibres (0..60 round the core), as the fragment draws it.
fn head_of(u: &Uniforms) -> f64 {
    f64::from(param(u, "ret_head"))
}

/// The shorter way round between two places on the 60-fibre ring.
fn ring_gap(a: f64, b: f64) -> f64 {
    let d = (b - a).rem_euclid(60.0);
    d.min(60.0 - d)
}

/// The splines' head glides: between two 60 fps frames it moves at most one fibre, and it moves on every frame of a
/// search (no hold, then a jump).
#[test]
fn the_splines_head_glides_at_most_one_fibre_a_frame() {
    let idle = inputs(Phase::Idle);
    let mut face = OrbFace::new(&idle, 0.0);
    for k in 1..=5 {
        face.step(&idle, k as f64 * DT, RES);
    }
    let thinking = inputs(Phase::Thinking);
    let heads: Vec<f64> = (6..=6 + 600)
        .map(|k| head_of(&face.step(&thinking, k as f64 * DT, RES).uniforms))
        .collect();
    let gaps: Vec<f64> = heads.windows(2).map(|w| ring_gap(w[0], w[1])).collect();
    let worst = gaps.iter().copied().fold(0.0, f64::max);
    assert!(worst <= 1.0, "the head jumped {worst} fibres in one frame");
    let held = gaps.iter().filter(|g| **g < 1e-6).count();
    assert_eq!(
        held, 0,
        "the head held still on {held} frames, then stepped"
    );
}

/// Neither thinking reticle ticks. Over ten seconds of thinking at 60 fps, each reticle's sweep (the three arcs' angle,
/// the target lock's head) moves on every frame at no less than a fifth of its median speed, and its speed changes
/// smoothly: no frame's step differs from the one before by more than a fifth of the median step. A sweep that holds,
/// then jumps (a beat), fails both.
#[test]
fn neither_thinking_reticle_ticks_like_a_second_hand() {
    let idle = inputs(Phase::Idle);
    let mut face = OrbFace::new(&idle, 0.0);
    for k in 1..=5 {
        face.step(&idle, k as f64 * DT, RES);
    }
    let thinking = inputs(Phase::Thinking);
    let frames: Vec<Uniforms> = (6..=6 + 630)
        .map(|k| face.step(&thinking, k as f64 * DT, RES).uniforms)
        .collect();
    for (key, lap) in [("ret_angle", std::f64::consts::TAU), ("ret_head", 60.0)] {
        // From the moment the search has faded in (240 ms), each frame's step forward round the ring.
        let place: Vec<f64> = frames[30..]
            .iter()
            .map(|u| f64::from(param(u, key)))
            .collect();
        let steps: Vec<f64> = place
            .windows(2)
            .map(|w| (w[1] - w[0]).rem_euclid(lap))
            .collect();
        let mut sorted = steps.clone();
        sorted.sort_by(f64::total_cmp);
        let median = sorted[sorted.len() / 2];
        assert!(median > 0.0, "{key} moves while thinking");
        let slowest = sorted[0];
        assert!(
            slowest >= 0.2 * median,
            "{key} nearly stops ({slowest:.5} against a median {median:.5} a frame): a hold, then a step"
        );
        let jerk = steps
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0, f64::max);
        assert!(
            jerk <= 0.2 * median,
            "{key}'s speed jumps by {jerk:.5} in one frame (median step {median:.5}): it ticks"
        );
    }
}

/// The states a person sees: the four phases with the mic on, and asleep (the mic off, behind the shutter).
#[derive(Clone, Copy, Debug, PartialEq)]
enum S {
    Idle,
    Listening,
    Thinking,
    Speaking,
    Asleep,
}

const STATES: [S; 5] = [S::Idle, S::Listening, S::Thinking, S::Speaking, S::Asleep];

/// A speech-shaped level (4.3 syllables a second under a slow swell): numbers, never audio.
fn level(t: f64) -> f64 {
    let syllable = 0.5 - 0.5 * (t * std::f64::consts::TAU * 4.3).cos();
    syllable * (0.6 + 0.4 * (t * 0.9).sin().abs())
}

fn state_inputs(s: S, t: f64) -> FaceInputs {
    let (phase, audio) = match s {
        S::Idle => (Phase::Idle, true),
        S::Listening => (Phase::Listening, true),
        S::Thinking => (Phase::Thinking, true),
        S::Speaking => (Phase::Speaking, true),
        S::Asleep => (Phase::Idle, false),
    };
    FaceInputs {
        phase,
        audio_enabled: audio,
        input: if s == S::Listening {
            0.8 * level(t)
        } else {
            0.0
        },
        output: if s == S::Speaking { level(t) } else { 0.0 },
        style: IRIS,
        ..FaceInputs::default()
    }
}

/// A host as the orb window composes the Iris: the face, and the hex shutter that sleeps while the mic is off.
struct Host {
    face: OrbFace,
    shutter: crate::HexShutter,
}

/// One frame: the face's uniforms, the shutter's block, both at rest.
type Frame = (Uniforms, crate::shutter::ShutterUniforms, bool);

impl Host {
    fn new(first: S) -> Host {
        let inputs = state_inputs(first, 0.0);
        Host {
            face: OrbFace::new(&inputs, 0.0),
            shutter: crate::HexShutter::for_style(IRIS, inputs.audio_enabled),
        }
    }

    fn step(&mut self, inputs: &FaceInputs, now: f64) -> Frame {
        if self
            .shutter
            .set_awake(inputs.audio_enabled, now, inputs.reduced_motion)
        {
            self.face.wake(now, self.shutter.reflex_delay());
        }
        let out = self.face.step(inputs, now, RES);
        let sh = self.shutter.frame(now, RES);
        (out.uniforms, sh.uniforms, out.settled && sh.settled)
    }

    /// Runs `script` ((seconds, state) in turn) at `hz` from `start`, returning every frame.
    fn run(&mut self, script: &[(f64, S)], start: f64, hz: f64) -> Vec<Frame> {
        let mut frames = Vec::new();
        let mut t0 = start;
        for (seconds, s) in script {
            let n = (seconds * hz).round() as usize;
            for k in 0..n {
                let now = t0 + k as f64 / hz;
                frames.push(self.step(&state_inputs(*s, now), now));
            }
            t0 += n as f64 / hz;
        }
        frames
    }
}

/// How shut the shutter looks, 0 open to 1 shut (the rings' progress read in its direction).
fn shut(sh: &crate::shutter::ShutterUniforms) -> f32 {
    let [progress, closing, _, _] = sh.motion();
    if closing > 0.5 {
        progress
    } else {
        1.0 - progress
    }
}

/// The largest one-step change a param may make at 480 Hz: its fastest designed move (a saccade, the lock's snap,
/// the pulse's 30 ms rise) fits; a pop (a value restarting, a light dropping out) does not.
const BOUNDS: [(&str, f32); 13] = [
    ("open", 0.05),
    ("glow", 0.03),
    ("halo", 0.03),
    ("grey", 0.03),
    ("look_x", 1.0),
    ("look_y", 1.0),
    ("ret_search", 0.04),
    ("ret_lock", 0.08),
    ("ret_ring_amt", 0.04),
    ("ret_flash", 0.08),
    ("pulse", 0.25),
    ("sweep_amt", 0.02),
    ("catch", 0.03),
];

/// Every pop in `frames`: a param, the shutter or a colour moving more in one 480 Hz step than its fastest designed
/// move, or the reticle's head jumping while it shows.
fn pops(frames: &[Frame]) -> Vec<String> {
    let mut found = Vec::new();
    for (i, w) in frames.windows(2).enumerate() {
        let (a, b) = (&w[0], &w[1]);
        for (key, bound) in BOUNDS {
            let d = (param(&b.0, key) - param(&a.0, key)).abs();
            if d > bound {
                found.push(format!("{key} {d:.3} at step {i}"));
            }
        }
        // A place (the ring's, the glint's) may reset only while its light is dark.
        for (place, light, bound) in [
            ("ret_ring", "ret_ring_amt", 0.04),
            ("sweep", "sweep_amt", 0.02),
        ] {
            let d = (param(&b.0, place) - param(&a.0, place)).abs();
            if param(&a.0, light) > 0.0 && param(&b.0, light) > 0.0 && d > bound {
                found.push(format!("{place} {d:.3} at step {i}"));
            }
        }
        let shows = param(&a.0, "ret_search") > 0.0 || param(&b.0, "ret_search") > 0.0;
        let head = ring_gap(head_of(&a.0), head_of(&b.0));
        if shows && head > 0.2 {
            found.push(format!("ret_head {head:.3} at step {i}"));
        }
        let tail = (param(&b.0, "ret_tail") - param(&a.0, "ret_tail")).abs();
        if shows && tail > 0.05 {
            found.push(format!("ret_tail {tail:.3} at step {i}"));
        }
        let ds = (shut(&b.1) - shut(&a.1)).abs();
        if ds > 0.02 {
            found.push(format!("shutter {ds:.3} at step {i}"));
        }
        let light = (b.1.motion()[3] - a.1.motion()[3]).abs();
        if light > 0.05 && shut(&a.1) > 0.0 && shut(&a.1) < 1.0 {
            found.push(format!("shutter light {light:.3} at step {i}"));
        }
        for c in 0..2 {
            let dc = (0..3)
                .map(|j| (b.0.color(c)[j] - a.0.color(c)[j]).abs())
                .fold(0.0f32, f32::max);
            if dc > 0.03 {
                found.push(format!("colour {c} {dc:.3} at step {i}"));
            }
        }
    }
    found
}

/// The design's first ask: walk the Iris through every state, every transition both ways and changes that cut a
/// transition short, and nothing pops: no value restarts, no light drops out, the shutter turns back from where it
/// is. Stepped at 480 Hz, so a jump cannot hide inside a frame.
#[test]
fn every_transition_and_every_interrupt_glides() {
    let hz = 480.0;
    let mut found = Vec::new();
    for a in STATES {
        for b in STATES {
            if a == b {
                continue;
            }
            // Straight, then cut short at four places and sent back, then on to a third state.
            let c = STATES[(STATES.iter().position(|s| *s == b).unwrap_or(0) + 1) % STATES.len()];
            let mut scripts = vec![vec![(1.5, a), (1.5, b)]];
            for cut in [0.05, 0.12, 0.2, 0.33] {
                scripts.push(vec![(1.5, a), (cut, b), (1.0, a)]);
                scripts.push(vec![(1.5, a), (cut, b), (1.0, c)]);
            }
            for script in scripts {
                let mut host = Host::new(a);
                let frames = host.run(&script, 0.0, hz);
                for p in pops(&frames[(0.5 * hz) as usize..]) {
                    found.push(format!("{script:?}: {p}"));
                }
            }
        }
    }
    assert!(
        found.is_empty(),
        "{} pops, first: {:?}",
        found.len(),
        &found[..found.len().min(8)]
    );
}

/// Nothing stays lit after its state: half a second after leaving a state, the lights only it drives are dark (the
/// thinking search, the listening ring, the speaking lock and pulse), and the lock flash and the bezel's glint have
/// gone.
#[test]
fn nothing_stays_lit_after_its_state_ends() {
    let own = |s: S| match s {
        S::Thinking => vec!["ret_search"],
        S::Listening => vec!["ret_ring_amt"],
        S::Speaking => vec!["ret_lock", "pulse"],
        S::Idle | S::Asleep => vec![],
    };
    let mut lit = Vec::new();
    for a in STATES {
        for b in STATES {
            if a == b {
                continue;
            }
            let mut host = Host::new(a);
            let frames = host.run(&[(2.0, a), (0.75, b)], 0.0, 60.0);
            let u = &frames[(2.0 * 60.0) as usize + 30].0;
            for key in own(a).iter().filter(|k| !own(b).contains(k)) {
                if param(u, key) > 0.01 {
                    lit.push(format!("{a:?} -> {b:?}: {key} {}", param(u, key)));
                }
            }
            for key in ["ret_flash", "sweep_amt"] {
                if param(u, key) > 0.01 && param(&frames.last().expect("frames").0, key) > 0.01 {
                    lit.push(format!("{a:?} -> {b:?}: {key}"));
                }
            }
        }
    }
    assert!(lit.is_empty(), "left lit: {lit:?}");
}

/// Counts flashes in `signal` (60 Hz): a flash is a pair of opposing changes of at least 0.1 (WCAG's 10 %), read
/// with that much hysteresis; returns the most in any one second.
fn flashes_per_second(signal: &[f32]) -> usize {
    let mut turns = Vec::new();
    let (mut lo, mut hi) = (signal[0], signal[0]);
    let mut rising: Option<bool> = None;
    for (i, v) in signal.iter().copied().enumerate() {
        (lo, hi) = (lo.min(v), hi.max(v));
        if rising != Some(true) && v - lo >= 0.1 {
            (rising, hi) = (Some(true), v);
            turns.push(i);
        } else if rising != Some(false) && hi - v >= 0.1 {
            (rising, lo) = (Some(false), v);
            turns.push(i);
        }
    }
    (0..signal.len())
        .map(|start| {
            turns
                .iter()
                .filter(|t| **t >= start && **t < start + 60)
                .count()
        })
        .max()
        .unwrap_or(0)
        .div_ceil(2)
}

/// WCAG 2.3.1: no element flashes more than three times in any second, through a real turn and through changes far
/// faster than a gateway makes (a thinking/speaking flicker every 100 ms, the mic toggled every 200 ms, every state in
/// turn every 120 ms): the pulse, the tightening ring, the lock, the lock flash, the bezel's glint, the search and
/// three fibres of the splines' sweep.
#[test]
fn no_element_flashes_more_than_three_times_a_second() {
    let flicker = |states: &[S], every: f64, n: usize| -> Vec<(f64, S)> {
        (0..n).map(|k| (every, states[k % states.len()])).collect()
    };
    let scripts: Vec<Vec<(f64, S)>> = vec![
        vec![
            (1.0, S::Idle),
            (3.0, S::Listening),
            (3.0, S::Thinking),
            (4.0, S::Speaking),
            (1.0, S::Idle),
        ],
        flicker(&[S::Thinking, S::Speaking], 0.1, 40),
        flicker(&[S::Listening, S::Idle], 0.15, 30),
        flicker(&[S::Idle, S::Asleep], 0.2, 20),
        flicker(&STATES, 0.12, 40),
    ];
    let mut over = Vec::new();
    for (i, script) in scripts.iter().enumerate() {
        let mut host = Host::new(script[0].1);
        let frames = host.run(script, 0.0, 60.0);
        let mut signals: Vec<(String, Vec<f32>)> = [
            "pulse",
            "ret_ring_amt",
            "ret_lock",
            "ret_flash",
            "sweep_amt",
            "ret_search",
        ]
        .iter()
        .map(|k| {
            (
                k.to_string(),
                frames.iter().map(|f| param(&f.0, k)).collect(),
            )
        })
        .collect();
        for fibre in [0.0, 17.0, 33.0] {
            let heat = frames
                .iter()
                .map(|f| {
                    let u = &f.0;
                    let h = reticle::heat(
                        fibre,
                        f64::from(param(u, "ret_head")),
                        f64::from(param(u, "ret_tail")),
                    );
                    param(u, "ret_search") * h as f32
                })
                .collect();
            signals.push((format!("fibre {fibre}"), heat));
        }
        for (name, signal) in signals {
            let most = flashes_per_second(&signal);
            if most > 3 {
                over.push(format!("script {i}: {name} {most} a second"));
            }
        }
    }
    assert!(over.is_empty(), "{over:?}");
}

/// Reduce Motion lands each state at once: every transition, the shutter's included, is at rest on its first frame.
#[test]
fn reduce_motion_lands_every_state_at_once() {
    for a in STATES {
        for b in STATES {
            let mut host = Host::new(a);
            let reduced = |s: S, t: f64| FaceInputs {
                reduced_motion: true,
                ..state_inputs(s, t)
            };
            host.step(&reduced(a, 0.0), 0.0);
            let (u, sh, settled) = host.step(&reduced(b, 1.0), 1.0);
            assert!(settled, "{a:?} -> {b:?}");
            assert_eq!(
                shut(&sh),
                if b == S::Asleep { 1.0 } else { 0.0 },
                "{a:?} -> {b:?}"
            );
            for key in [
                "ret_search",
                "ret_flash",
                "pulse",
                "sweep_amt",
                "ret_ring_amt",
            ] {
                assert_eq!(param(&u, key), 0.0, "{a:?} -> {b:?}: {key}");
            }
        }
    }
}

/// The Glyph's mood palette (the draft): a host that sends a mood's tint pair and lets the Iris follow it gets that
/// mood's light and ember, eased in over 300 ms and greyed by the mic-off fade; without it the Iris keeps its own amber
/// whatever pair arrives (the Glyph sends its theme's phase pair at a steady mood).
#[test]
fn a_reflective_tint_pair_gives_a_blue_ink() {
    // OrbUI's orbFamilyColors for "reflective" (ink 168 188 214, ember 72 96 140) over the listening pair.
    let reflective = [[172, 192, 219], [120, 139, 177]];
    let tinted = |audio| FaceInputs {
        colors: reflective,
        audio_enabled: audio,
        ..inputs(Phase::Idle)
    };
    let mut face = OrbFace::new(&inputs(Phase::Idle), 0.0);
    face.step(&inputs(Phase::Idle), DT, RES);
    face.tint_follows(true);
    let frames: Vec<Uniforms> = (2..=40)
        .map(|k| face.step(&tinted(true), k as f64 * DT, RES).uniforms)
        .collect();
    let ink = frames.last().expect("frames").color(0);
    assert!(ink[2] > ink[0] + 0.1, "a blue ink: {ink:?}");
    let ember = frames.last().expect("frames").color(1);
    assert!(ember[2] > ember[0] + 0.15, "a blue ember: {ember:?}");
    let mid = frames[8].color(0);
    assert!(
        mid[0] < 0.88 && mid[0] > ink[0],
        "eased, not snapped: {mid:?}"
    );
    let off = (41..=80)
        .map(|k| face.step(&tinted(false), k as f64 * DT, RES).uniforms)
        .last()
        .expect("frames");
    let m = muted(ink);
    assert!(
        (0..3).all(|j| (off.color(0)[j] - m[j]).abs() < 1e-4),
        "the mic-off fade greys it"
    );
    let mut own = OrbFace::new(&tinted(true), 0.0);
    let u = own.step(&tinted(true), DT, RES).uniforms;
    let amber = hex_rgb("#e8c48c").expect("ink");
    assert!(
        (0..3).all(|j| (u.color(0)[j] - amber[j]).abs() < 1e-5),
        "not following: the Iris's own amber"
    );
}
