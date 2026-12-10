//! Zero-dependency diffable JSON codec for `Song` with exact `f32` round-trip fidelity.

use std::fmt::{self, Write as _};

use super::super::music::{Arp, Bass, Lead};
use super::groove::{BassStyle, DrumBar, Kit};
use super::scale::PitchSet;
use super::song::{
    BarClip, BarCue, FxBar, HarmonyBar, LaneTrack, NoteEvent, PatternBody, Song, TrackKind,
};
use super::Vibe;

const MAX_JSON_BYTES: usize = 2 * 1024 * 1024;
const MAX_JSON_DEPTH: usize = 32;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JsonError {
    pub offset: usize,
    pub message: String,
}

impl fmt::Display for JsonError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "json error at byte {}: {}", self.offset, self.message)
    }
}

impl std::error::Error for JsonError {}

impl Song {
    /// Serializes this `Song` to deterministic, pretty-printed diffable JSON.
    pub fn to_json(&self) -> String {
        let mut out = String::with_capacity(2048);
        out.push_str("{\n");
        let _ = writeln!(out, "  \"title\": {},", quote(&self.title));
        let _ = writeln!(out, "  \"vibe\": {},", quote(self.vibe.as_str()));
        let _ = writeln!(out, "  \"bpm\": {},", self.bpm);
        let _ = writeln!(out, "  \"seed\": {},", self.seed);
        let _ = writeln!(out, "  \"key_root\": {},", self.key_root);
        let _ = writeln!(out, "  \"scale_mask\": {},", self.scale.mask());
        let _ = writeln!(out, "  \"kit\": {},", quote(self.kit.as_str()));
        let _ = writeln!(
            out,
            "  \"bass_style\": {},",
            quote(self.bass_style.as_str())
        );
        let _ = writeln!(out, "  \"length_bars\": {},", self.length_bars);
        out.push_str("  \"patterns\": [");
        if !self.patterns.is_empty() {
            out.push('\n');
            for (pi, pat) in self.patterns.iter().enumerate() {
                write_pattern(&mut out, pat);
                if pi + 1 < self.patterns.len() {
                    out.push(',');
                }
                out.push('\n');
            }
            out.push_str("  ");
        }
        out.push_str("],\n");
        out.push_str("  \"lanes\": [");
        if !self.lanes.is_empty() {
            out.push('\n');
            for (li, track) in self.lanes.iter().enumerate() {
                write_lane(&mut out, track);
                if li + 1 < self.lanes.len() {
                    out.push(',');
                }
                out.push('\n');
            }
            out.push_str("  ");
        }
        out.push_str("]\n}\n");
        out
    }

    /// Parses a `Song` from JSON produced by [`Song::to_json`].
    pub fn from_json(input: &str) -> Result<Self, JsonError> {
        if input.len() > MAX_JSON_BYTES {
            return Err(JsonError {
                offset: 0,
                message: "json input exceeds size limit".to_string(),
            });
        }
        let mut p = Parser::new(input);
        let root = p.parse_value(0)?;
        p.skip_ws();
        if p.pos != p.bytes.len() {
            return Err(p.err("trailing characters after json value"));
        }
        decode_song(&root)
    }
}

fn quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn fmt_f32(v: f32) -> String {
    if !v.is_finite() {
        return "0.0".to_string();
    }
    let s = format!("{v}");
    if s.contains('.') || s.contains('e') || s.contains('E') {
        s
    } else {
        format!("{s}.0")
    }
}

fn bass_str(b: Bass) -> &'static str {
    match b {
        Bass::Off => "off",
        Bass::Drive => "drive",
        Bass::Syncop => "syncop",
        Bass::Acid => "acid",
    }
}

fn parse_bass(s: &str) -> Option<Bass> {
    match s {
        "off" => Some(Bass::Off),
        "drive" => Some(Bass::Drive),
        "syncop" => Some(Bass::Syncop),
        "acid" => Some(Bass::Acid),
        _ => None,
    }
}

fn arp_str(a: Arp) -> &'static str {
    match a {
        Arp::Off => "off",
        Arp::Up => "up",
        Arp::High => "high",
    }
}

fn parse_arp(s: &str) -> Option<Arp> {
    match s {
        "off" => Some(Arp::Off),
        "up" => Some(Arp::Up),
        "high" => Some(Arp::High),
        _ => None,
    }
}

fn lead_str(l: Lead) -> &'static str {
    match l {
        Lead::Off => "off",
        Lead::Theme => "theme",
        Lead::Slow => "slow",
        Lead::Answer => "answer",
        Lead::Chip => "chip",
    }
}

fn parse_lead(s: &str) -> Option<Lead> {
    match s {
        "off" => Some(Lead::Off),
        "theme" => Some(Lead::Theme),
        "slow" => Some(Lead::Slow),
        "answer" => Some(Lead::Answer),
        "chip" => Some(Lead::Chip),
        _ => None,
    }
}

fn write_pattern(out: &mut String, pat: &BarClip) {
    out.push_str("    {\n");
    let _ = writeln!(out, "      \"id\": {},", quote(&pat.id));
    let _ = writeln!(out, "      \"kind\": {},", quote(pat.body.kind_str()));
    let _ = writeln!(out, "      \"length_bars\": {},", pat.length_bars);
    out.push_str("      \"items\": [");
    match &pat.body {
        PatternBody::Drums(items) => {
            for (i, d) in items.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                let _ = write!(
                    out,
                    "{{\"kick\": {}, \"snare\": {}, \"hat\": {}, \"open_hat\": {}}}",
                    d.kick, d.snare, d.hat, d.open_hat
                );
            }
        }
        PatternBody::Harmony(items) => {
            for (i, h) in items.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                let _ = write!(
                    out,
                    "{{\"root\": {}, \"minor\": {}, \"pad\": {}}}",
                    h.root,
                    h.minor,
                    fmt_f32(h.pad)
                );
            }
        }
        PatternBody::Bass(items) => {
            for (i, b) in items.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                out.push_str(&quote(bass_str(*b)));
            }
        }
        PatternBody::Arp(items) => {
            for (i, a) in items.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                out.push_str(&quote(arp_str(*a)));
            }
        }
        PatternBody::Lead(items) => {
            for (i, l) in items.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                out.push_str(&quote(lead_str(*l)));
            }
        }
        PatternBody::Fx(items) => {
            for (i, fx) in items.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                let _ = write!(
                    out,
                    "{{\"riser\": {}, \"blip\": {}}}",
                    fmt_f32(fx.riser),
                    fx.blip
                );
            }
        }
        PatternBody::Notes(items) => {
            for (i, n) in items.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                let _ = write!(
                    out,
                    "{{\"bar_offset\": {}, \"step\": {}, \"midi\": {}, \"len_steps\": {}, \"velocity\": {}}}",
                    n.bar_offset, n.step, n.midi, n.len_steps, n.velocity
                );
            }
        }
    }
    out.push_str("]\n    }");
}

fn write_lane(out: &mut String, track: &LaneTrack) {
    out.push_str("    {\n");
    let _ = writeln!(out, "      \"lane\": {},", quote(track.lane.as_str()));
    out.push_str("      \"placements\": [");
    for (i, pl) in track.placements.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        let _ = write!(
            out,
            "{{\"bar\": {}, \"pattern\": {}, \"repeat\": {}, \"transpose\": {}}}",
            pl.bar,
            quote(&pl.pattern),
            pl.repeat,
            pl.transpose
        );
    }
    out.push_str("]\n    }");
}

enum JVal {
    Null,
    Bool(bool),
    Num(String),
    Str(String),
    Arr(Vec<JVal>),
    Obj(Vec<(String, JVal)>),
}

struct Parser<'a> {
    src: &'a str,
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn new(src: &'a str) -> Self {
        Self {
            src,
            bytes: src.as_bytes(),
            pos: 0,
        }
    }

    fn err(&self, msg: impl Into<String>) -> JsonError {
        JsonError {
            offset: self.pos,
            message: msg.into(),
        }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len()
            && matches!(self.bytes[self.pos], b' ' | b'\n' | b'\r' | b'\t')
        {
            self.pos += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn parse_value(&mut self, depth: usize) -> Result<JVal, JsonError> {
        if depth > MAX_JSON_DEPTH {
            return Err(self.err("json nesting too deep"));
        }
        self.skip_ws();
        match self.peek() {
            Some(b'{') => self.parse_object(depth + 1),
            Some(b'[') => self.parse_array(depth + 1),
            Some(b'"') => self.parse_string().map(JVal::Str),
            Some(b't') => self.parse_lit(b"true", JVal::Bool(true)),
            Some(b'f') => self.parse_lit(b"false", JVal::Bool(false)),
            Some(b'n') => self.parse_lit(b"null", JVal::Null),
            Some(b'-' | b'0'..=b'9') => self.parse_number().map(JVal::Num),
            _ => Err(self.err("unexpected token")),
        }
    }

    fn parse_lit(&mut self, lit: &[u8], val: JVal) -> Result<JVal, JsonError> {
        if self.bytes[self.pos..].starts_with(lit) {
            self.pos += lit.len();
            Ok(val)
        } else {
            Err(self.err("invalid literal"))
        }
    }

    fn parse_number(&mut self) -> Result<String, JsonError> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        let digits_start = self.pos;
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.pos += 1;
        }
        if self.pos == digits_start {
            return Err(self.err("expected digit"));
        }
        if self.peek() == Some(b'.') {
            self.pos += 1;
            let frac_start = self.pos;
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
            if self.pos == frac_start {
                return Err(self.err("expected fractional digit"));
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            let exp_start = self.pos;
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
            if self.pos == exp_start {
                return Err(self.err("expected exponent digit"));
            }
        }
        Ok(self.src[start..self.pos].to_string())
    }

    fn parse_string(&mut self) -> Result<String, JsonError> {
        if self.peek() != Some(b'"') {
            return Err(self.err("expected string"));
        }
        self.pos += 1;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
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
                    b'u' => {
                        if self.pos + 4 > self.bytes.len() {
                            return Err(self.err("truncated unicode escape"));
                        }
                        let hex = &self.src[self.pos..self.pos + 4];
                        let cp = u32::from_str_radix(hex, 16)
                            .map_err(|_| self.err("invalid unicode escape"))?;
                        let ch =
                            char::from_u32(cp).ok_or_else(|| self.err("invalid unicode scalar"))?;
                        out.push(ch);
                        self.pos += 4;
                    }
                    _ => return Err(self.err("unsupported escape")),
                }
            } else {
                let ch = self.src[self.pos..]
                    .chars()
                    .next()
                    .ok_or_else(|| self.err("unexpected eof"))?;
                if (ch as u32) < 0x20 {
                    return Err(self.err("unescaped control character"));
                }
                out.push(ch);
                self.pos += ch.len_utf8();
            }
        }
        Err(self.err("unterminated string"))
    }

    fn parse_array(&mut self, depth: usize) -> Result<JVal, JsonError> {
        self.pos += 1;
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(JVal::Arr(items));
        }
        loop {
            items.push(self.parse_value(depth)?);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    return Ok(JVal::Arr(items));
                }
                _ => return Err(self.err("expected ',' or ']'")),
            }
        }
    }

    fn parse_object(&mut self, depth: usize) -> Result<JVal, JsonError> {
        self.pos += 1;
        let mut fields = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(JVal::Obj(fields));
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
                    return Ok(JVal::Obj(fields));
                }
                _ => return Err(self.err("expected ',' or '}'")),
            }
        }
    }
}

fn jerr(msg: impl Into<String>) -> JsonError {
    JsonError {
        offset: 0,
        message: msg.into(),
    }
}

fn as_obj(v: &JVal) -> Result<&[(String, JVal)], JsonError> {
    match v {
        JVal::Obj(fields) => Ok(fields),
        _ => Err(jerr("expected object")),
    }
}

fn as_arr(v: &JVal) -> Result<&[JVal], JsonError> {
    match v {
        JVal::Arr(items) => Ok(items),
        _ => Err(jerr("expected array")),
    }
}

fn get_field<'a>(obj: &'a [(String, JVal)], key: &str) -> Result<&'a JVal, JsonError> {
    obj.iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v)
        .ok_or_else(|| jerr(format!("missing field '{key}'")))
}

fn get_str<'a>(obj: &'a [(String, JVal)], key: &str) -> Result<&'a str, JsonError> {
    match get_field(obj, key)? {
        JVal::Str(s) => Ok(s.as_str()),
        _ => Err(jerr(format!("expected string for '{key}'"))),
    }
}

fn get_bool(obj: &[(String, JVal)], key: &str) -> Result<bool, JsonError> {
    match get_field(obj, key)? {
        JVal::Bool(b) => Ok(*b),
        _ => Err(jerr(format!("expected bool for '{key}'"))),
    }
}

fn get_num<T: std::str::FromStr>(obj: &[(String, JVal)], key: &str) -> Result<T, JsonError> {
    match get_field(obj, key)? {
        JVal::Num(s) => s
            .parse::<T>()
            .map_err(|_| jerr(format!("invalid number for '{key}'"))),
        _ => Err(jerr(format!("expected number for '{key}'"))),
    }
}

fn decode_song(root: &JVal) -> Result<Song, JsonError> {
    let obj = as_obj(root)?;
    let title = get_str(obj, "title")?.to_string();
    let vibe_s = get_str(obj, "vibe")?;
    let vibe = Vibe::parse(vibe_s).ok_or_else(|| jerr(format!("unknown vibe '{vibe_s}'")))?;
    let bpm: u16 = get_num(obj, "bpm")?;
    let seed: u64 = get_num(obj, "seed")?;
    let key_root: i32 = get_num(obj, "key_root")?;
    let scale_mask: u16 = get_num(obj, "scale_mask")?;
    let kit_s = get_str(obj, "kit")?;
    let kit = Kit::parse(kit_s).ok_or_else(|| jerr(format!("unknown kit '{kit_s}'")))?;
    let bass_s = get_str(obj, "bass_style")?;
    let bass_style =
        BassStyle::parse(bass_s).ok_or_else(|| jerr(format!("unknown bass_style '{bass_s}'")))?;
    let length_bars: u32 = get_num(obj, "length_bars")?;

    let mut patterns = Vec::new();
    for item in as_arr(get_field(obj, "patterns")?)? {
        patterns.push(decode_pattern(item)?);
    }

    let mut lanes = Vec::new();
    for item in as_arr(get_field(obj, "lanes")?)? {
        lanes.push(decode_lane(item)?);
    }

    Ok(Song {
        title,
        vibe,
        bpm,
        seed,
        key_root,
        scale: PitchSet::from_mask(scale_mask),
        kit,
        bass_style,
        length_bars,
        patterns,
        lanes,
    })
}

fn decode_pattern(v: &JVal) -> Result<BarClip, JsonError> {
    let obj = as_obj(v)?;
    let id = get_str(obj, "id")?.to_string();
    let kind = get_str(obj, "kind")?;
    let length_bars: u32 = get_num(obj, "length_bars")?;
    let raw_items = as_arr(get_field(obj, "items")?)?;
    let body = match kind {
        "drums" => {
            let mut items = Vec::with_capacity(raw_items.len());
            for it in raw_items {
                let o = as_obj(it)?;
                items.push(DrumBar {
                    kick: get_num(o, "kick")?,
                    snare: get_num(o, "snare")?,
                    hat: get_num(o, "hat")?,
                    open_hat: get_num(o, "open_hat")?,
                });
            }
            PatternBody::Drums(items)
        }
        "harmony" => {
            let mut items = Vec::with_capacity(raw_items.len());
            for it in raw_items {
                let o = as_obj(it)?;
                items.push(HarmonyBar {
                    root: get_num(o, "root")?,
                    minor: get_bool(o, "minor")?,
                    pad: get_num(o, "pad")?,
                });
            }
            PatternBody::Harmony(items)
        }
        "bass" => {
            let mut items = Vec::with_capacity(raw_items.len());
            for it in raw_items {
                let JVal::Str(s) = it else {
                    return Err(jerr("expected bass string"));
                };
                items.push(parse_bass(s).ok_or_else(|| jerr(format!("unknown bass '{s}'")))?);
            }
            PatternBody::Bass(items)
        }
        "arp" => {
            let mut items = Vec::with_capacity(raw_items.len());
            for it in raw_items {
                let JVal::Str(s) = it else {
                    return Err(jerr("expected arp string"));
                };
                items.push(parse_arp(s).ok_or_else(|| jerr(format!("unknown arp '{s}'")))?);
            }
            PatternBody::Arp(items)
        }
        "lead" => {
            let mut items = Vec::with_capacity(raw_items.len());
            for it in raw_items {
                let JVal::Str(s) = it else {
                    return Err(jerr("expected lead string"));
                };
                items.push(parse_lead(s).ok_or_else(|| jerr(format!("unknown lead '{s}'")))?);
            }
            PatternBody::Lead(items)
        }
        "fx" => {
            let mut items = Vec::with_capacity(raw_items.len());
            for it in raw_items {
                let o = as_obj(it)?;
                items.push(FxBar {
                    riser: get_num(o, "riser")?,
                    blip: get_bool(o, "blip")?,
                });
            }
            PatternBody::Fx(items)
        }
        "notes" => {
            let mut items = Vec::with_capacity(raw_items.len());
            for it in raw_items {
                let o = as_obj(it)?;
                items.push(NoteEvent {
                    bar_offset: get_num(o, "bar_offset")?,
                    step: get_num(o, "step")?,
                    midi: get_num(o, "midi")?,
                    len_steps: get_num(o, "len_steps")?,
                    velocity: get_num(o, "velocity")?,
                });
            }
            PatternBody::Notes(items)
        }
        other => return Err(jerr(format!("unknown pattern kind '{other}'"))),
    };
    Ok(BarClip {
        id,
        length_bars,
        body,
    })
}

fn decode_lane(v: &JVal) -> Result<LaneTrack, JsonError> {
    let obj = as_obj(v)?;
    let lane_s = get_str(obj, "lane")?;
    let lane = TrackKind::parse(lane_s).ok_or_else(|| jerr(format!("unknown lane '{lane_s}'")))?;
    let mut placements = Vec::new();
    for it in as_arr(get_field(obj, "placements")?)? {
        let o = as_obj(it)?;
        placements.push(BarCue {
            bar: get_num(o, "bar")?,
            pattern: get_str(o, "pattern")?.to_string(),
            repeat: get_num(o, "repeat")?,
            transpose: get_num(o, "transpose")?,
        });
    }
    Ok(LaneTrack { lane, placements })
}
