//! The voice contour's native gate (in the native gate's list): `vulpine_gpui_charts::contour`'s dot strip drawn
//! headless on Metal from synthetic fixtures only. Phosphor and Ribbon stay in the library as Labs looks, held by the
//! unit tests' properties only (no golden, no Metal run).
//!
//! - **Golden frames.** The dot strip at rest (the rising question settled) and in use (the long lively sentence 1.9 s
//!   in), fed a pitch and a level and fed the level only (what the Glyph has today), and the weekly card, held against
//!   `tests/visual/voice-contour/metal-darwin` (suite `voice-contour`) within the gate's tolerance, and every pixel
//!   within a CIEDE2000 bound of its baseline. Drawn, not blank: each state holds far more lit pixels than an empty
//!   board.
//! - **Steps and rest**. While it moves the strip asks no frame at the display's rate, one wake at the next column step
//!   instead; at rest it asks nothing (three draws, the next-frame callbacks counted); with reduced motion it asks none
//!   while moving.
//! - **Flashes on screen.** A strobe (the level and the pitch switched at 4 and 10 Hz) drawn on Metal at 30 fps, fed
//!   both ways: the mean relative luminance over the box and over each quarter of it changes by WCAG's flash step at
//!   most 3 times a second.
//! - `contour_sheet` (ignored, run by name): the stills at 2x and a 2x2 box-filtered 1x, the options page in use and
//!   at rest, and `contour-times.jsonl` (CPU frame and Metal render plus readback, p50 and p95 over 240 frames in use;
//!   the redraw at rest; the frames asked at rest).
//!
//! - `speech_strip_sheet` (ignored, run by name): the conversation window's strip, its cost and its three forms over
//!   the synthetic readings, and the LED face prototype "Trace" (the strip as a whole LED face).
//!
//! `VULPINE_NATIVE_GATE=update` blesses the set (refused under CI). The captures land in `.t/native-gate/voice-contour`
//! under the test target's temp folder, or under `VULPINE_NATIVE_GATE_OUT` (a remote run points it at its copy's `.t`).

mod common;

use std::path::{Path, PathBuf};
use std::time::Instant;

use image::RgbaImage;
use vulpine_gpui_charts::contour::fixtures::{self, Fixture, Spoken};
use vulpine_gpui_charts::contour::gallery::ContourGallery;
use vulpine_gpui_charts::contour::paint::{ContourChart, Feed};
use vulpine_gpui_charts::contour::speech::{Board, ColumnOf, LevelForm, StripSpec, STRIP};
use vulpine_gpui_charts::contour::week::{self, Week};
use vulpine_gpui_charts::contour::{ContourTune, LevelLook};
use vulpine_gpui_charts::contour::{ContourView, Sample, Variant};
use vulpine_gpui_charts::hex_voice::flash;
use vulpine_gpui_components::gpui::{
    div, px, AnyWindowHandle, AppContext, Context, Entity, IntoElement, ParentElement, Render,
    Rgba, Styled, Window, WindowHandle,
};
use vulpine_gpui_components::gpui_component::Root;
use vulpine_gpui_components::motion_trace::TimeSource;
use vulpine_gpui_components::theme::{self, hex, rgb, Theme};
use vulpine_gpui_gate::gate::{
    decode_png, encode_png, out_dir, BaselinePolicy, BaselineSet, Headless, Outcome,
};
use vulpine_gpui_looks::paint::PaintMode;

const W: f32 = 640.0;
const H: f32 = 150.0;
const IN_USE_AT: f64 = 1.9;

fn crate_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn sheet_dir(suite: &str) -> PathBuf {
    out_dir(Path::new(env!("CARGO_TARGET_TMPDIR")), suite)
}

fn the_theme() -> Theme {
    Theme::named(theme::DEFAULT_TOKENS).unwrap_or_else(Theme::fox)
}

fn ground() -> Rgba {
    hex(&the_theme().color.card)
}

/// A look on its ground, nothing else.
struct Stage {
    view: Entity<ContourView>,
    ground: Rgba,
}

impl Render for Stage {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().bg(self.ground).child(self.view.clone())
    }
}

/// The weekly card on the page ground.
struct WeekStage;

impl Render for WeekStage {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let theme = the_theme();
        div()
            .size_full()
            .p(px(20.0))
            .bg(hex(&theme.color.page))
            .font_family(theme::SANS)
            .text_size(px(theme::SIZE_BODY))
            .text_color(hex(&theme.color.text))
            .child(week::card(
                &Week::sample(),
                PaintMode::DotMatrix,
                rgb(0xff7a3d),
                &theme,
            ))
    }
}

/// The gated feeds: a tracker's pitch and level, and a meter's level alone.
const FEEDS: [(Feed, &str); 2] = [
    (Feed::PitchAndLevel, "dots"),
    (Feed::LevelOnly, "dots-level"),
];

/// A window of one look fed `feed` with `samples` heard and the clock frozen at `at`; its view (a level-only feed's
/// samples carry no pitch: the meter sends none).
fn open_fed(
    gate: &mut Headless,
    variant: Variant,
    feed: Feed,
    samples: Vec<Sample>,
    at: f64,
    reduced: bool,
) -> (AnyWindowHandle, Entity<ContourView>) {
    let samples: Vec<Sample> = match feed {
        Feed::PitchAndLevel => samples,
        Feed::LevelOnly => samples
            .into_iter()
            .map(|s| Sample::new(s.t, None, s.level))
            .collect(),
    };
    let mut view = None;
    let handle: WindowHandle<Root> = gate
        .open("vulpine · voice contour", W, H, |window, cx| {
            let v = cx.new(|cx| {
                let mut v = ContourView::new(variant, ground())
                    .with_feed(feed)
                    .with_reduced_motion(reduced);
                v.freeze_at(&samples, at, cx);
                v
            });
            view = Some(v.clone());
            let stage = cx.new(|_| Stage {
                view: v,
                ground: ground(),
            });
            cx.new(|cx| Root::new(stage, window, cx))
        })
        .expect("the look opens headless");
    (handle.into(), view.expect("the view"))
}

fn rest_time(samples: &[Sample]) -> f64 {
    samples.last().map_or(0.0, |s| s.t) + 1.6
}

fn frames_asked(gate: &mut Headless, window: AnyWindowHandle) -> usize {
    gate.app()
        .update_window(window, |_, window, cx| window.simulate_next_frame(cx))
        .expect("the window")
}

fn set_clock(gate: &mut Headless, view: &Entity<ContourView>, t: f64) {
    gate.app()
        .update(|cx| view.update(cx, |v, cx| v.set_clock(TimeSource::Fixed(t), cx)));
}

/// Device pixels at least this much brighter (summed channels) than the ground: lit.
fn lit_pixels(shot: &RgbaImage) -> usize {
    let g = ground();
    let gs = (g.r + g.g + g.b) * 255.0;
    shot.pixels()
        .filter(|p| (p.0[0] as f32 + p.0[1] as f32 + p.0[2] as f32) - gs >= 120.0)
        .count()
}

// ------------------------------------------------------------------------------------------------ CIEDE2000

/// sRGB (8 bit) to CIELAB (D65).
fn lab(p: [u8; 3]) -> [f64; 3] {
    let lin = |c: u8| {
        let c = c as f64 / 255.0;
        if c <= 0.040_45 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    let (r, g, b) = (lin(p[0]), lin(p[1]), lin(p[2]));
    let x = (0.412_456_4 * r + 0.357_576_1 * g + 0.180_437_5 * b) / 0.950_47;
    let y = 0.212_672_9 * r + 0.715_152_2 * g + 0.072_175 * b;
    let z = (0.019_333_9 * r + 0.119_192 * g + 0.950_304_1 * b) / 1.088_83;
    let f = |t: f64| {
        if t > 216.0 / 24389.0 {
            t.cbrt()
        } else {
            (24389.0 / 27.0 * t + 16.0) / 116.0
        }
    };
    let (fx, fy, fz) = (f(x), f(y), f(z));
    [116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)]
}

/// CIEDE2000 (Sharma, Wu and Dalal 2005), kL = kC = kH = 1.
fn ciede2000(a: [f64; 3], b: [f64; 3]) -> f64 {
    use std::f64::consts::PI;
    let (l1, a1, b1) = (a[0], a[1], a[2]);
    let (l2, a2, b2) = (b[0], b[1], b[2]);
    let c1 = a1.hypot(b1);
    let c2 = a2.hypot(b2);
    let cm = (c1 + c2) / 2.0;
    let g = 0.5 * (1.0 - (cm.powi(7) / (cm.powi(7) + 25f64.powi(7))).sqrt());
    let (a1p, a2p) = ((1.0 + g) * a1, (1.0 + g) * a2);
    let (c1p, c2p) = (a1p.hypot(b1), a2p.hypot(b2));
    let hue = |bb: f64, ap: f64| {
        if bb == 0.0 && ap == 0.0 {
            0.0
        } else {
            let h = bb.atan2(ap).to_degrees();
            if h < 0.0 {
                h + 360.0
            } else {
                h
            }
        }
    };
    let (h1p, h2p) = (hue(b1, a1p), hue(b2, a2p));
    let dlp = l2 - l1;
    let dcp = c2p - c1p;
    let dhp = if c1p * c2p == 0.0 {
        0.0
    } else if (h2p - h1p).abs() <= 180.0 {
        h2p - h1p
    } else if h2p - h1p > 180.0 {
        h2p - h1p - 360.0
    } else {
        h2p - h1p + 360.0
    };
    let dhp_big = 2.0 * (c1p * c2p).sqrt() * (dhp.to_radians() / 2.0).sin();
    let lpm = (l1 + l2) / 2.0;
    let cpm = (c1p + c2p) / 2.0;
    let hpm = if c1p * c2p == 0.0 {
        h1p + h2p
    } else if (h1p - h2p).abs() <= 180.0 {
        (h1p + h2p) / 2.0
    } else if h1p + h2p < 360.0 {
        (h1p + h2p + 360.0) / 2.0
    } else {
        (h1p + h2p - 360.0) / 2.0
    };
    let t = 1.0 - 0.17 * (hpm - 30.0).to_radians().cos()
        + 0.24 * (2.0 * hpm).to_radians().cos()
        + 0.32 * (3.0 * hpm + 6.0).to_radians().cos()
        - 0.20 * (4.0 * hpm - 63.0).to_radians().cos();
    let dtheta = 30.0 * (-((hpm - 275.0) / 25.0).powi(2)).exp();
    let rc = 2.0 * (cpm.powi(7) / (cpm.powi(7) + 25f64.powi(7))).sqrt();
    let sl = 1.0 + 0.015 * (lpm - 50.0).powi(2) / (20.0 + (lpm - 50.0).powi(2)).sqrt();
    let sc = 1.0 + 0.045 * cpm;
    let sh = 1.0 + 0.015 * cpm * t;
    let rt = -(2.0 * dtheta * PI / 180.0).sin() * rc;
    ((dlp / sl).powi(2)
        + (dcp / sc).powi(2)
        + (dhp_big / sh).powi(2)
        + rt * (dcp / sc) * (dhp_big / sh))
        .sqrt()
}

/// The share of pixels further than `bound` (CIEDE2000) from the baseline's, and the largest difference.
fn delta_e(actual: &RgbaImage, expected: &RgbaImage, bound: f64) -> Result<(f64, f64), String> {
    if actual.dimensions() != expected.dimensions() {
        return Err(format!(
            "{:?} against a {:?} baseline",
            actual.dimensions(),
            expected.dimensions()
        ));
    }
    let mut over = 0usize;
    let mut most = 0.0f64;
    for (p, q) in actual.pixels().zip(expected.pixels()) {
        if p.0[..3] == q.0[..3] {
            continue;
        }
        let d = ciede2000(lab([p.0[0], p.0[1], p.0[2]]), lab([q.0[0], q.0[1], q.0[2]]));
        most = most.max(d);
        if d > bound {
            over += 1;
        }
    }
    Ok((over as f64 / actual.pixels().len() as f64, most))
}

#[test]
fn ciede2000_matches_sharmas_pairs() {
    let pairs = [
        ([50.0, 2.6772, -79.7751], [50.0, 0.0, -82.7485], 2.0425),
        ([50.0, 0.0, 0.0], [50.0, -1.0, 2.0], 2.3669),
        ([50.0, 2.5, 0.0], [73.0, 25.0, -18.0], 27.1492),
        ([2.0776, 0.0795, -1.135], [0.9033, -0.0636, -0.5514], 0.9082),
    ];
    for (a, b, want) in pairs {
        let got = ciede2000(a, b);
        assert!((got - want).abs() < 1e-3, "{a:?} {b:?}: {got} not {want}");
    }
    assert!(lab([255, 255, 255])[0] > 99.9);
}

// ------------------------------------------------------------------------------------------------ the states

/// The largest CIEDE2000 a pixel may move from its baseline before it counts, and the share of pixels that may.
const DE_BOUND: f64 = 2.3;
const DE_SHARE: f64 = 0.001;
/// The fewest lit device pixels a drawn look holds (an empty board holds none).
const MIN_LIT: usize = 1_200;

#[test]
fn the_dot_strip_and_the_card_match_their_golden_frames() {
    let dir = crate_dir().join("tests/visual/voice-contour/metal-darwin");
    let policy = BaselinePolicy::from_env().expect("VULPINE_NATIVE_GATE");
    let mut set = BaselineSet::open(
        dir.clone(),
        sheet_dir("voice-contour"),
        "voice-contour",
        policy,
    )
    .expect("the set opens");
    let mut gate = common::kit_headless();
    let mut findings = Vec::new();
    let mut shots: Vec<(String, RgbaImage)> = Vec::new();
    for (feed, key) in FEEDS {
        let question = Fixture::Question.samples();
        let (window, _) = open_fed(
            &mut gate,
            Variant::Dots,
            feed,
            question.clone(),
            rest_time(&question),
            false,
        );
        shots.push((
            format!("{key}-rest@640"),
            gate.capture(window).expect("capture"),
        ));
        let (window, _) = open_fed(
            &mut gate,
            Variant::Dots,
            feed,
            Fixture::Lively.samples(),
            IN_USE_AT,
            false,
        );
        shots.push((
            format!("{key}-in-use@640"),
            gate.capture(window).expect("capture"),
        ));
    }
    let week: WindowHandle<Root> = gate
        .open(
            "vulpine · your week in voice",
            460.0,
            540.0,
            |window, cx| {
                let stage = cx.new(|_| WeekStage);
                cx.new(|cx| Root::new(stage, window, cx))
            },
        )
        .expect("the card opens headless");
    shots.push((
        "week@460".into(),
        gate.capture(week.into()).expect("capture"),
    ));
    for (name, shot) in &shots {
        let lit = lit_pixels(shot);
        eprintln!("{name}: {lit} lit pixels");
        if lit < MIN_LIT {
            findings.push(format!(
                "{name}: {lit} lit pixels (under {MIN_LIT}): it did not draw"
            ));
        }
        let baseline = dir.join(format!("{name}.png"));
        let before = std::fs::read(&baseline).ok();
        match set.apply(name, shot) {
            Ok(Outcome::Matched(c)) => eprintln!("{name}: matched ({} pixels moved)", c.differing),
            Ok(other) => eprintln!("{name}: {other:?}"),
            Err(e) => findings.push(e),
        }
        if let (Some(bytes), BaselinePolicy::Check { .. }) = (before, policy) {
            match decode_png(&bytes).and_then(|expected| delta_e(shot, &expected, DE_BOUND)) {
                Ok((share, most)) => {
                    eprintln!(
                        "{name}: {:.4}% of pixels over dE00 {DE_BOUND}, largest {most:.2}",
                        share * 100.0
                    );
                    if share > DE_SHARE {
                        findings.push(format!(
                            "{name}: {:.3}% of pixels moved more than dE00 {DE_BOUND} (largest {most:.1})",
                            share * 100.0
                        ));
                    }
                }
                Err(e) => findings.push(format!("{name}: {e}")),
            }
        }
    }
    if let Err(e) = set.finish() {
        findings.push(e);
    }
    assert!(
        findings.is_empty(),
        "visual findings:\n{}",
        findings.join("\n")
    );
}

/// The board's columns at the gate's 640 px (the dot strip's 5 px pitch): 128 across 4 s of strip.
const COLUMNS: f64 = 128.0;

#[test]
fn the_dot_strip_steps_by_columns_and_asks_nothing_at_rest() {
    let mut gate = common::kit_headless();
    let lively = Fixture::Lively.samples();
    let column = vulpine_gpui_charts::contour::ContourTune::DEFAULT.span / COLUMNS;
    for (feed, key) in FEEDS {
        let (window, view) = open_fed(
            &mut gate,
            Variant::Dots,
            feed,
            lively.clone(),
            IN_USE_AT,
            false,
        );
        gate.draw(window).unwrap();
        frames_asked(&mut gate, window);
        // Moving: no frame at the display's rate; one wake planned at the next column step.
        let mut moving = 0;
        for i in 0..4 {
            let now = IN_USE_AT + 0.02 * i as f64;
            set_clock(&mut gate, &view, now);
            gate.draw(window).unwrap();
            moving += frames_asked(&mut gate, window);
            let planned = gate.app().read_entity(&view, |v, _| v.planned_wake());
            let at = planned.unwrap_or_else(|| panic!("{key}: no wake planned while moving"));
            assert!(
                at > now && at <= now + column + 1e-9,
                "{key}: the wake at {at} is not the next column step after {now} ({column} s)"
            );
        }
        assert_eq!(
            moving, 0,
            "{key}: {moving} display-rate frames asked over four moving draws"
        );

        set_clock(&mut gate, &view, rest_time(&lively));
        gate.draw(window).unwrap();
        frames_asked(&mut gate, window);
        let mut resting = 0;
        for _ in 0..3 {
            gate.draw(window).unwrap();
            resting += frames_asked(&mut gate, window);
        }
        let waiting = gate.app().read_entity(&view, |v, _| v.waiting());
        let planned = gate.app().read_entity(&view, |v, _| v.planned_wake());
        assert_eq!(resting, 0, "{key}: {resting} frames asked at rest");
        assert!(
            !waiting && planned.is_none(),
            "{key}: a wake pending at rest"
        );

        // Reduced motion: nothing asked while the strip would move.
        let (window, _) = open_fed(
            &mut gate,
            Variant::Dots,
            feed,
            lively.clone(),
            IN_USE_AT,
            true,
        );
        frames_asked(&mut gate, window);
        let mut reduced = 0;
        for _ in 0..3 {
            gate.draw(window).unwrap();
            reduced += frames_asked(&mut gate, window);
        }
        assert_eq!(
            reduced, 0,
            "{key}: {reduced} frames asked with reduced motion"
        );

        // Silence: an empty board asks nothing.
        let (window, _) = open_fed(
            &mut gate,
            Variant::Dots,
            feed,
            fixtures::silence(2.0),
            1.0,
            false,
        );
        frames_asked(&mut gate, window);
        gate.draw(window).unwrap();
        assert_eq!(frames_asked(&mut gate, window), 0, "{key} on silence");
    }
}

/// The relative luminance of every 8-bit sRGB level, linear light.
fn linear_lut() -> [f32; 256] {
    let mut lut = [0.0; 256];
    for (i, v) in lut.iter_mut().enumerate() {
        let c = i as f32 / 255.0;
        *v = if c <= 0.040_45 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        };
    }
    lut
}

/// The mean relative luminance of the whole shot and of each quarter by width.
fn tile_luminance(shot: &RgbaImage, lut: &[f32; 256]) -> [f32; 5] {
    let (w, h) = shot.dimensions();
    let mut sums = [0.0f64; 5];
    for (x, _, p) in shot.enumerate_pixels() {
        let y = 0.2126 * lut[p.0[0] as usize]
            + 0.7152 * lut[p.0[1] as usize]
            + 0.0722 * lut[p.0[2] as usize];
        sums[0] += y as f64;
        sums[1 + (x * 4 / w).min(3) as usize] += y as f64;
    }
    let n = (w * h) as f64;
    [
        (sums[0] / n) as f32,
        (sums[1] * 4.0 / n) as f32,
        (sums[2] * 4.0 / n) as f32,
        (sums[3] * 4.0 / n) as f32,
        (sums[4] * 4.0 / n) as f32,
    ]
}

#[test]
fn a_strobe_drawn_on_metal_flashes_at_most_three_times_a_second() {
    let lut = linear_lut();
    let mut gate = common::kit_headless();
    let fps = 30.0;
    for hz in [4.0, 10.0] {
        let samples = fixtures::strobe(hz, 3.0);
        for (feed, key) in FEEDS {
            let (window, view) =
                open_fed(&mut gate, Variant::Dots, feed, samples.clone(), 0.0, false);
            let mut series: [Vec<f32>; 5] = Default::default();
            for i in 0..((3.0 + 1.0) * fps) as usize {
                set_clock(&mut gate, &view, i as f64 / fps);
                gate.draw(window).unwrap();
                let shot = gate.capture(window).expect("capture");
                for (k, l) in tile_luminance(&shot, &lut).into_iter().enumerate() {
                    series[k].push(l);
                }
            }
            for (k, s) in series.iter().enumerate() {
                let most = flash::max_per_second(s, fps as f32);
                eprintln!("strobe {hz} Hz {key} tile {k}: {most} flashes a second");
                assert!(
                    most <= 3,
                    "strobe {hz} Hz, {key}, tile {k}: {most} flashes a second"
                );
            }
        }
    }
}

// ------------------------------------------------------------------------------------------------ the sheet

fn p50_p95(ms: &mut [f64]) -> (f64, f64) {
    ms.sort_by(f64::total_cmp);
    let at = |q: f64| ms[((ms.len() - 1) as f64 * q).round() as usize];
    (at(0.50), at(0.95))
}

/// A 2x2 box filter: the 2x capture at 1x (not a scale-1 render: the headless window's scale is 2).
fn half(shot: &RgbaImage) -> RgbaImage {
    let (w, h) = (shot.width() / 2, shot.height() / 2);
    RgbaImage::from_fn(w, h, |x, y| {
        let mut acc = [0u32; 4];
        for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            let p = shot.get_pixel(2 * x + dx, 2 * y + dy);
            for (a, v) in acc.iter_mut().zip(p.0) {
                *a += v as u32;
            }
        }
        image::Rgba(acc.map(|v| ((v + 2) / 4) as u8))
    })
}

fn save(dir: &Path, name: &str, shot: &RgbaImage) {
    std::fs::write(dir.join(name), encode_png(shot).expect("png")).expect("write a still");
    eprintln!("wrote {}", dir.join(name).display());
}

#[test]
#[ignore = "the options sheet: run by name (the stills, page and frame times)"]
fn contour_sheet() {
    use std::io::Write as _;
    let dir = sheet_dir("voice-contour-sheet");
    std::fs::create_dir_all(&dir).expect("the sheet folder");
    let mut lines = std::fs::File::create(dir.join("contour-times.jsonl")).expect("the times file");
    let mut gate = common::kit_headless();
    let lively = Fixture::Lively.samples();
    let question = Fixture::Question.samples();
    for (feed, key) in FEEDS {
        let variant = Variant::Dots;
        let (window, _) = open_fed(
            &mut gate,
            variant,
            feed,
            question.clone(),
            rest_time(&question),
            false,
        );
        let rest = gate.capture(window).expect("capture");
        save(&dir, &format!("{key}-rest@2x.png"), &rest);
        save(&dir, &format!("{key}-rest@1x.png"), &half(&rest));
        let (window, view) = open_fed(&mut gate, variant, feed, lively.clone(), IN_USE_AT, false);
        let in_use = gate.capture(window).expect("capture");
        save(&dir, &format!("{key}-in-use@2x.png"), &in_use);
        save(&dir, &format!("{key}-in-use@1x.png"), &half(&in_use));
        // In use: 240 frames at 60 fps through the sentence, each a new strip. (a cached board measured against
        // this was slower.)
        let frames = 240;
        let (mut draw_ms, mut render_ms) = (Vec::new(), Vec::new());
        for i in 0..frames {
            set_clock(&mut gate, &view, 0.3 + i as f64 / 60.0);
            let t = Instant::now();
            gate.draw(window).unwrap();
            draw_ms.push(t.elapsed().as_secs_f64() * 1e3);
            let t = Instant::now();
            let _ = gate.capture(window).expect("capture");
            render_ms.push(t.elapsed().as_secs_f64() * 1e3);
            frames_asked(&mut gate, window);
        }
        // At rest: what a forced redraw costs, and what the view asks for by itself.
        set_clock(&mut gate, &view, rest_time(&lively));
        gate.draw(window).unwrap();
        frames_asked(&mut gate, window);
        let mut rest_ms = Vec::new();
        let mut asked = 0;
        for _ in 0..60 {
            gate.app().update(|cx| view.update(cx, |_, cx| cx.notify()));
            let t = Instant::now();
            gate.draw(window).unwrap();
            rest_ms.push(t.elapsed().as_secs_f64() * 1e3);
            asked += frames_asked(&mut gate, window);
        }
        // The shapes a moving frame paints and the frames a second the strip asks while it moves (one a column step,
        // not the display's).
        let trace = gate.app().read_entity(&view, |v, _| v.trace().clone());
        let chart = ContourChart::new(
            trace.frame(IN_USE_AT),
            variant,
            variant.default_ink(),
            ground(),
        )
        .with_feed(feed);
        let shapes = vulpine_gpui_charts::chart::Chart::shapes(&chart, PaintMode::Flat, W, H).len();
        let column = trace.tune().span / COLUMNS;
        let (mut t, mut steps) = (0.5, 0);
        while t < 1.5 {
            match trace.next_step(t, column) {
                Some(at) => {
                    steps += 1;
                    t = at + 0.002;
                }
                None => t = trace.next_after(t).unwrap_or(f64::INFINITY),
            }
        }
        let (d50, d95) = p50_p95(&mut draw_ms);
        let (r50, r95) = p50_p95(&mut render_ms);
        let (z50, z95) = p50_p95(&mut rest_ms);
        let line = format!(
            "{{\"variant\":\"{key}\",\"frames\":{frames},\"draw_ms\":[{d50:.3},{d95:.3}],\"render_readback_ms\":[{r50:.3},{r95:.3}],\"rest_redraw_ms\":[{z50:.3},{z95:.3}],\"frames_asked_at_rest\":{asked},\"shapes_in_use\":{shapes},\"frames_a_second_moving\":{steps}}}"
        );
        eprintln!("{line}");
        writeln!(lines, "{line}").expect("a times line");
    }
    // The options page: in use and at rest (the contact sheet).
    for (name, fixture, at) in [
        ("page-in-use", Fixture::Lively, IN_USE_AT),
        ("page-rest", Fixture::Question, rest_time(&question)),
    ] {
        let page: WindowHandle<Root> = gate
            .open(
                "vulpine · voice contour",
                1240.0,
                900.0,
                move |window, cx| {
                    let gallery = cx.new(|cx| ContourGallery::frozen(fixture, at, cx));
                    cx.new(|cx| Root::new(gallery, window, cx))
                },
            )
            .expect("the page opens headless");
        let shot = gate.capture(page.into()).expect("capture");
        save(&dir, &format!("{name}@2x.png"), &shot);
        save(&dir, &format!("{name}@1x.png"), &half(&shot));
    }
    let week: WindowHandle<Root> = gate
        .open(
            "vulpine · your week in voice",
            460.0,
            540.0,
            |window, cx| {
                let stage = cx.new(|_| WeekStage);
                cx.new(|cx| Root::new(stage, window, cx))
            },
        )
        .expect("the card opens headless");
    let shot = gate.capture(week.into()).expect("capture");
    save(&dir, "week@2x.png", &shot);
    save(&dir, "week@1x.png", &half(&shot));
}

// ------------------------------------------------------------------------------------------------

/// The conversation strip or the LED face, on a ground, in a box `pad` points inside it, corners `corner` round.
struct Housed {
    view: Entity<ContourView>,
    ground: Rgba,
    pad: f32,
    corner: f32,
}

impl Render for Housed {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .bg(self.ground)
            .rounded(px(self.corner))
            .overflow_hidden()
            .p(px(self.pad))
            .child(div().size_full().child(self.view.clone()))
    }
}

/// A meter's readings as a strip of `spec` takes them.
fn spoken_samples(spec: &StripSpec, spoken: Spoken) -> Vec<Sample> {
    spoken
        .readings()
        .into_iter()
        .map(|(t, raw)| Sample::new(t, None, spec.scale.level(raw)))
        .collect()
}

/// Where a strip is drawn: the window's size, its ground, the strip's inset and the corners' radius (points).
#[derive(Clone, Copy)]
struct Housing {
    size: (f32, f32),
    ground: Rgba,
    pad: f32,
    corner: f32,
}

/// A window of `spec`'s strip in its `housing`, `spoken` heard (none: nothing) and the clock frozen just after it.
fn open_strip(
    gate: &mut Headless,
    spec: &StripSpec,
    spoken: Option<Spoken>,
    housing: Housing,
) -> (AnyWindowHandle, Entity<ContourView>) {
    let Housing {
        size: (w, h),
        ground,
        pad,
        corner,
    } = housing;
    let samples = spoken.map(|s| spoken_samples(spec, s)).unwrap_or_default();
    let at = samples.last().map_or(0.0, |s| s.t + 0.1);
    let spec = *spec;
    let mut view = None;
    let handle: WindowHandle<Root> = gate
        .open("vulpine · voice strip", w, h, |window, cx| {
            let v = cx.new(|cx| {
                let mut v = ContourView::new(Variant::Dots, ground)
                    .with_tune(spec.tune)
                    .with_ink(rgb(0xff7a3d))
                    .with_feed(Feed::LevelOnly)
                    .with_dots(spec.dots)
                    .with_level(spec.look);
                v.freeze_at(&samples, at, cx);
                v
            });
            view = Some(v.clone());
            let stage = cx.new(|_| Housed {
                view: v,
                ground,
                pad,
                corner,
            });
            cx.new(|cx| Root::new(stage, window, cx))
        })
        .expect("the strip opens headless");
    (handle.into(), view.expect("the view"))
}

/// The sheet (run by name): the conversation strip's cost (`speech-strip-times.jsonl`: CPU draw p50 / p95 over 240
/// frames through the sentence, the redraw at rest, the frames asked at rest, the wakes a second while it moves) and
/// the LED face prototype "Trace" (the strip as the whole face of a 130-point LED stage, every reading, and the mic
/// off: the trace forgotten; the orb window's hex shutter is not drawn here).
#[test]
#[ignore = "the contour's stills and times: run by name"]
fn speech_strip_sheet() {
    use std::io::Write as _;
    let dir = sheet_dir("speech-strip-sheet");
    std::fs::create_dir_all(&dir).expect("the sheet folder");
    let mut gate = common::kit_headless();
    let page = rgb(0x0f1216);
    let band = Housing {
        size: STRIP.size,
        ground: page,
        pad: 0.0,
        corner: 0.0,
    };
    // The conversation strip at its box: 240 frames through the sentence, then at rest.
    let (window, view) = open_strip(&mut gate, &STRIP, Some(Spoken::Sentence), band);
    let mut draw_ms = Vec::new();
    for i in 0..240 {
        set_clock(&mut gate, &view, 0.3 + i as f64 / 60.0);
        let t = Instant::now();
        gate.draw(window).unwrap();
        draw_ms.push(t.elapsed().as_secs_f64() * 1e3);
        frames_asked(&mut gate, window);
    }
    let trace = gate.app().read_entity(&view, |v, _| v.trace().clone());
    let last = trace.samples().last().map_or(0.0, |p| p.t);
    set_clock(&mut gate, &view, last + 2.0);
    gate.draw(window).unwrap();
    frames_asked(&mut gate, window);
    let (mut rest_ms, mut asked) = (Vec::new(), 0);
    for _ in 0..60 {
        gate.app().update(|cx| view.update(cx, |_, cx| cx.notify()));
        let t = Instant::now();
        gate.draw(window).unwrap();
        rest_ms.push(t.elapsed().as_secs_f64() * 1e3);
        asked += frames_asked(&mut gate, window);
    }
    let (cols, ..) =
        vulpine_gpui_charts::contour::paint::board_grid(&STRIP.dots, STRIP.size.0, STRIP.size.1)
            .expect("a board");
    let column = STRIP.tune.span / cols as f64;
    let first = trace.samples().first().map_or(0.0, |p| p.t);
    let (mut t, mut steps) = (first, 0);
    while t < first + 1.0 {
        match trace.next_step(t, column) {
            Some(at) => {
                steps += 1;
                t = at + 0.0005;
            }
            None => t = trace.next_after(t).unwrap_or(f64::INFINITY),
        }
    }
    let shapes = vulpine_gpui_charts::chart::Chart::shapes(
        &ContourChart::new(trace.frame(last), Variant::Dots, rgb(0xff7a3d), page)
            .with_feed(Feed::LevelOnly)
            .with_dots(STRIP.dots)
            .with_level(STRIP.look),
        PaintMode::Flat,
        STRIP.size.0,
        STRIP.size.1,
    )
    .len();
    let (d50, d95) = p50_p95(&mut draw_ms);
    let (z50, z95) = p50_p95(&mut rest_ms);
    let line = format!(
        "{{\"strip\":\"conversation\",\"box\":[{},{}],\"columns\":{cols},\"frames\":240,\"draw_ms\":[{d50:.3},{d95:.3}],\"rest_redraw_ms\":[{z50:.3},{z95:.3}],\"frames_asked_at_rest\":{asked},\"shapes_sentence\":{shapes},\"wakes_first_second\":{steps}}}",
        STRIP.size.0, STRIP.size.1
    );
    eprintln!("{line}");
    let mut times =
        std::fs::File::create(dir.join("speech-strip-times.jsonl")).expect("the times file");
    writeln!(times, "{line}").expect("a times line");
    // The three forms at the conversation strip's box, every reading (the runners-up beside the pick).
    for form in LevelForm::ALL {
        let spec = StripSpec {
            look: LevelLook { form, ..STRIP.look },
            ..STRIP
        };
        for spoken in Spoken::ALL {
            let (window, _) = open_strip(&mut gate, &spec, Some(spoken), band);
            let shot = gate.capture(window).expect("capture");
            save(
                &dir,
                &format!("strip-{}-{}@2x.png", form.key(), spoken.key()),
                &shot,
            );
        }
    }
    // The LED face prototype: the strip is the face (a 130-point stage, its housing's corners, the LED face's own
    // 5-point LEDs, the whole board lit dim as an LED panel is), three seconds across.
    let side = 130.0;
    let face = StripSpec {
        tune: ContourTune {
            span: 3.0,
            ..ContourTune::DEFAULT
        },
        dots: vulpine_gpui_charts::contour::paint::DOTS,
        look: LevelLook {
            form: LevelForm::Mirrored,
            board: Board::Full,
            columns: ColumnOf::Mean,
        },
        ..STRIP
    };
    let black = rgb(0x050607);
    let mut states: Vec<(String, Option<Spoken>)> = Spoken::ALL
        .into_iter()
        .map(|s| (s.key().to_string(), Some(s)))
        .collect();
    states.push(("mic-off".into(), None));
    for (name, spoken) in states {
        let housing = Housing {
            size: (side, side),
            ground: black,
            pad: 8.0,
            corner: side * 0.24,
        };
        let (window, _) = open_strip(&mut gate, &face, spoken, housing);
        let shot = gate.capture(window).expect("capture");
        save(&dir, &format!("led-trace-{name}@2x.png"), &shot);
    }
}
