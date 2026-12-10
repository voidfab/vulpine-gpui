//! Seeded music composition contract (feature `demo`).
#![cfg(all(target_os = "macos", feature = "demo"))]

use std::collections::HashSet;

use vulpine_gpui_scene3d_three::demo::compose::{
    bjorklund, bjorklund_vec, compose, foxfire_bars_0_15, named_drum_groove, parse_grid,
    plan_sections, rotate_mask, BassStyle, PitchSet, SeededStream, Song, TrackKind, Vibe,
    MAX_SONG_BARS, MIN_SONG_BARS,
};
use vulpine_gpui_scene3d_three::demo::music;

#[test]
fn foxfire_song_expands_to_exact_bars_0_to_15() {
    let song = foxfire_bars_0_15();
    let expanded = song.expand();
    assert_eq!(expanded.len(), 16);
    for (bar, got) in expanded.iter().enumerate() {
        let expected = music::pattern(bar as u32);
        assert_eq!(*got, expected, "mismatch at FOXFIRE bar {bar}");
    }
    let json = song.to_json();
    let decoded = Song::from_json(&json).expect("foxfire json parses");
    assert_eq!(decoded, song);
    assert_eq!(decoded.expand(), expanded);
}

#[test]
fn compose_is_deterministic_and_scale_locked_across_all_vibes_and_64_seeds() {
    for vibe in Vibe::ALL {
        let mut distinct_songs = HashSet::new();
        for seed in 0u64..64 {
            let a = compose(vibe, 16, seed);
            let b = compose(vibe, 16, seed);
            assert_eq!(a, b, "determinism failed for {vibe:?} seed {seed}");
            assert_eq!(a.expand(), b.expand());

            let bars = a.expand();
            assert_eq!(bars.len(), 16);
            for (i, bar) in bars.iter().enumerate() {
                assert!(
                    a.scale.contains_in_key(a.key_root, bar.root),
                    "{vibe:?} seed {seed} bar {i}: chord root {} left scale {:?}",
                    bar.root,
                    a.scale
                );
            }

            let melody = a.expand_notes(TrackKind::MelodyNotes);
            assert!(
                !melody.is_empty(),
                "{vibe:?} seed {seed} produced empty melody"
            );
            for ev in &melody {
                assert!(
                    a.scale.contains_in_key(a.key_root, ev.midi),
                    "{vibe:?} seed {seed}: melody note {} left scale {:?} (root {})",
                    ev.midi,
                    a.scale,
                    a.key_root
                );
            }

            for ev in a.expand_notes(TrackKind::BassNotes) {
                assert!(
                    a.scale.contains_in_key(a.key_root, ev.midi),
                    "{vibe:?} seed {seed}: bass note {} left scale {:?} (root {})",
                    ev.midi,
                    a.scale,
                    a.key_root
                );
            }

            let json = a.to_json();
            let round = Song::from_json(&json).expect("composed song json round-trip");
            assert_eq!(round, a, "json struct mismatch for {vibe:?} seed {seed}");
            assert_eq!(round.expand(), bars);
            distinct_songs.insert((
                a.key_root,
                a.scale.mask(),
                bars.iter().map(|x| x.hat).collect::<Vec<_>>(),
                melody.iter().map(|n| n.midi).collect::<Vec<_>>(),
            ));
        }
        assert!(
            distinct_songs.len() >= 32,
            "{vibe:?} lacked seed diversity: only {} distinct out of 64",
            distinct_songs.len()
        );
    }
}

#[test]
fn scale_bitmask_contains_quantize_and_degree_invariants() {
    for &(_, scale) in &PitchSet::ALL_NAMED {
        for root in [24, 33, 60, 69] {
            let transposed = scale.transposed(root);
            for midi in 0..128 {
                assert_eq!(
                    transposed.contains(midi),
                    scale.contains_in_key(root, midi),
                    "transpose/contains mismatch for root {root} midi {midi}"
                );
                let q = scale.quantize(midi, root);
                assert!(
                    scale.contains_in_key(root, q),
                    "quantize({midi}, {root}) = {q} not in {scale:?}"
                );
                assert!((q - midi).abs() <= 6);
                if scale.contains_in_key(root, midi) {
                    assert_eq!(q, midi);
                }
            }
            for deg in -14..=14 {
                let m = scale.degree_midi(root, deg);
                assert!(scale.contains_in_key(root, m));
                let next = scale.degree_midi(root, deg + 1);
                assert!(next > m, "degree_midi must strictly ascend");
            }
        }
    }
    assert_eq!(PitchSet::MAJOR.degree_midi(60, 0), 60);
    assert_eq!(PitchSet::MAJOR.degree_midi(60, 2), 64);
    assert_eq!(PitchSet::MAJOR.degree_midi(60, 7), 72);
    assert_eq!(PitchSet::NATURAL_MINOR.degree_midi(69, 2), 72);
    assert_eq!(PitchSet::PHRYGIAN.degree_midi(69, 1), 70);
}

#[test]
fn bjorklund_euclidean_rhythm_properties_and_edge_bounds() {
    assert_eq!(bjorklund(0, 0), 0);
    assert_eq!(bjorklund(0, 5), 0);
    assert_eq!(bjorklund(16, 0), 0);
    assert_eq!(bjorklund(16, 16), u16::MAX);
    assert_eq!(bjorklund(16, 99), u16::MAX);
    assert_eq!(bjorklund(100, 100), u16::MAX);

    for steps in 1..=16 {
        for pulses in 0..=steps {
            let mask = bjorklund(steps, pulses);
            assert_eq!(
                mask.count_ones() as usize,
                pulses,
                "E({pulses},{steps}) popcount"
            );
            if pulses > 0 {
                assert_ne!(
                    mask & 1,
                    0,
                    "E({pulses},{steps}) starts with pulse on step 0"
                );
            }
            let seq = bjorklund_vec(steps, pulses);
            let onsets: Vec<usize> = seq
                .iter()
                .enumerate()
                .filter_map(|(i, &hit)| if hit { Some(i) } else { None })
                .collect();
            if onsets.len() >= 2 {
                let mut gaps = Vec::with_capacity(onsets.len());
                for i in 0..onsets.len() {
                    let next = if i + 1 < onsets.len() {
                        onsets[i + 1]
                    } else {
                        onsets[0] + steps
                    };
                    gaps.push(next - onsets[i]);
                }
                let min_gap = *gaps.iter().min().unwrap();
                let max_gap = *gaps.iter().max().unwrap();
                assert!(
                    max_gap - min_gap <= 1,
                    "E({pulses},{steps}) not maximally even: gaps={gaps:?}"
                );
            }
        }
    }

    assert_eq!(parse_grid("x...x...x...x..."), 0x1111);
    assert_eq!(parse_grid("....x... | ....x..."), 0x1010);
    assert_eq!(rotate_mask(0x0001, 16, 4), 0x0010);
    assert_eq!(rotate_mask(0x1111, 16, 0), 0x1111);
    assert_eq!(rotate_mask(0x1111, 16, 16), 0x1111);
    assert!(named_drum_groove("half-time").is_some());
    assert!(named_drum_groove("witch-house").is_some());
    assert!(named_drum_groove("nonexistent").is_none());
}

#[test]
fn compose_bounds_zero_and_huge_bar_lengths_safely() {
    let zero = compose(Vibe::Dungeon, 0, 42);
    assert_eq!(zero.length_bars, MIN_SONG_BARS);
    assert_eq!(zero.expand().len(), MIN_SONG_BARS as usize);

    let huge = compose(Vibe::Demoscene, u32::MAX, 42);
    assert_eq!(huge.length_bars, MAX_SONG_BARS);
    assert_eq!(huge.expand().len(), MAX_SONG_BARS as usize);

    assert_eq!(plan_sections(0).len(), 0);
    assert_eq!(plan_sections(1).len(), 1);
    assert_eq!(plan_sections(16).len(), 16);
}

#[test]
fn rng_child_streams_are_independent_and_bass_styles_stay_in_scale() {
    let base = SeededStream::new(0xdead_beef);
    let mut a = base.child("melody");
    let mut b = base.child("drums");
    assert_ne!(a.next_u64(), b.next_u64());

    for style in [
        BassStyle::Off,
        BassStyle::Sub,
        BassStyle::Driving,
        BassStyle::Syncopated,
        BassStyle::Acid,
        BassStyle::Walking,
        BassStyle::Drone,
    ] {
        for &(_, scale) in &PitchSet::ALL_NAMED {
            for (_, midi, _) in style.bar_notes(scale, 33, 2) {
                assert!(scale.contains_in_key(33, midi));
            }
        }
    }
}

#[test]
fn json_decoder_rejects_malformed_inputs_without_panicking() {
    for bad in [
        "",
        "{",
        "[]",
        "{\"title\": \"x\"}",
        "{\"vibe\": \"unknown\"}",
        "{\"title\": \"unterminated",
    ] {
        assert!(Song::from_json(bad).is_err(), "should reject: {bad}");
    }
}
