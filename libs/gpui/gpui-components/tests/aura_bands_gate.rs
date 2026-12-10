//! The listening glow follows the voices' real spectrum, both ways, drawn headless on Metal.
//!
//! - **The reply's bands light their lobes.** A played reading whose spectrum is lit in one band only (the band tap's
//!   16 bins, as a `speak-bands` line carries them) lights the lobes on that band and leaves the others resting; the
//!   glow (no band centres) wobbles every band on the loudness instead (the control).
//! - **The mic's bands, over a floor each.** A fan that sits in the lows is taken out of the lows alone (its floors start
//!   at 0 and creep up to it): a voice over it lights the mids and not the lows; without the floor per band the fan's
//!   band lights (the control).
//! - **The user's syllables pulse the glow.** With the pulse on, a syllable rising out of a held vowel on the mic swells
//!   the glow as a reply's does; never under Reduce Motion; spent to exact rest, then no frame.
//! - **No flash, both ways.** A full pulse on lobes the real spectrum raised to their full height (the listening
//!   palette and the speaking one, dark and light, quiet to full) moves no pixel's luminance by WCAG 2.3.1's flash,
//!   with the margin.

#[path = "support/headless.rs"]
mod support;

use image::RgbaImage;
use vulpine_gpui_components::aura::{self, AuraView};
use vulpine_gpui_components::gpui::{
    div, rgb, AnyWindowHandle, AppContext, Context, Entity, IntoElement, ParentElement, Render,
    Styled, Window, WindowHandle,
};
use vulpine_gpui_components::gpui_component::Root;
use vulpine_gpui_gate::gate::Headless;
use vulpine_gpui_looks::aura::{Aura, BeamPose, Colorway, Dress, Kind};
use vulpine_gpui_motion::{
    onsets::{Onsets, Pulses},
    voice_env::{band_of_hz, Driver, Levels, BAND_COUNT, LOBES},
};

const GROUND: u32 = 0x0011_1111;
const SIZE: (f32, f32) = (440.0, 300.0);
/// The meter's hop: a reading 30 times a second.
const DT: f64 = 1.0 / 30.0;

struct Stage {
    glow: Entity<AuraView>,
}

impl Render for Stage {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().bg(rgb(GROUND)).child(self.glow.clone())
    }
}

/// A glow made by `build` from a plain one on the manual clock.
fn open(
    gate: &mut Headless,
    build: impl FnOnce(AuraView) -> AuraView,
) -> (AnyWindowHandle, Entity<AuraView>) {
    let mut glow = None;
    let handle: WindowHandle<Root> = gate
        .open("vulpine · aura bands", SIZE.0, SIZE.1, |window, cx| {
            let g = cx.new(|_| build(AuraView::new(Dress::default()).with_manual_clock()));
            glow = Some(g.clone());
            let stage = cx.new(|_| Stage { glow: g });
            cx.new(|cx| Root::new(stage, window, cx))
        })
        .expect("the glow opens headless");
    (handle.into(), glow.expect("the glow"))
}

fn frames_asked(gate: &mut Headless, window: AnyWindowHandle) -> usize {
    gate.app()
        .update_window(window, |_, window, cx| window.simulate_next_frame(cx))
        .expect("the window")
}

/// One reading `DT` later (`touch` gives it), drawn; the frames the draw asked for.
fn reading(
    gate: &mut Headless,
    window: AnyWindowHandle,
    glow: &Entity<AuraView>,
    touch: impl FnOnce(&mut AuraView, &mut Context<AuraView>),
) -> usize {
    gate.app().update(|cx| {
        glow.update(cx, |g, cx| {
            touch(g, cx);
            g.advance(DT, cx);
        })
    });
    gate.draw(window).expect("draws");
    frames_asked(gate, window)
}

/// The band tap's 16 centres (log-spaced, 80 Hz to 5 kHz).
fn centres() -> Vec<f32> {
    (0..16)
        .map(|i| 80.0 * (5_000.0f32 / 80.0).powf((i as f32 + 0.5) / 16.0))
        .collect()
}

/// A tap reading lit only in lobe band `band` (at `value`).
fn only(band: usize, value: f32) -> Vec<f32> {
    centres()
        .iter()
        .map(|hz| if band_of_hz(*hz) == band { value } else { 0.0 })
        .collect()
}

fn lobe_bands(gate: &mut Headless, glow: &Entity<AuraView>) -> [f32; BAND_COUNT] {
    gate.app().update(|cx| glow.read(cx).lobe_bands())
}

fn at_rest(gate: &mut Headless, glow: &Entity<AuraView>) -> bool {
    gate.app().update(|cx| glow.read(cx).at_rest())
}

#[test]
fn the_reply_s_bands_light_their_lobes() {
    for band in [0usize, 2, 4] {
        let mut gate = support::headless();
        let (window, glow) = open(&mut gate, |v| v.with_band_centres(&centres()));
        frames_asked(&mut gate, window);
        let bins = only(band, 0.8);
        for _ in 0..15 {
            reading(&mut gate, window, &glow, |g, cx| {
                g.speak(Some(0.06), cx);
                g.speak_spectrum(Some(&bins), cx);
            });
        }
        let lit = lobe_bands(&mut gate, &glow);
        for (b, v) in lit.iter().enumerate() {
            if b == band {
                assert!(
                    *v > 0.9,
                    "the reply lit in band {band}: its band reads {v} ({lit:?})"
                );
            } else {
                assert!(
                    *v < 0.05,
                    "the reply lit in band {band}: band {b} reads {v} ({lit:?})"
                );
            }
        }
        // the reply ends: exact rest, then no frame
        let mut draws = 0;
        while !at_rest(&mut gate, &glow) {
            reading(&mut gate, window, &glow, |g, cx| {
                g.speak(None, cx);
                g.speak_spectrum(None, cx);
            });
            draws += 1;
            assert!(draws < 30 * 8, "never rested after the reply");
        }
        let resting: usize = (0..3)
            .map(|_| reading(&mut gate, window, &glow, |_, _| {}))
            .sum();
        assert_eq!(resting, 0, "frames asked at rest");
    }
    // the control: the glow (no band centres) wobbles every band on the loudness
    let mut gate = support::headless();
    let (window, glow) = open(&mut gate, |v| v);
    frames_asked(&mut gate, window);
    let bins = only(2, 0.8);
    let mut most = [0.0f32; BAND_COUNT];
    for _ in 0..15 {
        reading(&mut gate, window, &glow, |g, cx| {
            g.speak(Some(0.06), cx);
            g.speak_spectrum(Some(&bins), cx);
        });
        for (m, b) in most.iter_mut().zip(lobe_bands(&mut gate, &glow)) {
            *m = m.max(b);
        }
    }
    assert!(
        most.iter().all(|b| *b > 0.3),
        "the control: the loudness's wobble lights every band ({most:?})"
    );
}

/// A fan in the lows, read 30 times a second: the lows' bins at 0.5 with a little flutter, everything else dark, and
/// its RMS (the fan).
fn fan(k: usize) -> (f32, Vec<f32>) {
    let t = k as f32 / 30.0;
    let flutter = 1.0 + 0.02 * (t * 37.0).sin() + 0.01 * (t * 91.0 + 1.3).sin();
    let bins = only(0, 0.5).into_iter().map(|v| v * flutter).collect();
    (0.02 * flutter, bins)
}

#[test]
fn the_mic_s_bands_light_their_lobes_over_a_floor_per_band() {
    for floored in [true, false] {
        let mut gate = support::headless();
        let (window, glow) = open(&mut gate, |v| {
            let v = v.with_band_centres(&centres());
            if floored {
                v.with_noise_floor()
            } else {
                v
            }
        });
        frames_asked(&mut gate, window);
        // thirty seconds of the fan alone (its floors start at 0 and creep up to it)
        let mut asked = 0;
        for k in 0..30 * 30 {
            let (rms, bins) = fan(k);
            asked += reading(&mut gate, window, &glow, |g, cx| {
                g.hear(rms, cx);
                g.hear_spectrum(Some(&bins), cx);
            });
        }
        if floored {
            assert_eq!(asked, 0, "a fan over the floors asks frames");
        }
        // a voice in the mids over the fan, half a second
        let voice = only(2, 0.8);
        for k in 0..15 {
            let (rms, bins) = fan(30 * 30 + k);
            let both: Vec<f32> = bins.iter().zip(&voice).map(|(f, v)| f.max(*v)).collect();
            reading(&mut gate, window, &glow, |g, cx| {
                g.hear(rms + 0.05, cx);
                g.hear_spectrum(Some(&both), cx);
            });
        }
        let lit = lobe_bands(&mut gate, &glow);
        assert!(
            lit[2] > 0.9,
            "the voice lights the mids (floored {floored}): {lit:?}"
        );
        if floored {
            assert!(
                lit[0] < 0.1,
                "the fan's band stays dark over its floor: {lit:?}"
            );
        } else {
            assert!(
                lit[0] > 0.4,
                "the control: with no floor the fan's band lights ({lit:?})"
            );
        }
    }
}

/// Two shots' pixels that differ by more than four 8-bit steps (two headless windows' noise), and the worst.
fn differ(a: &RgbaImage, b: &RgbaImage) -> (usize, u8) {
    let mut n = 0;
    let mut worst = 0u8;
    for (p, q) in a.pixels().zip(b.pixels()) {
        let d = (0..3).map(|k| p.0[k].abs_diff(q.0[k])).max().unwrap_or(0);
        n += usize::from(d > 4);
        worst = worst.max(d);
    }
    (n, worst)
}

/// The user's own syllables, read off the mic's bands, pulse the glow while it listens, as a reply's do while it
/// speaks: a glow with the pulse beside one without, the same mic into both: equal on a held vowel, different on the
/// syllable that rises out of it, equal again once the pulse is spent; never under Reduce Motion; exact rest after.
#[test]
fn the_user_s_syllables_pulse_the_glow_while_listening() {
    for reduced in [false, true] {
        let mut gate = support::headless();
        let build = |pulse: bool| {
            move |v: AuraView| {
                let v = v
                    .with_band_centres(&centres())
                    .with_noise_floor()
                    .with_reduced_motion(reduced);
                if pulse {
                    v.with_pulse(Onsets::with_centres(&centres()))
                } else {
                    v
                }
            }
        };
        let (pw, pulsed) = open(&mut gate, build(true));
        let (bw, plain) = open(&mut gate, build(false));
        frames_asked(&mut gate, pw);
        frames_asked(&mut gate, bw);
        let held = [0.35f32; 16];
        let syllable = [0.8f32; 16];
        let both = |gate: &mut Headless, bins: &[f32], loudness: f32| {
            reading(gate, pw, &pulsed, |g, cx| {
                g.hear(loudness, cx);
                g.hear_spectrum(Some(bins), cx);
            });
            reading(gate, bw, &plain, |g, cx| {
                g.hear(loudness, cx);
                g.hear_spectrum(Some(bins), cx);
            });
        };
        // a quiet room first (the loudness's floor seeds from it), then the user's held vowel
        both(&mut gate, &[0.0f32; 16], 0.0);
        for _ in 0..45 {
            both(&mut gate, &held, 0.06);
        }
        let quiet = gate.app().update(|cx| pulsed.read(cx).pulses());
        assert_eq!(
            quiet,
            Pulses::REST,
            "a held vowel: no pulse (reduced {reduced})"
        );
        both(&mut gate, &syllable, 0.06);
        let pulse = gate.app().update(|cx| pulsed.read(cx).pulses());
        let (n, worst) = differ(
            &gate.capture(pw).expect("captures"),
            &gate.capture(bw).expect("captures"),
        );
        eprintln!("aura mic pulse onset (reduced {reduced}): {pulse:?}, {n} px over the noise, worst {worst}");
        if reduced {
            assert_eq!(pulse, Pulses::REST, "Reduce Motion: no pulse");
            assert!(
                worst <= 4,
                "Reduce Motion: the same picture ({n} px, worst {worst})"
            );
        } else {
            assert!(pulse.max() > 0.5, "the syllable fires: {pulse:?}");
            assert!(
                n > 2_000 && worst > 8,
                "the syllable swells the glow ({n} px, worst {worst})"
            );
        }
        for _ in 0..45 {
            both(&mut gate, &syllable, 0.06);
        }
        let spent = gate.app().update(|cx| pulsed.read(cx).pulses());
        assert_eq!(
            spent,
            Pulses::REST,
            "the pulse is spent (reduced {reduced})"
        );
        // the user stops: the mic's last reading, then nothing; exact rest, no frame
        let mut draws = 0;
        while !at_rest(&mut gate, &pulsed) {
            reading(&mut gate, pw, &pulsed, |g, cx| {
                g.hear(0.0, cx);
                g.hear_spectrum(None, cx);
            });
            draws += 1;
            assert!(draws < 30 * 8, "never rested (reduced {reduced})");
        }
        let resting: usize = (0..3)
            .map(|_| reading(&mut gate, pw, &pulsed, |_, _| {}))
            .sum();
        assert_eq!(resting, 0, "frames asked at rest (reduced {reduced})");
    }
}

/// The bound, kept for both paths: the most a full pulse may move a pixel's relative luminance (WCAG 2.3.1's flash is
/// 0.1).
const FLASH_BOUND: f32 = 0.085;

fn luminance([r, g, b]: [f32; 3]) -> f32 {
    let lin = |c: f32| {
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b)
}

/// A full pulse on lobes the real spectrum raised (every band at full, then one band at a time: the tallest lobes the
/// driver makes, 1.3 of their size, where the bound was read on lobes at 1.0) is no flash, listening (Ocean) and
/// speaking (Sunset), dark and light, at a quiet, a speaking, a loud and a full rise.
#[test]
fn a_pulse_on_spectrum_lobes_is_no_flash() {
    let style = |dark: bool, mix: f32| Dress {
        kind: Kind::Standard,
        dark,
        palette: Colorway::Ocean,
        second: Colorway::Sunset,
        mix,
        corner_radius: 14.0,
        ..Dress::default()
    };
    let shapes: Vec<[f32; BAND_COUNT]> = std::iter::once([1.0; BAND_COUNT])
        .chain((0..BAND_COUNT).map(|b| std::array::from_fn(|i| if i == b { 1.0 } else { 0.0 })))
        .collect();
    let mut worst_of_all = 0.0f32;
    for shape in &shapes {
        let mut driver = Driver::default();
        driver.config.flow = 0.0;
        let mut frame = driver.step(1.0 / 60.0, Levels::SILENCE);
        for _ in 0..60 {
            frame = driver.step(
                1.0 / 60.0,
                Levels {
                    loudness: 0.1,
                    bands: Some(*shape),
                },
            );
        }
        // (each lit band at full, so the lobes on it stand at their tallest, 1.3 of their size)
        for (b, lit) in shape.iter().enumerate() {
            if *lit > 0.0 {
                assert!(
                    frame.bands[b] > 0.95,
                    "the spectrum raised band {b}: {:?}",
                    frame.bands
                );
            }
        }
        let _ = LOBES;
        for (dark, mix) in [(true, 0.0), (true, 1.0), (false, 0.0), (false, 1.0)] {
            let style = style(dark, mix);
            let g = if dark {
                [0x11 as f32 / 255.0; 3]
            } else {
                [0xf4 as f32 / 255.0; 3]
            };
            for rise in [0.3f32, 0.6, 0.9, 1.0] {
                let voice = vulpine_gpui_looks::aura::Voice {
                    level: rise,
                    rise,
                    ..aura::voice_of(&frame)
                };
                let calm = Aura::new(&voice, &BeamPose::REST, &style, [SIZE.0, SIZE.1]);
                let pulsed = aura::pulse_voice(voice, Pulses::from_array([1.0; 3]));
                let swollen = Aura::new(&pulsed, &BeamPose::REST, &style, [SIZE.0, SIZE.1]);
                let reach = calm.reach().max(swollen.reach());
                let mut worst = 0.0f32;
                for y in ((SIZE.1 - reach).max(0.0) as u32)..SIZE.1 as u32 {
                    for x in 0..SIZE.0 as u32 {
                        let q = [x as f32 + 0.5, y as f32 + 0.5];
                        let over = |c: [f32; 4]| {
                            [0, 1, 2].map(|k| (c[k] + g[k] * (1.0 - c[3])).clamp(0.0, 1.0))
                        };
                        let d = (luminance(over(swollen.shade(q)))
                            - luminance(over(calm.shade(q))))
                        .abs();
                        worst = worst.max(d);
                    }
                }
                worst_of_all = worst_of_all.max(worst);
                assert!(
                    worst < FLASH_BOUND,
                    "a full pulse on {shape:?} lobes (dark {dark}, mix {mix}, rise {rise}) is near a flash: {worst}"
                );
            }
        }
    }
    eprintln!("aura spectrum pulse: the worst luminance change over every shape, palette and rise {worst_of_all:.4}");
}

/// Of, G1: no more than three luminance swings of [`FLASH_BOUND`] or more in any second (WCAG 2.3.1 counts flashes a
/// second) on an adversarial spectrum: readings 30 a second alternating between a voice's lows and its hiss alone,
/// through what the window draws (the onset detector on the 16 bins, the five bands' follower, the pulse on the lobes),
/// with Pulse on and off, listening and speaking, dark and light. Each sampled pixel's swings are counted from the
/// extreme of its current trend: a swing is a reversal of at least the bound (a glow rising once is no swing). The
/// follower (50 ms up, 230 ms down) smooths the alternation; the control (the follower made instant and the voice
/// itself cut on every other reading) swings many times a second, so the count can fail. Swapping the bands alone moves
/// no pixel by the bound even with an instant follower: the lobes' 0.6 to 1.3 of their height stays under it.
#[test]
fn alternating_bands_make_no_more_than_three_swings_a_second() {
    const READ: f32 = 1.0 / 30.0;
    const DRAW: f32 = 1.0 / 60.0;
    const SECONDS: f32 = 3.0;
    let centres = centres();
    let lows = only(0, 0.8);
    let hiss = only(4, 0.8);
    let style = |dark: bool, mix: f32| Dress {
        kind: Kind::Standard,
        dark,
        palette: Colorway::Ocean,
        second: Colorway::Sunset,
        mix,
        corner_radius: 14.0,
        ..Dress::default()
    };
    let points: Vec<[f32; 2]> = (0..SIZE.1 as u32)
        .step_by(6)
        .flat_map(|y| {
            (0..SIZE.0 as u32)
                .step_by(6)
                .map(move |x| [x as f32 + 0.5, y as f32 + 0.5])
        })
        .collect();
    let mut most = 0usize;
    for (pulse, instant) in [(true, false), (false, false), (true, true)] {
        for (dark, mix) in [(true, 0.0), (true, 1.0), (false, 0.0), (false, 1.0)] {
            let style = style(dark, mix);
            let g = if dark {
                [0x11 as f32 / 255.0; 3]
            } else {
                [0xf4 as f32 / 255.0; 3]
            };
            let mut driver = Driver::default();
            driver.config.flow = 0.0;
            driver.config.hue_range = 0.0;
            if instant {
                driver.config.attack = 0.001;
                driver.config.release = 0.001;
            }
            let mut onsets = Onsets::with_centres(&centres);
            let mut since_read = READ;
            let mut reading = 0usize;
            let mut bands = None;
            // each pixel: the extreme of its current trend, the trend (0 before the first), and the times of its swings
            let mut extreme = vec![f32::NAN; points.len()];
            let mut trend = vec![0i8; points.len()];
            let mut swings: Vec<Vec<f32>> = vec![Vec::new(); points.len()];
            let frames = (SECONDS / DRAW) as usize;
            for frame in 0..frames {
                let t = frame as f32 * DRAW;
                if since_read >= READ - 1e-4 {
                    let bins = if reading.is_multiple_of(2) {
                        &lows
                    } else {
                        &hiss
                    };
                    onsets.push(bins, READ);
                    bands = Some(vulpine_gpui_motion::voice_env::group_bands(bins, &centres));
                    reading += 1;
                    since_read = 0.0;
                }
                let frame_out = driver.step(
                    DRAW,
                    Levels {
                        loudness: if instant && reading.is_multiple_of(2) {
                            0.0
                        } else {
                            0.08
                        },
                        bands,
                    },
                );
                let pulses = if pulse {
                    onsets.after(since_read)
                } else {
                    Pulses::REST
                };
                since_read += DRAW;
                let voice = aura::pulse_voice(aura::voice_of(&frame_out), pulses);
                let look = Aura::new(&voice, &BeamPose::REST, &style, [SIZE.0, SIZE.1]);
                for (i, q) in points.iter().enumerate() {
                    let c = look.shade(*q);
                    let l =
                        luminance([0, 1, 2].map(|k| (c[k] + g[k] * (1.0 - c[3])).clamp(0.0, 1.0)));
                    if extreme[i].is_nan() {
                        extreme[i] = l;
                    }
                    let (e, d) = (extreme[i], trend[i]);
                    let (rose, fell) = (l - e >= FLASH_BOUND, e - l >= FLASH_BOUND);
                    if (d == 1 && l > e) || (d == -1 && l < e) {
                        extreme[i] = l;
                    } else if (d >= 0 && fell) || (d <= 0 && rose) {
                        if d != 0 {
                            swings[i].push(t);
                        }
                        trend[i] = if rose { 1 } else { -1 };
                        extreme[i] = l;
                    }
                }
            }
            // the most swings any pixel makes inside any one second
            let worst = swings
                .iter()
                .map(|s| {
                    s.iter()
                        .map(|from| {
                            s.iter()
                                .filter(|t| **t >= *from && **t < *from + 1.0)
                                .count()
                        })
                        .max()
                        .unwrap_or(0)
                })
                .max()
                .unwrap_or(0);
            eprintln!(
                "aura alternating bands (pulse {pulse}, instant follower {instant}, dark {dark}, mix {mix}): at most \
                 {worst} swings over {FLASH_BOUND} in a second, {reading} readings"
            );
            if instant {
                // the control: a pixel swings many times a second, so the count can fail (dark: the glow is light)
                assert!(
                    !dark || worst > 3,
                    "the control: an instant follower should flash ({worst} swings, mix {mix})"
                );
                continue;
            }
            most = most.max(worst);
            assert!(
                worst <= 3,
                "alternating bands swing a pixel {worst} times in a second (pulse {pulse}, dark {dark}, mix {mix})"
            );
        }
    }
    eprintln!("aura alternating bands: the most swings in any second {most}");
}
