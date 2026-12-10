//! Words as they happen: text effects for words that arrive live, drawn as native text (GPUI's
//! `StyledText`, so the words stay selectable and readable by VoiceOver) or handed to any text pass.
//!
//! - [`Decode`]: a line that changes as it is heard (a transcript's partials). A character that is new or changed
//!   shows a few scramble glyphs from a [`Charset`], then lands on its letter; a character the old line had in the
//!   same place keeps still, so a growing partial decodes only its new end and a revision only what it changed.
//! - [`Typewriter`]: a reply revealed on an audio clock. Word marks (start and end, milliseconds from the first
//!   audio) and a playback cursor say how much has been spoken; [`Reveal::Type`] types the current word on with a
//!   block cursor, [`Reveal::Sweep`] lights it across a soft edge over the rest drawn as a ghost.
//! - [`FadeEnd`]: a one-line label whose clipped end fades into the ground instead of an ellipsis.
//! - [`Pending`]: a repeating shimmer over text still arriving; it stops when the text lands.
//! - [`contrast`]: light-on-dark contrast and gamma alpha correction for a glyph's coverage, the CPU twin of the
//!   WGSL the kit's Slug text pass runs (`surface3d::sharp_labels`).
//! - [`highlights`]: a frame's runs as GPUI highlight styles for `StyledText::with_highlights`.
//!
//! Library-shaped: strings and milliseconds in, display text and colored byte ranges out; the clock is the caller's
//! (a frame's time, an audio cursor). No window, protocol or service type. Technique references, re-derived: the
//! matrix-decode caption (each word scrambles before it lands, a seeded scramble so a frame is reproducible), the
//! lyric sweep (a feathered gradient across the line being sung), Windows Terminal's contrast and gamma ratios (MIT).

use std::ops::Range;

use gpui::{HighlightStyle, Hsla, UnderlineStyle};

/// The glyphs a scrambling character shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Charset {
    /// Dense braille cells (the dot-matrix family).
    #[default]
    Braille,
    /// Quadrant and half blocks.
    Blocks,
    /// The three shades.
    Shade,
    /// Upper-case letters and digits (the matrix-decode caption's).
    Alnum,
}

const BRAILLE: &[char] = &[
    '⣿', '⣷', '⣯', '⣟', '⡿', '⢿', '⣻', '⣽', '⣾', '⣶', '⣦', '⣤', '⣴', '⡷', '⢾', '⣼',
];
const BLOCKS: &[char] = &[
    '▖', '▗', '▘', '▙', '▚', '▛', '▜', '▝', '▞', '▟', '▀', '▄', '▌', '▐', '█',
];
const SHADE: &[char] = &['░', '▒', '▓'];
const ALNUM: &[char] = &[
    'A', 'B', 'C', 'D', 'E', 'F', 'G', 'H', 'J', 'K', 'L', 'M', 'N', 'P', 'Q', 'R', 'S', 'T', 'U',
    'V', 'W', 'X', 'Y', 'Z', '0', '1', '2', '3', '4', '5', '6', '7', '8', '9',
];

impl Charset {
    pub const ALL: [Charset; 4] = [
        Charset::Braille,
        Charset::Blocks,
        Charset::Shade,
        Charset::Alnum,
    ];

    pub fn glyphs(self) -> &'static [char] {
        match self {
            Charset::Braille => BRAILLE,
            Charset::Blocks => BLOCKS,
            Charset::Shade => SHADE,
            Charset::Alnum => ALNUM,
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Charset::Braille => "braille",
            Charset::Blocks => "blocks",
            Charset::Shade => "shade",
            Charset::Alnum => "alnum",
        }
    }

    pub fn parse(word: &str) -> Option<Charset> {
        Charset::ALL.into_iter().find(|c| c.word() == word)
    }
}

/// A 32-bit mix of two numbers (a mulberry32 step), so a scramble is the same on every run.
fn mix(a: u32, b: u32) -> u32 {
    let mut t = a.wrapping_mul(0x9E37_79B9) ^ b.wrapping_add(0x6D2B_79F5);
    t = (t ^ (t >> 15)).wrapping_mul(t | 1);
    t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61));
    t ^ (t >> 14)
}

/// How a character of a frame is drawn; [`highlights`] colors each.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DecodeState {
    /// Its decode has not started yet (a scramble drawn faint).
    Pending,
    /// Scrambling.
    Scramble,
    /// Just landed on its letter (a short flash).
    Landed,
    /// Its letter, at rest.
    Settled,
    /// A reply's word spoken.
    Spoken,
    /// The current word, lit to this level (0..=1, in eighths) across the sweep's edge.
    Sweep(f32),
    /// A word not spoken yet, drawn as a ghost.
    Ghost,
    /// Pending text under [`Pending`]'s band: the ghost mixed toward the ink by this level (0..=1, in eighths).
    Shimmer(f32),
    /// The typewriter's block cursor.
    Cursor,
}

/// One frame of an effect: the text to draw and its runs (byte ranges into `text`, in order, covering it).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TextRuns {
    pub text: String,
    pub runs: Vec<(Range<usize>, DecodeState)>,
    /// Whether a later frame differs (the caller asks for one); `false` once everything has landed.
    pub moving: bool,
}

impl TextRuns {
    fn push(&mut self, s: &str, ink: DecodeState) {
        if s.is_empty() {
            return;
        }
        let start = self.text.len();
        self.text.push_str(s);
        let end = self.text.len();
        match self.runs.last_mut() {
            Some((range, last)) if *last == ink && range.end == start => range.end = end,
            _ => self.runs.push((start..end, ink)),
        }
    }

    fn push_char(&mut self, c: char, ink: DecodeState) {
        let mut buf = [0u8; 4];
        self.push(c.encode_utf8(&mut buf), ink);
    }
}

/// [`Decode`]'s timing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DecodeTiming {
    /// Between one new character's start and the next's (a left-to-right wave), ms.
    pub stagger_ms: f64,
    /// How long a character scrambles, ms.
    pub settle_ms: f64,
    /// How long each scramble glyph shows, ms.
    pub step_ms: f64,
    /// How long a landed character flashes, ms.
    pub flash_ms: f64,
}

impl Default for DecodeTiming {
    /// Two scramble glyphs of 50 ms each, 14 ms apart, a 90 ms landing flash: the caption's cadence at speaking
    /// pace (a partial arrives every few hundred ms).
    fn default() -> Self {
        DecodeTiming {
            stagger_ms: 14.0,
            settle_ms: 100.0,
            step_ms: 50.0,
            flash_ms: 90.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Cell {
    ch: char,
    /// When its decode starts (ms on the caller's clock).
    born: f64,
}

/// A line that decodes in as it changes. [`Decode::set`] hands it the newest words; [`Decode::frame`] draws it.
#[derive(Clone, Debug, PartialEq)]
pub struct Decode {
    cells: Vec<Cell>,
    pub charset: Charset,
    pub timing: DecodeTiming,
    /// Every change lands at once (Reduce Motion): no scramble is drawn.
    pub still: bool,
    seed: u32,
}

impl Decode {
    pub fn new(charset: Charset) -> Decode {
        Decode {
            cells: Vec::new(),
            charset,
            timing: DecodeTiming::default(),
            still: false,
            seed: 0x5EED,
        }
    }

    /// The line now reads `text` (at `now` ms). A character the old line had at the same place keeps its state; a
    /// new or changed one starts decoding, each a stagger after the last; whitespace lands at once.
    pub fn set(&mut self, text: &str, now: f64) {
        let mut wave = 0.0;
        let cells = text
            .chars()
            .enumerate()
            .map(|(i, ch)| match self.cells.get(i) {
                Some(old) if old.ch == ch => *old,
                _ if ch.is_whitespace() || self.still => Cell {
                    ch,
                    born: f64::NEG_INFINITY,
                },
                _ => {
                    let born = now + wave;
                    wave += self.timing.stagger_ms;
                    Cell { ch, born }
                }
            })
            .collect();
        self.cells = cells;
    }

    /// The line's words as they will read once everything has landed.
    pub fn text(&self) -> String {
        self.cells.iter().map(|c| c.ch).collect()
    }

    /// When the last character lands, ms (none when the line is empty or settled long ago).
    pub fn settles_at(&self) -> Option<f64> {
        self.cells
            .iter()
            .map(|c| c.born + self.timing.settle_ms + self.timing.flash_ms)
            .filter(|t| t.is_finite())
            .reduce(f64::max)
    }

    /// The scramble glyph of character `i` at step `step`.
    fn scramble(&self, i: usize, step: i64) -> char {
        let glyphs = self.charset.glyphs();
        glyphs[mix(self.seed ^ i as u32, step as u32) as usize % glyphs.len()]
    }

    /// The line at `now` ms.
    pub fn frame(&self, now: f64) -> TextRuns {
        let t = self.timing;
        let mut frame = TextRuns::default();
        for (i, cell) in self.cells.iter().enumerate() {
            let age = now - cell.born;
            if age < 0.0 {
                frame.moving = true;
                frame.push_char(self.scramble(i, -1), DecodeState::Pending);
            } else if age < t.settle_ms {
                frame.moving = true;
                frame.push_char(
                    self.scramble(i, (age / t.step_ms) as i64),
                    DecodeState::Scramble,
                );
            } else if age < t.settle_ms + t.flash_ms {
                frame.moving = true;
                frame.push_char(cell.ch, DecodeState::Landed);
            } else {
                frame.push_char(cell.ch, DecodeState::Settled);
            }
        }
        frame
    }
}

/// A spoken word's place in the reply and its time on the audio clock (ms from the first audio).
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub bytes: Range<usize>,
    pub start_ms: f64,
    pub end_ms: f64,
}

/// `words` (each a word as spoken and its start and end ms) found in `text` in order: each word's letters and digits
/// matched, case folded, at its next place in the text. A word not found is skipped.
pub fn marks<'a>(text: &str, words: impl IntoIterator<Item = (&'a str, f64, f64)>) -> Vec<Mark> {
    let fold = |s: &str| -> Vec<char> {
        s.chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect()
    };
    // the text's word tokens (byte range, folded letters), in order
    let mut tokens = Vec::new();
    let mut start = None;
    for (i, c) in text
        .char_indices()
        .chain(std::iter::once((text.len(), ' ')))
    {
        match (start, c.is_whitespace()) {
            (None, false) => start = Some(i),
            (Some(s), true) => {
                tokens.push((s..i, fold(&text[s..i])));
                start = None;
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    let mut next = 0;
    for (word, start_ms, end_ms) in words {
        let want = fold(word);
        if want.is_empty() {
            continue;
        }
        if let Some(k) = tokens[next..].iter().position(|(_, f)| *f == want) {
            let (range, _) = &tokens[next + k];
            out.push(Mark {
                bytes: range.clone(),
                start_ms,
                end_ms,
            });
            next += k + 1;
        }
    }
    out
}

/// Word marks for `text` with no speech engine's timing: each word `per_char_ms` a letter plus `gap_ms`, a comma or a
/// stop adding `pause_ms`. The caller with a voice's own clock (the fox's viseme estimate, a TTS engine's word
/// boundaries) passes those to [`marks`] instead.
pub fn estimate(text: &str, per_char_ms: f64, gap_ms: f64, pause_ms: f64) -> Vec<Mark> {
    let mut out = Vec::new();
    let mut at = 0.0;
    let mut start = None;
    for (i, c) in text
        .char_indices()
        .chain(std::iter::once((text.len(), ' ')))
    {
        match (start, c.is_whitespace()) {
            (None, false) => start = Some(i),
            (Some(s), true) => {
                let word = &text[s..i];
                let letters = word.chars().filter(|c| c.is_alphanumeric()).count() as f64;
                let end = at + letters * per_char_ms;
                out.push(Mark {
                    bytes: s..i,
                    start_ms: at,
                    end_ms: end,
                });
                at = end + gap_ms;
                if word.ends_with([',', '.', '?', '!', ';', ':']) {
                    at += pause_ms;
                }
                start = None;
            }
            _ => {}
        }
    }
    out
}

/// How the typewriter shows what is not yet spoken.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Reveal {
    /// Typed on a letter at a time with the current word, a block cursor after; nothing after it.
    #[default]
    Type,
    /// The whole reply as a ghost, the current word lit across a soft edge, the spoken words in full ink.
    Sweep,
    /// The whole reply at once (the plain window's behavior; the comparison).
    Plain,
}

impl Reveal {
    pub const ALL: [Reveal; 3] = [Reveal::Type, Reveal::Sweep, Reveal::Plain];

    pub fn word(self) -> &'static str {
        match self {
            Reveal::Type => "type",
            Reveal::Sweep => "sweep",
            Reveal::Plain => "plain",
        }
    }

    pub fn parse(word: &str) -> Option<Reveal> {
        Reveal::ALL.into_iter().find(|r| r.word() == word)
    }
}

/// The block cursor.
pub const CURSOR: char = '▌';
/// The sweep's soft edge, in characters.
pub const FEATHER: usize = 4;

/// A reply revealed on an audio clock.
#[derive(Clone, Debug, PartialEq)]
pub struct Typewriter {
    text: String,
    marks: Vec<Mark>,
    pub reveal: Reveal,
}

impl Typewriter {
    /// A reply and its word marks. A mark outside the text, off a character boundary, overlapping the one before it,
    /// or with a time that is not finite or runs backward is dropped, so no mark can make a frame slice the text
    /// wrongly.
    pub fn new(text: impl Into<String>, marks: Vec<Mark>, reveal: Reveal) -> Typewriter {
        let text = text.into();
        let mut kept: Vec<Mark> = Vec::with_capacity(marks.len());
        for m in marks {
            let after = kept
                .last()
                .map_or((0, f64::NEG_INFINITY), |p| (p.bytes.end, p.end_ms));
            let fits = m.bytes.start <= m.bytes.end
                && m.bytes.end <= text.len()
                && text.is_char_boundary(m.bytes.start)
                && text.is_char_boundary(m.bytes.end)
                && m.bytes.start >= after.0;
            let timed = m.start_ms.is_finite()
                && m.end_ms.is_finite()
                && m.start_ms <= m.end_ms
                && m.start_ms >= after.1;
            if fits && timed {
                kept.push(m);
            }
        }
        Typewriter {
            text,
            marks: kept,
            reveal,
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// When the last word ends, ms from the first audio.
    pub fn ends_ms(&self) -> f64 {
        self.marks.last().map_or(0.0, |m| m.end_ms)
    }

    /// How far the voice is at `cursor` ms from the first audio (`None`: no audio yet): the bytes fully spoken and
    /// the current word with how much of it is spoken (0..=1).
    pub fn spoken(&self, cursor: Option<f64>) -> (usize, Option<(Range<usize>, f32)>) {
        let Some(at) = cursor else {
            return (0, None);
        };
        let mut done = 0;
        for m in &self.marks {
            if at >= m.end_ms {
                done = m.bytes.end;
            } else if at >= m.start_ms {
                let span = (m.end_ms - m.start_ms).max(1.0);
                return (
                    done,
                    Some((m.bytes.clone(), ((at - m.start_ms) / span) as f32)),
                );
            } else {
                break;
            }
        }
        // past the last word (or a reply with no marks, once heard): all of it
        if self.marks.last().is_none_or(|m| at >= m.end_ms) {
            done = self.text.len();
        }
        (done, None)
    }

    /// The reply at `cursor` ms from the first audio (`None`: no audio yet).
    pub fn frame(&self, cursor: Option<f64>) -> TextRuns {
        let mut frame = TextRuns::default();
        if self.reveal == Reveal::Plain {
            frame.push(&self.text, DecodeState::Settled);
            return frame;
        }
        let (done, word) = self.spoken(cursor);
        let finished = done >= self.text.len();
        frame.moving = cursor.is_some() && !finished;
        frame.push(&self.text[..done], DecodeState::Spoken);
        let rest_from = match &word {
            Some((range, progress)) => {
                // the gap between the last spoken word and this one is spoken too
                frame.push(&self.text[done..range.start], DecodeState::Spoken);
                let chars: Vec<(usize, char)> = self.text[range.clone()].char_indices().collect();
                let lit = progress.clamp(0.0, 1.0) * chars.len() as f32;
                match self.reveal {
                    Reveal::Type => {
                        let shown = (lit.ceil() as usize).min(chars.len());
                        let cut = chars.get(shown).map_or(range.end, |(b, _)| range.start + b);
                        frame.push(&self.text[range.start..cut], DecodeState::Spoken);
                        frame.push_char(CURSOR, DecodeState::Cursor);
                        return frame;
                    }
                    _ => {
                        for (k, (_, c)) in chars.iter().enumerate() {
                            let level = ((lit - k as f32) / FEATHER as f32 + 1.0).clamp(0.0, 1.0);
                            let level = (level * 8.0).round() / 8.0;
                            frame.push_char(*c, DecodeState::Sweep(level));
                        }
                        range.end
                    }
                }
            }
            None => done,
        };
        if self.reveal == Reveal::Sweep {
            frame.push(&self.text[rest_from..], DecodeState::Ghost);
        } else if cursor.is_some() && !finished {
            frame.push_char(CURSOR, DecodeState::Cursor);
        }
        frame
    }
}

/// Light-on-dark contrast and gamma alpha correction for a glyph's coverage: coverage blended in sRGB thins light
/// strokes on a dark ground and fattens dark ones on a light ground. Two steps put weight back where it belongs: a
/// contrast boost of the mid-tones, faded out for light inks (it would bloat them), then a gamma correction keyed to
/// the ink's brightness that raises a light ink's mid-tones and lowers a dark one's. The ratios are Windows Terminal's
/// DirectWrite gamma table (MIT), re-derived; [`contrast::WGSL`] is the same math for a fragment shader.
pub mod contrast {
    /// The contrast boost at a light-on-dark default and the display gamma the ratios are for.
    pub const ENHANCE: f32 = 1.0;
    pub const GAMMA: f32 = 1.8;

    /// A color's perceived brightness (Rec. 601 weights), 0..=1.
    pub fn brightness(rgb: [f32; 3]) -> f32 {
        rgb[0] * 0.30 + rgb[1] * 0.59 + rgb[2] * 0.11
    }

    /// The contrast boost `k` for an ink: whole for an ink of half brightness or darker, faded to none at three
    /// quarters (a light ink on a dark ground gets its weight from the gamma step instead).
    pub fn light_on_dark(k: f32, rgb: [f32; 3]) -> f32 {
        k * (4.0 * (0.75 - brightness(rgb))).clamp(0.0, 1.0)
    }

    /// Coverage `a` with its mid-tones raised by `k` (0 leaves it; 0 and 1 stay put).
    pub fn enhance(a: f32, k: f32) -> f32 {
        a * (k + 1.0) / (a * k + 1.0)
    }

    /// The gamma ratios for `gamma` (1.0 to 2.2, nearest tenth): the four terms of the alpha correction.
    pub fn ratios(gamma: f32) -> [f32; 4] {
        const TABLE: [[f32; 4]; 13] = [
            [0.0000, 0.0000, 0.0000, 0.0000],
            [0.0166, -0.0807, 0.2227, -0.0751],
            [0.0350, -0.1760, 0.4325, -0.1370],
            [0.0543, -0.2821, 0.6302, -0.1876],
            [0.0739, -0.3963, 0.8167, -0.2287],
            [0.0933, -0.5161, 0.9926, -0.2616],
            [0.1121, -0.6395, 1.1588, -0.2877],
            [0.1300, -0.7649, 1.3159, -0.3080],
            [0.1469, -0.8911, 1.4644, -0.3234],
            [0.1627, -1.0170, 1.6051, -0.3347],
            [0.1773, -1.1420, 1.7385, -0.3426],
            [0.1908, -1.2652, 1.8650, -0.3476],
            [0.2031, -1.3864, 1.9851, -0.3501],
        ];
        let i = ((gamma - 1.0) * 10.0).round().clamp(0.0, 12.0) as usize;
        TABLE[i].map(|v| v / 4.0)
    }

    /// Coverage `a` corrected for an ink of brightness `b` with ratios `g`.
    pub fn alpha(a: f32, b: f32, g: [f32; 4]) -> f32 {
        let c = (g[0] * b + g[1]) * a + (g[2] * b + g[3]);
        (a + a * (1.0 - a) * c).clamp(0.0, 1.0)
    }

    /// Both steps: coverage `a` of an ink `rgb`, boosted by `k` light on dark, corrected for `gamma`.
    pub fn correct(a: f32, rgb: [f32; 3], k: f32, gamma: f32) -> f32 {
        let boosted = enhance(a, light_on_dark(k, rgb));
        alpha(boosted, brightness(rgb), ratios(gamma))
    }

    /// [`correct`] in WGSL: `fn text_correct(a: f32, rgb: vec3f, k: f32, g: vec4f) -> f32` (the caller passes
    /// [`ratios`]).
    pub const WGSL: &str = r#"
fn text_brightness(rgb: vec3f) -> f32 {
    return dot(rgb, vec3f(0.30, 0.59, 0.11));
}
fn text_correct(a: f32, rgb: vec3f, k: f32, g: vec4f) -> f32 {
    let b = text_brightness(rgb);
    let kk = k * saturate(4.0 * (0.75 - b));
    let boosted = a * (kk + 1.0) / (a * kk + 1.0);
    let c = (g.x * b + g.y) * boosted + (g.z * b + g.w);
    return saturate(boosted + boosted * (1.0 - boosted) * c);
}
fn text_ratios(gamma: f32) -> vec4f {
    var t = array<vec4f, 13>(
        vec4f(0.0000, 0.0000, 0.0000, 0.0000),
        vec4f(0.0166, -0.0807, 0.2227, -0.0751),
        vec4f(0.0350, -0.1760, 0.4325, -0.1370),
        vec4f(0.0543, -0.2821, 0.6302, -0.1876),
        vec4f(0.0739, -0.3963, 0.8167, -0.2287),
        vec4f(0.0933, -0.5161, 0.9926, -0.2616),
        vec4f(0.1121, -0.6395, 1.1588, -0.2877),
        vec4f(0.1300, -0.7649, 1.3159, -0.3080),
        vec4f(0.1469, -0.8911, 1.4644, -0.3234),
        vec4f(0.1627, -1.0170, 1.6051, -0.3347),
        vec4f(0.1773, -1.1420, 1.7385, -0.3426),
        vec4f(0.1908, -1.2652, 1.8650, -0.3476),
        vec4f(0.2031, -1.3864, 1.9851, -0.3501),
    );
    let i = u32(clamp(round((gamma - 1.0) * 10.0), 0.0, 12.0));
    return t[i] / 4.0;
}
// coverage `a` of a premultiplied ink, corrected by a packed code (0: left as it is)
fn text_coverage(a: f32, ink: vec4f, code: u32) -> f32 {
    if (code == 0u || ink.a <= 0.0) {
        return a;
    }
    let k = f32(code & 0xFFFFu) / 100.0;
    let gamma = f32(code >> 16u) / 100.0;
    return text_correct(a, ink.rgb / ink.a, k, text_ratios(gamma));
}
"#;

    /// `k` and `gamma` packed for [`WGSL`]'s `text_coverage` (hundredths, `k` low, `gamma` high); 0 is no correction.
    pub fn code(k: f32, gamma: f32) -> u32 {
        let k = (k.clamp(0.0, 600.0) * 100.0).round() as u32;
        let g = (gamma.clamp(1.0, 2.2) * 100.0).round() as u32;
        (g << 16) | k
    }
}

/// The colors [`highlights`] draws a frame's inks in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DecodeColors {
    /// The words at rest (and spoken).
    pub ink: Hsla,
    /// A scramble glyph (a vivid phosphor reads as "decoding").
    pub scramble: Hsla,
    /// A character's landing flash.
    pub landed: Hsla,
    /// Words not spoken yet.
    pub ghost: Hsla,
}

/// `a` to `b` by `t` in each channel (a straight blend of two nearby colors; the sweep's edge).
fn blend(a: Hsla, b: Hsla, t: f32) -> Hsla {
    let (a, b) = (a.to_rgb(), b.to_rgb());
    gpui::Rgba {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: a.a + (b.a - a.a) * t,
    }
    .into()
}

/// `a` to `b` by `t` in OKLab (an even step in lightness and hue), alpha straight.
fn mix_oklab(a: Hsla, b: Hsla, t: f32) -> Hsla {
    crate::hex::mix(a.to_rgb(), b.to_rgb(), t).into()
}

/// A frame's runs as highlight styles; `tentative` draws a curly underline under its words (a partial heard with low
/// confidence, say).
pub fn highlights(
    frame: &TextRuns,
    palette: &DecodeColors,
    tentative: bool,
) -> Vec<(Range<usize>, HighlightStyle)> {
    frame
        .runs
        .iter()
        .map(|(range, ink)| {
            let color = match *ink {
                DecodeState::Pending => Hsla {
                    a: palette.scramble.a * 0.35,
                    ..palette.scramble
                },
                DecodeState::Scramble => palette.scramble,
                DecodeState::Landed => palette.landed,
                DecodeState::Settled | DecodeState::Spoken | DecodeState::Cursor => palette.ink,
                DecodeState::Sweep(level) => blend(palette.ghost, palette.ink, level),
                DecodeState::Ghost => palette.ghost,
                DecodeState::Shimmer(level) => mix_oklab(palette.ghost, palette.ink, level),
            };
            let underline = (tentative
                && matches!(ink, DecodeState::Settled | DecodeState::Landed))
            .then(|| UnderlineStyle {
                thickness: gpui::px(1.0),
                color: Some(Hsla {
                    a: 0.6,
                    ..palette.ink
                }),
                wavy: true,
            });
            (
                range.clone(),
                HighlightStyle {
                    color: Some(color),
                    underline,
                    ..HighlightStyle::default()
                },
            )
        })
        .collect()
}

#[path = "text_fx_fade.rs"]
mod fade;
#[path = "text_fx_pending.rs"]
mod pending;
pub use fade::{Fade, FadeEnd};
pub use pending::Pending;

#[cfg(test)]
#[path = "text_fx_tests.rs"]
mod tests;
