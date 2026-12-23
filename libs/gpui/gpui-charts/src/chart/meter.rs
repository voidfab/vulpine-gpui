//! A level meter: ballistics (the level falls at a steady dB a second, the peak holds and then falls), a two-segment dB
//! taper (a fader and its meter on one scale) and an LED ladder with three zones and a held peak. After flupmix (MIT,
//! Copyright (c) 2026 flupmix contributors; `LICENSE-flupmix` beside this crate's manifest):
//! crates/flupmix-core/src/db.rs (the taper) and crates/flupmix-ui/src/widgets/fader.rs (the sampler's fall and hold,
//! the 36-LED ladder, its zones at -12 and -3 dB and the 18 % unlit mix), ported; no PipeWire, mixer or preset code.
//!
//! - [`MeterFall`]: the fall in dB a second and the hold in seconds; [`MeterFall::step`] moves a [`Needle`] by one
//!   reading after `dt` (capped at 0.1 s, fader.rs) and says whether it moved more than 0.01 dB;
//! - [`DbTaper`]: -60..-20 dB over the lower 42 % of travel, -20..+12 dB above; [`DbTaper::pos_from_db`] and
//!   [`DbTaper::db_from_pos`] are inverses;
//! - [`ladder`]: which of `segments` LEDs are lit, their zones and the held one;
//! - [`LedLadder`]: channels of LEDs as a [`Chart`], the colors the caller's ([`LadderInk`]).
//!
//! Frames: a meter repaints only while a level or a hold moved ([`MeterFall::step`]'s answer); once the level rests at
//! the floor and the hold has fallen to it, nothing moves and nothing is asked. Under Reduce Motion the caller may step
//! with [`MeterFall::INSTANT`], which lands every reading at once (no fall, no hold).
//!
//! Library-shaped: dB in, LEDs and shapes out, colors the caller's; no vulpine type.

use gpui::Rgba;

use super::{fx, Chart};
use vulpine_gpui_components::look::Figure;
use vulpine_gpui_looks::paint::PaintMode;

/// The floor and the top of the scale, dB (db.rs MIN_DB, MAX_DB).
pub const FLOOR_DB: f32 = -60.0;
pub const TOP_DB: f32 = 12.0;
/// A step never covers more than this, s (fader.rs's `.min(0.1)`).
pub const STEP_CAP_S: f32 = 0.1;
/// A move smaller than this, dB, is no move (fader.rs's 0.01).
pub const STILL_DB: f32 = 0.01;
/// The ladder's LEDs (fader.rs LED_SEGMENTS) and its zone joints, dB.
pub const SEGMENTS: usize = 36;
pub const MID_DB: f32 = -12.0;
pub const HIGH_DB: f32 = -3.0;
/// An unlit LED is its zone's color at this share over the track (fader.rs `dim`).
pub const UNLIT_MIX: f32 = 0.18;

/// How a meter falls: dB a second, and how long a peak holds before it falls, s.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MeterFall {
    pub fall_db_per_s: f32,
    pub hold_s: f32,
}

/// Where a meter stands: the level, the held peak and how long it has held, s.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Needle {
    pub level_db: f32,
    pub hold_db: f32,
    pub held_s: f32,
}

impl Default for Needle {
    fn default() -> Self {
        Needle {
            level_db: FLOOR_DB,
            hold_db: FLOOR_DB,
            held_s: 0.0,
        }
    }
}

impl Needle {
    /// At rest: the level and the hold on the floor.
    pub fn resting(&self) -> bool {
        self.level_db <= FLOOR_DB + STILL_DB && self.hold_db <= FLOOR_DB + STILL_DB
    }
}

impl MeterFall {
    /// A broadcast meter's: 20 dB a second, a 1.5 s hold.
    pub const DEFAULT: MeterFall = MeterFall {
        fall_db_per_s: 20.0,
        hold_s: 1.5,
    };
    /// Reduce Motion: every reading lands at once, no hold.
    pub const INSTANT: MeterFall = MeterFall {
        fall_db_per_s: f32::INFINITY,
        hold_s: 0.0,
    };

    /// Moves `needle` by one reading `peak_db` after `dt_s` (capped at [`STEP_CAP_S`]): the level rises to the peak at
    /// once and falls at `fall_db_per_s`; the hold takes any higher peak and waits `hold_s` before it falls to the
    /// level. Whether the level or the hold moved more than [`STILL_DB`].
    pub fn step(&self, needle: &mut Needle, dt_s: f32, peak_db: f32) -> bool {
        let dt = dt_s.clamp(0.0, STEP_CAP_S);
        let peak = if peak_db.is_finite() {
            peak_db.clamp(FLOOR_DB, TOP_DB)
        } else {
            FLOOR_DB
        };
        let fall = if self.fall_db_per_s.is_finite() {
            self.fall_db_per_s * dt
        } else {
            f32::INFINITY
        };
        let level = peak.max(needle.level_db - fall).max(FLOOR_DB);
        let before = (needle.level_db, needle.hold_db);
        needle.level_db = level;
        if peak >= needle.hold_db {
            needle.hold_db = peak;
            needle.held_s = 0.0;
        } else {
            needle.held_s += dt;
            if needle.held_s >= self.hold_s {
                needle.hold_db = (needle.hold_db - fall).max(level);
            }
        }
        (before.0 - needle.level_db).abs() > STILL_DB
            || (before.1 - needle.hold_db).abs() > STILL_DB
    }
}

/// A two-segment dB taper: `knee_db` sits at `knee_pos` of the travel (db.rs: -20 dB at 42 %).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DbTaper {
    pub floor_db: f32,
    pub top_db: f32,
    pub knee_db: f32,
    pub knee_pos: f32,
}

impl Default for DbTaper {
    fn default() -> Self {
        DbTaper {
            floor_db: FLOOR_DB,
            top_db: TOP_DB,
            knee_db: -20.0,
            knee_pos: 0.42,
        }
    }
}

impl DbTaper {
    /// The travel (0 bottom .. 1 top) for `db`.
    pub fn pos_from_db(&self, db: f32) -> f32 {
        let db = db.clamp(
            self.floor_db.min(self.top_db),
            self.floor_db.max(self.top_db),
        );
        if db <= self.knee_db {
            (db - self.floor_db) / (self.knee_db - self.floor_db) * self.knee_pos
        } else {
            self.knee_pos
                + (db - self.knee_db) / (self.top_db - self.knee_db) * (1.0 - self.knee_pos)
        }
    }

    /// The dB at travel `pos` (0 bottom .. 1 top).
    pub fn db_from_pos(&self, pos: f32) -> f32 {
        let pos = pos.clamp(0.0, 1.0);
        if pos <= self.knee_pos {
            self.floor_db + pos / self.knee_pos * (self.knee_db - self.floor_db)
        } else {
            self.knee_db
                + (pos - self.knee_pos) / (1.0 - self.knee_pos) * (self.top_db - self.knee_db)
        }
    }
}

/// An LED's zone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LedZone {
    /// Below -12 dB.
    Low,
    /// -12 to -3 dB.
    Mid,
    /// From -3 dB.
    High,
}

impl LedZone {
    pub fn of(db: f32) -> LedZone {
        if db >= HIGH_DB {
            LedZone::High
        } else if db >= MID_DB {
            LedZone::Mid
        } else {
            LedZone::Low
        }
    }
}

/// One LED of a ladder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LedCell {
    pub lit: bool,
    pub zone: LedZone,
    /// The held peak's LED (lit even above the level).
    pub hold: bool,
}

/// `segments` equal LEDs along `taper`, bottom first: lit up to `level_db`, the held peak's LED lit too (fader.rs
/// `led_segments`).
pub fn ladder(level_db: f32, hold_db: f32, segments: usize, taper: &DbTaper) -> Vec<LedCell> {
    let n = segments.max(1);
    let step = 1.0 / n as f32;
    let level = taper.pos_from_db(level_db);
    let held = ((taper.pos_from_db(hold_db) / step) as usize).min(n - 1);
    let shows_hold = hold_db > taper.floor_db + 1.0;
    (0..n)
        .map(|k| {
            let mid = k as f32 * step + step / 2.0;
            let hold = shows_hold && k == held;
            LedCell {
                lit: level >= mid || hold,
                zone: LedZone::of(taper.db_from_pos(mid)),
                hold,
            }
        })
        .collect()
}

/// A ladder's colors.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LadderInk {
    pub low: Rgba,
    pub mid: Rgba,
    pub high: Rgba,
    /// The dark track under the LEDs.
    pub track: Rgba,
}

impl LadderInk {
    pub fn zone(&self, zone: LedZone) -> Rgba {
        match zone {
            LedZone::Low => self.low,
            LedZone::Mid => self.mid,
            LedZone::High => self.high,
        }
    }

    /// An unlit LED: the zone's color at [`UNLIT_MIX`] over the track.
    pub fn unlit(&self, zone: LedZone) -> Rgba {
        let (c, t) = (self.zone(zone), self.track);
        let m = |a: f32, b: f32| b + (a - b) * UNLIT_MIX;
        Rgba {
            r: m(c.r, t.r),
            g: m(c.g, t.g),
            b: m(c.b, t.b),
            a: 1.0,
        }
    }
}

/// Channels of LED ladders side by side, bottom to top.
#[derive(Clone, Debug, PartialEq)]
pub struct LedLadder {
    pub channels: Vec<Needle>,
    pub segments: usize,
    pub taper: DbTaper,
    pub ink: LadderInk,
}

impl LedLadder {
    pub fn new(channels: Vec<Needle>, ink: LadderInk) -> LedLadder {
        LedLadder {
            channels,
            segments: SEGMENTS,
            taper: DbTaper::default(),
            ink,
        }
    }

    /// The meter in words: "-14 dB, peak -6 dB" (the loudest channel).
    pub fn says(&self) -> String {
        let loud = self.channels.iter().fold(Needle::default(), |a, n| Needle {
            level_db: a.level_db.max(n.level_db),
            hold_db: a.hold_db.max(n.hold_db),
            held_s: 0.0,
        });
        if loud.resting() {
            return "silent".into();
        }
        format!("{:.0} dB, peak {:.0} dB", loud.level_db, loud.hold_db)
    }
}

impl Chart for LedLadder {
    fn shapes(&self, look: PaintMode, w: f32, h: f32) -> Vec<Figure> {
        let ch = self.channels.len();
        if w <= 0.0 || h <= 0.0 || ch == 0 {
            return Vec::new();
        }
        let n = self.segments.max(1);
        let gap_x = (w * 0.08).min(6.0);
        let col_w = ((w - gap_x * (ch as f32 - 1.0)) / ch as f32).max(1.0);
        let led_h = h / n as f32;
        let pad = (led_h * 0.18).clamp(0.5, 1.0);
        let mut flat = Vec::with_capacity(ch * n);
        for (c, needle) in self.channels.iter().enumerate() {
            let x = c as f32 * (col_w + gap_x);
            if x >= w {
                break; // no room for the rest
            }
            for (k, led) in ladder(needle.level_db, needle.hold_db, n, &self.taper)
                .into_iter()
                .enumerate()
            {
                let y = h - (k as f32 + 1.0) * led_h + pad;
                let color = if led.lit {
                    self.ink.zone(led.zone)
                } else {
                    self.ink.unlit(led.zone)
                };
                flat.push(Figure::Rect {
                    x,
                    y: y.max(0.0),
                    w: col_w.min(w - x),
                    h: (led_h - 2.0 * pad).max(0.5),
                    color,
                    radius: 0.0,
                });
            }
        }
        fx::relook(flat, look, w, h)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vulpine_gpui_components::theme::rgb;

    #[test]
    fn the_level_falls_at_its_rate_and_the_peak_holds_then_falls() {
        let fall = MeterFall {
            fall_db_per_s: 20.0,
            hold_s: 1.0,
        };
        let mut n = Needle::default();
        assert!(fall.step(&mut n, 0.016, -6.0), "a peak lifts it");
        assert_eq!((n.level_db, n.hold_db), (-6.0, -6.0));
        // Silence for 0.5 s in 0.1 s steps: the level falls 10 dB, the hold waits.
        for _ in 0..5 {
            assert!(fall.step(&mut n, 0.1, FLOOR_DB));
        }
        assert!((n.level_db - -16.0).abs() < 1e-3, "{}", n.level_db);
        assert_eq!(n.hold_db, -6.0, "held");
        // A long gap is cut to 0.1 s: one more step falls 2 dB, not 20.
        fall.step(&mut n, 1.0, FLOOR_DB);
        assert!((n.level_db - -18.0).abs() < 1e-3, "{}", n.level_db);
        // Past the hold the peak falls too, never below the level.
        for _ in 0..5 {
            fall.step(&mut n, 0.1, FLOOR_DB);
        }
        assert!(n.hold_db < -6.0 && n.hold_db >= n.level_db, "{n:?}");
        let mut steps = 0;
        while fall.step(&mut n, 0.1, FLOOR_DB) {
            steps += 1;
            assert!(steps < 100, "never rests");
        }
        assert!(n.resting(), "{n:?}");
        assert!(!fall.step(&mut n, 0.1, FLOOR_DB), "at rest nothing moves");
    }

    #[test]
    fn instant_lands_every_reading() {
        let mut n = Needle::default();
        MeterFall::INSTANT.step(&mut n, 0.016, -3.0);
        MeterFall::INSTANT.step(&mut n, 0.016, -30.0);
        assert_eq!((n.level_db, n.hold_db), (-30.0, -30.0));
    }

    #[test]
    fn the_taper_round_trips_and_meets_at_the_knee() {
        let t = DbTaper::default();
        assert_eq!(t.pos_from_db(FLOOR_DB), 0.0);
        assert!((t.pos_from_db(TOP_DB) - 1.0).abs() < 1e-6);
        assert!((t.pos_from_db(-20.0) - 0.42).abs() < 1e-6, "the knee");
        assert!((t.db_from_pos(0.42) - -20.0).abs() < 1e-4);
        // Both segments meet at the joint from either side.
        let below = t.pos_from_db(-20.0 - 1e-3);
        let above = t.pos_from_db(-20.0 + 1e-3);
        assert!((above - below).abs() < 1e-3, "{below} {above}");
        for db in [-60.0, -45.0, -20.5, -20.0, -19.5, -3.0, 0.0, 12.0] {
            let back = t.db_from_pos(t.pos_from_db(db));
            assert!((back - db).abs() < 1e-3, "{db} -> {back}");
        }
        assert_eq!(t.pos_from_db(-90.0), 0.0, "clamped");
    }

    #[test]
    fn the_ladder_lights_to_the_level_with_one_held_led() {
        let t = DbTaper::default();
        let leds = ladder(-20.0, -3.0, SEGMENTS, &t);
        assert_eq!(leds.len(), 36);
        let lit_below: Vec<bool> = leds.iter().map(|l| l.lit && !l.hold).collect();
        // -20 dB is 42 % of travel: about 15 of 36 LEDs.
        assert_eq!(lit_below.iter().filter(|b| **b).count(), 15);
        assert_eq!(leds.iter().filter(|l| l.hold).count(), 1);
        let held = leds.iter().position(|l| l.hold).unwrap();
        assert!(
            leds[held].lit && leds[held].zone == LedZone::High,
            "{:?}",
            leds[held]
        );
        assert_eq!(leds[0].zone, LedZone::Low);
        assert_eq!(leds[35].zone, LedZone::High);
        assert!(leds.iter().any(|l| l.zone == LedZone::Mid));
        assert!(
            ladder(FLOOR_DB, FLOOR_DB, 36, &t).iter().all(|l| !l.lit),
            "silent"
        );
    }

    #[test]
    fn the_unlit_led_is_a_dim_mix_and_the_chart_stays_in_its_box() {
        let ink = LadderInk {
            low: rgb(0x9be27a),
            mid: rgb(0xffb13d),
            high: rgb(0xff4d4d),
            track: rgb(0x0b0d12),
        };
        let dim = ink.unlit(LedZone::High);
        assert!(dim.r < 0.3 && dim.r > ink.track.r, "{dim:?}");
        let meter = LedLadder::new(
            vec![
                Needle {
                    level_db: -14.0,
                    hold_db: -6.0,
                    held_s: 0.0,
                },
                Needle::default(),
            ],
            ink,
        );
        assert_eq!(meter.says(), "-14 dB, peak -6 dB");
        for look in PaintMode::ALL {
            let shapes = meter.shapes(look, 40.0, 180.0);
            assert!(!shapes.is_empty(), "{look:?}");
        }
        for s in meter.shapes(PaintMode::Flat, 40.0, 180.0) {
            if let Figure::Rect { x, y, w, h, .. } = s {
                assert!(x >= 0.0 && y >= 0.0 && x + w <= 40.01 && y + h <= 180.01);
            }
        }
        assert_eq!(
            LedLadder::new(vec![Needle::default()], ink).says(),
            "silent"
        );
    }

    #[test]
    fn more_channels_than_fit_and_an_upside_down_scale_are_no_panic() {
        let one = rgb(0x444444);
        let ink = LadderInk {
            low: one,
            mid: one,
            high: one,
            track: one,
        };
        let crowd = LedLadder::new(vec![Needle::default(); 10], ink);
        for shape in crowd.shapes(PaintMode::Flat, 5.0, 40.0) {
            if let Figure::Rect { x, w, .. } = shape {
                assert!(w > 0.0 && x + w <= 5.001, "{x} + {w}");
            }
        }
        let taper = DbTaper {
            floor_db: 12.0,
            top_db: -60.0,
            ..DbTaper::default()
        };
        assert!(taper.pos_from_db(-20.0).is_finite());
    }
}
