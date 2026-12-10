//! Seeded music composition (`compose(vibe, length_bars, seed) -> Song`) emitting FOXFIRE `BarPattern`s.

pub mod critic;
pub mod groove;
pub mod json;
pub mod ops;
pub mod scale;
pub mod song;

use super::music::{Arp, Bass, Lead};
pub use critic::{
    extract_song_features, render_song_spec, run_critic_loop, vibe_profile, CriticConfig,
    CriticCycle, CriticResult, RenderSpecResult, SongFeatures, VibeProfile, MAX_CRITIC_CYCLES,
};
pub use groove::{
    bjorklund, bjorklund_vec, named_drum_groove, parse_grid, plan_sections, rotate_mask, BassStyle,
    DrumBar, Kit, SectionKind,
};
pub use json::JsonError;
pub use ops::{
    apply_op, apply_ops, check_invariants, parse_ops_json, InvariantPolicy, InvariantReport,
    InvariantViolation, SongOp, SongOpError, MAX_OPS_PER_BATCH, MAX_SONG_BPM, MIN_SONG_BPM,
};
pub use scale::PitchSet;
pub use song::{
    BarClip, BarCue, FxBar, HarmonyBar, LaneTrack, NoteEvent, PatternBody, Song, TrackKind,
    MAX_SONG_BARS,
};

pub const MIN_SONG_BARS: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Vibe {
    Dungeon,
    Demoscene,
    Ambient,
    Dubstep,
    WitchHouse,
    Foxfire,
}

impl Vibe {
    pub const ALL: [Self; 6] = [
        Self::Dungeon,
        Self::Demoscene,
        Self::Ambient,
        Self::Dubstep,
        Self::WitchHouse,
        Self::Foxfire,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Dungeon => "dungeon",
            Self::Demoscene => "demoscene",
            Self::Ambient => "ambient",
            Self::Dubstep => "dubstep",
            Self::WitchHouse => "witch_house",
            Self::Foxfire => "foxfire",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "dungeon" => Some(Self::Dungeon),
            "demoscene" => Some(Self::Demoscene),
            "ambient" => Some(Self::Ambient),
            "dubstep" => Some(Self::Dubstep),
            "witch_house" => Some(Self::WitchHouse),
            "foxfire" => Some(Self::Foxfire),
            _ => None,
        }
    }
}

/// SplitMix64 PRNG with domain-separated `child(label)` substreams.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SeededStream {
    state: u64,
}

impl SeededStream {
    pub const fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    pub fn range_usize(&mut self, bound: usize) -> usize {
        if bound <= 1 {
            return 0;
        }
        (self.next_u64() % bound as u64) as usize
    }

    pub fn range_i32(&mut self, lo: i32, hi_inclusive: i32) -> i32 {
        if hi_inclusive <= lo {
            return lo;
        }
        let span = (hi_inclusive as i64 - lo as i64 + 1) as u64;
        lo + (self.next_u64() % span) as i32
    }

    pub fn unit(&mut self) -> f32 {
        (self.next_u64() >> 40) as f32 / (1u64 << 24) as f32
    }

    pub fn chance(&mut self, probability: f32) -> bool {
        self.unit() < probability
    }

    /// Derives an independent substream keyed by `label` via FNV-1a + SplitMix finalizer.
    pub fn child(&self, label: &str) -> Self {
        let mut h = 0xcbf2_9ce4_8422_2325u64 ^ self.state;
        for b in label.as_bytes() {
            h ^= u64::from(*b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        let mut derived = Self::new(h);
        let mixed = derived.next_u64();
        Self::new(mixed)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Contour {
    Ascend,
    Descend,
    Arch,
    Wave,
}

/// Degree-space random walk guaranteed never to emit a pitch outside `scale`.
#[derive(Clone, Debug)]
pub struct MelodyWalk {
    scale: PitchSet,
    key_root: i32,
    min_deg: i32,
    max_deg: i32,
    degree: i32,
    contour: Contour,
}

impl MelodyWalk {
    pub fn new(
        scale: PitchSet,
        key_root: i32,
        min_deg: i32,
        max_deg: i32,
        start_deg: i32,
        contour: Contour,
    ) -> Self {
        let lo = min_deg.min(max_deg);
        let hi = min_deg.max(max_deg);
        Self {
            scale,
            key_root,
            min_deg: lo,
            max_deg: hi,
            degree: start_deg.clamp(lo, hi),
            contour,
        }
    }

    pub fn step(&mut self, rng: &mut SeededStream, phase: f32, pull_to_target: f32) -> i32 {
        let target = match self.contour {
            Contour::Ascend => self.min_deg + ((self.max_deg - self.min_deg) as f32 * phase) as i32,
            Contour::Descend => {
                self.max_deg - ((self.max_deg - self.min_deg) as f32 * phase) as i32
            }
            Contour::Arch => {
                let arc = 1.0 - (2.0 * phase - 1.0).abs();
                self.min_deg + ((self.max_deg - self.min_deg) as f32 * arc) as i32
            }
            Contour::Wave => {
                let w = 0.5 + 0.5 * (phase * std::f32::consts::TAU).sin();
                self.min_deg + ((self.max_deg - self.min_deg) as f32 * w) as i32
            }
        };
        let delta = if rng.chance(pull_to_target) {
            (target - self.degree).signum()
        } else {
            let leaps = [-2, -1, -1, 0, 1, 1, 2];
            leaps[rng.range_usize(leaps.len())]
        };
        self.degree = (self.degree + delta).clamp(self.min_deg, self.max_deg);
        self.scale.degree_midi(self.key_root, self.degree)
    }
}

struct VibeRecipe {
    bpm_range: (u16, u16),
    scales: &'static [PitchSet],
    roots: &'static [i32],
    kits: &'static [Kit],
    bass_styles: &'static [BassStyle],
    groove_name: &'static str,
    progressions: &'static [[i32; 4]],
    pad_level: f32,
    melody_density: f32,
    euclid_hat_pulses: usize,
}

const PROG_MINOR: [[i32; 4]; 3] = [[0, 5, 2, 6], [0, 3, 4, 0], [0, 6, 5, 4]];
const PROG_DARK: [[i32; 4]; 3] = [[0, 1, 0, 4], [0, 5, 1, 0], [0, 3, 1, 6]];
const PROG_AMBIENT: [[i32; 4]; 3] = [[0, 2, 4, 3], [0, 5, 3, 2], [0, 4, 2, 5]];

fn recipe(vibe: Vibe) -> VibeRecipe {
    match vibe {
        Vibe::Dungeon => VibeRecipe {
            bpm_range: (84, 104),
            scales: &[
                PitchSet::NATURAL_MINOR,
                PitchSet::PHRYGIAN,
                PitchSet::HARMONIC_MINOR,
            ],
            roots: &[33, 31, 29, 36],
            kits: &[Kit::Lofi, Kit::Dread],
            bass_styles: &[BassStyle::Drone, BassStyle::Walking, BassStyle::Sub],
            groove_name: "dungeon",
            progressions: &PROG_DARK,
            pad_level: 0.75,
            melody_density: 0.40,
            euclid_hat_pulses: 5,
        },
        Vibe::Demoscene => VibeRecipe {
            bpm_range: (122, 138),
            scales: &[
                PitchSet::NATURAL_MINOR,
                PitchSet::DORIAN,
                PitchSet::PENTATONIC_MINOR,
            ],
            roots: &[33, 36, 38, 31],
            kits: &[Kit::Chip, Kit::K909, Kit::Punchy],
            bass_styles: &[BassStyle::Driving, BassStyle::Acid, BassStyle::Syncopated],
            groove_name: "four-on-floor",
            progressions: &PROG_MINOR,
            pad_level: 0.50,
            melody_density: 0.65,
            euclid_hat_pulses: 9,
        },
        Vibe::Ambient => VibeRecipe {
            bpm_range: (68, 86),
            scales: &[
                PitchSet::DORIAN,
                PitchSet::LYDIAN,
                PitchSet::PENTATONIC_MAJOR,
            ],
            roots: &[36, 33, 38, 31],
            kits: &[Kit::Lofi],
            bass_styles: &[BassStyle::Drone, BassStyle::Off],
            groove_name: "ambient",
            progressions: &PROG_AMBIENT,
            pad_level: 0.90,
            melody_density: 0.28,
            euclid_hat_pulses: 3,
        },
        Vibe::Dubstep => VibeRecipe {
            bpm_range: (138, 144),
            scales: &[
                PitchSet::PHRYGIAN,
                PitchSet::HARMONIC_MINOR,
                PitchSet::NATURAL_MINOR,
            ],
            roots: &[29, 31, 33, 28],
            kits: &[Kit::K808, Kit::Punchy],
            bass_styles: &[BassStyle::Sub, BassStyle::Acid, BassStyle::Syncopated],
            groove_name: "half-time",
            progressions: &PROG_DARK,
            pad_level: 0.45,
            melody_density: 0.35,
            euclid_hat_pulses: 7,
        },
        Vibe::WitchHouse => VibeRecipe {
            bpm_range: (70, 90),
            scales: &[
                PitchSet::PHRYGIAN,
                PitchSet::HIRAJOSHI,
                PitchSet::HARMONIC_MINOR,
            ],
            roots: &[31, 29, 33, 28],
            kits: &[Kit::K808, Kit::Dread],
            bass_styles: &[BassStyle::Sub, BassStyle::Drone, BassStyle::Syncopated],
            groove_name: "witch-house",
            progressions: &PROG_DARK,
            pad_level: 0.85,
            melody_density: 0.38,
            euclid_hat_pulses: 11,
        },
        Vibe::Foxfire => VibeRecipe {
            bpm_range: (125, 125),
            scales: &[PitchSet::NATURAL_MINOR, PitchSet::DORIAN],
            roots: &[33, 36, 31],
            kits: &[Kit::K909, Kit::Chip],
            bass_styles: &[BassStyle::Driving, BassStyle::Syncopated, BassStyle::Acid],
            groove_name: "four-on-floor",
            progressions: &PROG_MINOR,
            pad_level: 0.60,
            melody_density: 0.60,
            euclid_hat_pulses: 8,
        },
    }
}

/// Deterministic seeded composition producing a diffable `Song` whose notes stay strictly in its `PitchSet`.
pub fn compose(vibe: Vibe, length_bars: u32, seed: u64) -> Song {
    let bars = length_bars.clamp(MIN_SONG_BARS, MAX_SONG_BARS);
    let rec = recipe(vibe);
    let root_rng = SeededStream::new(seed ^ ((vibe as u64).wrapping_mul(0x517c_c1b7_2722_0a95)));
    let mut meta_rng = root_rng.child("meta");
    let mut drum_rng = root_rng.child("drums");
    let mut mel_rng = root_rng.child("melody");
    let mut harm_rng = root_rng.child("harmony");

    let bpm = if rec.bpm_range.0 == rec.bpm_range.1 {
        rec.bpm_range.0
    } else {
        rec.bpm_range.0
            + meta_rng.range_usize((rec.bpm_range.1 - rec.bpm_range.0 + 1) as usize) as u16
    };
    let scale = rec.scales[meta_rng.range_usize(rec.scales.len())];
    let key_root = rec.roots[meta_rng.range_usize(rec.roots.len())];
    let kit = rec.kits[meta_rng.range_usize(rec.kits.len())];
    let bass_style = rec.bass_styles[meta_rng.range_usize(rec.bass_styles.len())];
    let prog = rec.progressions[harm_rng.range_usize(rec.progressions.len())];

    let sections = plan_sections(bars);
    let base_groove = named_drum_groove(rec.groove_name).unwrap_or_default();
    let hat_shift = drum_rng.range_usize(16) as u32;
    let euclid_hat = rotate_mask(bjorklund(16, rec.euclid_hat_pulses), 16, hat_shift);

    let mut drum_bars = Vec::with_capacity(bars as usize);
    let mut harm_bars = Vec::with_capacity(bars as usize);
    let mut bass_bars = Vec::with_capacity(bars as usize);
    let mut arp_bars = Vec::with_capacity(bars as usize);
    let mut lead_bars = Vec::with_capacity(bars as usize);
    let mut fx_bars = Vec::with_capacity(bars as usize);
    let mut melody_notes = Vec::new();
    let mut bass_notes = Vec::new();

    let contours = [
        Contour::Ascend,
        Contour::Descend,
        Contour::Arch,
        Contour::Wave,
    ];
    let contour = contours[mel_rng.range_usize(contours.len())];
    let deg_oct = scale.degree_count().max(1) as i32;
    let min_mel_deg = deg_oct * 2;
    let max_mel_deg = deg_oct * 4;
    let start_deg = mel_rng.range_i32(min_mel_deg, max_mel_deg);
    let mut walk = MelodyWalk::new(
        scale,
        key_root,
        min_mel_deg,
        max_mel_deg,
        start_deg,
        contour,
    );

    for (bar_idx, &sec) in sections.iter().enumerate() {
        let chord_deg = prog[bar_idx % prog.len()];
        let chord_root = scale.degree_midi(key_root, chord_deg);
        let minor = scale.degree_is_minor(chord_deg);

        let (pad, riser, blip) = match sec {
            SectionKind::Intro => (
                rec.pad_level * 0.7,
                0.0,
                vibe == Vibe::Foxfire || vibe == Vibe::Demoscene,
            ),
            SectionKind::VerseA => (rec.pad_level, 0.0, false),
            SectionKind::ChorusB => ((rec.pad_level + 0.15).min(1.0), 0.0, false),
            SectionKind::Breakdown => ((rec.pad_level + 0.25).min(1.0), 0.0, false),
            SectionKind::Fill => (rec.pad_level, 0.85, false),
            SectionKind::Outro => (rec.pad_level * 0.65, 0.0, false),
        };
        harm_bars.push(HarmonyBar {
            root: chord_root,
            minor,
            pad,
        });
        fx_bars.push(FxBar { riser, blip });

        let mut db = match sec {
            SectionKind::Intro => DrumBar {
                kick: if bar_idx % 2 == 0 {
                    base_groove.kick & 0x0101
                } else {
                    0
                },
                snare: 0,
                hat: euclid_hat & 0x5555,
                open_hat: 0,
            },
            SectionKind::Breakdown => DrumBar {
                kick: 0,
                snare: 0,
                hat: euclid_hat,
                open_hat: 0,
            },
            SectionKind::Outro => DrumBar {
                kick: base_groove.kick & 0x0001,
                snare: 0,
                hat: 0,
                open_hat: 0,
            },
            SectionKind::Fill => DrumBar {
                kick: base_groove.kick,
                snare: base_groove.snare | bjorklund(16, 4 + drum_rng.range_usize(5)),
                hat: base_groove.hat | euclid_hat,
                open_hat: base_groove.open_hat,
            },
            SectionKind::VerseA | SectionKind::ChorusB => DrumBar {
                kick: base_groove.kick,
                snare: base_groove.snare,
                hat: if sec == SectionKind::ChorusB {
                    base_groove.hat | euclid_hat
                } else {
                    base_groove.hat
                },
                open_hat: base_groove.open_hat,
            },
        };
        if drum_rng.chance(0.25) && matches!(sec, SectionKind::VerseA | SectionKind::ChorusB) {
            let ghost_bit = 1u16 << (2 * drum_rng.range_usize(8) + 1);
            db.hat ^= ghost_bit;
        }
        drum_bars.push(db);

        let bar_bass = match sec {
            SectionKind::Intro | SectionKind::Breakdown | SectionKind::Outro => Bass::Off,
            SectionKind::VerseA | SectionKind::ChorusB | SectionKind::Fill => {
                bass_style.to_foxfire_bass()
            }
        };
        bass_bars.push(bar_bass);

        let bar_arp = match (vibe, sec) {
            (Vibe::Ambient | Vibe::Dubstep, _) => Arp::Off,
            (_, SectionKind::ChorusB) => Arp::High,
            (_, SectionKind::VerseA | SectionKind::Fill) => Arp::Up,
            _ => Arp::Off,
        };
        arp_bars.push(bar_arp);

        let bar_lead = match sec {
            SectionKind::ChorusB => {
                if vibe == Vibe::Demoscene {
                    Lead::Chip
                } else {
                    Lead::Theme
                }
            }
            SectionKind::Breakdown => Lead::Slow,
            SectionKind::VerseA if bar_idx % 2 == 1 => Lead::Answer,
            _ => Lead::Off,
        };
        lead_bars.push(bar_lead);

        if bar_bass != Bass::Off {
            for (step, midi, len_steps) in bass_style.bar_notes(scale, key_root, chord_deg) {
                bass_notes.push(NoteEvent {
                    bar_offset: bar_idx as u32,
                    step,
                    midi: scale.quantize(midi, key_root),
                    len_steps,
                    velocity: 100,
                });
            }
        }

        let section_density = match sec {
            SectionKind::Intro | SectionKind::Outro => rec.melody_density * 0.5,
            SectionKind::ChorusB => (rec.melody_density * 1.25).min(0.95),
            _ => rec.melody_density,
        };
        let onset_pulses = ((section_density * 8.0).round() as usize).clamp(1, 8);
        let onset_mask = rotate_mask(bjorklund(8, onset_pulses), 8, mel_rng.range_usize(8) as u32);
        for eighth in 0..8usize {
            if (onset_mask & (1u16 << eighth)) != 0 && mel_rng.chance(0.85) {
                let phase = (bar_idx as f32 + eighth as f32 / 8.0) / bars as f32;
                let midi = walk.step(&mut mel_rng, phase, 0.35);
                let vel = 76 + mel_rng.range_usize(40) as u8;
                melody_notes.push(NoteEvent {
                    bar_offset: bar_idx as u32,
                    step: (eighth * 2) as u8,
                    midi,
                    len_steps: 2,
                    velocity: vel,
                });
            }
        }
    }

    let patterns = vec![
        BarClip {
            id: "drums_main".to_string(),
            length_bars: bars,
            body: PatternBody::Drums(drum_bars),
        },
        BarClip {
            id: "harmony_main".to_string(),
            length_bars: bars,
            body: PatternBody::Harmony(harm_bars),
        },
        BarClip {
            id: "bass_main".to_string(),
            length_bars: bars,
            body: PatternBody::Bass(bass_bars),
        },
        BarClip {
            id: "arp_main".to_string(),
            length_bars: bars,
            body: PatternBody::Arp(arp_bars),
        },
        BarClip {
            id: "lead_main".to_string(),
            length_bars: bars,
            body: PatternBody::Lead(lead_bars),
        },
        BarClip {
            id: "fx_main".to_string(),
            length_bars: bars,
            body: PatternBody::Fx(fx_bars),
        },
        BarClip {
            id: "melody_notes".to_string(),
            length_bars: bars,
            body: PatternBody::Notes(melody_notes),
        },
        BarClip {
            id: "bass_notes".to_string(),
            length_bars: bars,
            body: PatternBody::Notes(bass_notes),
        },
    ];

    let single = |name: &str| {
        vec![BarCue {
            bar: 0,
            pattern: name.to_string(),
            repeat: 1,
            transpose: 0,
        }]
    };
    let lanes = vec![
        LaneTrack {
            lane: TrackKind::Drums,
            placements: single("drums_main"),
        },
        LaneTrack {
            lane: TrackKind::Harmony,
            placements: single("harmony_main"),
        },
        LaneTrack {
            lane: TrackKind::Bass,
            placements: single("bass_main"),
        },
        LaneTrack {
            lane: TrackKind::Arp,
            placements: single("arp_main"),
        },
        LaneTrack {
            lane: TrackKind::Lead,
            placements: single("lead_main"),
        },
        LaneTrack {
            lane: TrackKind::Fx,
            placements: single("fx_main"),
        },
        LaneTrack {
            lane: TrackKind::MelodyNotes,
            placements: single("melody_notes"),
        },
        LaneTrack {
            lane: TrackKind::BassNotes,
            placements: single("bass_notes"),
        },
    ];

    Song {
        title: format!("{}-{seed:016x}", vibe.as_str()),
        vibe,
        bpm,
        seed,
        key_root,
        scale,
        kit,
        bass_style,
        length_bars: bars,
        patterns,
        lanes,
    }
}

/// Diffable `Song` encoding FOXFIRE's first 16 bars (`music::pattern(0..16)`) via reusable patterns & placements.
pub fn foxfire_bars_0_15() -> Song {
    let chords = [(33, true), (29, false), (36, false), (31, false)];
    let harm_intro: Vec<HarmonyBar> = chords
        .iter()
        .enumerate()
        .map(|(i, &(root, minor))| HarmonyBar {
            root,
            minor,
            pad: 0.35 + 0.15 * i as f32,
        })
        .collect();
    let harm_08: Vec<HarmonyBar> = chords
        .iter()
        .map(|&(root, minor)| HarmonyBar {
            root,
            minor,
            pad: 0.8,
        })
        .collect();
    let harm_05: Vec<HarmonyBar> = chords
        .iter()
        .map(|&(root, minor)| HarmonyBar {
            root,
            minor,
            pad: 0.5,
        })
        .collect();

    let boot = named_drum_groove("foxfire-boot").unwrap_or_default();
    let build = named_drum_groove("foxfire-build").unwrap_or_default();
    let drive = named_drum_groove("four-on-floor").unwrap_or_default();

    let patterns = vec![
        BarClip {
            id: "harm_intro".to_string(),
            length_bars: 4,
            body: PatternBody::Harmony(harm_intro),
        },
        BarClip {
            id: "harm_08".to_string(),
            length_bars: 4,
            body: PatternBody::Harmony(harm_08),
        },
        BarClip {
            id: "harm_05".to_string(),
            length_bars: 4,
            body: PatternBody::Harmony(harm_05),
        },
        BarClip {
            id: "drums_boot".to_string(),
            length_bars: 1,
            body: PatternBody::Drums(vec![boot]),
        },
        BarClip {
            id: "drums_build".to_string(),
            length_bars: 1,
            body: PatternBody::Drums(vec![build]),
        },
        BarClip {
            id: "drums_drive".to_string(),
            length_bars: 1,
            body: PatternBody::Drums(vec![drive]),
        },
        BarClip {
            id: "bass_drive".to_string(),
            length_bars: 1,
            body: PatternBody::Bass(vec![Bass::Drive]),
        },
        BarClip {
            id: "arp_up".to_string(),
            length_bars: 1,
            body: PatternBody::Arp(vec![Arp::Up]),
        },
        BarClip {
            id: "fx_intro".to_string(),
            length_bars: 4,
            body: PatternBody::Fx(vec![
                FxBar {
                    riser: 0.0,
                    blip: true,
                },
                FxBar {
                    riser: 0.0,
                    blip: true,
                },
                FxBar {
                    riser: 0.0,
                    blip: true,
                },
                FxBar {
                    riser: 0.8,
                    blip: true,
                },
            ]),
        },
        BarClip {
            id: "fx_blip".to_string(),
            length_bars: 1,
            body: PatternBody::Fx(vec![FxBar {
                riser: 0.0,
                blip: true,
            }]),
        },
        BarClip {
            id: "fx_riser_1".to_string(),
            length_bars: 1,
            body: PatternBody::Fx(vec![FxBar {
                riser: 1.0,
                blip: false,
            }]),
        },
    ];

    let lanes = vec![
        LaneTrack {
            lane: TrackKind::Harmony,
            placements: vec![
                BarCue {
                    bar: 0,
                    pattern: "harm_intro".to_string(),
                    repeat: 1,
                    transpose: 0,
                },
                BarCue {
                    bar: 4,
                    pattern: "harm_08".to_string(),
                    repeat: 2,
                    transpose: 0,
                },
                BarCue {
                    bar: 12,
                    pattern: "harm_05".to_string(),
                    repeat: 1,
                    transpose: 0,
                },
            ],
        },
        LaneTrack {
            lane: TrackKind::Drums,
            placements: vec![
                BarCue {
                    bar: 4,
                    pattern: "drums_boot".to_string(),
                    repeat: 4,
                    transpose: 0,
                },
                BarCue {
                    bar: 8,
                    pattern: "drums_build".to_string(),
                    repeat: 4,
                    transpose: 0,
                },
                BarCue {
                    bar: 12,
                    pattern: "drums_drive".to_string(),
                    repeat: 4,
                    transpose: 0,
                },
            ],
        },
        LaneTrack {
            lane: TrackKind::Bass,
            placements: vec![BarCue {
                bar: 8,
                pattern: "bass_drive".to_string(),
                repeat: 8,
                transpose: 0,
            }],
        },
        LaneTrack {
            lane: TrackKind::Arp,
            placements: vec![BarCue {
                bar: 12,
                pattern: "arp_up".to_string(),
                repeat: 4,
                transpose: 0,
            }],
        },
        LaneTrack {
            lane: TrackKind::Fx,
            placements: vec![
                BarCue {
                    bar: 0,
                    pattern: "fx_intro".to_string(),
                    repeat: 1,
                    transpose: 0,
                },
                BarCue {
                    bar: 4,
                    pattern: "fx_blip".to_string(),
                    repeat: 4,
                    transpose: 0,
                },
                BarCue {
                    bar: 11,
                    pattern: "fx_riser_1".to_string(),
                    repeat: 1,
                    transpose: 0,
                },
            ],
        },
    ];

    Song {
        title: "foxfire-bars-0-15".to_string(),
        vibe: Vibe::Foxfire,
        bpm: 125,
        seed: 0,
        key_root: 33,
        scale: PitchSet::NATURAL_MINOR,
        kit: Kit::K909,
        bass_style: BassStyle::Driving,
        length_bars: 16,
        patterns,
        lanes,
    }
}
