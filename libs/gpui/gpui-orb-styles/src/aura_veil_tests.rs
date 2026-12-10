//! Aura is a curtain of light bent into a hoop. Its six lines are the folds of one pleated veil; between them the veil
//! hangs, combed with rays that stream along it. These hold, on the GPU:
//!
//! - the colouring is untouched: with the veil off and upstream's two voice knobs back (Swell 0.17, Voice glow 1) every
//!   frame is the base shader (`aura_base_fixture`, the text), byte for byte;
//! - the veil hangs between the folds only, and its light varies along the ribbon (the rays);
//! - live and quiet (listening, the mic on, nobody talking) it streams along the ribbon from the first seconds and
//!   never pulses: judged on the ribbon's own pixels against the shader's own two ends (a frozen picture and pictures
//!   20 s and more apart), with a step bar taken from those ends, a breath guard shown to see a breath, and no pinwheel
//!   (the method);
//! - the voice never swells or brightens it: with the bend held off a loud phrase leaves its size and its light where
//!   they were (upstream's knobs swell and brighten it, the control); over a spoken reply the part of its light that
//!   follows the voice is under 5 % (upstream's knobs: several times that, the control), and its light and size
//!   swing less than they do on upstream's knobs;
//! - at Idle, and in every state under Reduce Motion, it is one still frame, the veil in it.

use crate::alive_tests::gpu;
use crate::render::{picture, picture_float, StyleRenderer, FLOAT_FORMAT, PICTURE_FORMAT};
use crate::{find, FaceInputs, OrbFace, OrbStyle, Phase, Uniforms};

const SIDE: u32 = 128;
const HZ: f64 = 60.0;
const TAU: f64 = std::f64::consts::TAU;
/// The ribbon's own pixels: the annulus from 0.40 to 0.94 of the half side, cut into 36 sectors of 3 radial bands.
const SECTORS: usize = 36;
const BANDS: usize = 3;

fn aura() -> &'static OrbStyle {
    find("aura").expect("aura")
}

fn knob(key: &str) -> usize {
    aura()
        .param_index(key)
        .unwrap_or_else(|| panic!("Aura declares {key}"))
}

/// Upstream's voice knobs back on a frame's uniforms: the phrase swells the hoop and the voice brightens it.
fn upstream_voice(u: &mut Uniforms) {
    u.set_param(knob("zoom"), 0.17);
    u.set_param(knob("lift"), 1.0);
}

/// Luma of an RGBA8 picture, pixel by pixel (Rec. 709 weights on the stored values, 0..255).
fn luma_grid(rgba: &[u8]) -> Vec<f64> {
    rgba.as_chunks::<4>()
        .0
        .iter()
        .map(|p| 0.2126 * f64::from(p[0]) + 0.7152 * f64::from(p[1]) + 0.0722 * f64::from(p[2]))
        .collect()
}

/// A pixel's place: (its radius as a share of the half side, its angle).
fn polar(i: usize, side: u32) -> (f64, f64) {
    let half = f64::from(side) / 2.0;
    let x = ((i % side as usize) as f64 + 0.5 - half) / half;
    let y = (half - (i / side as usize) as f64 - 0.5) / half;
    (x.hypot(y), y.atan2(x))
}

/// The ribbon's sector cells: the mean luma of each sector's three bands, the sectors turned by `turn` first.
fn ribbon_cells(luma: &[f64], side: u32, turn: f64) -> Vec<f64> {
    let (mut sum, mut n) = (vec![0.0; SECTORS * BANDS], vec![0.0; SECTORS * BANDS]);
    for (i, v) in luma.iter().enumerate() {
        let (rho, angle) = polar(i, side);
        if !(0.40..0.94).contains(&rho) {
            continue;
        }
        let sector = (((angle - turn).rem_euclid(TAU)) / TAU * SECTORS as f64) as usize % SECTORS;
        let band = (((rho - 0.40) / 0.18) as usize).min(BANDS - 1);
        sum[sector * BANDS + band] += v;
        n[sector * BANDS + band] += 1.0;
    }
    sum.iter()
        .zip(&n)
        .map(|(s, n)| s / f64::max(*n, 1.0))
        .collect()
}

/// What varies along the ribbon: each band's own mean round the hoop taken off its cells (a hoop is bright on its line
/// and dark inside it in every frame; that is the figure, not its motion).
fn along(cells: &[f64]) -> Vec<f64> {
    let mut out = cells.to_vec();
    for band in 0..BANDS {
        let mean = (0..SECTORS).map(|s| cells[s * BANDS + band]).sum::<f64>() / SECTORS as f64;
        for s in 0..SECTORS {
            out[s * BANDS + band] -= mean;
        }
    }
    out
}

/// Pearson's correlation of two pictures' variation along the ribbon (1 the same picture, 0 unrelated).
fn correlation(a: &[f64], b: &[f64]) -> f64 {
    let (a, b) = (along(a), along(b));
    let (mut ab, mut aa, mut bb) = (0.0, 0.0, 0.0);
    for (x, y) in a.iter().zip(&b) {
        ab += x * y;
        aa += x * x;
        bb += y * y;
    }
    if aa * bb < 1e-12 {
        return 1.0;
    }
    ab / (aa * bb).sqrt()
}

/// The mean absolute change of the cells, as a share of the mean cell.
fn change(a: &[f64], b: &[f64]) -> f64 {
    let mean = a.iter().sum::<f64>() / a.len() as f64;
    a.iter().zip(b).map(|(x, y)| (y - x).abs()).sum::<f64>() / a.len() as f64 / mean.max(1e-9)
}

/// The picture's mean luma and its light's mean radius (luma-weighted, a share of the half side).
fn light_and_radius(luma: &[f64], side: u32) -> (f64, f64) {
    let (mut sum, mut moment) = (0.0, 0.0);
    for (i, v) in luma.iter().enumerate() {
        sum += v;
        moment += v * polar(i, side).0;
    }
    (sum / luma.len() as f64, moment / sum.max(1e-9))
}

/// The ribbon's own light: the mean luma of the annulus the hoop lies on (0.40 to 0.94 of the half side), the glass
/// inside it and the stage outside it left out, so a swing is not diluted by pixels that never change.
fn ribbon_light(luma: &[f64], side: u32) -> f64 {
    let (mut sum, mut n) = (0.0, 0.0);
    for (i, v) in luma.iter().enumerate() {
        if (0.40..0.94).contains(&polar(i, side).0) {
            sum += v;
            n += 1.0;
        }
    }
    sum / f64::max(n, 1.0)
}

/// The deepest periodic part of `series` (sampled `rate` times a second) between `low` and `high` Hz, as a share of its
/// mean, and where: the straight-line trend is taken off, the rest is weighed by a Hann window and read at every whole
/// number of cycles in the run that falls in the band (a pure sine of amplitude a reads a). The breath guard.
fn deepest_period(series: &[f64], rate: f64, low: f64, high: f64) -> (f64, f64) {
    let n = series.len() as f64;
    let mean = series.iter().sum::<f64>() / n;
    let mid = (n - 1.0) / 2.0;
    let (mut num, mut den) = (0.0, 0.0);
    for (i, v) in series.iter().enumerate() {
        num += (i as f64 - mid) * (v - mean);
        den += (i as f64 - mid) * (i as f64 - mid);
    }
    let slope = num / den;
    let (mut best, mut at) = (0.0, 0.0);
    let mut cycles = 1.0;
    while cycles * rate / n <= high {
        let hz = cycles * rate / n;
        if hz >= low {
            let (mut re, mut im, mut weight) = (0.0, 0.0, 0.0);
            for (i, v) in series.iter().enumerate() {
                let i = i as f64;
                let hann = 0.5 - 0.5 * (TAU * i / (n - 1.0)).cos();
                let x = v - mean - slope * (i - mid);
                re += hann * x * (TAU * cycles * i / n).cos();
                im += hann * x * (TAU * cycles * i / n).sin();
                weight += hann;
            }
            let depth = 2.0 * (re * re + im * im).sqrt() / weight / mean;
            if depth > best {
                (best, at) = (depth, hz);
            }
        }
        cycles += 1.0;
    }
    (best, at)
}

/// The base shader (the `aura.wgsl`), on Aura's own table: the new knobs are uniforms it
/// never reads.
fn base_aura() -> &'static OrbStyle {
    Box::leak(Box::new(OrbStyle {
        frag: Box::leak(
            [
                include_str!("opal.wgsl"),
                include_str!("skin.wgsl"),
                crate::aura_base_fixture::AURA_WGSL,
            ]
            .concat()
            .into_boxed_str(),
        ),
        ..*aura()
    }))
}

/// The colouring is untouched, and the earlier look is three knobs away: with the veil off, Swell at upstream's 0.17
/// and Voice glow at 1, Aura draws the base shader byte for byte, in every state, with motion
/// and under Reduce Motion: a voice that rises and falls heard (so the phrase's followers are caught mid-glide, at
/// three moments), the pointer near the rim (the face bends a waiting or thinking hoop toward it), and, on each of
/// those frames again, the hover bend and the loudest phrase put on by hand (the bend at 0.6 toward the rim, every
/// voice follower at 0.9), so the bend's and the split's own code is compared too.
#[test]
fn with_the_veil_off_and_upstreams_voice_knobs_aura_is_the_frame_it_was_byte_for_byte() {
    let gpu = gpu();
    let now = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, aura());
    let then = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, base_aura());
    let veil = knob("veil");
    let mut off = Vec::new();
    for side in [128u32, 260] {
        for phase in [
            Phase::Idle,
            Phase::Listening,
            Phase::Thinking,
            Phase::Speaking,
        ] {
            for reduced in [false, true] {
                let inputs = FaceInputs {
                    style: aura(),
                    phase,
                    input: 0.8,
                    output: 0.8,
                    reduced_motion: reduced,
                    ..FaceInputs::default()
                };
                let mut inputs = inputs;
                let mut face = OrbFace::new(&inputs, 0.0);
                face.set_pointer(Some([0.8, 0.1]));
                let res = [side as f32; 2];
                for k in 0..=120u32 {
                    let at = f64::from(k) / 60.0;
                    let voice = 0.5 + 0.4 * (at * 5.0).sin();
                    (inputs.input, inputs.output) = (voice, voice);
                    let mut u = face.step(&inputs, at, res).uniforms;
                    if ![75, 100, 120].contains(&k) {
                        continue;
                    }
                    u.set_param(veil, 0.0);
                    upstream_voice(&mut u);
                    let mut by_hand = u;
                    by_hand.set_param(knob(crate::hover::X), 0.8);
                    by_hand.set_param(knob(crate::hover::Y), 0.1);
                    by_hand.set_param(knob(crate::hover::AMOUNT), 0.6);
                    for key in ["voice_soft", "voice_soft_lo", "voice_soft_mid", "voice_hi"] {
                        by_hand.set_param(knob(key), 0.9);
                    }
                    for (what, u) in [
                        ("the face's frame", &u),
                        ("bend and phrase by hand", &by_hand),
                    ] {
                        let a = picture(&gpu.device, &gpu.queue, &now, u, (side, side));
                        let b = picture(&gpu.device, &gpu.queue, &then, u, (side, side));
                        if a != b {
                            let n = a.iter().zip(&b).filter(|(x, y)| x != y).count();
                            off.push(format!(
                                "{side} px {phase:?} reduced {reduced} step {k}, {what}: {n} bytes differ"
                            ));
                        }
                    }
                }
            }
        }
    }
    assert!(off.is_empty(), "{off:?}");
}

/// The face's uniforms a second into `phase` at `side` px, the voice quiet.
fn settled(phase: Phase, side: u32) -> Uniforms {
    let inputs = FaceInputs {
        style: aura(),
        phase,
        input: 0.0,
        output: 0.0,
        ..FaceInputs::default()
    };
    let mut face = OrbFace::new(&inputs, 0.0);
    let res = [side as f32; 2];
    let mut u = face.step(&inputs, 0.0, res).uniforms;
    for k in 1..=60 {
        u = face.step(&inputs, f64::from(k) / 60.0, res).uniforms;
    }
    u
}

/// The veil: light added between the folds and nowhere else, uneven along the ribbon (its rays and surges), on a face
/// at rest and on a listening one.
#[test]
fn the_veil_hangs_between_the_folds_and_is_combed_with_rays() {
    const SIDE: u32 = 256;
    let gpu = gpu();
    let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, FLOAT_FORMAT, aura());
    let veil = knob("veil");
    assert!(
        aura().params[veil].default > 0.0,
        "the veil ships on (default {})",
        aura().params[veil].default
    );
    for phase in [Phase::Idle, Phase::Listening] {
        let with = settled(phase, SIDE);
        let mut without = with;
        without.set_param(veil, 0.0);
        let luma = |u: &Uniforms| -> Vec<f64> {
            picture_float(&gpu.device, &gpu.queue, &renderer, u, (SIDE, SIDE))
                .chunks(4)
                .map(|p| f64::from(0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2]))
                .collect()
        };
        let (a, b) = (luma(&without), luma(&with));
        let (mut gain, mut inside, mut base) = (0.0, 0.0, 0.0);
        let mut by_sector = vec![0.0; SECTORS];
        for (i, (x, y)) in a.iter().zip(&b).enumerate() {
            let g = (y - x).max(0.0);
            let (rho, angle) = polar(i, SIDE);
            base += x;
            gain += g;
            if (0.40..0.97).contains(&rho) {
                inside += g;
            }
            by_sector[(angle.rem_euclid(TAU) / TAU * SECTORS as f64) as usize % SECTORS] += g;
        }
        let mean = by_sector.iter().sum::<f64>() / SECTORS as f64;
        let uneven = (by_sector
            .iter()
            .map(|v| (v - mean) * (v - mean))
            .sum::<f64>()
            / SECTORS as f64)
            .sqrt()
            / mean.max(1e-9);
        eprintln!(
            "aura's veil {phase:?}: adds {:.1} % to the light, {:.1} % of it on the ribbon's annulus, unevenness along the ribbon {uneven:.2}",
            gain / base * 100.0,
            inside / gain.max(1e-9) * 100.0
        );
        assert!(
            gain > 0.04 * base,
            "{phase:?}: the veil is there to see ({:.2} % of the light)",
            gain / base * 100.0
        );
        assert!(
            inside > 0.97 * gain,
            "{phase:?}: it hangs on the ribbon, not on the glass ({:.1} %)",
            inside / gain * 100.0
        );
        assert!(
            uneven > 0.15,
            "{phase:?}: it is combed, not a flat fill (unevenness {uneven:.2})"
        );
    }
}

/// Live and quiet for 40 s from the first frame (listening, the mic on, nobody talking), on the ribbon's own pixels:
///
/// - something to see within the first seconds: from the first second to the third (the half second a state takes to
///   glide in is left out, so this is the look's own motion) the ribbon's cells change by at least half of what two
///   pictures 25 s apart differ by (the shader's own unrelated end);
/// - three seconds apart, what varies along the ribbon has gone at least half of the way from a frozen picture
///   (correlation 1, what Idle draws) to pictures 20 s to 30 s apart;
/// - no pinwheel: under the best turn of the earlier picture (every 10 degrees) it has still gone half of the way from 1
///   to what the best turn gives two unrelated pictures;
/// - nothing swells: the light's mean radius holds within 2 %;
/// - no pulse, on the ribbon's own light (`ribbon_light`: the hoop's annulus, the glass left out). The step bar is the
///   shader's own: from one tenth of a second to the next, after the first second (the state's glide in is not the
///   look's), the ribbon's light moves less than the lights of two pictures 20 s to 30 s apart differ by (the frozen
///   end is 0, a still; the unrelated end is how far apart two arrangements of the same ribbon are; a voice pump steps
///   several times that). Half a second apart the change of the mean is a small part of the change there is
///   (together-ness under a third); and the ribbon's light has no periodic part between 0.1 and 1 Hz as deep as 5 %
///   (the same measure reads a 10 % breath put on the series, at the better of two phases a quarter of a cycle apart).
///   Its whole wander over 20 s is held under 15 %.
#[test]
fn aura_streams_along_its_ribbon_from_the_first_seconds_and_never_pulses_live_and_quiet() {
    let gpu = gpu();
    let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, aura());
    let inputs = FaceInputs {
        style: aura(),
        phase: Phase::Listening,
        audio_enabled: true,
        ..FaceInputs::default()
    };
    let mut face = OrbFace::new(&inputs, 0.0);
    let (mut cells, mut lumas, mut lights, mut radii) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let mut ribbon = Vec::new();
    let mut now = 0.0;
    for k in 0..=(40.0 * HZ) as usize {
        now += 1.0 / HZ;
        let u = face.step(&inputs, now, [SIDE as f32; 2]).uniforms;
        if k % 6 != 0 {
            continue;
        }
        let luma = luma_grid(&picture(
            &gpu.device,
            &gpu.queue,
            &renderer,
            &u,
            (SIDE, SIDE),
        ));
        let (light, radius) = light_and_radius(&luma, SIDE);
        lights.push(light);
        radii.push(radius);
        ribbon.push(ribbon_light(&luma, SIDE));
        if k % 30 == 0 {
            cells.push(ribbon_cells(&luma, SIDE, 0.0));
            lumas.push(luma);
        }
    }
    let plain_at = |lag: usize| -> f64 {
        let pairs = cells.len() - lag;
        (0..pairs)
            .map(|k| correlation(&cells[k], &cells[k + lag]))
            .sum::<f64>()
            / pairs as f64
    };
    let turned_at = |lag: usize, every: usize| -> f64 {
        let ks: Vec<usize> = (0..cells.len() - lag).step_by(every).collect();
        ks.iter()
            .map(|&k| {
                (0..SECTORS)
                    .map(|step| {
                        let turn = step as f64 * TAU / SECTORS as f64;
                        correlation(&ribbon_cells(&lumas[k], SIDE, turn), &cells[k + lag])
                    })
                    .fold(f64::MIN, f64::max)
            })
            .sum::<f64>()
            / ks.len() as f64
    };
    let early = change(&cells[2], &cells[6]);
    let unrelated = (0..30)
        .step_by(3)
        .map(|k| change(&cells[k], &cells[k + 50]))
        .sum::<f64>()
        / 10.0;
    let (plain, turned) = (plain_at(6), turned_at(6, 4));
    let far = (plain_at(40) + plain_at(50) + plain_at(60)) / 3.0;
    let far_turned = (turned_at(40, 8) + turned_at(50, 8) + turned_at(60, 8)) / 3.0;
    let (ceiling, turned_ceiling) = ((1.0 + far) / 2.0, (1.0 + far_turned) / 2.0);
    // the ribbon's light ten times a second; the step from the first second on, against the unrelated end
    let mean_light = ribbon.iter().sum::<f64>() / ribbon.len() as f64;
    let step = ribbon[10..]
        .windows(2)
        .map(|w| (w[1] - w[0]).abs() / mean_light)
        .fold(0.0, f64::max);
    let apart: Vec<f64> = [200usize, 250, 300]
        .into_iter()
        .flat_map(|lag| (10..100).step_by(5).map(move |k| (k, k + lag)))
        .map(|(a, b)| (ribbon[b] - ribbon[a]).abs() / mean_light)
        .collect();
    let step_bar = apart.iter().sum::<f64>() / apart.len() as f64;
    let whole_frame = lights.iter().sum::<f64>() / lights.len() as f64;
    let spread = |v: &[f64]| {
        let (lo, hi) = v
            .iter()
            .fold((f64::MAX, f64::MIN), |(lo, hi), x| (lo.min(*x), hi.max(*x)));
        (hi - lo) / (v.iter().sum::<f64>() / v.len() as f64)
    };
    let (wander, size) = (spread(&ribbon[10..210]), spread(&radii));
    let (mut together, mut spans) = (0.0, 0.0);
    for pair in cells.windows(2) {
        let signed = pair[0]
            .iter()
            .zip(&pair[1])
            .map(|(x, y)| y - x)
            .sum::<f64>();
        let absolute = pair[0]
            .iter()
            .zip(&pair[1])
            .map(|(x, y)| (y - x).abs())
            .sum::<f64>();
        together += signed.abs() / absolute.max(1e-9);
        spans += 1.0;
    }
    let together = together / spans;
    let (depth, at) = deepest_period(&ribbon[..400], 10.0, 0.1, 1.0);
    // the control, at two phases a quarter of a cycle apart: the ribbon's own slow part can sit against a breath at one
    // phase and take some of it off, never at both
    let (seen, seen_at) = [0.0, TAU / 4.0]
        .into_iter()
        .map(|phase| {
            let breathing: Vec<f64> = ribbon[..400]
                .iter()
                .enumerate()
                .map(|(i, v)| v * (1.0 + 0.10 * (TAU * i as f64 / 10.0 / 5.5 + phase).sin()))
                .collect();
            deepest_period(&breathing, 10.0, 0.1, 1.0)
        })
        .fold(
            (0.0, 0.0),
            |best, now| if now.0 > best.0 { now } else { best },
        );
    eprintln!(
        "aura live and quiet 40 s: from 1 s to 3 s {:.1} % of the ribbon's light changed (unrelated pictures differ by {:.1} %); 3 s apart correlation {plain:.3} (unrelated {far:.3}, ceiling {ceiling:.3}); under the best turn {turned:.3} (unrelated {far_turned:.3}, ceiling {turned_ceiling:.3}); mean radius spread {:.2} %; on the ribbon's own light (mean {mean_light:.1} of 255, the whole frame's {whole_frame:.1}): largest step a tenth of a second after the first second {:.2} % (two unrelated pictures' lights differ by {:.2} %, the bar), wander over 20 s {:.1} %, together-ness {together:.3}, deepest periodic part {:.2} % at {at:.3} Hz (a 10 % breath every 5.5 s put on it reads {:.2} % at {seen_at:.3} Hz)",
        early * 100.0,
        unrelated * 100.0,
        size * 100.0,
        step * 100.0,
        step_bar * 100.0,
        wander * 100.0,
        depth * 100.0,
        seen * 100.0
    );
    assert!(
        early > 0.5 * unrelated,
        "something to see within the first seconds ({:.1} % against {:.1} %)",
        early * 100.0,
        unrelated * 100.0
    );
    assert!(
        plain < ceiling,
        "three seconds on, the ribbon is at least half way to an unrelated one ({plain:.3}, ceiling {ceiling:.3})"
    );
    assert!(
        turned < turned_ceiling,
        "no turn of the old picture gives the new one: no pinwheel ({turned:.3}, ceiling {turned_ceiling:.3})"
    );
    assert!(size < 0.02, "nothing swells ({:.2} %)", size * 100.0);
    assert!(
        step < step_bar,
        "its light never jumps: a tenth of a second moves it {:.2} %, two unrelated pictures differ by {:.2} %",
        step * 100.0,
        step_bar * 100.0
    );
    assert!(
        wander < 0.15,
        "the ribbon's light wanders {:.1} % over 20 s",
        wander * 100.0
    );
    assert!(
        together < 0.33,
        "the picture changes by moving light about, not by brightening together ({together:.3})"
    );
    assert!(
        seen > 0.08 && (seen_at - 1.0 / 5.5).abs() < 0.03,
        "the measure sees a 10 % breath every 5.5 s ({:.2} % at {seen_at:.3} Hz)",
        seen * 100.0
    );
    assert!(
        depth < 0.05,
        "no breath: the deepest periodic part is {:.2} % of the mean at {at:.3} Hz",
        depth * 100.0
    );
}

/// The radius (in pixels from the centre) where the picture's mean luminance round the centre peaks: the hoop.
fn hoop_and_light(px: &[f32], side: u32) -> (f32, f32) {
    let half = side as f32 / 2.0;
    let bins = side as usize / 2;
    let (mut sum, mut n) = (vec![0.0f32; bins], vec![0usize; bins]);
    let mut light = 0.0;
    for (i, p) in px.chunks(4).enumerate() {
        let x = (i % side as usize) as f32 + 0.5 - half;
        let y = (i / side as usize) as f32 + 0.5 - half;
        let l = 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2];
        light += l;
        let b = (x * x + y * y).sqrt() as usize;
        if b < bins {
            sum[b] += l;
            n[b] += 1;
        }
    }
    let peak = (0..bins)
        .max_by(|a, b| (sum[*a] / n[*a].max(1) as f32).total_cmp(&(sum[*b] / n[*b].max(1) as f32)))
        .unwrap();
    (peak as f32, light)
}

/// The Mercury method's restraint (no pulse, no brightness lift on the voice, a fixed silhouette): with the bend held
/// off (so only size and light can answer), the loudest phrase leaves Aura's hoop where it was and its light within a
/// twentieth. The control is the same frame on upstream's knobs: there the phrase swells the hoop and the syllable
/// brightens it, so the measure sees both.
#[test]
fn a_loud_phrase_neither_swells_nor_brightens_aura() {
    const SIDE: u32 = 256;
    let gpu = gpu();
    let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, FLOAT_FORMAT, aura());
    let base = settled(Phase::Speaking, SIDE);
    let frame = |voice: f32, upstream: bool| {
        let mut u = base;
        u.set_levels(0.0, voice);
        for key in ["voice_soft", "voice_soft_lo", "voice_soft_mid", "voice_hi"] {
            u.set_param(knob(key), voice);
        }
        u.set_param(knob("deform"), 0.0);
        if upstream {
            upstream_voice(&mut u);
        }
        hoop_and_light(
            &picture_float(&gpu.device, &gpu.queue, &renderer, &u, (SIDE, SIDE)),
            SIDE,
        )
    };
    let ((still, still_light), (loud, loud_light)) = (frame(0.0, false), frame(1.0, false));
    let ((was, was_light), (swollen, lit)) = (frame(0.0, true), frame(1.0, true));
    eprintln!(
        "aura, the bend off: silent to loudest the hoop {still} -> {loud} px, its light {still_light:.0} -> {loud_light:.0} ({:+.1} %); on upstream's knobs {was} -> {swollen} px, {was_light:.0} -> {lit:.0} ({:+.1} %)",
        (loud_light / still_light - 1.0) * 100.0,
        (lit / was_light - 1.0) * 100.0
    );
    assert!(
        swollen >= was + 8.0 && lit > 1.1 * was_light,
        "the control: upstream's knobs swell and brighten it ({was} -> {swollen} px, {was_light:.0} -> {lit:.0})"
    );
    assert!(
        (loud - still).abs() <= 1.0,
        "the voice moved the hoop from {still} to {loud} px"
    );
    assert!(
        (loud_light / still_light - 1.0).abs() < 0.05,
        "the voice changed its light from {still_light:.0} to {loud_light:.0}"
    );
}

/// A speech-shaped level `t` seconds in (the clip tool's: syllables on a phrase contour, with pauses).
fn speech(t: f64) -> f64 {
    let syllable = 0.5 - 0.5 * (t * TAU * 4.3).cos();
    let phrase = 0.6 + 0.4 * (t * 0.9).sin().abs();
    let gap = if (t * 0.55).fract() > 0.82 { 0.15 } else { 1.0 };
    syllable * phrase * gap
}

/// The 5th-to-95th percentile spread of a series, as a share of its mean.
fn swing(v: &[f64]) -> f64 {
    let mut s = v.to_vec();
    s.sort_by(f64::total_cmp);
    (s[s.len() * 95 / 100] - s[s.len() * 5 / 100]) / (s.iter().sum::<f64>() / s.len() as f64)
}

/// The part of a light series that follows the voice: the least-squares fit of the light on a constant, the voice's
/// level and its phrase (the two columns of `voice`), and that fit's own swing as a share of the light's mean. A look the
/// voice pumps has most of its swing here; one that only wanders on its own has almost none.
fn voice_locked(light: &[f64], voice: &[[f64; 2]]) -> f64 {
    // normal equations of the three columns (1, level, phrase), solved by Cramer's rule
    let mut m = [[0.0f64; 3]; 3];
    let mut y = [0.0f64; 3];
    for (l, v) in light.iter().zip(voice) {
        let x = [1.0, v[0], v[1]];
        for (i, xi) in x.iter().enumerate() {
            y[i] += xi * l;
            for (j, xj) in x.iter().enumerate() {
                m[i][j] += xi * xj;
            }
        }
    }
    let det = |m: &[[f64; 3]; 3]| {
        m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
            - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
            + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
    };
    let whole = det(&m);
    if whole.abs() < 1e-12 {
        return 0.0;
    }
    let mut beta = [0.0f64; 3];
    for (i, b) in beta.iter_mut().enumerate() {
        let mut swapped = m;
        for (row, value) in swapped.iter_mut().zip(y) {
            row[i] = value;
        }
        *b = det(&swapped) / whole;
    }
    let fit: Vec<f64> = voice
        .iter()
        .map(|v| beta[0] + beta[1] * v[0] + beta[2] * v[1])
        .collect();
    let mean = light.iter().sum::<f64>() / light.len() as f64;
    swing(&fit) * (fit.iter().sum::<f64>() / fit.len() as f64) / mean
}

/// Over eight seconds of a spoken reply (the face's own followers on a speech-shaped level), on the ribbon's own
/// light (`ribbon_light`):
///
/// - the voice does not pump it, as an absolute bar: the part of its light that follows the voice (its level, eased as
///   the driver eases it, and its phrase on voice.ts's slow envelope; `voice_locked`) swings under 5 % of the mean.
///   The control is the same frames on upstream's knobs, where that part must read over 8 %: the measure sees a pump;
/// - its light as a whole swings under 12 %, and less than three quarters of what it does on upstream's knobs. What
///   is left is the ribbon's own slow wander (its pleats slide past each other, faster on the voice's clock, and a
///   veil seen more edge on is brighter): the quiet-room test holds that wander, and it does not follow the voice;
/// - its light's mean radius swings less than three fifths of what it does on upstream's knobs.
#[test]
fn over_a_spoken_reply_the_voice_does_not_pump_auras_light_or_size() {
    let gpu = gpu();
    let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, aura());
    let mut inputs = FaceInputs {
        style: aura(),
        phase: Phase::Speaking,
        audio_enabled: true,
        ..FaceInputs::default()
    };
    let mut face = OrbFace::new(&inputs, 0.0);
    let mut series = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
    let mut voice = Vec::new();
    let (mut level, mut phrase) = (0.0f64, 0.0f64);
    for k in 1..=(9.0 * HZ) as usize {
        let now = k as f64 / HZ;
        inputs.output = speech(now);
        // the voice as the look meets it: the level eased at the driver's rate, the phrase 0.35 s up and 0.9 s down
        level += (inputs.output - level) * (1.0 - (-12.0 / HZ).exp());
        let pace = if level > phrase { 0.35 } else { 0.9 };
        phrase += (level - phrase) * (1.0 - (-1.0 / (pace * HZ)).exp());
        let u = face.step(&inputs, now, [SIDE as f32; 2]).uniforms;
        if now < 1.0 || k % 3 != 0 {
            continue;
        }
        voice.push([level, phrase]);
        let mut pumped = u;
        upstream_voice(&mut pumped);
        for (at, u) in [(0, &u), (2, &pumped)] {
            let luma = luma_grid(&picture(
                &gpu.device,
                &gpu.queue,
                &renderer,
                u,
                (SIDE, SIDE),
            ));
            series[at].push(ribbon_light(&luma, SIDE));
            series[at + 1].push(light_and_radius(&luma, SIDE).1);
        }
    }
    let [light, size, pumped_light, pumped_size] = series.each_ref().map(|v| swing(v));
    let (locked, pumped_locked) = (
        voice_locked(&series[0], &voice),
        voice_locked(&series[2], &voice),
    );
    eprintln!(
        "aura over a spoken reply, the ribbon's light: the part that follows the voice swings {:.2} % (upstream's knobs {:.2} %); the whole swings {:.1} % (upstream's knobs {:.1} %); its mean radius {:.2} % (upstream's knobs {:.2} %)",
        locked * 100.0,
        pumped_locked * 100.0,
        light * 100.0,
        pumped_light * 100.0,
        size * 100.0,
        pumped_size * 100.0
    );
    assert!(
        pumped_locked > 0.08,
        "the control: on upstream's knobs the voice pumps the light ({:.2} %)",
        pumped_locked * 100.0
    );
    assert!(
        locked < 0.05,
        "the voice moves its light by {:.2} %",
        locked * 100.0
    );
    assert!(
        light < 0.12 && light < 0.75 * pumped_light,
        "its light swings {:.1} %, on upstream's knobs {:.1} %",
        light * 100.0,
        pumped_light * 100.0
    );
    assert!(
        size < 0.6 * pumped_size,
        "its size swings {:.2} %, on upstream's knobs {:.2} %",
        size * 100.0,
        pumped_size * 100.0
    );
}

/// At Idle the orb rests on one frame, and under Reduce Motion every state does, a loud voice given (the veil reads
/// the ambient clock, the voice's clock and thinking's spin: all three stand still): the veil in each, its rays still.
#[test]
fn aura_at_idle_and_under_reduce_motion_is_one_still_frame_with_its_veil() {
    let gpu = gpu();
    let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, aura());
    let veil = knob("veil");
    for (phase, reduced) in [
        (Phase::Idle, false),
        (Phase::Idle, true),
        (Phase::Listening, true),
        (Phase::Thinking, true),
        (Phase::Speaking, true),
    ] {
        let inputs = FaceInputs {
            style: aura(),
            phase,
            audio_enabled: true,
            input: if reduced { 0.8 } else { 0.0 },
            output: if reduced { 0.8 } else { 0.0 },
            reduced_motion: reduced,
            ..FaceInputs::default()
        };
        let mut face = OrbFace::new(&inputs, 0.0);
        let mut shots = Vec::new();
        for k in 1..=(6.0 * HZ) as usize {
            let u = face.step(&inputs, k as f64 / HZ, [SIDE as f32; 2]).uniforms;
            if k == (4.0 * HZ) as usize || k == (6.0 * HZ) as usize {
                shots.push(picture(
                    &gpu.device,
                    &gpu.queue,
                    &renderer,
                    &u,
                    (SIDE, SIDE),
                ));
                let mut bare = u;
                bare.set_param(veil, 0.0);
                shots.push(picture(
                    &gpu.device,
                    &gpu.queue,
                    &renderer,
                    &bare,
                    (SIDE, SIDE),
                ));
            }
        }
        assert!(
            shots[0] == shots[2],
            "{phase:?} reduced {reduced}: it holds one frame"
        );
        assert!(
            shots[0] != shots[1],
            "{phase:?} reduced {reduced}: the veil is in the still"
        );
    }
}
