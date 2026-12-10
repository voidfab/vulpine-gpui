//! Closed-op transactional song editing, JSON op decoding, and structural invariant checks.

use std::collections::HashSet;
use std::fmt;

use super::super::music::Bass;
use super::groove::{bjorklund, parse_grid, rotate_mask, BassStyle, DrumBar, Kit};
use super::song::{BarCue, LaneTrack, NoteEvent, PatternBody, Song, TrackKind};
use super::{Contour, MelodyWalk, SeededStream};

pub const MAX_OPS_PER_BATCH: usize = 64;
pub const MIN_SONG_BPM: u16 = 40;
pub const MAX_SONG_BPM: u16 = 240;

const MAX_OPS_JSON_BYTES: usize = 512 * 1024;
const MAX_OPS_JSON_DEPTH: usize = 16;

#[derive(Clone, Debug, PartialEq)]
pub enum SongOp {
    SetTempo {
        bpm: u16,
    },
    TransposeRoot {
        semitones: i32,
    },
    SwapKit {
        kit: Kit,
    },
    SwapBassStyle {
        style: BassStyle,
    },
    SetDrumClipSteps {
        clip_id: String,
        kick: u16,
        snare: u16,
        hat: u16,
    },
    MutateMelodyBar {
        clip_id: String,
        seed: u64,
    },
    ReplaceClipCue {
        track: TrackKind,
        bar: u32,
        clip_id: String,
    },
    RemoveClipCue {
        track: TrackKind,
        bar: u32,
    },
    AdjustSectionDensity {
        bar_start: u32,
        bar_end: u32,
        density: f32,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SongOpError {
    UnknownClipId { clip_id: String },
    DanglingReference { track: TrackKind, clip_id: String },
    BarOutOfRange { bar: u32, length_bars: u32 },
    TempoOutOfRange { bpm: u16, min: u16, max: u16 },
    OpBudgetExceeded { count: usize, max: usize },
    TrackMismatch { expected: TrackKind, actual: String },
    InvalidParameter { field: String, reason: String },
}

fn invalid_param(field: &str, reason: impl Into<String>) -> SongOpError {
    SongOpError::InvalidParameter {
        field: field.to_string(),
        reason: reason.into(),
    }
}

impl fmt::Display for SongOpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownClipId { clip_id } => write!(f, "unknown clip id '{clip_id}'"),
            Self::DanglingReference { track, clip_id } => {
                write!(f, "dangling clip '{clip_id}' on track '{}'", track.as_str())
            }
            Self::BarOutOfRange { bar, length_bars } => {
                write!(f, "bar {bar} out of range for song length {length_bars}")
            }
            Self::TempoOutOfRange { bpm, min, max } => {
                write!(f, "tempo {bpm} bpm out of allowed range {min}..={max}")
            }
            Self::OpBudgetExceeded { count, max } => {
                write!(f, "op batch size {count} exceeds budget {max}")
            }
            Self::TrackMismatch { expected, actual } => {
                write!(
                    f,
                    "track '{}' cannot bind clip of kind '{actual}'",
                    expected.as_str()
                )
            }
            Self::InvalidParameter { field, reason } => {
                write!(f, "invalid parameter '{field}': {reason}")
            }
        }
    }
}

impl std::error::Error for SongOpError {}

pub use super::critic::{check_invariants, InvariantPolicy, InvariantReport, InvariantViolation};

pub(crate) fn track_matches_body(track: TrackKind, body: &PatternBody) -> bool {
    matches!(
        (track, body),
        (TrackKind::Drums, PatternBody::Drums(_))
            | (TrackKind::Harmony, PatternBody::Harmony(_))
            | (TrackKind::Bass, PatternBody::Bass(_))
            | (TrackKind::Arp, PatternBody::Arp(_))
            | (TrackKind::Lead, PatternBody::Lead(_))
            | (TrackKind::Fx, PatternBody::Fx(_))
            | (
                TrackKind::MelodyNotes | TrackKind::BassNotes,
                PatternBody::Notes(_)
            )
    )
}

fn validate_song_refs(song: &Song) -> Result<(), SongOpError> {
    for track in &song.lanes {
        for pl in &track.placements {
            let Some(pat) = song.patterns.iter().find(|p| p.id == pl.pattern) else {
                return Err(SongOpError::DanglingReference {
                    track: track.lane,
                    clip_id: pl.pattern.clone(),
                });
            };
            if !track_matches_body(track.lane, &pat.body) {
                return Err(SongOpError::TrackMismatch {
                    expected: track.lane,
                    actual: pat.body.kind_str().to_string(),
                });
            }
        }
    }
    Ok(())
}

pub fn apply_op(song: &mut Song, op: &SongOp) -> Result<(), SongOpError> {
    apply_ops(song, std::slice::from_ref(op))
}

pub fn apply_ops(song: &mut Song, ops: &[SongOp]) -> Result<(), SongOpError> {
    if ops.len() > MAX_OPS_PER_BATCH {
        return Err(SongOpError::OpBudgetExceeded {
            count: ops.len(),
            max: MAX_OPS_PER_BATCH,
        });
    }
    let mut staged = song.clone();
    validate_song_refs(&staged)?;
    for op in ops {
        apply_op_inner(&mut staged, op)?;
    }
    validate_song_refs(&staged)?;
    *song = staged;
    Ok(())
}

fn lane_clip_ids(song: &Song, lane: TrackKind) -> HashSet<String> {
    song.lanes
        .iter()
        .filter(|t| t.lane == lane)
        .flat_map(|t| t.placements.iter().map(|p| p.pattern.clone()))
        .collect()
}

fn apply_op_inner(song: &mut Song, op: &SongOp) -> Result<(), SongOpError> {
    match op {
        SongOp::SetTempo { bpm } => {
            if !(MIN_SONG_BPM..=MAX_SONG_BPM).contains(bpm) {
                return Err(SongOpError::TempoOutOfRange {
                    bpm: *bpm,
                    min: MIN_SONG_BPM,
                    max: MAX_SONG_BPM,
                });
            }
            song.bpm = *bpm;
        }
        SongOp::TransposeRoot { semitones } => apply_transpose(song, *semitones)?,
        SongOp::SwapKit { kit } => song.kit = *kit,
        SongOp::SwapBassStyle { style } => apply_swap_bass_style(song, *style),
        SongOp::SetDrumClipSteps {
            clip_id,
            kick,
            snare,
            hat,
        } => {
            let pat = song
                .patterns
                .iter_mut()
                .find(|p| p.id == *clip_id)
                .ok_or_else(|| SongOpError::UnknownClipId {
                    clip_id: clip_id.clone(),
                })?;
            let PatternBody::Drums(bars) = &mut pat.body else {
                return Err(SongOpError::TrackMismatch {
                    expected: TrackKind::Drums,
                    actual: pat.body.kind_str().to_string(),
                });
            };
            if bars.is_empty() {
                bars.push(DrumBar {
                    kick: *kick,
                    snare: *snare,
                    hat: *hat,
                    open_hat: 0,
                });
                pat.length_bars = pat.length_bars.max(1);
            } else {
                for d in bars {
                    (d.kick, d.snare, d.hat) = (*kick, *snare, *hat);
                }
            }
        }
        SongOp::MutateMelodyBar { clip_id, seed } => apply_mutate_melody(song, clip_id, *seed)?,
        SongOp::ReplaceClipCue {
            track,
            bar,
            clip_id,
        } => {
            if *bar >= song.length_bars {
                return Err(SongOpError::BarOutOfRange {
                    bar: *bar,
                    length_bars: song.length_bars,
                });
            }
            let pat = song
                .patterns
                .iter()
                .find(|p| p.id == *clip_id)
                .ok_or_else(|| SongOpError::UnknownClipId {
                    clip_id: clip_id.clone(),
                })?;
            if !track_matches_body(*track, &pat.body) {
                return Err(SongOpError::TrackMismatch {
                    expected: *track,
                    actual: pat.body.kind_str().to_string(),
                });
            }
            let cue = BarCue {
                bar: *bar,
                pattern: clip_id.clone(),
                repeat: 1,
                transpose: 0,
            };
            if let Some(lane) = song.lanes.iter_mut().find(|l| l.lane == *track) {
                if let Some(existing) = lane.placements.iter_mut().find(|c| c.bar == *bar) {
                    existing.pattern = clip_id.clone();
                } else {
                    lane.placements.push(cue);
                    lane.placements.sort_by_key(|c| c.bar);
                }
            } else {
                song.lanes.push(LaneTrack {
                    lane: *track,
                    placements: vec![cue],
                });
            }
        }
        SongOp::RemoveClipCue { track, bar } => {
            if *bar >= song.length_bars {
                return Err(SongOpError::BarOutOfRange {
                    bar: *bar,
                    length_bars: song.length_bars,
                });
            }
            if let Some(lane) = song.lanes.iter_mut().find(|l| l.lane == *track) {
                lane.placements.retain(|c| c.bar != *bar);
            }
        }
        SongOp::AdjustSectionDensity {
            bar_start,
            bar_end,
            density,
        } => {
            apply_section_density(song, *bar_start, *bar_end, *density)?;
        }
    }
    Ok(())
}

fn apply_transpose(song: &mut Song, semitones: i32) -> Result<(), SongOpError> {
    if !(-24..=24).contains(&semitones) {
        return Err(invalid_param("semitones", "must be in -24..=24"));
    }
    let new_root = song.key_root + semitones;
    if !(12..=108).contains(&new_root) {
        return Err(invalid_param(
            "semitones",
            format!("key_root {new_root} outside 12..=108"),
        ));
    }
    for pat in &song.patterns {
        let out_of_bounds = match &pat.body {
            PatternBody::Harmony(bars) => bars
                .iter()
                .any(|h| !(0..=127).contains(&(h.root + semitones))),
            PatternBody::Notes(notes) => notes
                .iter()
                .any(|n| !(0..=127).contains(&(n.midi + semitones))),
            _ => false,
        };
        if out_of_bounds {
            return Err(invalid_param(
                "semitones",
                "transposed pitch outside 0..=127",
            ));
        }
    }
    song.key_root = new_root;
    for pat in &mut song.patterns {
        match &mut pat.body {
            PatternBody::Harmony(bars) => bars.iter_mut().for_each(|h| h.root += semitones),
            PatternBody::Notes(notes) => notes.iter_mut().for_each(|n| n.midi += semitones),
            _ => {}
        }
    }
    Ok(())
}

fn apply_swap_bass_style(song: &mut Song, style: BassStyle) {
    song.bass_style = style;
    let mapped = style.to_foxfire_bass();
    for pat in &mut song.patterns {
        if let PatternBody::Bass(bars) = &mut pat.body {
            for b in bars {
                *b = if style == BassStyle::Off || *b == Bass::Off {
                    Bass::Off
                } else {
                    mapped
                };
            }
        }
    }
    let melody_ids = lane_clip_ids(song, TrackKind::MelodyNotes);
    let bass_ids: HashSet<String> = lane_clip_ids(song, TrackKind::BassNotes)
        .into_iter()
        .filter(|id| !melody_ids.contains(id))
        .collect();
    if bass_ids.is_empty() {
        return;
    }
    let (expanded, intervals, scale, key_root) = (
        song.expand(),
        song.scale.intervals(),
        song.scale,
        song.key_root,
    );
    for pat in &mut song.patterns {
        let PatternBody::Notes(notes) = &mut pat.body else {
            continue;
        };
        if !bass_ids.contains(&pat.id) {
            continue;
        }
        notes.clear();
        for (bar_idx, bar) in expanded.iter().take(pat.length_bars as usize).enumerate() {
            if bar.bass == Bass::Off || style == BassStyle::Off {
                continue;
            }
            let rel_pc = (bar.root - key_root).rem_euclid(12);
            let deg = intervals.iter().position(|&iv| iv == rel_pc).unwrap_or(0) as i32;
            for (step, midi, len_steps) in style.bar_notes(scale, key_root, deg) {
                notes.push(NoteEvent {
                    bar_offset: bar_idx as u32,
                    step,
                    midi: scale.quantize(midi, key_root),
                    len_steps,
                    velocity: 100,
                });
            }
        }
    }
}

fn apply_mutate_melody(song: &mut Song, clip_id: &str, seed: u64) -> Result<(), SongOpError> {
    let (scale, key_root) = (song.scale, song.key_root);
    let pat = song
        .patterns
        .iter_mut()
        .find(|p| p.id == clip_id)
        .ok_or_else(|| SongOpError::UnknownClipId {
            clip_id: clip_id.to_string(),
        })?;
    let pat_bars = pat.length_bars.max(1);
    let PatternBody::Notes(notes) = &mut pat.body else {
        return Err(SongOpError::TrackMismatch {
            expected: TrackKind::MelodyNotes,
            actual: pat.body.kind_str().to_string(),
        });
    };
    let mut rng = SeededStream::new(seed);
    let target_bar = rng.range_usize(pat_bars as usize) as u32;
    notes.retain(|n| n.bar_offset != target_bar);

    let deg_oct = scale.degree_count().max(1) as i32;
    let (min_deg, max_deg) = (deg_oct * 2, deg_oct * 4);
    let contours = [
        Contour::Ascend,
        Contour::Descend,
        Contour::Arch,
        Contour::Wave,
    ];
    let contour = contours[rng.range_usize(contours.len())];
    let mut walk = MelodyWalk::new(
        scale,
        key_root,
        min_deg,
        max_deg,
        rng.range_i32(min_deg, max_deg),
        contour,
    );
    let mask = rotate_mask(
        bjorklund(8, rng.range_i32(3, 6) as usize),
        8,
        rng.range_usize(8) as u32,
    );
    for eighth in 0..8usize {
        if (mask & (1u16 << eighth)) != 0 {
            let midi = walk.step(&mut rng, eighth as f32 / 8.0, 0.45);
            notes.push(NoteEvent {
                bar_offset: target_bar,
                step: (eighth * 2) as u8,
                midi,
                len_steps: 2,
                velocity: 78 + rng.range_usize(38) as u8,
            });
        }
    }
    notes.sort_by_key(|n| (n.bar_offset, n.step));
    Ok(())
}

fn apply_section_density(
    song: &mut Song,
    bar_start: u32,
    bar_end: u32,
    density: f32,
) -> Result<(), SongOpError> {
    if !density.is_finite() || !(0.0..=1.0).contains(&density) {
        return Err(invalid_param("density", "must be finite and in 0.0..=1.0"));
    }
    if bar_start >= bar_end {
        return Err(invalid_param(
            "bar_start",
            "bar_start must be less than bar_end",
        ));
    }
    if bar_end > song.length_bars {
        return Err(SongOpError::BarOutOfRange {
            bar: bar_end,
            length_bars: song.length_bars,
        });
    }
    let (drum_ids, melody_ids) = (
        lane_clip_ids(song, TrackKind::Drums),
        lane_clip_ids(song, TrackKind::MelodyNotes),
    );
    let hat_mask = if density < 0.05 {
        0
    } else {
        bjorklund(16, ((density * 14.0).round() as usize).clamp(1, 14))
    };
    let target_mel = if density < 0.05 {
        0
    } else {
        ((density * 8.0).round() as usize).clamp(1, 8)
    };
    let (scale, key_root, song_seed) = (song.scale, song.key_root, song.seed);

    for pat in &mut song.patterns {
        match &mut pat.body {
            PatternBody::Drums(bars) if drum_ids.contains(&pat.id) => {
                for bar_idx in bar_start..bar_end {
                    if let Some(d) = bars.get_mut(bar_idx as usize) {
                        d.hat = hat_mask;
                        d.open_hat = if density >= 0.7 {
                            parse_grid("..x...x...x...x.")
                        } else {
                            0
                        };
                    }
                }
            }
            PatternBody::Notes(notes) if melody_ids.contains(&pat.id) => {
                adjust_melody_notes_density(
                    notes, bar_start, bar_end, target_mel, scale, key_root, song_seed,
                );
            }
            _ => {}
        }
    }
    Ok(())
}

fn adjust_melody_notes_density(
    notes: &mut Vec<NoteEvent>,
    bar_start: u32,
    bar_end: u32,
    target: usize,
    scale: super::scale::PitchSet,
    key_root: i32,
    song_seed: u64,
) {
    let deg_oct = scale.degree_count().max(1) as i32;
    let (min_deg, max_deg) = (deg_oct * 2, deg_oct * 4);
    for bar in bar_start..bar_end {
        let mut bar_notes: Vec<NoteEvent> = notes
            .iter()
            .copied()
            .filter(|n| n.bar_offset == bar)
            .collect();
        notes.retain(|n| n.bar_offset != bar);
        bar_notes.sort_by_key(|n| n.step);
        if target == 0 {
            continue;
        }
        if bar_notes.len() > target {
            let len = bar_notes.len();
            bar_notes = (0..target).map(|i| bar_notes[(i * len) / target]).collect();
        } else if bar_notes.len() < target {
            let mut rng =
                SeededStream::new(song_seed ^ (u64::from(bar).wrapping_mul(0x9E37_79B9_7F4A_7C15)));
            let mut walk = MelodyWalk::new(
                scale,
                key_root,
                min_deg,
                max_deg,
                rng.range_i32(min_deg, max_deg),
                Contour::Wave,
            );
            let mask = bjorklund(8, target);
            let mut candidates: Vec<u8> = (0..8usize)
                .filter(|e| (mask & (1u16 << e)) != 0)
                .map(|e| (e * 2) as u8)
                .collect();
            candidates.extend((0..16u8).step_by(2));
            for step in candidates {
                if bar_notes.len() >= target {
                    break;
                }
                if !bar_notes.iter().any(|n| n.step == step) {
                    let midi = walk.step(&mut rng, step as f32 / 16.0, 0.4);
                    bar_notes.push(NoteEvent {
                        bar_offset: bar,
                        step,
                        midi,
                        len_steps: 2,
                        velocity: 90,
                    });
                }
            }
            bar_notes.sort_by_key(|n| n.step);
        }
        notes.extend(bar_notes);
    }
    notes.sort_by_key(|n| (n.bar_offset, n.step));
}

pub fn parse_ops_json(input: &str) -> Result<Vec<SongOp>, SongOpError> {
    if input.len() > MAX_OPS_JSON_BYTES {
        return Err(invalid_param("json", "input exceeds size limit"));
    }
    let mut parser = OpJsonParser {
        src: input,
        bytes: input.as_bytes(),
        pos: 0,
    };
    let val = parser.parse_value(0)?;
    parser.skip_ws();
    if parser.pos != parser.bytes.len() {
        return Err(invalid_param(
            "json",
            "trailing characters after json value",
        ));
    }
    let OpJVal::Arr(items) = val else {
        return Err(invalid_param(
            "json",
            "expected top-level json array of ops",
        ));
    };
    if items.len() > MAX_OPS_PER_BATCH {
        return Err(SongOpError::OpBudgetExceeded {
            count: items.len(),
            max: MAX_OPS_PER_BATCH,
        });
    }
    items.iter().map(decode_op).collect()
}

enum OpJVal {
    Null,
    Bool,
    Num(String),
    Str(String),
    Arr(Vec<OpJVal>),
    Obj(Vec<(String, OpJVal)>),
}

struct OpJsonParser<'a> {
    src: &'a str,
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> OpJsonParser<'a> {
    fn err(&self, msg: &str) -> SongOpError {
        invalid_param("json", format!("at byte {}: {msg}", self.pos))
    }
    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }
    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }
    fn eat_digits(&mut self) -> bool {
        let start = self.pos;
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.pos += 1;
        }
        self.pos > start
    }
    fn parse_value(&mut self, depth: usize) -> Result<OpJVal, SongOpError> {
        if depth > MAX_OPS_JSON_DEPTH {
            return Err(self.err("nesting too deep"));
        }
        self.skip_ws();
        match self.peek() {
            Some(b'{') => self.parse_object(depth + 1),
            Some(b'[') => self.parse_array(depth + 1),
            Some(b'"') => self.parse_string().map(OpJVal::Str),
            Some(b't') => self.parse_lit(b"true", OpJVal::Bool),
            Some(b'f') => self.parse_lit(b"false", OpJVal::Bool),
            Some(b'n') => self.parse_lit(b"null", OpJVal::Null),
            Some(b'-' | b'0'..=b'9') => self.parse_number().map(OpJVal::Num),
            _ => Err(self.err("unexpected token")),
        }
    }
    fn parse_lit(&mut self, lit: &[u8], val: OpJVal) -> Result<OpJVal, SongOpError> {
        if self.bytes[self.pos..].starts_with(lit) {
            self.pos += lit.len();
            Ok(val)
        } else {
            Err(self.err("invalid literal"))
        }
    }
    fn parse_number(&mut self) -> Result<String, SongOpError> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        if !self.eat_digits() {
            return Err(self.err("expected digit"));
        }
        if self.peek() == Some(b'.') {
            self.pos += 1;
            if !self.eat_digits() {
                return Err(self.err("expected fractional digit"));
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            if !self.eat_digits() {
                return Err(self.err("expected exponent digit"));
            }
        }
        Ok(self.src[start..self.pos].to_string())
    }
    fn parse_string(&mut self) -> Result<String, SongOpError> {
        if self.peek() != Some(b'"') {
            return Err(self.err("expected string"));
        }
        self.pos += 1;
        let mut out = String::new();
        while let Some(&b) = self.bytes.get(self.pos) {
            if b == b'"' {
                self.pos += 1;
                return Ok(out);
            }
            if b == b'\\' {
                self.pos += 1;
                let esc = self.peek().ok_or_else(|| self.err("unterminated escape"))?;
                self.pos += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'u' if self.pos + 4 <= self.bytes.len() => {
                        let cp = u32::from_str_radix(&self.src[self.pos..self.pos + 4], 16)
                            .map_err(|_| self.err("invalid unicode escape"))?;
                        out.push(char::from_u32(cp).ok_or_else(|| self.err("invalid scalar"))?);
                        self.pos += 4;
                    }
                    _ => return Err(self.err("unsupported escape")),
                }
            } else {
                let ch = self.src[self.pos..]
                    .chars()
                    .next()
                    .ok_or_else(|| self.err("eof"))?;
                if (ch as u32) < 0x20 {
                    return Err(self.err("unescaped control character"));
                }
                out.push(ch);
                self.pos += ch.len_utf8();
            }
        }
        Err(self.err("unterminated string"))
    }
    fn parse_array(&mut self, depth: usize) -> Result<OpJVal, SongOpError> {
        self.pos += 1;
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(OpJVal::Arr(items));
        }
        loop {
            items.push(self.parse_value(depth)?);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    return Ok(OpJVal::Arr(items));
                }
                _ => return Err(self.err("expected ',' or ']'")),
            }
        }
    }
    fn parse_object(&mut self, depth: usize) -> Result<OpJVal, SongOpError> {
        self.pos += 1;
        let mut fields = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(OpJVal::Obj(fields));
        }
        loop {
            self.skip_ws();
            let key = self.parse_string()?;
            self.skip_ws();
            if self.peek() != Some(b':') {
                return Err(self.err("expected ':'"));
            }
            self.pos += 1;
            let val = self.parse_value(depth)?;
            fields.push((key, val));
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(OpJVal::Obj(fields));
                }
                _ => return Err(self.err("expected ',' or '}'")),
            }
        }
    }
}

fn req_field<'a>(obj: &'a [(String, OpJVal)], key: &str) -> Result<&'a OpJVal, SongOpError> {
    obj.iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v)
        .ok_or_else(|| invalid_param(key, "missing required field"))
}

fn req_str<'a>(obj: &'a [(String, OpJVal)], key: &str) -> Result<&'a str, SongOpError> {
    match req_field(obj, key)? {
        OpJVal::Str(s) => Ok(s.as_str()),
        _ => Err(invalid_param(key, "expected string")),
    }
}

fn req_num<T: std::str::FromStr>(obj: &[(String, OpJVal)], key: &str) -> Result<T, SongOpError> {
    match req_field(obj, key)? {
        OpJVal::Num(s) => s
            .parse::<T>()
            .map_err(|_| invalid_param(key, format!("invalid number '{s}'"))),
        _ => Err(invalid_param(key, "expected number")),
    }
}

fn req_step_mask(obj: &[(String, OpJVal)], key: &str) -> Result<u16, SongOpError> {
    match req_field(obj, key)? {
        OpJVal::Num(s) => s
            .parse::<u16>()
            .map_err(|_| invalid_param(key, format!("invalid u16 '{s}'"))),
        OpJVal::Str(grid) => Ok(parse_grid(grid)),
        _ => Err(invalid_param(
            key,
            "expected u16 bitmask or 16-step grid string",
        )),
    }
}

fn reject_unknown(obj: &[(String, OpJVal)], allowed: &[&str]) -> Result<(), SongOpError> {
    for (k, _) in obj {
        if !allowed.contains(&k.as_str()) {
            return Err(invalid_param(k, "unknown field for op"));
        }
    }
    Ok(())
}

fn decode_op(val: &OpJVal) -> Result<SongOp, SongOpError> {
    let OpJVal::Obj(obj) = val else {
        return Err(invalid_param("op", "expected json object"));
    };
    match req_str(obj, "op")? {
        "set_tempo" => {
            reject_unknown(obj, &["op", "bpm"])?;
            Ok(SongOp::SetTempo {
                bpm: req_num(obj, "bpm")?,
            })
        }
        "transpose_root" => {
            reject_unknown(obj, &["op", "semitones"])?;
            Ok(SongOp::TransposeRoot {
                semitones: req_num(obj, "semitones")?,
            })
        }
        "swap_kit" => {
            reject_unknown(obj, &["op", "kit"])?;
            let raw = req_str(obj, "kit")?;
            let kit = Kit::parse(raw)
                .ok_or_else(|| invalid_param("kit", format!("unknown kit '{raw}'")))?;
            Ok(SongOp::SwapKit { kit })
        }
        "swap_bass_style" => {
            reject_unknown(obj, &["op", "style"])?;
            let raw = req_str(obj, "style")?;
            let style = BassStyle::parse(raw)
                .ok_or_else(|| invalid_param("style", format!("unknown style '{raw}'")))?;
            Ok(SongOp::SwapBassStyle { style })
        }
        "set_drum_clip_steps" => {
            reject_unknown(obj, &["op", "clip_id", "kick", "snare", "hat"])?;
            Ok(SongOp::SetDrumClipSteps {
                clip_id: req_str(obj, "clip_id")?.to_string(),
                kick: req_step_mask(obj, "kick")?,
                snare: req_step_mask(obj, "snare")?,
                hat: req_step_mask(obj, "hat")?,
            })
        }
        "mutate_melody_bar" => {
            reject_unknown(obj, &["op", "clip_id", "seed"])?;
            Ok(SongOp::MutateMelodyBar {
                clip_id: req_str(obj, "clip_id")?.to_string(),
                seed: req_num(obj, "seed")?,
            })
        }
        "replace_clip_cue" => {
            reject_unknown(obj, &["op", "track", "bar", "clip_id"])?;
            let raw = req_str(obj, "track")?;
            let track = TrackKind::parse(raw)
                .ok_or_else(|| invalid_param("track", format!("unknown track '{raw}'")))?;
            Ok(SongOp::ReplaceClipCue {
                track,
                bar: req_num(obj, "bar")?,
                clip_id: req_str(obj, "clip_id")?.to_string(),
            })
        }
        "remove_clip_cue" => {
            reject_unknown(obj, &["op", "track", "bar"])?;
            let raw = req_str(obj, "track")?;
            let track = TrackKind::parse(raw)
                .ok_or_else(|| invalid_param("track", format!("unknown track '{raw}'")))?;
            Ok(SongOp::RemoveClipCue {
                track,
                bar: req_num(obj, "bar")?,
            })
        }
        "adjust_section_density" => {
            reject_unknown(obj, &["op", "bar_start", "bar_end", "density"])?;
            Ok(SongOp::AdjustSectionDensity {
                bar_start: req_num(obj, "bar_start")?,
                bar_end: req_num(obj, "bar_end")?,
                density: req_num(obj, "density")?,
            })
        }
        other => Err(invalid_param("op", format!("unknown op '{other}'"))),
    }
}
