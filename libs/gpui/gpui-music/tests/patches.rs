//! patch: every genre patch renders finite, bounded, loud enough and the same twice; each is golden.
mod common;

use common::*;
use vulpine_gpui_audio_io::loudness;
use vulpine_gpui_music::analysis::{fnv1a, spectral_centroid};
use vulpine_gpui_music::env::{asr, perc};
use vulpine_gpui_music::patch::{
    midi_hz, render_note, ChipLead, DarkAmbience, DreadPad, DroneDark, DubstepWobble, Growl,
    Kick808Sine, Patch, Reese, SubBass, SupersawPad, Wobble, WobbleClassic,
};

type Case = (
    &'static str,
    Box<dyn Patch>,
    f32,
    f32,
    f32,
    (f32, f32),
    f32,
    u64,
);

/// (name, patch, freq, gate s, tail s, peak range, LUFS floor, golden: pinned on macOS/aarch64)
fn cases() -> Vec<Case> {
    vec![
        (
            "wobble_classic",
            Box::new(WobbleClassic::default()),
            55.0,
            1.0,
            0.2,
            (0.05, 8.0),
            -40.0,
            0x0a44_a251_e95c_0b2f,
        ),
        (
            "dubstep_wobble",
            Box::new(DubstepWobble::default()),
            55.0,
            1.0,
            0.2,
            (0.05, 1.0),
            -40.0,
            0x83ce_3852_ff01_aa78,
        ),
        (
            "reese",
            Box::new(Reese::default()),
            55.0,
            1.0,
            0.2,
            (0.05, 1.0),
            -40.0,
            0x07e0_d6f4_f39c_4d8c,
        ),
        (
            "growl",
            Box::new(Growl::default()),
            55.0,
            1.0,
            0.2,
            (0.05, 1.0),
            -40.0,
            0xfe24_b291_1b1d_ce98,
        ),
        (
            "kick_808",
            Box::new(Kick808Sine::default()),
            60.0,
            0.5,
            0.1,
            (0.3, 1.2),
            -40.0,
            0x0b26_b266_0350_fc51,
        ),
        (
            "drone_dark",
            Box::new(DroneDark::default()),
            55.0,
            4.0,
            0.5,
            (0.01, 1.0),
            -50.0,
            0x35e6_bab7_fd34_b262,
        ),
        (
            "dread_pad",
            Box::new(DreadPad::default()),
            130.8,
            2.0,
            0.5,
            (0.3, 1.0),
            -40.0,
            0x8453_ec37_de8b_f1bb,
        ),
        (
            "sub_bass",
            Box::new(SubBass::default()),
            41.2,
            1.0,
            0.2,
            (0.3, 1.0),
            -40.0,
            0x89be_4919_0b52_6a5e,
        ),
        (
            "wobble",
            Box::new(Wobble::default()),
            55.0,
            1.0,
            0.2,
            (0.05, 1.0),
            -40.0,
            0x4646_398b_fd1b_fcfb,
        ),
        (
            "dark_ambience",
            Box::new(DarkAmbience::default()),
            110.0,
            3.0,
            1.0,
            (0.01, 1.0),
            -50.0,
            0x25c7_df60_e6a7_a83d,
        ),
        (
            "chip_lead",
            Box::new(ChipLead::default()),
            440.0,
            0.5,
            0.1,
            (0.1, 1.0),
            -40.0,
            0x9b1b_3c9b_b97e_e76b,
        ),
        (
            "supersaw_pad",
            Box::new(SupersawPad::default()),
            220.0,
            1.0,
            0.5,
            (0.05, 1.5),
            -40.0,
            0x8e56_a46a_2d0b_2e02,
        ),
    ]
}

#[test]
fn every_patch_renders_finite_bounded_and_audible() {
    for (name, p, f, gate, tail, (lo, hi), floor, _) in cases() {
        let y = render_note(p.as_ref(), f, gate, tail, RATE);
        assert_eq!(
            y.len(),
            ((gate + tail) * RATE_F).ceil() as usize,
            "{name} length"
        );
        assert!(all_finite(&y), "{name} is finite");
        let pk = peak_in(&y, 0, y.len());
        assert!(pk >= lo && pk <= hi, "{name} peak {pk} outside {lo}..{hi}");
        let lufs = loudness::integrated(&[&y, &y], RATE) as f32;
        assert!(lufs > floor && lufs < 6.0, "{name} loudness {lufs} LUFS");
    }
}

#[test]
fn every_patch_renders_the_same_twice() {
    for (name, p, f, gate, tail, _, _, _) in cases() {
        let a = render_note(p.as_ref(), f, gate, tail, RATE);
        let b = render_note(p.as_ref(), f, gate, tail, RATE);
        assert_eq!(a, b, "{name} renders the same twice");
    }
}

#[test]
// The goldens hash exact f32 bits, and sin, exp, tanh and powf come from the platform's libm: they are pinned on
// macOS/aarch64 (the build hosts) and only judged there; other targets run the behaviour tests alone.
#[cfg_attr(
    not(all(target_os = "macos", target_arch = "aarch64")),
    ignore = "golden hashes are pinned to macOS/aarch64 libm"
)]
fn every_patch_is_golden() {
    let mut report = Vec::new();
    for (name, p, f, gate, tail, _, _, golden) in cases() {
        let h = fnv1a(&render_note(p.as_ref(), f, gate, tail, RATE));
        if h != golden {
            report.push(format!("{name}: {h:#018x}"));
        }
    }
    assert!(
        report.is_empty(),
        "golden hashes moved: {}",
        report.join(", ")
    );
}

#[test]
fn a_longer_tail_leaves_the_k_synth_notes_as_they_were() {
    // DreadPad and SubBass decay over the note (gate plus release), not over the buffer they fill
    let pad = DreadPad::default();
    let short = render_note(&pad, 130.8, 1.0, 0.5, RATE);
    let long = render_note(&pad, 130.8, 1.0, 3.0, RATE);
    assert_eq!(short[..], long[..short.len()], "dread pad");
    assert!(
        long[short.len()..].iter().all(|v| *v == 0.0),
        "dread pad's tail after its release"
    );
    let sub = SubBass::default();
    let short = render_note(&sub, 41.2, 0.5, 0.1, RATE);
    let long = render_note(&sub, 41.2, 0.5, 2.0, RATE);
    assert_eq!(short[..], long[..short.len()], "sub bass");
}

#[test]
fn wobble_classic_opens_and_closes_its_filter() {
    // the LFO is a 4 Hz sine from phase 0: open at 62.5 ms, shut at 187.5 ms
    let y = render_note(&WobbleClassic::default(), 55.0, 1.0, 0.0, RATE);
    let open = spectral_centroid(&y[2_400..3_600], RATE);
    let shut = spectral_centroid(&y[8_400..9_600], RATE);
    assert!(open > 2.0 * shut, "open {open} Hz, shut {shut} Hz");
}

#[test]
fn envelopes_follow_supercollider_shapes() {
    assert_eq!(perc(0.01, 1.0, 0.0), 0.0);
    assert!((perc(0.01, 1.0, 0.01) - 1.0).abs() < 1e-6);
    assert!(perc(0.01, 1.0, 1.02).abs() < 1e-6);
    assert!(perc(0.01, 1.0, 0.5) < 0.2, "curve -4 falls fast");
    assert_eq!(asr(0.01, 0.1, 0.5, 0.0), 0.0);
    assert!((asr(0.01, 0.1, 0.5, 0.3) - 1.0).abs() < 1e-6);
    assert!(asr(0.01, 0.1, 0.5, 0.6).abs() < 1e-6);
    assert!(asr(0.01, 0.1, 0.5, 0.55) > 0.0);
}

#[test]
fn midi_hz_is_a440() {
    assert_eq!(midi_hz(69.0), 440.0);
    assert!((midi_hz(57.0) - 220.0).abs() < 1e-3);
}

/// Each patch's integrated loudness (the note on both channels), as vulpine-gpui-music's own
/// `analysis::lufs_integrated` read it, in the commit where the shared meter (vulpine-gpui-audio-io) read it bit for
/// bit, before that copy was deleted.
const LUFS_BEFORE: [(&str, f64); 12] = [
    ("wobble_classic", -5.6113),
    ("dubstep_wobble", -10.8419),
    ("reese", -16.8596),
    ("growl", -9.3889),
    ("kick_808", -12.8371),
    ("drone_dark", -19.7679),
    ("dread_pad", -8.7273),
    ("sub_bass", -13.2856),
    ("wobble", -11.9419),
    ("dark_ambience", -12.1952),
    ("chip_lead", -6.8635),
    ("supersaw_pad", -15.3468),
];

#[test]
fn every_patch_reads_its_old_lufs_through_the_shared_meter() {
    let before: std::collections::HashMap<_, _> = LUFS_BEFORE.into_iter().collect();
    assert_eq!(before.len(), cases().len());
    for (name, p, f, gate, tail, _, _, _) in cases() {
        let y = render_note(p.as_ref(), f, gate, tail, RATE);
        let lufs = loudness::integrated(&[&y, &y], RATE);
        let was = before[name];
        // the design bound: the shared meter moves no render's loudness by more than 0.01 LU
        assert!(
            (lufs - was).abs() <= 0.01,
            "{name}: {lufs:.4} LUFS, {was:.4} before"
        );
    }
}
