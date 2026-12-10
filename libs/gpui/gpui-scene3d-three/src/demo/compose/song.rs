//! Diffable `Song` / `BarClip` / `BarCue` model that expands into FOXFIRE `BarPattern`s and note events.

use super::super::music::{Arp, BarPattern, Bass, Lead};
use super::groove::{BassStyle, DrumBar, Kit};
use super::scale::PitchSet;
use super::Vibe;

pub const MAX_SONG_BARS: u32 = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TrackKind {
    Drums,
    Harmony,
    Bass,
    Arp,
    Lead,
    Fx,
    MelodyNotes,
    BassNotes,
}

impl TrackKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Drums => "drums",
            Self::Harmony => "harmony",
            Self::Bass => "bass",
            Self::Arp => "arp",
            Self::Lead => "lead",
            Self::Fx => "fx",
            Self::MelodyNotes => "melody_notes",
            Self::BassNotes => "bass_notes",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "drums" => Some(Self::Drums),
            "harmony" => Some(Self::Harmony),
            "bass" => Some(Self::Bass),
            "arp" => Some(Self::Arp),
            "lead" => Some(Self::Lead),
            "fx" => Some(Self::Fx),
            "melody_notes" => Some(Self::MelodyNotes),
            "bass_notes" => Some(Self::BassNotes),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HarmonyBar {
    pub root: i32,
    pub minor: bool,
    pub pad: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FxBar {
    pub riser: f32,
    pub blip: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoteEvent {
    pub bar_offset: u32,
    pub step: u8,
    pub midi: i32,
    pub len_steps: u8,
    pub velocity: u8,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PatternBody {
    Drums(Vec<DrumBar>),
    Harmony(Vec<HarmonyBar>),
    Bass(Vec<Bass>),
    Arp(Vec<Arp>),
    Lead(Vec<Lead>),
    Fx(Vec<FxBar>),
    Notes(Vec<NoteEvent>),
}

impl PatternBody {
    pub const fn kind_str(&self) -> &'static str {
        match self {
            Self::Drums(_) => "drums",
            Self::Harmony(_) => "harmony",
            Self::Bass(_) => "bass",
            Self::Arp(_) => "arp",
            Self::Lead(_) => "lead",
            Self::Fx(_) => "fx",
            Self::Notes(_) => "notes",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct BarClip {
    pub id: String,
    pub length_bars: u32,
    pub body: PatternBody,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BarCue {
    pub bar: u32,
    pub pattern: String,
    pub repeat: u32,
    pub transpose: i32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LaneTrack {
    pub lane: TrackKind,
    pub placements: Vec<BarCue>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Song {
    pub title: String,
    pub vibe: Vibe,
    pub bpm: u16,
    pub seed: u64,
    pub key_root: i32,
    pub scale: PitchSet,
    pub kit: Kit,
    pub bass_style: BassStyle,
    pub length_bars: u32,
    pub patterns: Vec<BarClip>,
    pub lanes: Vec<LaneTrack>,
}

impl Song {
    fn find_pattern(&self, id: &str) -> Option<&BarClip> {
        self.patterns.iter().find(|p| p.id == id)
    }

    /// Expands all lane placements into a flat timeline of FOXFIRE `BarPattern`s.
    pub fn expand(&self) -> Vec<BarPattern> {
        let len = self.length_bars.min(MAX_SONG_BARS) as usize;
        let mut bars = vec![BarPattern::default(); len];
        for track in &self.lanes {
            for pl in &track.placements {
                let Some(pat) = self.find_pattern(&pl.pattern) else {
                    continue;
                };
                let pat_len = pat.length_bars.max(1);
                let reps = pl.repeat.max(1);
                for rep in 0..reps {
                    let start = pl.bar.saturating_add(rep.saturating_mul(pat_len));
                    if start as usize >= len {
                        break;
                    }
                    match (track.lane, &pat.body) {
                        (TrackKind::Drums, PatternBody::Drums(items)) => {
                            for (i, d) in items.iter().enumerate() {
                                let idx = start as usize + i;
                                if idx >= len {
                                    break;
                                }
                                bars[idx].kick = d.kick;
                                bars[idx].snare = d.snare;
                                bars[idx].hat = d.hat;
                                bars[idx].open_hat = d.open_hat;
                            }
                        }
                        (TrackKind::Harmony, PatternBody::Harmony(items)) => {
                            for (i, h) in items.iter().enumerate() {
                                let idx = start as usize + i;
                                if idx >= len {
                                    break;
                                }
                                bars[idx].root = h.root + pl.transpose;
                                bars[idx].minor = h.minor;
                                bars[idx].pad = h.pad;
                            }
                        }
                        (TrackKind::Bass, PatternBody::Bass(items)) => {
                            for (i, b) in items.iter().enumerate() {
                                let idx = start as usize + i;
                                if idx >= len {
                                    break;
                                }
                                bars[idx].bass = *b;
                            }
                        }
                        (TrackKind::Arp, PatternBody::Arp(items)) => {
                            for (i, a) in items.iter().enumerate() {
                                let idx = start as usize + i;
                                if idx >= len {
                                    break;
                                }
                                bars[idx].arp = *a;
                            }
                        }
                        (TrackKind::Lead, PatternBody::Lead(items)) => {
                            for (i, l) in items.iter().enumerate() {
                                let idx = start as usize + i;
                                if idx >= len {
                                    break;
                                }
                                bars[idx].lead = *l;
                            }
                        }
                        (TrackKind::Fx, PatternBody::Fx(items)) => {
                            for (i, fx) in items.iter().enumerate() {
                                let idx = start as usize + i;
                                if idx >= len {
                                    break;
                                }
                                bars[idx].riser = fx.riser;
                                bars[idx].blip = fx.blip;
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        bars
    }

    /// Expands all `NoteEvent`s placed on a note lane (`TrackKind::MelodyNotes` or `TrackKind::BassNotes`).
    pub fn expand_notes(&self, lane: TrackKind) -> Vec<NoteEvent> {
        let len = self.length_bars.min(MAX_SONG_BARS);
        let mut out = Vec::new();
        for track in &self.lanes {
            if track.lane != lane {
                continue;
            }
            for pl in &track.placements {
                let Some(pat) = self.find_pattern(&pl.pattern) else {
                    continue;
                };
                let PatternBody::Notes(events) = &pat.body else {
                    continue;
                };
                let pat_len = pat.length_bars.max(1);
                let reps = pl.repeat.max(1);
                for rep in 0..reps {
                    let start = pl.bar.saturating_add(rep.saturating_mul(pat_len));
                    if start >= len {
                        break;
                    }
                    for ev in events {
                        let abs_bar = start.saturating_add(ev.bar_offset);
                        if abs_bar < len {
                            out.push(NoteEvent {
                                bar_offset: abs_bar,
                                step: ev.step,
                                midi: ev.midi + pl.transpose,
                                len_steps: ev.len_steps,
                                velocity: ev.velocity,
                            });
                        }
                    }
                }
            }
        }
        out
    }
}
