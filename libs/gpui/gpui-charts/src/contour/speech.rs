//! The level-only dot strip shaped as speech. The strip held each column's PEAK, stretched the level so a voice filled
//! it and drew a full unlit board on a plate: a sentence read as one orange block. Here:
//!
//! - **Columns are means.** A level-only column is the mean of the levels heard in it, not their peak, so the dips
//!   between syllables survive (the dot strip's board is about 46 ms a column in a 412-point band over 4.8 s).
//! - **A compressive scale** ([`MeterScale`]): a meter's reading (a mic analyser's mean spectrum byte, already in
//!   decibels) less a quiet room's, over a shout's, on a gentle power curve, so a normal voice sits mid-strip and only a
//!   shout fills it.
//! - **Three forms** ([`LevelForm`]): [`LevelForm::Mirrored`], the voice-note bars about a middle rule (the pick);
//!   [`LevelForm::Rising`], bars from a floor rule; [`LevelForm::Trace`], one lit LED per column at the level with a
//!   dithered fill under it. A bar's tip is dithered (the house Bayer grain) for the part of an LED the level reaches,
//!   never a flat block.
//! - **No plate** ([`Board::Rule`]): only the rule the bars grow from is drawn unlit; the rest of the board is the
//!   caller's ground. [`Board::Full`] keeps the whole board (the options page's look).
//!
//! Library-shaped: levels and colours in, no vulpine type, nothing read. Level only: no form draws a pitch.

use super::paint::LevelLook;
use super::trace::ContourTune;
use vulpine_gpui_components::look::DotTune;

/// A level-only strip as a caller draws it: its clock, its LEDs, its look, the meter's scale and the box it was tuned
/// for (points).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StripSpec {
    pub tune: ContourTune,
    pub dots: DotTune,
    pub look: LevelLook,
    pub scale: MeterScale,
    pub size: (f32, f32),
}

/// The strip a conversation window draws from a mic meter: 4.8 s over a 412 x 36 point band (103 columns of about 47
/// ms, nine rows), each column its mean, voice-note bars about a middle rule and no plate, the meter on
/// [`MeterScale::MIC_METER`]. The strip across the face was three seconds over a 96 x 31 band (24 columns of 125 ms),
/// each column its peak, the whole board lit dim and the meter stretched so a voice filled it: a block.
pub const STRIP: StripSpec = StripSpec {
    tune: ContourTune {
        span: 4.8,
        ..ContourTune::DEFAULT
    },
    dots: DotTune {
        pitch: 4.0,
        radius: 1.4,
        off: 0.12,
        ..super::paint::DOTS
    },
    look: LevelLook {
        form: LevelForm::Mirrored,
        board: Board::Rule,
        columns: ColumnOf::Mean,
    },
    scale: MeterScale::MIC_METER,
    size: (412.0, 36.0),
};

/// How a level-only strip draws a column.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum LevelForm {
    /// Bars mirrored about the middle rule, the voice-note look (the pick).
    #[default]
    Mirrored,
    /// Bars rising from a floor rule, a meter's look.
    Rising,
    /// One lit LED per column at the level, a dithered fill under it: a contour line.
    Trace,
}

impl LevelForm {
    pub const ALL: [LevelForm; 3] = [LevelForm::Mirrored, LevelForm::Rising, LevelForm::Trace];

    pub fn key(self) -> &'static str {
        match self {
            LevelForm::Mirrored => "mirrored",
            LevelForm::Rising => "rising",
            LevelForm::Trace => "trace",
        }
    }

    pub fn parse(word: &str) -> Option<LevelForm> {
        LevelForm::ALL.into_iter().find(|f| f.key() == word)
    }

    pub fn word(self) -> &'static str {
        match self {
            LevelForm::Mirrored => "Bars",
            LevelForm::Rising => "Meter",
            LevelForm::Trace => "Line",
        }
    }
}

/// Which unlit LEDs a strip draws.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Board {
    /// Every LED of the board (the panel).
    #[default]
    Full,
    /// Only the rule the form grows from (the middle row for [`LevelForm::Mirrored`], the bottom row else): no plate.
    Rule,
}

/// A meter's reading to a strip level, 0..1: `((raw - floor) / (full - floor))` clamped, raised to `curve`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MeterScale {
    /// A quiet room's reading: 0 at or under it.
    pub floor: f32,
    /// A shout's reading: 1 at or over it.
    pub full: f32,
    /// The curve's power (under 1 lifts the middle).
    pub curve: f32,
}

impl MeterScale {
    /// A Web Audio analyser's mean spectrum byte (0..1; decibels mapped between the analyser's floor and ceiling):
    /// a quiet room under 0.04, a voice's syllables about 0.1 to 0.25 once the analyser has smoothed them, a shout or
    /// a voice up close from 0.32 (full). Not yet checked against a real voice: synthetic readings only.
    pub const MIC_METER: MeterScale = MeterScale {
        floor: 0.04,
        full: 0.32,
        curve: 0.75,
    };

    /// `raw` as a strip level.
    pub fn level(&self, raw: f32) -> f32 {
        let span = self.full - self.floor;
        if !raw.is_finite() || span.is_nan() || span <= 0.0 {
            return 0.0;
        }
        let k = ((raw - self.floor) / span).clamp(0.0, 1.0);
        k.powf(self.curve.max(0.05))
    }
}

/// A level-only bar's body alpha (of the ink): brightest by the rule, dimmer toward the tip, which is full.
const BODY: (f32, f32) = (0.8, 0.5);
/// The trace form's fill under its line.
const FILL_ALPHA: f32 = 0.42;

/// The rule's rows on a board `rows` tall for `form`.
pub fn on_rule(form: LevelForm, r: i64, rows: i64) -> bool {
    match form {
        LevelForm::Mirrored => (2 * r - (rows - 1)).abs() <= 1,
        LevelForm::Rising | LevelForm::Trace => r == 0,
    }
}

/// One LED of a level-only column `level` (0..1, 0 for nothing heard) at row `r` of `rows` (0 at the bottom), the
/// Bayer `threshold` its grain cell draws: its alpha of the ink (0 for unlit) and whether it is the tip (the head's
/// bloom goes on a tip).
pub fn light(form: LevelForm, level: f32, (r, rows): (i64, i64), threshold: f32) -> (f32, bool) {
    if level.is_nan() || level <= 0.0 || rows < 1 {
        return (0.0, false);
    }
    let level = level.min(1.0);
    match form {
        LevelForm::Mirrored => {
            let middle = (rows - 1) as f32 / 2.0;
            // At least the middle LED (or pair) lights for anything heard; a full level reaches the edges with its tips
            // whole (a level of 0.7 lights 7 of 9 rows, a normal voice's loud syllable).
            let least = if rows % 2 == 1 { 0.5 } else { 1.0 };
            let reach = (level * (middle + 1.0)).max(least);
            let d = (r as f32 - middle).abs();
            bar(d, reach, threshold)
        }
        LevelForm::Rising => {
            let reach = (level * rows as f32).max(0.5);
            bar(r as f32, reach, threshold)
        }
        LevelForm::Trace => {
            let top = (level * (rows - 1) as f32).round() as i64;
            if r == top {
                (1.0, true)
            } else if r < top {
                let density = 0.1 + 0.65 * r as f32 / top.max(1) as f32;
                if density > threshold {
                    (FILL_ALPHA, false)
                } else {
                    (0.0, false)
                }
            } else {
                (0.0, false)
            }
        }
    }
}

/// A bar's LED `d` rows from its rule, the bar reaching `reach` rows: its body under the tip, the tip full where the
/// level covers at least half of it and dithered by how much of it the level covers under that.
fn bar(d: f32, reach: f32, threshold: f32) -> (f32, bool) {
    if d >= reach {
        return (0.0, false);
    }
    if d + 1.0 < reach {
        let k = d / reach.max(1.0);
        return (BODY.0 + (BODY.1 - BODY.0) * k, false);
    }
    let covered = reach - d;
    if covered >= 0.5 || covered * 2.0 > threshold {
        (1.0, true)
    } else {
        (0.0, false)
    }
}

/// How a column of strip time reads the levels heard in it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ColumnOf {
    /// Their mean: the dips between syllables survive.
    #[default]
    Mean,
    /// Their peak, as the strip held it (kept for the comparison: on wide columns it reads as a block).
    Peak,
}
