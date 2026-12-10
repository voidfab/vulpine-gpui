//! Pure song feature extraction, invariant checker, spec rendering, and bounded actor-critic refinement.

use super::super::music::{Arp, Bass, Lead};
use super::ops::{apply_ops, track_matches_body, SongOp, MAX_SONG_BPM, MIN_SONG_BPM};
use super::song::{Song, TrackKind};
use super::{SeededStream, Vibe};

pub const MAX_CRITIC_CYCLES: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InvariantPolicy {
    pub lock_bar_count: bool,
    pub lock_root: bool,
    pub lock_scale: bool,
    pub lock_kick_mask: bool,
    pub min_bpm: u16,
    pub max_bpm: u16,
}

impl Default for InvariantPolicy {
    fn default() -> Self {
        Self {
            lock_bar_count: true,
            lock_root: true,
            lock_scale: true,
            lock_kick_mask: false,
            min_bpm: MIN_SONG_BPM,
            max_bpm: MAX_SONG_BPM,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InvariantViolation {
    BarCountChanged {
        before: u32,
        after: u32,
    },
    RootChanged {
        before: i32,
        after: i32,
    },
    ScaleChanged {
        before_mask: u16,
        after_mask: u16,
    },
    NoteOutOfScale {
        track: TrackKind,
        bar: u32,
        step: u8,
        midi: i32,
    },
    ChordRootOutOfScale {
        bar: u32,
        root: i32,
    },
    DanglingClipReference {
        track: TrackKind,
        clip_id: String,
    },
    TrackClipMismatch {
        track: TrackKind,
        clip_id: String,
        actual_kind: String,
    },
    KickMaskChanged {
        bar: u32,
        before: u16,
        after: u16,
    },
    TempoOutOfBounds {
        bpm: u16,
        min: u16,
        max: u16,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvariantReport {
    pub passed: bool,
    pub violations: Vec<InvariantViolation>,
}

pub fn check_invariants(before: &Song, after: &Song, policy: &InvariantPolicy) -> InvariantReport {
    let mut violations = Vec::new();
    if policy.lock_bar_count && before.length_bars != after.length_bars {
        violations.push(InvariantViolation::BarCountChanged {
            before: before.length_bars,
            after: after.length_bars,
        });
    }
    if policy.lock_root && before.key_root != after.key_root {
        violations.push(InvariantViolation::RootChanged {
            before: before.key_root,
            after: after.key_root,
        });
    }
    if policy.lock_scale && before.scale.mask() != after.scale.mask() {
        violations.push(InvariantViolation::ScaleChanged {
            before_mask: before.scale.mask(),
            after_mask: after.scale.mask(),
        });
    }
    if after.bpm < policy.min_bpm || after.bpm > policy.max_bpm {
        violations.push(InvariantViolation::TempoOutOfBounds {
            bpm: after.bpm,
            min: policy.min_bpm,
            max: policy.max_bpm,
        });
    }
    for track in &after.lanes {
        for pl in &track.placements {
            match after.patterns.iter().find(|p| p.id == pl.pattern) {
                None => violations.push(InvariantViolation::DanglingClipReference {
                    track: track.lane,
                    clip_id: pl.pattern.clone(),
                }),
                Some(pat) if !track_matches_body(track.lane, &pat.body) => {
                    violations.push(InvariantViolation::TrackClipMismatch {
                        track: track.lane,
                        clip_id: pl.pattern.clone(),
                        actual_kind: pat.body.kind_str().to_string(),
                    });
                }
                _ => {}
            }
        }
    }
    for lane in [TrackKind::MelodyNotes, TrackKind::BassNotes] {
        for ev in after.expand_notes(lane) {
            if !after.scale.contains_in_key(after.key_root, ev.midi) {
                violations.push(InvariantViolation::NoteOutOfScale {
                    track: lane,
                    bar: ev.bar_offset,
                    step: ev.step,
                    midi: ev.midi,
                });
            }
        }
    }
    let after_bars = after.expand();
    if after
        .lanes
        .iter()
        .any(|l| l.lane == TrackKind::Harmony && !l.placements.is_empty())
    {
        for (i, bar) in after_bars.iter().enumerate() {
            if !after.scale.contains_in_key(after.key_root, bar.root) {
                violations.push(InvariantViolation::ChordRootOutOfScale {
                    bar: i as u32,
                    root: bar.root,
                });
            }
        }
    }
    if policy.lock_kick_mask {
        for (i, (b, a)) in before.expand().iter().zip(after_bars.iter()).enumerate() {
            if b.kick != a.kick {
                violations.push(InvariantViolation::KickMaskChanged {
                    bar: i as u32,
                    before: b.kick,
                    after: a.kick,
                });
            }
        }
    }
    InvariantReport {
        passed: violations.is_empty(),
        violations,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SongFeatures {
    pub bar_count: u32,
    pub bpm: u16,
    pub active_bar_ratio: f32,
    pub drum_density: f32,
    pub melody_density: f32,
    pub melodic_range_semitones: u32,
    pub pitch_class_entropy: f32,
    pub syncopation_ratio: f32,
    pub melody_note_count: usize,
    pub bass_note_count: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RenderSpecResult {
    pub ok: bool,
    pub features: Option<SongFeatures>,
    pub warnings: Vec<String>,
    pub errors: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VibeProfile {
    pub target_bpm_min: u16,
    pub target_bpm_max: u16,
    pub target_drum_density: f32,
    pub target_melody_density: f32,
    pub min_pitch_class_entropy: f32,
    pub target_syncopation: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CriticConfig {
    pub target_vibe: Vibe,
    pub max_cycles: usize,
    pub seed: u64,
    pub policy: InvariantPolicy,
    pub target_score: f32,
}

impl CriticConfig {
    pub fn for_vibe(target_vibe: Vibe, seed: u64) -> Self {
        Self {
            target_vibe,
            max_cycles: MAX_CRITIC_CYCLES,
            seed,
            policy: InvariantPolicy::default(),
            target_score: 0.92,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CriticCycle {
    pub cycle: usize,
    pub proposed_ops: Vec<SongOp>,
    pub accepted: bool,
    pub rollback_reason: Option<String>,
    pub invariants: InvariantReport,
    pub features_before: SongFeatures,
    pub features_after: SongFeatures,
    pub score_before: f32,
    pub score_after: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CriticResult {
    pub song: Song,
    pub initial_features: SongFeatures,
    pub final_features: SongFeatures,
    pub initial_score: f32,
    pub final_score: f32,
    pub cycles: Vec<CriticCycle>,
}

pub const fn vibe_profile(vibe: Vibe) -> VibeProfile {
    match vibe {
        Vibe::Dungeon => VibeProfile {
            target_bpm_min: 84,
            target_bpm_max: 104,
            target_drum_density: 0.30,
            target_melody_density: 0.40,
            min_pitch_class_entropy: 1.8,
            target_syncopation: 0.45,
        },
        Vibe::Demoscene => VibeProfile {
            target_bpm_min: 122,
            target_bpm_max: 138,
            target_drum_density: 0.52,
            target_melody_density: 0.65,
            min_pitch_class_entropy: 2.0,
            target_syncopation: 0.55,
        },
        Vibe::Ambient => VibeProfile {
            target_bpm_min: 68,
            target_bpm_max: 86,
            target_drum_density: 0.16,
            target_melody_density: 0.28,
            min_pitch_class_entropy: 1.5,
            target_syncopation: 0.50,
        },
        Vibe::Dubstep => VibeProfile {
            target_bpm_min: 138,
            target_bpm_max: 144,
            target_drum_density: 0.38,
            target_melody_density: 0.35,
            min_pitch_class_entropy: 1.6,
            target_syncopation: 0.58,
        },
        Vibe::WitchHouse => VibeProfile {
            target_bpm_min: 70,
            target_bpm_max: 90,
            target_drum_density: 0.42,
            target_melody_density: 0.38,
            min_pitch_class_entropy: 1.7,
            target_syncopation: 0.62,
        },
        Vibe::Foxfire => VibeProfile {
            target_bpm_min: 122,
            target_bpm_max: 128,
            target_drum_density: 0.50,
            target_melody_density: 0.58,
            min_pitch_class_entropy: 1.9,
            target_syncopation: 0.55,
        },
    }
}

pub fn extract_song_features(song: &Song) -> SongFeatures {
    let bars = song.expand();
    let bar_count = bars.len() as u32;
    let melody = song.expand_notes(TrackKind::MelodyNotes);
    let bass = song.expand_notes(TrackKind::BassNotes);

    if bar_count == 0 {
        return SongFeatures {
            bar_count: 0,
            bpm: song.bpm,
            active_bar_ratio: 0.0,
            drum_density: 0.0,
            melody_density: 0.0,
            melodic_range_semitones: 0,
            pitch_class_entropy: 0.0,
            syncopation_ratio: 0.0,
            melody_note_count: 0,
            bass_note_count: 0,
        };
    }

    let mut bar_has_note = vec![false; bars.len()];
    for ev in melody.iter().chain(bass.iter()) {
        if let Some(slot) = bar_has_note.get_mut(ev.bar_offset as usize) {
            *slot = true;
        }
    }

    let mut active_bars = 0usize;
    let mut total_drum_hits = 0u32;
    let mut total_onsets = 0u32;
    let mut offbeat_onsets = 0u32;
    let offbeat_mask: u16 = 0xEEEE;

    for (idx, bar) in bars.iter().enumerate() {
        let drum_mask = bar.kick | bar.snare | bar.hat | bar.open_hat;
        let active = drum_mask != 0
            || bar.bass != Bass::Off
            || bar.arp != Arp::Off
            || bar.lead != Lead::Off
            || bar.pad > 0.01
            || bar_has_note[idx];
        if active {
            active_bars += 1;
        }

        let hits = bar.kick.count_ones()
            + bar.snare.count_ones()
            + bar.hat.count_ones()
            + bar.open_hat.count_ones();
        total_drum_hits += hits;

        for mask in [bar.kick, bar.snare, bar.hat, bar.open_hat] {
            total_onsets += mask.count_ones();
            offbeat_onsets += (mask & offbeat_mask).count_ones();
        }
    }

    let mut pc_counts = [0u32; 12];
    let mut lo_midi = i32::MAX;
    let mut hi_midi = i32::MIN;
    for ev in &melody {
        let pc = ev.midi.rem_euclid(12) as usize;
        pc_counts[pc] += 1;
        lo_midi = lo_midi.min(ev.midi);
        hi_midi = hi_midi.max(ev.midi);
        total_onsets += 1;
        if ev.step % 4 != 0 {
            offbeat_onsets += 1;
        }
    }

    let melodic_range_semitones = if melody.len() >= 2 {
        (hi_midi - lo_midi).max(0) as u32
    } else {
        0
    };

    let pitch_class_entropy = if melody.is_empty() {
        0.0
    } else {
        let total = melody.len() as f32;
        let mut h = 0.0f32;
        for &count in &pc_counts {
            if count > 0 {
                let p = count as f32 / total;
                h -= p * p.log2();
            }
        }
        h
    };

    let active_bar_ratio = active_bars as f32 / bar_count as f32;
    let drum_density = (total_drum_hits as f32 / (bar_count as f32 * 32.0)).clamp(0.0, 1.0);
    let melody_density = (melody.len() as f32 / (bar_count as f32 * 8.0)).clamp(0.0, 1.0);
    let syncopation_ratio = if total_onsets == 0 {
        0.0
    } else {
        offbeat_onsets as f32 / total_onsets as f32
    };

    SongFeatures {
        bar_count,
        bpm: song.bpm,
        active_bar_ratio,
        drum_density,
        melody_density,
        melodic_range_semitones,
        pitch_class_entropy,
        syncopation_ratio,
        melody_note_count: melody.len(),
        bass_note_count: bass.len(),
    }
}

pub fn render_song_spec(spec_json: &str) -> RenderSpecResult {
    let song = match Song::from_json(spec_json) {
        Ok(s) => s,
        Err(err) => {
            return RenderSpecResult {
                ok: false,
                features: None,
                warnings: Vec::new(),
                errors: vec![err.to_string()],
            };
        }
    };

    let report = check_invariants(&song, &song, &InvariantPolicy::default());
    let errors: Vec<String> = report.violations.iter().map(describe_violation).collect();

    let features = extract_song_features(&song);
    let mut warnings = Vec::new();
    if features.bar_count == 0 {
        warnings.push("song has zero bars".to_string());
    }
    if features.bar_count > 0 && features.active_bar_ratio < 0.5 {
        warnings.push("low active bar ratio".to_string());
    }
    if features.bar_count > 0 && features.drum_density < 0.05 {
        warnings.push("sparse or silent drum lane".to_string());
    }
    if features.melody_note_count == 0 {
        warnings.push("no melody notes present".to_string());
    } else if features.melodic_range_semitones < 3 {
        warnings.push("narrow melodic range".to_string());
    }
    if features.melody_note_count >= 4 && features.pitch_class_entropy < 1.0 {
        warnings.push("low pitch-class entropy".to_string());
    }

    RenderSpecResult {
        ok: errors.is_empty(),
        features: Some(features),
        warnings,
        errors,
    }
}

fn describe_violation(v: &InvariantViolation) -> String {
    match v {
        InvariantViolation::BarCountChanged { before, after } => {
            format!("bar count changed from {before} to {after}")
        }
        InvariantViolation::RootChanged { before, after } => {
            format!("key root changed from {before} to {after}")
        }
        InvariantViolation::ScaleChanged {
            before_mask,
            after_mask,
        } => format!("scale mask changed from {before_mask} to {after_mask}"),
        InvariantViolation::NoteOutOfScale {
            track,
            bar,
            step,
            midi,
        } => format!(
            "note midi {midi} out of scale on {} bar {bar} step {step}",
            track.as_str()
        ),
        InvariantViolation::ChordRootOutOfScale { bar, root } => {
            format!("chord root {root} out of scale at bar {bar}")
        }
        InvariantViolation::DanglingClipReference { track, clip_id } => {
            format!("dangling clip '{clip_id}' on track {}", track.as_str())
        }
        InvariantViolation::TrackClipMismatch {
            track,
            clip_id,
            actual_kind,
        } => format!(
            "clip '{clip_id}' of kind '{actual_kind}' does not match track {}",
            track.as_str()
        ),
        InvariantViolation::KickMaskChanged { bar, before, after } => {
            format!("kick mask changed at bar {bar}: {before:#06x} -> {after:#06x}")
        }
        InvariantViolation::TempoOutOfBounds { bpm, min, max } => {
            format!("tempo {bpm} bpm outside {min}..={max}")
        }
    }
}

fn score_against_profile(features: &SongFeatures, profile: &VibeProfile) -> f32 {
    let bpm_dist = if features.bpm < profile.target_bpm_min {
        profile.target_bpm_min - features.bpm
    } else {
        features.bpm.saturating_sub(profile.target_bpm_max)
    };
    let bpm_err = (f32::from(bpm_dist) / 60.0).min(1.0);
    let drum_err = (features.drum_density - profile.target_drum_density)
        .abs()
        .min(1.0);
    let mel_err = (features.melody_density - profile.target_melody_density)
        .abs()
        .min(1.0);
    let entropy_err =
        ((profile.min_pitch_class_entropy - features.pitch_class_entropy).max(0.0) / 2.5).min(1.0);
    let sync_err = (features.syncopation_ratio - profile.target_syncopation)
        .abs()
        .min(1.0);

    let weighted_err =
        0.25 * bpm_err + 0.25 * drum_err + 0.20 * mel_err + 0.15 * entropy_err + 0.15 * sync_err;
    (1.0 - weighted_err).clamp(0.0, 1.0)
}

fn first_melody_clip_id(song: &Song) -> Option<String> {
    song.lanes
        .iter()
        .find(|l| l.lane == TrackKind::MelodyNotes)
        .and_then(|l| l.placements.first())
        .map(|c| c.pattern.clone())
}

fn propose_cycle_ops(
    song: &Song,
    features: &SongFeatures,
    profile: &VibeProfile,
    rng: &mut SeededStream,
    cycle: usize,
) -> Vec<SongOp> {
    let mut ops = Vec::new();
    let mid_bpm = u16::midpoint(profile.target_bpm_min, profile.target_bpm_max);

    if song.bpm < profile.target_bpm_min || song.bpm > profile.target_bpm_max {
        ops.push(SongOp::SetTempo { bpm: mid_bpm });
    }

    let drum_gap = (features.drum_density - profile.target_drum_density).abs();
    let mel_gap = (features.melody_density - profile.target_melody_density).abs();
    if song.length_bars > 0 && (drum_gap > 0.06 || mel_gap > 0.10) {
        let blend = (0.55 * profile.target_melody_density + 0.45 * profile.target_drum_density)
            .clamp(0.05, 0.95);
        let jitter = (rng.unit() - 0.5) * 0.06 * cycle as f32;
        let density = (blend + jitter).clamp(0.05, 0.95);
        ops.push(SongOp::AdjustSectionDensity {
            bar_start: 0,
            bar_end: song.length_bars,
            density,
        });
    }

    let needs_melody_variety = features.pitch_class_entropy < profile.min_pitch_class_entropy
        || features.melodic_range_semitones < 5;
    if let Some(clip_id) = needs_melody_variety
        .then(|| first_melody_clip_id(song))
        .flatten()
    {
        ops.push(SongOp::MutateMelodyBar {
            clip_id,
            seed: rng.next_u64(),
        });
    }

    if ops.is_empty() {
        if let Some(clip_id) = first_melody_clip_id(song) {
            ops.push(SongOp::MutateMelodyBar {
                clip_id,
                seed: rng.next_u64(),
            });
        } else if song.length_bars > 0 {
            ops.push(SongOp::AdjustSectionDensity {
                bar_start: 0,
                bar_end: song.length_bars,
                density: profile.target_drum_density.clamp(0.05, 0.95),
            });
        }
    }

    ops
}

pub fn run_critic_loop(initial: &Song, config: &CriticConfig) -> CriticResult {
    let budget = config.max_cycles.min(MAX_CRITIC_CYCLES);
    let profile = vibe_profile(config.target_vibe);
    let initial_features = extract_song_features(initial);
    let initial_score = score_against_profile(&initial_features, &profile);

    let mut current = initial.clone();
    let mut rng = SeededStream::new(
        config.seed ^ ((config.target_vibe as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)),
    );
    let mut cycles = Vec::with_capacity(budget);

    for cycle in 0..budget {
        let features_before = extract_song_features(&current);
        let score_before = score_against_profile(&features_before, &profile);
        if score_before >= config.target_score {
            break;
        }

        let proposed_ops = propose_cycle_ops(&current, &features_before, &profile, &mut rng, cycle);
        if proposed_ops.is_empty() {
            break;
        }

        let mut candidate = current.clone();
        match apply_ops(&mut candidate, &proposed_ops) {
            Err(err) => {
                let invariants = check_invariants(&current, &current, &config.policy);
                cycles.push(CriticCycle {
                    cycle,
                    proposed_ops,
                    accepted: false,
                    rollback_reason: Some(err.to_string()),
                    invariants,
                    features_before: features_before.clone(),
                    features_after: features_before,
                    score_before,
                    score_after: score_before,
                });
            }
            Ok(()) => {
                let invariants = check_invariants(&current, &candidate, &config.policy);
                if !invariants.passed {
                    cycles.push(CriticCycle {
                        cycle,
                        proposed_ops,
                        accepted: false,
                        rollback_reason: Some("invariant violation".to_string()),
                        invariants,
                        features_before: features_before.clone(),
                        features_after: features_before,
                        score_before,
                        score_after: score_before,
                    });
                    continue;
                }
                let features_after = extract_song_features(&candidate);
                let score_after = score_against_profile(&features_after, &profile);
                if score_after + 1e-5 < score_before {
                    cycles.push(CriticCycle {
                        cycle,
                        proposed_ops,
                        accepted: false,
                        rollback_reason: Some("score regression".to_string()),
                        invariants,
                        features_before: features_before.clone(),
                        features_after: features_before,
                        score_before,
                        score_after: score_before,
                    });
                    continue;
                }
                current = candidate;
                cycles.push(CriticCycle {
                    cycle,
                    proposed_ops,
                    accepted: true,
                    rollback_reason: None,
                    invariants,
                    features_before,
                    features_after,
                    score_before,
                    score_after,
                });
            }
        }
    }

    let final_features = extract_song_features(&current);
    let final_score = score_against_profile(&final_features, &profile);
    CriticResult {
        song: current,
        initial_features,
        final_features,
        initial_score,
        final_score,
        cycles,
    }
}
