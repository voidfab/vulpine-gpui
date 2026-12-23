//! The classic disc is the Fold, a plate creased along the mark's V and inked in the tint pair through an ordered
//! dither. What these hold, on the GPU at 128 px, through the face every host steps (the quiet-room bars, the voice's
//! light and thinking's breath stay in [`crate::classic_signal_tests`], which reads the classic disc too):
//!
//! - **flat inks, not a haze**: the plate is drawn in a handful of inks (five of the pair and the pilot's), no gradient;
//! - **Vulpi blue by default**: the pair a host that names no colours gets, and the picture it draws;
//! - **a voice pleats the plate**: speaking a reply the plate carries many more creases than speaking silence, with
//!   the same light (the voice changes shape and detail);
//! - **thinking ticks**: it moves at blob scale, light moving about, with no breath;
//! - **the four states read apart** at blob scale.

use std::collections::HashMap;

use crate::motion_kit::{
    blob_change, deepest_period, luma, luma_grid, mean_light, together, Lattice,
};
use crate::quiet_motion_tests::FLOOR;
use crate::render::{picture, StyleRenderer, PICTURE_FORMAT};
use crate::{find, FaceInputs, OrbFace, Phase};

const SIDE: u32 = 128;
const HZ: f64 = 60.0;
const RADIUS: f64 = 56.0;
/// The plate inside its bezel at 128 px (the disc's radius is 58.4 px; the plate ends at 0.86 of it).
const PLATE: f64 = 46.0;

/// A speech-shaped level `t` seconds in (style_clip's replayed curve; numbers, never audio).
fn reply(t: f64) -> f64 {
    let syllable = 0.5 - 0.5 * (t * std::f64::consts::TAU * 4.3).cos();
    let phrase = 0.6 + 0.4 * (t * 0.9).sin().abs();
    let gap = if (t * 0.55).fract() > 0.82 { 0.15 } else { 1.0 };
    syllable * phrase * gap
}

/// The classic disc from a second at rest into `phase`: `settle` seconds unread, then a picture every tenth of a
/// second for `seconds` (the reply's level while `voiced`: the mic's listening, the voice's speaking).
fn run(
    gpu: &crate::alive_tests::Gpu,
    phase: Phase,
    voiced: bool,
    settle: f64,
    seconds: f64,
) -> Vec<Vec<u8>> {
    let style = find("classic").expect("the classic disc");
    let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, style);
    let mut inputs = FaceInputs {
        style,
        phase: Phase::Idle,
        audio_enabled: true,
        ..FaceInputs::default()
    };
    let mut face = OrbFace::new(&inputs, 0.0);
    let res = [SIDE as f32; 2];
    let mut out = Vec::new();
    let total = ((1.0 + settle + seconds) * HZ) as usize;
    for k in 1..=total {
        let now = k as f64 / HZ;
        let level = if voiced && now > 1.0 { reply(now) } else { 0.0 };
        if now > 1.0 {
            inputs.phase = phase;
            inputs.input = if phase == Phase::Listening {
                0.9 * level
            } else {
                0.0
            };
            inputs.output = if phase == Phase::Speaking { level } else { 0.0 };
        }
        let u = face.step(&inputs, now, res).uniforms;
        if now > 1.0 + settle && k % 6 == 0 {
            out.push(picture(
                &gpu.device,
                &gpu.queue,
                &renderer,
                &u,
                (SIDE, SIDE),
            ));
        }
    }
    out
}

/// The opaque pixels inside the plate, as colours.
fn plate(rgba: &[u8]) -> Vec<[u8; 3]> {
    let mid = f64::from(SIDE) / 2.0 - 0.5;
    rgba.as_chunks::<4>()
        .0
        .iter()
        .enumerate()
        .filter(|(i, p)| {
            let (x, y) = (
                (i % SIDE as usize) as f64 - mid,
                (i / SIDE as usize) as f64 - mid,
            );
            p[3] == 255 && x * x + y * y <= PLATE * PLATE
        })
        .map(|(_, p)| [p[0], p[1], p[2]])
        .collect()
}

/// The share of the plate drawn in its `n` commonest colours.
fn ink_share(rgba: &[u8], n: usize) -> f64 {
    let pixels = plate(rgba);
    let mut counts: HashMap<[u8; 3], usize> = HashMap::new();
    for p in &pixels {
        *counts.entry(*p).or_default() += 1;
    }
    let mut by: Vec<usize> = counts.into_values().collect();
    by.sort_unstable_by(|a, b| b.cmp(a));
    by.iter().take(n).sum::<usize>() as f64 / pixels.len().max(1) as f64
}

/// The share of the plate's 2 px boxes (a box holds one cell of the dither, so an ink's pattern reads as its mean)
/// that lie on a crease: the light steps by more than 14 levels to the box 4 px away ACROSS the ray from the fold's
/// vertex, on either side, and by no more than that to the boxes 4 px away ALONG the ray. Every crease is a ray from
/// the vertex, and a shard is flat along its rays; the edge of a band of sheen crosses the rays, so it steps along
/// them and is not counted (a measure that counted any step to the right or up counted the bands' edges too: an
/// eighth of the silent plate when only the brow carried a band, a third once every plane did).
/// Boxes nearer the vertex than 10 px are left out (there every neighbour is another shard).
fn creased(rgba: &[u8]) -> f64 {
    let s = SIDE as usize;
    let l = luma_grid(rgba);
    let half = s / 2;
    let boxed = |bx: f64, by: f64| {
        let (bx, by) = (bx.round() as usize, by.round() as usize);
        (l[2 * by * s + 2 * bx]
            + l[2 * by * s + 2 * bx + 1]
            + l[(2 * by + 1) * s + 2 * bx]
            + l[(2 * by + 1) * s + 2 * bx + 1])
            / 4.0
    };
    let mid = half as f64 / 2.0 - 0.5;
    // The fold's vertex (classic.wgsl's FOLD_VERTEX: 0.36 of the disc's radius below the centre), in boxes.
    let vertex = (mid, (1.0 + 0.36 * 0.912_260_4) / 2.0 * half as f64 - 0.5);
    let (mut edges, mut n) = (0usize, 0usize);
    for by in 0..half {
        for bx in 0..half {
            let (x, y) = (bx as f64 - mid, by as f64 - mid);
            if x * x + y * y > (PLATE / 2.0 - 3.0) * (PLATE / 2.0 - 3.0) {
                continue;
            }
            let (dx, dy) = (bx as f64 - vertex.0, by as f64 - vertex.1);
            let far = dx.hypot(dy);
            if far < 5.0 {
                continue;
            }
            n += 1;
            let (rx, ry) = (2.0 * dx / far, 2.0 * dy / far);
            let (fx, fy) = (bx as f64, by as f64);
            let here = boxed(fx, fy);
            let step = |ox: f64, oy: f64| (boxed(fx + ox, fy + oy) - here).abs() > 14.0;
            let across = step(-ry, rx) || step(ry, -rx);
            let along = step(rx, ry) || step(-rx, -ry);
            if across && !along {
                edges += 1;
            }
        }
    }
    edges as f64 / n.max(1) as f64
}

fn light(rgba: &[u8]) -> f64 {
    mean_light(&luma_grid(rgba), SIDE, RADIUS)
}

fn mean(v: &[f64]) -> f64 {
    v.iter().sum::<f64>() / v.len().max(1) as f64
}

#[test]
fn the_plate_is_drawn_in_flat_inks_not_a_haze() {
    let gpu = crate::alive_tests::gpu();
    for (word, phase) in [
        ("listening", Phase::Listening),
        ("thinking", Phase::Thinking),
        ("speaking", Phase::Speaking),
    ] {
        let pictures = run(&gpu, phase, true, 3.0, 0.5);
        let share = ink_share(pictures.last().expect("a picture"), 6);
        eprintln!(
            "classic {word}: {:.1} % of the plate is its six commonest colours",
            share * 100.0
        );
        assert!(
            share >= 0.95,
            "classic {word}: a haze ({:.1} % of the plate in six colours)",
            share * 100.0
        );
    }
}

#[test]
fn its_inks_are_vulpi_blue_when_a_host_names_no_colours() {
    let vulpi = [[0x5f, 0xd6, 0xff], [0x12, 0x57, 0xc2]];
    assert_eq!(FaceInputs::default().colors, vulpi, "the face's pair");
    let style = find("classic").expect("the classic disc");
    let defaults: Vec<&str> = style.colors.iter().map(|c| c.default).collect();
    assert_eq!(defaults, ["#5fd6ff", "#1257c2"], "the style's pair");
    let gpu = crate::alive_tests::gpu();
    let pictures = run(&gpu, Phase::Listening, false, 3.0, 0.5);
    let pixels = plate(pictures.last().expect("a picture"));
    let sum = pixels.iter().fold([0.0f64; 3], |mut s, p| {
        for c in 0..3 {
            s[c] += f64::from(p[c]);
        }
        s
    });
    eprintln!(
        "classic listening: the plate's mean colour is {sum:?} over {}",
        pixels.len()
    );
    assert!(
        sum[2] > 1.3 * sum[1] && sum[1] > 1.5 * sum[0],
        "not Vulpi blue: {sum:?}"
    );
}

#[test]
fn a_voice_pleats_the_plate_and_adds_no_light() {
    let gpu = crate::alive_tests::gpu();
    let quiet = run(&gpu, Phase::Speaking, false, 3.0, 6.0);
    let voiced = run(&gpu, Phase::Speaking, true, 3.0, 6.0);
    let creases = |r: &[Vec<u8>]| mean(&r.iter().map(|p| creased(p)).collect::<Vec<_>>());
    let lights = |r: &[Vec<u8>]| mean(&r.iter().map(|p| light(p)).collect::<Vec<_>>());
    let (cq, cv) = (creases(&quiet), creases(&voiced));
    let lift = lights(&voiced) / lights(&quiet) - 1.0;
    eprintln!(
        "classic speaking: {:.1} % of the plate is creases in silence, {:.1} % in a reply; the reply moves its light {:+.2} %",
        cq * 100.0,
        cv * 100.0,
        lift * 100.0
    );
    assert!(
        cv >= 1.8 * cq && cv >= 0.10,
        "a reply does not pleat the plate ({:.1} % then {:.1} %)",
        cq * 100.0,
        cv * 100.0
    );
    assert!(
        lift.abs() <= 0.04,
        "a reply lifts its light {:+.1} %",
        lift * 100.0
    );
}

#[test]
fn thinking_ticks_light_about_and_never_breathes() {
    let gpu = crate::alive_tests::gpu();
    let pictures = run(&gpu, Phase::Thinking, false, 2.0, 20.0);
    let lattice = Lattice::new(SIDE, RADIUS);
    let cells: Vec<Vec<f64>> = pictures
        .iter()
        .map(|p| lattice.cells(&luma_grid(p), 0.0))
        .collect();
    let per_s = mean(
        &(0..19)
            .map(|s| blob_change(&cells[s * 10], &cells[(s + 1) * 10]))
            .collect::<Vec<_>>(),
    );
    let halves: Vec<f64> = (0..cells.len() - 5)
        .step_by(5)
        .filter_map(|k| together(&cells[k], &cells[k + 5]))
        .collect();
    let tog = mean(&halves);
    let lights: Vec<f64> = pictures.iter().map(|p| light(p)).collect();
    let (breath, hz) = deepest_period(&lights, 10.0, 0.1, 1.0);
    eprintln!(
        "classic thinking: {per_s:.2} levels a second at blob scale, together {tog:.2}, deepest 0.1 to 1 Hz part {:.2} % at {hz:.2} Hz",
        breath * 100.0
    );
    assert!(
        per_s >= FLOOR,
        "near still while it thinks ({per_s:.2} levels a second)"
    );
    assert!(tog < 0.33, "thinking pulses (together {tog:.2})");
    assert!(breath < 0.05, "thinking breathes ({:.1} %)", breath * 100.0);
}

#[test]
fn the_four_states_read_apart_at_blob_scale() {
    let gpu = crate::alive_tests::gpu();
    let lattice = Lattice::new(SIDE, RADIUS);
    let cells = |phase: Phase, voiced: bool| {
        let pictures = run(&gpu, phase, voiced, 3.0, 0.5);
        lattice.cells(&luma_grid(pictures.last().expect("a picture")), 0.0)
    };
    let states = [
        ("idle", cells(Phase::Idle, false)),
        ("listening", cells(Phase::Listening, false)),
        ("thinking", cells(Phase::Thinking, false)),
        ("speaking", cells(Phase::Speaking, true)),
    ];
    let mut alike = Vec::new();
    for (i, (a, ca)) in states.iter().enumerate() {
        for (b, cb) in &states[i + 1..] {
            let apart = blob_change(ca, cb);
            eprintln!("classic {a} and {b}: {apart:.2} levels apart at blob scale");
            if apart < 5.0 {
                alike.push(format!("{a} and {b} ({apart:.2} levels)"));
            }
        }
    }
    assert!(alike.is_empty(), "states that read alike: {alike:?}");
    // the measure's own floor: luma of a full-white pixel
    assert!((luma(&[255, 255, 255, 255]) - 255.0).abs() < 1e-6);
}

/// The creases' angles are constants, so the fragment holds them as a table; the table is the formula (crease k
/// at k steps, shards jittered by the integer hash, the crown, the seams and the chin true).
#[test]
fn the_crease_angles_in_the_fragment_are_the_formulas() {
    const HEAD: &str = "const FOLD_ANGLE: array<f32, 18> = array<f32, 18>(";
    const STEP: f32 = 0.349_065_85;
    let frag = crate::find("classic").expect("classic").frag;
    let start = frag.find(HEAD).expect("the angle table") + HEAD.len();
    let end = start + frag[start..].find(')').expect("the table ends");
    let table: Vec<f32> = frag[start..end]
        .split(',')
        .filter_map(|v| v.trim().parse().ok())
        .collect();
    assert_eq!(table.len(), 18, "{table:?}");
    for (i, got) in table.iter().enumerate() {
        let k = i as i32 - 9;
        let pinned = k.abs() == 2 || k == 0 || k.abs() >= 8;
        let jitter = if pinned {
            0.0
        } else {
            crate::hash::hash([k as f32, 42.0]) * 0.55
        };
        let want = (k as f32 + jitter) * STEP;
        assert!((got - want).abs() < 1e-6, "crease {k}: {got} vs {want}");
    }
}

/// A constant table of eighteen numbers in the fragment, by the line that opens it.
fn table(head: &str) -> Vec<f32> {
    let frag = crate::find("classic").expect("classic").frag;
    let start = frag.find(head).expect("the table") + head.len();
    let end = start + frag[start..].find(')').expect("the table ends");
    let table: Vec<f32> = frag[start..end]
        .split(',')
        .filter_map(|v| v.trim().parse().ok())
        .collect();
    assert_eq!(table.len(), 18, "{head} {table:?}");
    table
}

/// The ribs sway and the seams swing, and the fan keeps its order. The sway table is its rule
/// (0.09, or 0.36 of the narrower gap beside the crease; none at the crown, the seams and the chin), and with the
/// seams' swing no two creases can meet at the far ends of their reach.
#[test]
fn the_ribs_sway_inside_their_gaps() {
    let angle = table("const FOLD_ANGLE: array<f32, 18> = array<f32, 18>(");
    let sway = table("const FOLD_SWAY: array<f32, 18> = array<f32, 18>(");
    let frag = crate::find("classic").expect("classic").frag;
    const SWING: &str = "const FOLD_SWING: f32 = ";
    let at = frag.find(SWING).expect("the swing") + SWING.len();
    let swing: f32 = frag[at..at + frag[at..].find(';').expect("the swing ends")]
        .parse()
        .expect("a number");
    let gap = |i: usize| {
        let j = (i + 1) % 18;
        angle[j] - angle[i] + if j == 0 { std::f32::consts::TAU } else { 0.0 }
    };
    let seam = |i: usize| (i as i32 - 9).abs() == 2;
    for i in 0..18 {
        let k = i as i32 - 9;
        let narrower = gap(i).min(gap((i + 17) % 18));
        let pinned = k == 0 || seam(i) || k.abs() >= 8;
        let want = if pinned {
            0.0
        } else {
            0.09f32.min(0.36 * narrower)
        };
        assert!(
            (sway[i] - want).abs() < 1e-6,
            "crease {k} sways {} and the rule says {want}",
            sway[i]
        );
        let reach = |i: usize| if seam(i) { swing } else { sway[i] };
        let j = (i + 1) % 18;
        assert!(
            reach(i) + reach(j) < gap(i) - 0.05,
            "creases {k} and {} can meet ({} and {} in a gap of {})",
            j as i32 - 9,
            reach(i),
            reach(j),
            gap(i)
        );
    }
}
