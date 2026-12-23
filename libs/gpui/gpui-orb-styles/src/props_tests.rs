//! Proptest over any style x size x sequence of face events, on the CPU (the uniforms a host uploads; the pictures are
//! `props_gpu_tests.rs`). Each property names what a viewer would see:
//!
//! 1. **Nothing jumps.** Between two frames no param, colour, level or clock moves more than its rate allows
//!    (a spring's, a clock's) unless the frame starts a named transition: a style change, Reduce Motion turned on or
//!    off (a still lands at once), a drawn-small or look change (layout, not motion), or a frame under Reduce Motion.
//!    The voice's onset kick is the one value that steps by design, and it may not rise twice within a third of a
//!    second (WCAG 2.3.1's three flashes a second). Every uniform stays finite whatever the levels are (NaN and
//!    infinities included).
//! 2. **Rest.** After any history the face held at idle (or with the mic off, at any phase) comes to rest within ten
//!    seconds, then asks for no frame: the next half second of frames are all at rest and draw the same uniforms.
//! 3. **The mic off.** After any history the mic-off face wears the shared grey: a registry style's schema colours are
//!    its idle colours faded by `face::muted` (or it declares `mute` and gets 1), the classic disc's pair is faded by
//!    0.88 toward the warm grey, the Iris's `grey` is 1; and what it draws then does not depend on what came before.
//! 4. **The registry.** Every style has a unique id and name, a label, a 64 px still on disk, is found by its id and
//!    its name, is offered with Labs on, and is offered with Labs off unless it is Labs'. The Glyph's native sheet
//!    lists `STYLES` itself; the webview picker's pin left with the page.
//! 5. **The hex shutter.** For any sequence of wakes and sleeps (turned back mid-move, any frame rate, Reduce Motion
//!    on or off), no ring of blades and neither the bezel nor its light jumps outside a Reduce Motion landing; once
//!    the last move ends it rests: awake it is not drawn, asleep it is one still frame.
//!
//! The seed is fixed ([`SEED`]) so a receipt's run can be repeated; `PROPTEST_RNG_SEED` and `PROPTEST_CASES` override
//! the seed and the case count. No failure file is written (a failure prints its shrunk case).

use proptest::prelude::*;
use proptest::test_runner::{RngSeed, TestCaseError};

use crate::face::iris::reticle::FLASH_GAP_S;
use crate::face::{display, linear, muted, PoseScales, KICK, MUTE, WARM_GREY};
use crate::shutter::{ring_gone, HexShutter, ShutterFrame, CLOSE_S, OPEN_S};
use crate::{
    find, find_named, hex_rgb, offered, FaceInputs, OrbFace, OrbState, OrbStyle, Phase, Uniforms,
    CLASSIC, IRIS, STYLES,
};
use vulpine_gpui_motion::onsets::level::MIN_GAP;

/// The fixed seed of every property here (the receipt names it).
pub const SEED: u64 = 0x5eed_0b17_2026_1108;

/// The fastest a non-clock param may move, in its own range per second: a spring at ω 4 peaks near 1.5 a second and
/// the level springs at ω 12 near 4.4; twelve is a step a viewer would see as a pop, short of a full range in 83 ms.
const PARAM_RATE: f64 = 12.0;
/// The Iris's own bound: its micro-animations (`face::iris::MOVES`: the reticle's lock, tighten and flash, the
/// thinking wander's saccades, the speaking pulse, the wake reflex) are 120 to 400 ms moves on named easings whose
/// slopes reach 3, so up to 25 of a range a second by design; thirty still refuses a step a 60 Hz frame cannot glide.
const IRIS_RATE: f64 = 30.0;
/// The fastest a colour channel (0..1) may move a second: the driver's colour springs and the classic disc's 0.3 s
/// ease stay under 1.5.
const COLOR_RATE: f64 = 6.0;
/// The fastest a level (0..1) may move a second (the level springs at ω 12 peak near 4.4 a second).
const LEVEL_RATE: f64 = 6.0;
/// The slack every bound carries (f32 rounding of values up to a few hundred).
const EPS: f64 = 2e-3;

/// The params whose value wraps by design (a circle drawn from an angle or a place on a ring), so a step across the
/// wrap is no jump on screen; each with why (found by property 1's first runs).
const NAMED_FAST: &[(&str, &str, &str)] = &[
    (
        "iris",
        "ret_head",
        "the target lock's head: a place on the sixty fibres round the core, wrapped (rem_euclid) at sixty",
    ),
    (
        "iris",
        "ret_angle",
        "the thinking reticle's sweep: a third of a turn every 360 ms on a surging speed, wrapped at a full turn \
         (an angle the Iris's own drive pins, not the driver's rate clock)",
    ),
];

/// The params a style may reset in one frame when another param hides them in the frame it lands in (under a
/// thousandth), each with why (found by property 1's runs): a reset nobody can see is no jump; the hiding param itself
/// is still held to its rate.
const HIDDEN_RESETS: &[(&str, &str, &str, &str)] = &[(
    "iris",
    "ret_ring",
    "ret_ring_amt",
    "the reticle's tightening ring returns to its start when its pass ends, where its amount (a sine over the pass) is 0",
), (
    "iris",
    "sweep",
    "sweep_amt",
    "the bezel's specular sweep returns to its start when its pass ends, where its amount (a sine) is 0",
)];

/// The params a style's own drive keeps as clocks without declaring them rates: where each stopped is history, not a
/// look, so property 3 compares them only through what shows them (the Iris's reticle is hidden at a mic-off rest).
const UNDECLARED_CLOCKS: &[(&str, &str)] = &[
    ("iris", "ret_head"),
    ("iris", "ret_tail"),
    ("iris", "lab_time"),
];

/// How far a resting face's next frame may differ from its rest (property 2): under a 255th of a colour (the classic
/// disc reports rest while its mic-off grey is within 1e-4 of its target), a thousandth of a param's range.
const REST_COLOR: f32 = 1.0 / 512.0;
const REST_PARAM: f32 = 1e-3;

/// proptest's own case count when `PROPTEST_CASES` is not set.
const PROPTEST_DEFAULT_CASES: u32 = 256;

/// The config every property here runs on: `cases` (or `PROPTEST_CASES`), [`SEED`] (or `PROPTEST_RNG_SEED`), no
/// failure file. proptest reads both variables itself (`ProptestConfig::default`); this crate reads no environment.
pub(crate) fn config(cases: u32) -> ProptestConfig {
    let env = ProptestConfig::default();
    ProptestConfig {
        cases: if env.cases == PROPTEST_DEFAULT_CASES {
            cases
        } else {
            env.cases
        },
        rng_seed: if matches!(env.rng_seed, RngSeed::Random) {
            RngSeed::Fixed(SEED)
        } else {
            env.rng_seed
        },
        failure_persistence: None,
        ..env
    }
}

// ---------------------------------------------------------------------------------------------------------- the events

/// One thing a host tells the face.
#[derive(Clone, Copy, Debug)]
enum Event {
    Phase(Phase),
    Mic(bool),
    Levels(f64, f64),
    Reduce(bool),
    Style(usize),
    Small(bool),
    Look(bool),
    /// The shutter's last ring opened (the Iris's light reflex).
    Wake(f64),
    /// Nothing changes: the face is stepped on.
    Hold,
}

impl Event {
    /// A frame that starts with this event may move at once (see the module docs).
    fn named(self, inputs: &FaceInputs) -> bool {
        match self {
            Event::Style(i) => !std::ptr::eq(STYLES[i], inputs.style),
            Event::Reduce(on) => on != inputs.reduced_motion,
            Event::Small(on) => on != inputs.small,
            Event::Look(on) => on != inputs.look.is_some(),
            _ => false,
        }
    }

    fn apply(self, inputs: &mut FaceInputs) {
        match self {
            Event::Phase(p) => inputs.phase = p,
            Event::Mic(on) => inputs.audio_enabled = on,
            Event::Levels(i, o) => (inputs.input, inputs.output) = (i, o),
            Event::Reduce(on) => inputs.reduced_motion = on,
            Event::Style(i) => inputs.style = STYLES[i],
            Event::Small(on) => inputs.small = on,
            Event::Look(on) => {
                inputs.look = on.then_some(PoseScales {
                    level_gain: 1.6,
                    ..PoseScales::DEFAULT
                })
            }
            Event::Wake(_) | Event::Hold => {}
        }
    }
}

fn phase() -> impl Strategy<Value = Phase> {
    prop_oneof![
        Just(Phase::Idle),
        Just(Phase::Listening),
        Just(Phase::Armed),
        Just(Phase::Thinking),
        Just(Phase::Speaking),
    ]
}

/// A level as a host may send one: silence, full, anything between, and now and then a value no mic gives.
fn level() -> impl Strategy<Value = f64> {
    prop_oneof![
        4 => 0.0..=1.0f64,
        2 => Just(0.0),
        2 => Just(1.0),
        1 => prop_oneof![Just(f64::NAN), Just(f64::INFINITY), Just(-0.5), Just(7.0)],
    ]
}

fn event() -> impl Strategy<Value = Event> {
    prop_oneof![
        6 => phase().prop_map(Event::Phase),
        3 => any::<bool>().prop_map(Event::Mic),
        6 => (level(), level()).prop_map(|(i, o)| Event::Levels(i, o)),
        1 => any::<bool>().prop_map(Event::Reduce),
        2 => (0..STYLES.len()).prop_map(Event::Style),
        1 => any::<bool>().prop_map(Event::Small),
        1 => any::<bool>().prop_map(Event::Look),
        1 => (0.0..0.8f64).prop_map(Event::Wake),
        3 => Just(Event::Hold),
    ]
}

/// A host's frame interval: a 120 Hz display, 60 Hz, a dropped frame, the 50 ms every drive clamps to.
fn dt() -> impl Strategy<Value = f64> {
    prop_oneof![
        Just(1.0 / 120.0),
        Just(1.0 / 60.0),
        Just(1.0 / 30.0),
        Just(0.05)
    ]
}

/// One event, then `frames` frames `dt` apart.
#[derive(Clone, Copy, Debug)]
struct Segment {
    event: Event,
    frames: u16,
    dt: f64,
}

fn history() -> impl Strategy<Value = Vec<Segment>> {
    proptest::collection::vec(
        (event(), 1..45u16, dt()).prop_map(|(event, frames, dt)| Segment { event, frames, dt }),
        1..18,
    )
}

/// The target sizes a host draws at: the Glyph's small and large faces, the picker's still, a wide stage.
fn size() -> impl Strategy<Value = [f32; 2]> {
    prop_oneof![
        Just([24.0, 24.0]),
        Just([64.0, 64.0]),
        Just([130.0, 130.0]),
        Just([260.0, 260.0]),
        Just([480.0, 270.0]),
    ]
}

fn start(style: usize) -> FaceInputs {
    FaceInputs {
        style: STYLES[style],
        ..FaceInputs::default()
    }
}

// ----------------------------------------------------------------------------------------------------------- 1. jumps

/// The flashes a style draws by design: params that step up at once and must not rise again within their gap (WCAG
/// 2.3.1's three flashes a second): the driver's onset kick (every style that declares it), and the Iris's speaking
/// pulse and lock flash (shots with no lead, at most every `reticle::FLASH_GAP_S`).
fn kick_gap(style: &OrbStyle, key: &str) -> Option<f64> {
    if key == KICK {
        return Some(MIN_GAP);
    }
    (style.id == "iris" && matches!(key, "pulse" | "ret_flash")).then_some(FLASH_GAP_S)
}

/// A param whose value wraps by design ([`NAMED_FAST`]).
fn named_fast(style: &OrbStyle, key: &str) -> bool {
    NAMED_FAST
        .iter()
        .any(|(s, k, _)| *s == style.id && *k == key)
}

/// What moved too far between `a` and `b` (`dt` apart) on `style`, or nothing.
fn jumps(style: &OrbStyle, a: &Uniforms, b: &Uniforms, dt: f64) -> Vec<String> {
    let mut out = Vec::new();
    let [ta, aa, ia, oa] = a.clocks_and_levels().map(f64::from);
    let [tb, ab, ib, ob] = b.clocks_and_levels().map(f64::from);
    // The driver's clocks: time at half speed, the flow clock at most 1 a second; neither runs backward.
    for (name, from, to, rate) in [("time", ta, tb, 0.5), ("anim", aa, ab, 1.0)] {
        if to < from - EPS || to - from > rate * dt + EPS {
            out.push(format!("{name} {from:.4} -> {to:.4} in {dt:.4} s"));
        }
    }
    for (name, from, to) in [("input level", ia, ib), ("output level", oa, ob)] {
        if (to - from).abs() > LEVEL_RATE * dt + EPS {
            out.push(format!("{name} {from:.4} -> {to:.4} in {dt:.4} s"));
        }
    }
    for (i, p) in style.params.iter().enumerate() {
        if kick_gap(style, p.key).is_some()
            || named_fast(style, p.key)
            || crate::trail::is_ledger(p.key)
            || crate::voice_shape::is_shape(p.key)
        {
            continue;
        }
        let hidden = HIDDEN_RESETS.iter().any(|(s, k, by, _)| {
            *s == style.id
                && *k == p.key
                && style
                    .param_index(by)
                    .is_some_and(|j| b.param(j).abs() < 1e-3)
        });
        if hidden {
            continue;
        }
        let (from, to) = (f64::from(a.param(i)), f64::from(b.param(i)));
        let span = f64::from(p.max.abs().max(p.min.abs())).max(1e-3);
        let range = f64::from((p.max - p.min).abs()).max(1e-3);
        // A rate is a clock: it moves at most its largest value a second (speed and motion are at most 1).
        let rate = if style.id == "iris" {
            IRIS_RATE
        } else {
            PARAM_RATE
        };
        let bound = if p.integrate {
            span * dt
        } else {
            rate * range * dt
        };
        if (to - from).abs() > bound + EPS * range.max(1.0) {
            out.push(format!(
                "param {} {from:.4} -> {to:.4} in {dt:.4} s (bound {bound:.4})",
                p.key
            ));
        }
    }
    for i in 0..style.colors.len() {
        let (ca, cb) = (a.color(i), b.color(i));
        for k in 0..3 {
            let d = f64::from((cb[k] - ca[k]).abs());
            if d > COLOR_RATE * dt + EPS {
                out.push(format!(
                    "colour {} channel {k} {:.4} -> {:.4} in {dt:.4} s",
                    style.colors[i].key, ca[k], cb[k]
                ));
            }
        }
    }
    out
}

fn finite(u: &Uniforms) -> bool {
    u.as_floats().iter().all(|v| v.is_finite())
}

/// Runs `history` on a face from rest at idle on `style`; calls `frame` with each frame's inputs, uniforms, the
/// interval and whether the frame started a named transition. Returns the last inputs and the clock.
fn run(
    style: usize,
    res: [f32; 2],
    history: &[Segment],
    mut frame: impl FnMut(&FaceInputs, &Uniforms, f64, bool, f64),
) -> (OrbFace, FaceInputs, f64) {
    let mut inputs = start(style);
    let mut face = OrbFace::new(&inputs, 0.0);
    let mut now = 0.0;
    let first = face.step(&inputs, now, res);
    frame(&inputs, &first.uniforms, 0.0, true, now);
    for seg in history {
        let named = seg.event.named(&inputs);
        let was_reduced = inputs.reduced_motion;
        seg.event.apply(&mut inputs);
        for k in 0..seg.frames {
            now += seg.dt;
            if k == 0
                && let Event::Wake(hold) = seg.event
            {
                face.wake(now, hold);
            }
            let out = face.step(&inputs, now, res);
            let at_once = (k == 0 && (named || was_reduced)) || inputs.reduced_motion;
            frame(&inputs, &out.uniforms, seg.dt, at_once, now);
        }
    }
    (face, inputs, now)
}

proptest! {
    #![proptest_config(config(384))]

    /// Property 1: nothing jumps outside a named transition, the kick rises at most every third of a second, and
    /// every uniform is finite.
    #[test]
    fn a_face_never_jumps_outside_a_named_transition(
        style in 0..STYLES.len(),
        res in size(),
        history in history(),
    ) {
        let mut last: Option<(Uniforms, &'static OrbStyle)> = None;
        // Per flash param: its last value, whether it was rising, and when its last flash started.
        let mut kicks: std::collections::BTreeMap<&'static str, (f32, bool, Option<f64>)> = Default::default();
        let mut problems = Vec::new();
        run(style, res, &history, |inputs, u, dt, at_once, now| {
            if !finite(u) {
                problems.push(format!("{} at {now:.3} s: a uniform is not finite ({inputs:?})", inputs.style.id));
            }
            let s = inputs.style;
            if let Some((prev, prev_style)) = last
                && std::ptr::eq(prev_style, s)
                && !at_once
            {
                for j in jumps(s, &prev, u, dt) {
                    problems.push(format!("{} at {now:.3} s: {j}", s.id));
                }
            }
            if at_once {
                kicks.clear();
            }
            for (i, p) in s.params.iter().enumerate() {
                let Some(gap) = kick_gap(s, p.key) else { continue };
                // A flash starts when the value turns up by more than 0.05 after falling or holding; a rise over
                // several frames (a shot's lead) is one flash.
                let value = u.param(i);
                let (was, rising, rose) = kicks.get(p.key).copied().unwrap_or((value, false, None));
                let mut rose = rose;
                if value > was + 0.05 && !rising {
                    if let Some(t) = rose
                        && now - t < gap - 1e-6
                    {
                        problems.push(format!("{} at {now:.3} s: {} rose again {:.3} s after the last", s.id, p.key, now - t));
                    }
                    rose = Some(now);
                }
                kicks.insert(p.key, (value, value > was + 1e-6, rose));
            }
            last = Some((*u, s));
        });
        prop_assert!(problems.is_empty(), "{} problems, first: {:?}", problems.len(), &problems[..problems.len().min(6)]);
    }
}

// ------------------------------------------------------------------------------------------------------------ 2. rest

/// Steps `face` at 60 Hz on `inputs` from `now` until it rests; the frame it rested on and the clock, or `None`.
fn rest(
    face: &mut OrbFace,
    inputs: &FaceInputs,
    mut now: f64,
    res: [f32; 2],
) -> Option<(Uniforms, f64)> {
    for _ in 0..600 {
        now += 1.0 / 60.0;
        let out = face.step(inputs, now, res);
        if out.settled {
            return Some((out.uniforms, now));
        }
    }
    None
}

/// What a resting face's later frame `b` moved from its rest `a`, past [`REST_COLOR`] and [`REST_PARAM`].
fn rest_moved(style: &OrbStyle, a: &Uniforms, b: &Uniforms) -> Vec<String> {
    let mut out = Vec::new();
    if a.clocks_and_levels() != b.clocks_and_levels() {
        out.push(format!(
            "clocks and levels {:?} -> {:?}",
            a.clocks_and_levels(),
            b.clocks_and_levels()
        ));
    }
    for (i, p) in style.params.iter().enumerate() {
        if (a.param(i) - b.param(i)).abs() > REST_PARAM * (p.max - p.min).abs().max(1.0) {
            out.push(format!("param {} {} -> {}", p.key, a.param(i), b.param(i)));
        }
    }
    for (i, c) in style.colors.iter().enumerate() {
        if !near(a.color(i), b.color(i), REST_COLOR) {
            out.push(format!(
                "colour {} {:?} -> {:?}",
                c.key,
                a.color(i),
                b.color(i)
            ));
        }
    }
    out
}

proptest! {
    #![proptest_config(config(256))]

    /// Property 2: after any history, idle (or the mic off at any phase) rests within ten seconds and then asks for
    /// no frame: half a second more of frames are all at rest and draw the same uniforms.
    #[test]
    fn every_face_rests_after_any_history_then_asks_no_frames(
        style in 0..STYLES.len(),
        res in size(),
        history in history(),
        mic in any::<bool>(),
        final_phase in phase(),
        levels in (level(), level()),
        reduced in any::<bool>(),
    ) {
        let (mut face, mut inputs, now) = run(style, res, &history, |_, _, _, _, _| {});
        inputs.audio_enabled = mic;
        inputs.phase = if mic { Phase::Idle } else { final_phase };
        (inputs.input, inputs.output) = levels;
        inputs.reduced_motion = reduced;
        let Some((at_rest, mut now)) = rest(&mut face, &inputs, now, res) else {
            return Err(TestCaseError::fail(format!(
                "{} never rested in 10 s after {} events ({inputs:?})", inputs.style.id, history.len()
            )));
        };
        for k in 0..30 {
            now += 1.0 / 60.0;
            let out = face.step(&inputs, now, res);
            prop_assert!(out.settled, "{}: asked for frame {k} after resting", inputs.style.id);
            let moved = rest_moved(inputs.style, &at_rest, &out.uniforms);
            prop_assert!(moved.is_empty(), "{}: frame {} after resting drew something else: {:?}", inputs.style.id, k, moved);
        }
    }
}

// -------------------------------------------------------------------------------------------------------- 3. mic off

/// Whether two colours are within `tol` on every channel.
fn near(a: [f32; 3], b: [f32; 3], tol: f32) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() <= tol)
}

/// What a mic-off face at rest must wear, or why it does not.
fn wears_the_grey(inputs: &FaceInputs, u: &Uniforms) -> Result<(), String> {
    let style = inputs.style;
    if std::ptr::eq(style, CLASSIC) {
        let g = linear(WARM_GREY);
        for (i, c) in inputs.colors.iter().enumerate() {
            let l = linear(*c);
            let want = display(std::array::from_fn(|k| l[k] + (g[k] - l[k]) * 0.88));
            if !near(u.color(i), want, 2.0 / 255.0) {
                return Err(format!(
                    "classic colour {i} is {:?}, not the grey mix {want:?}",
                    u.color(i)
                ));
            }
        }
        return Ok(());
    }
    if std::ptr::eq(style, IRIS) {
        let grey = style.param_index("grey").map(|i| u.param(i));
        return if grey == Some(1.0) {
            Ok(())
        } else {
            Err(format!("the Iris's grey is {grey:?}, not 1"))
        };
    }
    if let Some(i) = style.param_index(MUTE)
        && u.param(i) != 1.0
    {
        return Err(format!("{}: mute is {}, not 1", style.id, u.param(i)));
    }
    for (i, c) in style.colors.iter().enumerate() {
        let idle = style
            .color_target(OrbState::Idle, c.key)
            .and_then(hex_rgb)
            .unwrap_or([1.0; 3]);
        let want = muted(idle);
        if !near(u.color(i), want, 2.0 / 255.0) {
            return Err(format!(
                "{}: colour {} is {:?}, not the faded {want:?}",
                style.id,
                c.key,
                u.color(i)
            ));
        }
    }
    if style.colors.is_empty() && style.param_index(MUTE).is_none() {
        return Err(format!(
            "{}: no schema colour and no mute param: the mic off cannot grey it",
            style.id
        ));
    }
    Ok(())
}

/// `u` with its clocks, its integrated rates and its undeclared clocks ([`UNDECLARED_CLOCKS`]) zeroed: what a still at
/// rest draws apart from where its clocks stopped.
fn without_clocks(style: &OrbStyle, u: &Uniforms) -> Uniforms {
    let mut out = *u;
    out.set_clocks(0.0, 0.0);
    for (i, p) in style.params.iter().enumerate() {
        if p.integrate || UNDECLARED_CLOCKS.contains(&(style.id, p.key)) {
            out.set_param(i, 0.0);
        }
    }
    out
}

/// Where two mic-off rests differ by more than an 8-bit display can show: a 255th of a colour, a thousandth of a
/// param's range, a thousandth of a level. (The classic disc reports rest within 1e-3 of its grey, so its colour at
/// rest depends on its history by up to 0.6 of a level, which no screen draws.)
fn history_apart(style: &OrbStyle, a: &Uniforms, b: &Uniforms) -> Vec<String> {
    let mut out = Vec::new();
    let (la, lb) = (a.clocks_and_levels(), b.clocks_and_levels());
    for k in 2..4 {
        if (la[k] - lb[k]).abs() > 1e-3 {
            out.push(format!("level {k}: {} vs {}", la[k], lb[k]));
        }
    }
    for (i, p) in style.params.iter().enumerate() {
        if (a.param(i) - b.param(i)).abs() > 1e-3 * (p.max - p.min).abs().max(1.0) {
            out.push(format!("param {}: {} vs {}", p.key, a.param(i), b.param(i)));
        }
    }
    for (i, c) in style.colors.iter().enumerate() {
        if !near(a.color(i), b.color(i), 1.0 / 255.0) {
            out.push(format!(
                "colour {}: {:?} vs {:?}",
                c.key,
                a.color(i),
                b.color(i)
            ));
        }
    }
    out
}

proptest! {
    #![proptest_config(config(256))]

    /// Property 3: after any history the mic off rests in the shared grey, and what it draws then does not depend on
    /// what came before (only on where its clocks stopped).
    #[test]
    fn the_mic_off_ends_in_the_shared_grey_whatever_came_before(
        style in 0..STYLES.len(),
        res in size(),
        history in history(),
        final_phase in phase(),
        levels in (level(), level()),
    ) {
        let (mut face, mut inputs, now) = run(style, res, &history, |_, _, _, _, _| {});
        inputs.audio_enabled = false;
        inputs.reduced_motion = false;
        inputs.phase = final_phase;
        (inputs.input, inputs.output) = levels;
        let Some((u, _)) = rest(&mut face, &inputs, now, res) else {
            return Err(TestCaseError::fail(format!("{}: the mic off never rested", inputs.style.id)));
        };
        // The Iris's reticle (whose head and tail are undeclared clocks) is hidden at the mic-off rest.
        if let Some(i) = inputs.style.param_index("ret_search") {
            prop_assert_eq!(u.param(i), 0.0, "{}: the reticle shows at the mic-off rest", inputs.style.id);
        }
        if let Err(why) = wears_the_grey(&inputs, &u) {
            prop_assert!(false, "{why} (after {} events)", history.len());
        }
        // A fresh face that went straight to the same mic-off inputs.
        let mut fresh = OrbFace::new(&inputs, 0.0);
        let Some((f, _)) = rest(&mut fresh, &inputs, 0.0, res) else {
            return Err(TestCaseError::fail(format!("{}: a fresh mic-off face never rested", inputs.style.id)));
        };
        let (a, b) = (without_clocks(inputs.style, &u), without_clocks(inputs.style, &f));
        let apart = history_apart(inputs.style, &a, &b);
        prop_assert!(apart.is_empty(), "{}: the mic-off rest depends on its history: {apart:?}", inputs.style.id);
    }
}

// ------------------------------------------------------------------------------------------------------- 4. registry

/// Property 4: every registry style is offered with a still and a label. (The Glyph's native sheet lists `STYLES`
/// itself; the pin on the webview picker's ORB_STYLE_CHOICES left with the page,.)
#[test]
fn every_registry_style_is_offered_with_a_still_and_a_label() {
    let mut problems = Vec::new();
    let stills = concat!(env!("CARGO_MANIFEST_DIR"), "/stills");
    for (k, style) in STYLES.iter().enumerate() {
        let id = style.id;
        if style.label.trim().is_empty() || style.name.trim().is_empty() {
            problems.push(format!("{id}: an empty label or name"));
        }
        if STYLES[..k].iter().any(|s| s.id == id) {
            problems.push(format!("{id}: the id is used twice"));
        }
        if STYLES[..k]
            .iter()
            .any(|s| s.name.eq_ignore_ascii_case(style.name))
        {
            problems.push(format!("{id}: the name {} is used twice", style.name));
        }
        if !find(id).is_some_and(|s| std::ptr::eq(s, *style)) {
            problems.push(format!("{id}: find(id) does not return it"));
        }
        if !find_named(style.name).is_some_and(|s| std::ptr::eq(s, *style)) {
            problems.push(format!(
                "{id}: find_named({}) does not return it",
                style.name
            ));
        }
        match std::fs::read(format!("{stills}/{id}.png")) {
            Ok(bytes) if bytes.get(1..4) == Some(b"PNG") => {}
            _ => problems.push(format!(
                "{id}: no still at libs/gpui/gpui-orb-styles/stills/{id}.png"
            )),
        }
        if !offered(true).any(|s| std::ptr::eq(s, *style)) {
            problems.push(format!("{id}: not offered with Labs on"));
        }
        if offered(false).any(|s| std::ptr::eq(s, *style)) == style.labs {
            problems.push(format!(
                "{id}: offered with Labs off is {}, Labs is {}",
                !style.labs, style.labs
            ));
        }
    }
    assert!(problems.is_empty(), "{problems:#?}");
}

// --------------------------------------------------------------------------------------------------------- 5. shutter

/// One step of a shutter's history: maybe turn awake or asleep, then `frames` frames `dt` apart.
#[derive(Clone, Copy, Debug)]
struct ShutterStep {
    awake: Option<bool>,
    reduced: bool,
    frames: u16,
    dt: f64,
}

fn shutter_history() -> impl Strategy<Value = Vec<ShutterStep>> {
    proptest::collection::vec(
        (
            prop_oneof![2 => Just(None), 3 => any::<bool>().prop_map(Some)],
            prop_oneof![9 => Just(false), 1 => Just(true)],
            1..40u16,
            dt(),
        )
            .prop_map(|(awake, reduced, frames, dt)| ShutterStep {
                awake,
                reduced,
                frames,
                dt,
            }),
        1..16,
    )
}

/// The shutter's moving values: each ring's blade (0 shut, 1 gone), the bezel's alpha, the bezel's light.
fn shutter_values(f: &ShutterFrame) -> Vec<f32> {
    let u = &f.uniforms.0;
    let (progress, closing, rings) = (u[9], u[10] > 0.5, u[8] as u32);
    let mut out: Vec<f32> = (0..=rings)
        .map(|r| ring_gone(r, rings, progress, closing))
        .collect();
    out.extend([u[13], u[14]]);
    out
}

proptest! {
    #![proptest_config(config(512))]

    /// Property 5: the hex shutter never jumps outside a Reduce Motion landing, and rests once its last move ends.
    #[test]
    fn the_hex_shutter_never_jumps_and_rests_after_any_wakes_and_sleeps(
        style in 0..STYLES.len(),
        res in size(),
        start_awake in any::<bool>(),
        history in shutter_history(),
    ) {
        let mut shutter = HexShutter::for_style(STYLES[style], start_awake);
        let mut now = 0.0;
        let mut prev = shutter_values(&shutter.frame(now, res));
        let mut last_turn = 0.0;
        for step in &history {
            if let Some(awake) = step.awake {
                let turns = awake != shutter.awake();
                let before = shutter_values(&shutter.frame(now, res));
                shutter.set_awake(awake, now, step.reduced);
                if step.reduced {
                    // Reduce Motion may change during a play without another
                    // mic toggle. Require the exact cold-start frame now.
                    let rest = HexShutter::for_style(STYLES[style], awake).frame(now, res);
                    prop_assert_eq!(shutter.frame(now, res), rest);
                    prev = shutter_values(&rest);
                }
                if turns {
                    last_turn = now;
                    // A wake or a sleep, from rest or turned back mid-move, starts where the shutter is: the same
                    // instant drawn before and after the turn is the same picture (a Reduce Motion landing excepted).
                    if !step.reduced {
                        let after = shutter_values(&shutter.frame(now, res));
                        for (i, (a, b)) in before.iter().zip(&after).enumerate() {
                            prop_assert!(
                                (a - b).abs() <= 0.02,
                                "{} at {now:.3} s: turning {} moved shutter value {i} {a:.3} -> {b:.3} at once",
                                STYLES[style].id, if awake { "awake" } else { "asleep" }
                            );
                        }
                    }
                }
            }
            for _ in 0..step.frames {
                now += step.dt;
                let f = shutter.frame(now, res);
                let values = shutter_values(&f);
                prop_assert!(values.iter().all(|v| v.is_finite()), "a shutter value is not finite at {now:.3} s");
                {
                    // The designed speeds: a ring's blade (easeInOutCubic, slope 3, over 45 % of a 0.48 to 0.61 s
                    // move) peaks near 14 of its travel a second; the bezel's fade (0.12 to 0.15 s) near 25.
                    let n = values.len();
                    for (i, (a, b)) in prev.iter().zip(&values).enumerate() {
                        let rate = if i + 2 >= n { 30.0 } else { 15.0 };
                        prop_assert!(
                            f64::from((b - a).abs()) <= rate * step.dt + 0.02,
                            "{} at {now:.3} s: shutter value {i} {a:.3} -> {b:.3} in {:.4} s", STYLES[style].id, step.dt
                        );
                    }
                }
                prev = values;
            }
        }
        // The last move ends within its length, then the shutter rests.
        let end = last_turn + OPEN_S.max(CLOSE_S) + 0.1;
        while now < end {
            now += 1.0 / 60.0;
            prev = shutter_values(&shutter.frame(now, res));
        }
        let rest = shutter.frame(now + 1.0 / 60.0, res);
        prop_assert!(rest.settled, "the shutter is still moving {:.2} s after its last turn", now - last_turn);
        prop_assert_eq!(rest.draw, !shutter.awake(), "at rest awake it is not drawn, asleep it is");
        let again = shutter.frame(now + 0.5, res);
        prop_assert_eq!(again, rest, "the resting shutter moved");
        prop_assert_eq!(shutter_values(&again), prev, "the resting shutter is not where its last frame left it");
    }
}

// ------------------------------------------------------------------------------------------- found by the properties

/// The classic disc's wobble clock (`animation`: the surface time plus a twentieth of the body's turn) never runs
/// backward. The turn was wrapped at a full circle, so the clock dropped by 0.31 once a turn (every 7 s while thinking,
/// 24 s while speaking) and the rim's wobble jolted; the web disc did the same. Found by property 1's soak
/// (`PROPTEST_RNG_SEED=987654321 PROPTEST_CASES=3000`), failing before the fix.
#[test]
fn the_classic_wobble_clock_never_runs_backward() {
    let i = CLASSIC
        .param_index("animation")
        .expect("the classic disc's animation param");
    for phase in [Phase::Thinking, Phase::Speaking, Phase::Listening] {
        let inputs = FaceInputs {
            phase,
            input: 0.4,
            output: 0.6,
            ..FaceInputs::default()
        };
        let mut face = OrbFace::new(&inputs, 0.0);
        let mut last = f32::MIN;
        for k in 1..=(60 * 40) {
            let now = f64::from(k) / 60.0;
            let value = face.step(&inputs, now, [128.0; 2]).uniforms.param(i);
            assert!(
                value >= last - 1e-5,
                "{phase:?} at {now:.2} s: the wobble clock ran back from {last} to {value}"
            );
            last = value;
        }
    }
}
