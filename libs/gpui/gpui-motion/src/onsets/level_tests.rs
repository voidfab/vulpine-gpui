use super::*;

const DT: f64 = 1.0 / 60.0;

/// A syllable train: `hz` bursts a second of a 0.8 level, silence between.
fn syllables(hz: f64, t: f64) -> f64 {
    if (t * hz).fract() < 0.4 {
        0.8
    } else {
        0.0
    }
}

/// An onset lifts the envelope at once and it decays after, back to rest with no voice.
#[test]
fn an_onset_kicks_and_the_kick_decays_to_rest() {
    let mut o = Kick::default();
    let quiet: Vec<f32> = (1..=30)
        .map(|k| o.step(Some(0.0), false, false, k as f64 * DT))
        .collect();
    assert!(quiet.iter().all(|k| *k == 0.0), "silence never kicks");
    let first = o.step(Some(0.8), false, false, 31.0 * DT);
    assert!(first >= 0.4, "an onset kicks: {first}");
    let mut last = first;
    for k in 32..=50 {
        let v = o.step(Some(0.8), false, false, k as f64 * DT);
        assert!(v <= last, "a held level decays the kick: {v} after {last}");
        last = v;
    }
    let rested = (51..=400).find(|k| {
        o.step(None, false, false, *k as f64 * DT);
        o.at_rest()
    });
    assert!(rested.is_some(), "the envelope comes to rest with no voice");
}

/// However fast the syllables come, the envelope jumps at most three times a second (WCAG 2.3.1).
#[test]
fn onsets_fire_at_most_three_times_a_second() {
    let mut o = Kick::default();
    let mut jumps = Vec::new();
    let mut last = 0.0f32;
    for k in 1..=(10.0 / DT) as usize {
        let t = k as f64 * DT;
        let v = o.step(Some(syllables(8.0, t)), false, false, t);
        if v > last + 1e-6 {
            jumps.push(t);
        }
        last = v;
    }
    assert!(
        jumps.len() >= 20,
        "a fast voice still kicks: {}",
        jumps.len()
    );
    for pair in jumps.windows(2) {
        assert!(
            pair[1] - pair[0] >= MIN_GAP - 1e-9,
            "two onsets {:.3} s apart",
            pair[1] - pair[0]
        );
    }
}

/// The wake word heard kicks once on its way in, not every frame it is held.
#[test]
fn the_wake_kicks_once() {
    let mut o = Kick::default();
    let woke = o.step(None, true, false, DT);
    assert_eq!(woke, 1.0);
    let held: Vec<f32> = (2..=120)
        .map(|k| o.step(None, true, false, k as f64 * DT))
        .collect();
    assert!(
        held.windows(2).all(|w| w[1] <= w[0]),
        "a held wake only decays"
    );
}

/// Under Reduce Motion the envelope is 0, whatever the voice.
#[test]
fn reduce_motion_never_kicks() {
    let mut o = Kick::default();
    for k in 1..=240 {
        let t = k as f64 * DT;
        assert_eq!(o.step(Some(syllables(3.0, t)), k == 1, true, t), 0.0);
    }
    assert!(o.at_rest());
}

// ----: the numbers the follower had in vulpine_gpui_orb_styles::onsets, before it moved ----------------

/// One step of the script: the voice's level (`None`: no voice drives the face), the wake heard, Reduce Motion, the
/// host's clock in seconds.
type Step = (Option<f64>, bool, bool, f64);

/// A scripted voice that reaches every branch of the follower: silence, syllables at several rates and levels, no voice,
/// the wake held and let go, a stall past the longest step, a clock that goes back and one that repeats, levels that
/// are not finite or out of 0..1, Reduce Motion on and off mid-voice, jittered frame times and the settle to rest.
fn script() -> Vec<Step> {
    let mut steps = Vec::new();
    let mut t = 0.0_f64;
    for _ in 0..60 {
        t += 1.0 / 60.0;
        steps.push((Some(0.0), false, false, t));
    }
    for k in 0..240 {
        t += 1.0 / 60.0;
        let level = if (t * 5.0).fract() < 0.4 {
            0.3 + 0.5 * (k % 7) as f64 / 6.0
        } else {
            0.05
        };
        steps.push((Some(level), false, false, t));
    }
    for _ in 0..30 {
        t += 1.0 / 30.0;
        steps.push((None, false, false, t));
    }
    for k in 0..60 {
        t += 1.0 / 120.0;
        steps.push((None, k < 40, false, t));
    }
    t += 0.5;
    steps.push((Some(0.9), false, false, t));
    steps.push((Some(0.2), false, false, t - 0.1));
    steps.push((Some(0.95), false, false, t));
    for level in [f64::NAN, f64::INFINITY, -1.0, 2.0, f64::NEG_INFINITY, 0.7] {
        t += 0.1;
        steps.push((Some(level), false, false, t));
    }
    for k in 0..60 {
        t += 1.0 / 60.0;
        steps.push((Some(if k % 10 < 4 { 0.8 } else { 0.1 }), k == 30, k < 40, t));
    }
    for k in 0..180 {
        t += 1.0 / 60.0 + if k % 3 == 0 { 0.004 } else { -0.002 };
        let level = if (t * 8.0).fract() < 0.4 {
            0.6 + 0.04 * (k % 5) as f64
        } else {
            0.0
        };
        steps.push((Some(level), k == 90, false, t));
    }
    for _ in 0..180 {
        t += 1.0 / 60.0;
        steps.push((None, false, false, t));
    }
    steps
}

/// Each step's envelope (its bits) and whether the follower is at rest after it.
fn trace(steps: &[Step]) -> Vec<(u32, bool)> {
    let mut kick = Kick::default();
    steps
        .iter()
        .map(|&(level, armed, still, now)| {
            (
                kick.step(level, armed, still, now).to_bits(),
                kick.at_rest(),
            )
        })
        .collect()
}

/// FNV-1a over the trace: the envelope's bits, little-endian, then the rest flag.
fn digest(trace: &[(u32, bool)]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &(bits, rest) in trace {
        for b in bits.to_le_bytes().into_iter().chain([u8::from(rest)]) {
            h = (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    h
}

/// The old follower's trace over [`script`], read on one Mac from `vulpine_gpui_orb_styles::onsets::Onsets`
/// before this follower (819 steps): its digest, and a sample of its steps as (step, the envelope's bits, at rest).
const GOLDEN_LEN: usize = 819;
const GOLDEN_DIGEST: u64 = 0xdd50_e5d0_25aa_0b78;
const GOLDEN_STEPS: [(usize, u32, bool); 22] = [
    (60, 0x3f66_6666, false),
    (61, 0x3f59_15fd, false),
    (70, 0x3efe_197a, false),
    (83, 0x3f71_26ef, false),
    (330, 0x3f80_0000, false),
    (331, 0x3f78_7e43, false),
    (345, 0x3f23_d11b, false),
    (390, 0x3f80_0000, false),
    (391, 0x3f80_0000, false),
    (392, 0x3f56_2286, false),
    (397, 0x3eaf_5ea2, false),
    (398, 0x3f80_0000, false),
    (399, 0x0000_0000, true),
    (439, 0x3f80_0000, false),
    (440, 0x3f71_34e1, false),
    (459, 0x3e99_7a95, false),
    (460, 0x3f80_0000, false),
    (600, 0x3f3c_bf9f, false),
    (639, 0x3e8a_36b3, false),
    (700, 0x3bea_548c, false),
    (733, 0x3a83_7706, false),
    (734, 0x0000_0000, true),
];

/// The follower in its new home gives the old one's numbers bit for bit: every step's envelope and rest flag.
#[test]
fn the_follower_keeps_the_numbers_it_had_in_orb_styles() {
    let tr = trace(&script());
    assert_eq!(tr.len(), GOLDEN_LEN);
    for (step, bits, rest) in GOLDEN_STEPS {
        assert_eq!(
            tr[step],
            (bits, rest),
            "step {step}: {} against {}",
            f32::from_bits(tr[step].0),
            f32::from_bits(bits)
        );
    }
    assert_eq!(digest(&tr), GOLDEN_DIGEST, "the trace moved");
}
