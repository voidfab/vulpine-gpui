//! The demo's script: the parts in order, each a whole number of four-bar phrases, and the cue a time resolves to
//! (which part, how far in, where in the beat, how hard the drums just hit, the cut's flash and the ends' fades).
//! Everything here is a pure function of time, so frame N is the same picture on every run.

use super::beat::{Beat, Tempo, BPM, STEPS_PER_BAR};
use super::music;
use super::transport::Transport;

/// The film's frame rate (the live window draws at the display's).
pub const FPS: u32 = 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Part {
    /// A terminal wakes: dot-matrix boot lines over embers.
    Boot,
    /// The signal as a sphere of dots that breathes with the kick.
    Signal,
    /// The dot tunnel.
    Tunnel,
    /// Glenz vectors over a rotozoomed floor.
    Glenz,
    /// A plasma rotozoom of fox heads.
    Rotozoom,
    /// The twister columns.
    Twister,
    /// The breakdown: a voxel-style landscape under foxfire.
    Foxfire,
    /// Raymarched metaballs.
    Metaballs,
    /// A particle storm that settles into the fox.
    Constellation,
    /// The greetings scroller.
    Greets,
    /// The title card.
    End,
}

impl Part {
    pub fn word(self) -> &'static str {
        match self {
            Part::Boot => "boot",
            Part::Signal => "signal",
            Part::Tunnel => "tunnel",
            Part::Glenz => "glenz",
            Part::Rotozoom => "rotozoom",
            Part::Twister => "twister",
            Part::Foxfire => "foxfire",
            Part::Metaballs => "metaballs",
            Part::Constellation => "constellation",
            Part::Greets => "greets",
            Part::End => "end",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub part: Part,
    pub first_bar: u32,
    pub bars: u32,
}

const fn span(part: Part, first_bar: u32, bars: u32) -> Span {
    Span {
        part,
        first_bar,
        bars,
    }
}

pub const SPANS: [Span; 11] = [
    span(Part::Boot, 0, 4),
    span(Part::Signal, 4, 8),
    span(Part::Tunnel, 12, 8),
    span(Part::Glenz, 20, 8),
    span(Part::Rotozoom, 28, 8),
    span(Part::Twister, 36, 8),
    span(Part::Foxfire, 44, 12),
    span(Part::Metaballs, 56, 8),
    span(Part::Constellation, 64, 8),
    span(Part::Greets, 72, 8),
    span(Part::End, 80, 4),
];

pub const BARS: u32 = 84;

/// The piece's clock.
pub const CLOCK: Tempo = Tempo::new(BPM);
/// The opening fade from black, s.
const FADE_IN_S: f64 = 1.2;
/// The closing fade to black, s.
const FADE_OUT_S: f64 = 2.4;
/// How fast a cut's flash and a drum's hit fall, 1/s.
const FLASH_FALL: f64 = 7.0;
const HIT_FALL: f64 = 7.0;

/// The still title card (Reduce Motion, and a tile that has not played yet): the middle of the last part's second
/// bar, fully lit, long after the cut's flash.
pub fn card_s() -> f64 {
    CLOCK.bar_start(81) + CLOCK.bar_s() / 2.0
}

/// A stopped transport for this piece: its length and its card.
pub fn transport() -> Transport {
    Transport::new(duration_s(), card_s())
}

pub fn duration_s() -> f64 {
    CLOCK.bar_start(BARS)
}

pub fn frames() -> u32 {
    (duration_s() * f64::from(FPS)).ceil() as u32
}

/// What a time resolves to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cue {
    pub part: Part,
    /// The part's place in [`SPANS`].
    pub index: usize,
    /// Seconds since the start (held at the end).
    pub t: f64,
    /// Seconds into the part.
    pub local: f64,
    /// 0..1 through the part.
    pub progress: f64,
    pub beat: Beat,
    /// 1 on a kick, falling to 0: the music's own pattern.
    pub kick: f64,
    /// 1 on a snare, falling to 0.
    pub snare: f64,
    /// 1 on a cut, falling to 0.
    pub flash: f64,
    /// 0 at black, 1 lit: the fade in at the start and out at the end.
    pub fade: f64,
}

/// The time of the latest step at or before `t` whose bit is set in `mask(bar)`, looking back two bars.
fn last_hit(t: f64, beat: &Beat, mask: impl Fn(u32) -> u16) -> Option<f64> {
    for back in 0..=2u32 {
        let Some(bar) = beat.bar.checked_sub(back) else {
            break;
        };
        if bar >= BARS {
            continue;
        }
        let bits = mask(bar);
        let from = if back == 0 {
            beat.step
        } else {
            STEPS_PER_BAR - 1
        };
        for step in (0..=from).rev() {
            if bits & (1 << step) != 0 {
                let at = CLOCK.step_start(bar, step);
                if at <= t {
                    return Some(at);
                }
            }
        }
    }
    None
}

fn fall(t: f64, hit: Option<f64>) -> f64 {
    hit.map_or(0.0, |at| (-(t - at) * HIT_FALL).exp().clamp(0.0, 1.0))
}

pub fn cue(t: f64) -> Cue {
    let duration = duration_s();
    let t = t.clamp(0.0, duration);
    let beat = CLOCK.at(t);
    let index = SPANS
        .iter()
        .rposition(|s| beat.bar >= s.first_bar)
        .unwrap_or(0)
        .min(SPANS.len() - 1);
    let span = SPANS[index];
    let start = CLOCK.bar_start(span.first_bar);
    let length = CLOCK.bar_start(span.bars);
    let local = (t - start).clamp(0.0, length);
    let flash = if index == 0 {
        0.0
    } else {
        (-local * FLASH_FALL).exp()
    };
    let fade = (t / FADE_IN_S)
        .min((duration - t) / FADE_OUT_S)
        .clamp(0.0, 1.0);
    Cue {
        part: span.part,
        index,
        t,
        local,
        progress: (local / length).clamp(0.0, 1.0),
        beat,
        kick: fall(t, last_hit(t, &beat, |bar| music::pattern(bar).kick)),
        snare: fall(t, last_hit(t, &beat, |bar| music::pattern(bar).snare)),
        flash,
        fade,
    }
}

pub fn cue_at_frame(frame: u32) -> Cue {
    cue(f64::from(frame) / f64::from(FPS))
}
