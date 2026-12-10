//! Closed-op editing, invariant checker, render features, and bounded critic loop contract.
#![cfg(all(target_os = "macos", feature = "demo"))]

use vulpine_gpui_scene3d_three::demo::compose::{
    apply_op, apply_ops, check_invariants, compose, extract_song_features, parse_grid,
    parse_ops_json, render_song_spec, run_critic_loop, BarClip, BarCue, BassStyle, CriticConfig,
    DrumBar, InvariantPolicy, InvariantViolation, Kit, NoteEvent, PatternBody, PitchSet, SongOp,
    SongOpError, TrackKind, Vibe, MAX_CRITIC_CYCLES, MAX_OPS_PER_BATCH, MAX_SONG_BPM, MIN_SONG_BPM,
};

#[test]
fn closed_ops_apply_all_variants_and_preserve_scale_and_refs() {
    let base = compose(Vibe::Demoscene, 16, 7);
    let mut song = base.clone();

    song.patterns.push(BarClip {
        id: "drums_alt".to_string(),
        length_bars: 1,
        body: PatternBody::Drums(vec![DrumBar {
            kick: parse_grid("x...x...x...x..."),
            snare: parse_grid("....x.......x..."),
            hat: parse_grid("x.x.x.x.x.x.x.x."),
            open_hat: 0,
        }]),
    });

    let ops = vec![
        SongOp::SetTempo { bpm: 132 },
        SongOp::TransposeRoot { semitones: 2 },
        SongOp::SwapKit { kit: Kit::K808 },
        SongOp::SwapBassStyle {
            style: BassStyle::Acid,
        },
        SongOp::SetDrumClipSteps {
            clip_id: "drums_alt".to_string(),
            kick: parse_grid("x...x...x...x..."),
            snare: parse_grid("....x.......x..."),
            hat: parse_grid("xxxxxxxxxxxxxxxx"),
        },
        SongOp::MutateMelodyBar {
            clip_id: "melody_notes".to_string(),
            seed: 99,
        },
        SongOp::ReplaceClipCue {
            track: TrackKind::Drums,
            bar: 4,
            clip_id: "drums_alt".to_string(),
        },
        SongOp::RemoveClipCue {
            track: TrackKind::Drums,
            bar: 4,
        },
        SongOp::AdjustSectionDensity {
            bar_start: 4,
            bar_end: 12,
            density: 0.75,
        },
    ];

    apply_ops(&mut song, &ops).expect("all closed ops apply cleanly");
    assert_eq!(song.bpm, 132);
    assert_eq!(song.key_root, base.key_root + 2);
    assert_eq!(song.kit, Kit::K808);
    assert_eq!(song.bass_style, BassStyle::Acid);

    let policy = InvariantPolicy {
        lock_root: false,
        ..InvariantPolicy::default()
    };
    let report = check_invariants(&base, &song, &policy);
    assert!(
        report.passed,
        "invariants failed after valid ops: {:?}",
        report.violations
    );
}

#[test]
fn apply_ops_is_transactional_and_rejects_errors_as_data() {
    let original = compose(Vibe::Dungeon, 8, 11);
    let mut song = original.clone();

    let err = apply_ops(
        &mut song,
        &[
            SongOp::SetTempo { bpm: 110 },
            SongOp::SwapKit { kit: Kit::Chip },
            SongOp::SetDrumClipSteps {
                clip_id: "missing_clip".to_string(),
                kick: 0x1111,
                snare: 0x1010,
                hat: 0x5555,
            },
        ],
    )
    .expect_err("unknown clip must fail");
    assert_eq!(
        err,
        SongOpError::UnknownClipId {
            clip_id: "missing_clip".to_string()
        }
    );
    assert_eq!(
        song, original,
        "failed batch must not partially mutate song"
    );

    let over_budget = vec![SongOp::SetTempo { bpm: 120 }; MAX_OPS_PER_BATCH + 1];
    assert_eq!(
        apply_ops(&mut song, &over_budget),
        Err(SongOpError::OpBudgetExceeded {
            count: MAX_OPS_PER_BATCH + 1,
            max: MAX_OPS_PER_BATCH,
        })
    );
    assert_eq!(song, original);

    assert_eq!(
        apply_op(
            &mut song,
            &SongOp::SetTempo {
                bpm: MIN_SONG_BPM - 1
            }
        ),
        Err(SongOpError::TempoOutOfRange {
            bpm: MIN_SONG_BPM - 1,
            min: MIN_SONG_BPM,
            max: MAX_SONG_BPM,
        })
    );
    assert_eq!(
        apply_op(
            &mut song,
            &SongOp::ReplaceClipCue {
                track: TrackKind::Drums,
                bar: 8,
                clip_id: "drums_main".to_string(),
            }
        ),
        Err(SongOpError::BarOutOfRange {
            bar: 8,
            length_bars: 8,
        })
    );
    assert!(matches!(
        apply_op(
            &mut song,
            &SongOp::ReplaceClipCue {
                track: TrackKind::Drums,
                bar: 0,
                clip_id: "melody_notes".to_string(),
            }
        ),
        Err(SongOpError::TrackMismatch {
            expected: TrackKind::Drums,
            ..
        })
    ));

    let mut dangling = original.clone();
    dangling.lanes[0].placements.push(BarCue {
        bar: 0,
        pattern: "ghost_clip".to_string(),
        repeat: 1,
        transpose: 0,
    });
    assert!(matches!(
        apply_op(&mut dangling, &SongOp::SetTempo { bpm: 100 }),
        Err(SongOpError::DanglingReference {
            clip_id,
            ..
        }) if clip_id == "ghost_clip"
    ));
}

#[test]
fn parse_ops_json_decodes_closed_ops_and_rejects_unknown_ops_fail_closed() {
    let raw = r#"[
        {"op": "set_tempo", "bpm": 128},
        {"op": "transpose_root", "semitones": -2},
        {"op": "swap_kit", "kit": "909"},
        {"op": "swap_bass_style", "style": "syncopated"},
        {"op": "set_drum_clip_steps", "clip_id": "drums_main", "kick": "x...x...x...x...", "snare": 4112, "hat": "x.x.x.x.x.x.x.x."},
        {"op": "mutate_melody_bar", "clip_id": "melody_notes", "seed": 77},
        {"op": "replace_clip_cue", "track": "drums", "bar": 0, "clip_id": "drums_main"},
        {"op": "remove_clip_cue", "track": "fx", "bar": 0},
        {"op": "adjust_section_density", "bar_start": 0, "bar_end": 8, "density": 0.6}
    ]"#;
    let ops = parse_ops_json(raw).expect("valid closed op list decodes");
    assert_eq!(ops.len(), 9);
    assert_eq!(ops[0], SongOp::SetTempo { bpm: 128 });
    assert_eq!(ops[2], SongOp::SwapKit { kit: Kit::K909 });

    let mut song = compose(Vibe::Foxfire, 8, 3);
    apply_ops(&mut song, &ops).expect("decoded json ops apply");
    assert_eq!(song.bpm, 128);

    for bad in [
        r#"[{"op": "delete_everything"}]"#,
        r#"[{"op": "set_tempo", "bpm": 120, "extra": 1}]"#,
        r#"{"op": "set_tempo", "bpm": 120}"#,
        r#"[{"op": "swap_kit", "kit": "unknown"}]"#,
    ] {
        assert!(
            matches!(
                parse_ops_json(bad),
                Err(SongOpError::InvalidParameter { .. })
            ),
            "expected fail-closed rejection for: {bad}"
        );
    }
}

#[test]
fn invariant_checker_catches_every_configured_violation() {
    let before = compose(Vibe::Foxfire, 8, 5);
    let mut after = before.clone();
    after.length_bars = 12;
    after.key_root += 1;
    after.scale = PitchSet::LYDIAN;
    after.bpm = 300;
    if let Some(PatternBody::Drums(bars)) = after
        .patterns
        .iter_mut()
        .find(|p| p.id == "drums_main")
        .map(|p| &mut p.body)
    {
        bars[0].kick ^= 0x0002;
    }
    if let Some(PatternBody::Notes(notes)) = after
        .patterns
        .iter_mut()
        .find(|p| p.id == "melody_notes")
        .map(|p| &mut p.body)
    {
        let mut bad_midi = after.key_root + 1;
        while after.scale.contains_in_key(after.key_root, bad_midi) {
            bad_midi += 1;
        }
        notes.push(NoteEvent {
            bar_offset: 0,
            step: 1,
            midi: bad_midi,
            len_steps: 1,
            velocity: 90,
        });
    }
    after.lanes[0].placements.push(BarCue {
        bar: 0,
        pattern: "missing_ref".to_string(),
        repeat: 1,
        transpose: 0,
    });

    let policy = InvariantPolicy {
        lock_kick_mask: true,
        ..InvariantPolicy::default()
    };
    let report = check_invariants(&before, &after, &policy);
    assert!(!report.passed);
    assert!(report
        .violations
        .iter()
        .any(|v| matches!(v, InvariantViolation::BarCountChanged { .. })));
    assert!(report
        .violations
        .iter()
        .any(|v| matches!(v, InvariantViolation::RootChanged { .. })));
    assert!(report
        .violations
        .iter()
        .any(|v| matches!(v, InvariantViolation::ScaleChanged { .. })));
    assert!(report
        .violations
        .iter()
        .any(|v| matches!(v, InvariantViolation::TempoOutOfBounds { .. })));
    assert!(report
        .violations
        .iter()
        .any(|v| matches!(v, InvariantViolation::DanglingClipReference { .. })));
    assert!(report
        .violations
        .iter()
        .any(|v| matches!(v, InvariantViolation::NoteOutOfScale { .. })));
    assert!(report
        .violations
        .iter()
        .any(|v| matches!(v, InvariantViolation::KickMaskChanged { .. })));
}

#[test]
fn render_song_spec_is_pure_deterministic_and_reports_features_and_errors() {
    let song = compose(Vibe::WitchHouse, 16, 17);
    let json = song.to_json();

    let a = render_song_spec(&json);
    let b = render_song_spec(&json);
    assert_eq!(a, b);
    assert!(a.ok, "valid song spec must render ok: {:?}", a.errors);
    let feat = a.features.expect("features present");
    assert_eq!(feat.bar_count, 16);
    assert_eq!(feat.bpm, song.bpm);
    assert!(feat.active_bar_ratio > 0.5);
    assert!(feat.drum_density > 0.0 && feat.drum_density <= 1.0);
    assert!(feat.pitch_class_entropy > 0.0);
    assert!((0.0..=1.0).contains(&feat.syncopation_ratio));
    assert_eq!(feat, extract_song_features(&song));

    let bad = render_song_spec("{not valid json");
    assert!(!bad.ok);
    assert!(bad.features.is_none());
    assert!(!bad.errors.is_empty());
}

#[test]
fn critic_loop_is_bounded_deterministic_improves_score_and_rolls_back_invariant_breaches() {
    let initial = compose(Vibe::Ambient, 16, 23);
    let cfg = CriticConfig {
        target_vibe: Vibe::Demoscene,
        max_cycles: 99,
        seed: 42,
        policy: InvariantPolicy {
            lock_kick_mask: true,
            ..InvariantPolicy::default()
        },
        target_score: 0.99,
    };

    let run_a = run_critic_loop(&initial, &cfg);
    let run_b = run_critic_loop(&initial, &cfg);
    assert_eq!(run_a, run_b, "critic loop must be deterministic");
    assert!(
        run_a.cycles.len() <= MAX_CRITIC_CYCLES,
        "critic loop must respect hard MAX_CRITIC_CYCLES bound"
    );
    assert!(
        run_a.final_score > run_a.initial_score,
        "expected score improvement: {} -> {}",
        run_a.initial_score,
        run_a.final_score
    );
    assert!(
        check_invariants(&initial, &run_a.song, &cfg.policy).passed,
        "final song must satisfy all locked invariants including kick mask"
    );

    let strict_cfg = CriticConfig {
        target_vibe: Vibe::Ambient,
        max_cycles: 2,
        seed: 7,
        policy: InvariantPolicy {
            min_bpm: 120,
            max_bpm: 140,
            ..InvariantPolicy::default()
        },
        target_score: 0.99,
    };
    let fast_song = compose(Vibe::Demoscene, 8, 9);
    let blocked = run_critic_loop(&fast_song, &strict_cfg);
    assert!(
        blocked
            .cycles
            .iter()
            .any(|c| !c.accepted && !c.invariants.passed),
        "critic must roll back candidate breaching policy tempo bounds"
    );
    assert_eq!(
        blocked.song.bpm, fast_song.bpm,
        "rolled-back candidate must not leak invalid tempo into final song"
    );
}
