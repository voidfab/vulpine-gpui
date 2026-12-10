//! The listening glow through a dot screen: silence draws no dot, every dot sits on the screen inside its box, a
//! brighter cell draws a bigger dot, a louder voice heaps higher and wider, the heap runs through the palette, sparks
//! ride only a lit column and only with a seed, and the thinking beam gathers the dots.

use super::super::{BeamPose, Dress, Voice};
use super::*;

/// A composer's box, points.
const HOST: [f32; 2] = [440.0, 120.0];

fn voice(rise: f32) -> Voice {
    Voice {
        level: rise,
        rise,
        ..Voice::silent()
    }
}

fn aura(rise: f32) -> Aura {
    Aura::new(&voice(rise), &BeamPose::REST, &Dress::default(), HOST)
}

/// The thinking beam, gathered, in silence.
fn gathered() -> BeamPose {
    BeamPose {
        gather: 1.0,
        offset: 0.0,
        stretch: 0.0,
        held_level: super::super::Sweep::HELD,
        corner_follow: 1.0,
    }
}

fn beam() -> Aura {
    Aura::new(&Voice::silent(), &gathered(), &Dress::default(), HOST)
}

/// The hue of a straight colour, degrees (none for a grey).
fn hue(c: [f32; 4]) -> Option<f32> {
    let (r, g, b) = (c[0], c[1], c[2]);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    if d < 0.08 {
        return None;
    }
    let h = if max == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    Some(h * 60.0)
}

#[test]
fn a_dark_glow_draws_no_dot() {
    let dark = Aura::new(&Voice::silent(), &BeamPose::REST, &Dress::default(), HOST);
    assert!(dark.is_dark());
    assert!(
        dots(&dark, &Halftone::LED, None).is_empty(),
        "dots in silence"
    );
    assert!(
        dots(&dark, &Halftone::LED, Some(7)).is_empty(),
        "sparks in silence"
    );
}

#[test]
fn every_dot_sits_on_the_screen_inside_its_box() {
    let s = Halftone::LED;
    let xs: Vec<f32> = columns(HOST[0], s.pitch).collect();
    assert_eq!(xs.len(), (HOST[0] / s.pitch) as usize);
    let left = xs[0];
    let right = HOST[0] - xs[xs.len() - 1];
    assert!(
        (left - right).abs() < 1e-3,
        "the screen sits centred: {left} {right}"
    );
    let all = dots(&aura(0.8), &s, Some(3));
    assert!(all.len() > 40, "a loud glow draws a heap: {}", all.len());
    for d in &all {
        let [x, y] = d.center;
        assert!(
            xs.iter().any(|c| (c - x).abs() < 1e-3),
            "off the screen's columns: {d:?}"
        );
        let k = (HOST[1] - s.pitch / 2.0 - y) / s.pitch;
        assert!((k - k.round()).abs() < 1e-3, "off the screen's rows: {d:?}");
        assert!(
            x - d.radius >= 0.0 && x + d.radius <= HOST[0],
            "out of the box: {d:?}"
        );
        assert!(
            y - d.radius >= 0.0 && y + d.radius <= HOST[1],
            "out of the box: {d:?}"
        );
        assert!(d.radius > 0.0 && d.radius <= s.max_radius() + 1e-4, "{d:?}");
        assert!(d.color.iter().all(|v| (0.0..=1.0).contains(v)), "{d:?}");
    }
    // no two dots share a cell
    let mut cells: Vec<(i32, i32)> = all
        .iter()
        .map(|d| ((d.center[0] * 10.0) as i32, (d.center[1] * 10.0) as i32))
        .collect();
    cells.sort_unstable();
    cells.dedup();
    assert_eq!(cells.len(), all.len(), "two dots in one cell");
}

#[test]
fn a_brighter_cell_draws_a_bigger_dot() {
    let s = Halftone::LED;
    assert_eq!(s.radius(0.0), 0.0);
    assert_eq!(s.radius(s.floor * 0.99), 0.0, "under the floor: no dot");
    assert!(s.radius(s.floor) > 0.0, "at the floor: the smallest dot");
    assert!(
        (s.radius(1.0) - s.max_radius()).abs() < 1e-5,
        "full light: the biggest dot"
    );
    let mut last = 0.0;
    for n in 0..=100 {
        let r = s.radius(n as f32 / 100.0);
        assert!(r >= last, "the halftone shrank at {n}%: {r} after {last}");
        last = r;
    }
    // and on a real glow: a dot's size follows the glow's light at its centre
    let a = aura(0.7);
    let mut by_light: Vec<(f32, f32)> = dots(&a, &s, None)
        .iter()
        .map(|d| (s.light(a.shade(d.center)[3]), d.radius))
        .collect();
    by_light.sort_by(|p, q| p.0.total_cmp(&q.0));
    for pair in by_light.windows(2) {
        assert!(
            pair[1].1 >= pair[0].1 - 1e-5,
            "a brighter cell drew a smaller dot: {pair:?}"
        );
    }
}

#[test]
fn a_louder_voice_heaps_higher_and_wider() {
    let s = Halftone::LED;
    let heap = |rise: f32| {
        let d = dots(&aura(rise), &s, None);
        let top = d.iter().map(|d| d.center[1]).fold(HOST[1], f32::min);
        let width = d.iter().map(|d| d.center[0]).fold(f32::MIN, f32::max)
            - d.iter().map(|d| d.center[0]).fold(f32::MAX, f32::min);
        (d.len(), HOST[1] - top, width)
    };
    let quiet = heap(0.2);
    let loud = heap(0.9);
    assert!(
        quiet.0 > 0,
        "a quiet voice still lights a few dots: {quiet:?}"
    );
    assert!(loud.0 > quiet.0, "more dots: {quiet:?} then {loud:?}");
    assert!(loud.1 > quiet.1, "a higher heap: {quiet:?} then {loud:?}");
    assert!(loud.2 >= quiet.2, "no narrower: {quiet:?} then {loud:?}");
}

#[test]
fn the_heap_runs_through_the_palette() {
    let hues: Vec<f32> = dots(&aura(0.8), &Halftone::LED, None)
        .iter()
        .filter_map(|d| hue(d.color))
        .collect();
    assert!(hues.len() > 20, "coloured dots: {}", hues.len());
    // the widest gap round the colour wheel: a heap in one colour leaves a gap near 360
    let mut sorted = hues.clone();
    sorted.sort_by(f32::total_cmp);
    let mut gap = 360.0 - sorted[sorted.len() - 1] + sorted[0];
    for pair in sorted.windows(2) {
        gap = f32::max(gap, pair[1] - pair[0]);
    }
    assert!(
        360.0 - gap > 90.0,
        "the heap spans {} degrees of hue",
        360.0 - gap
    );
}

#[test]
fn sparks_ride_only_a_lit_column_and_only_with_a_seed() {
    let s = Halftone::LED;
    let a = aura(0.8);
    let still = dots(&a, &s, None);
    let lit_columns: Vec<i32> = still.iter().map(|d| d.center[0].round() as i32).collect();
    let mut sparked = 0;
    let mut differs = false;
    for seed in 0..8 {
        let moving = dots(&a, &s, Some(seed));
        assert!(moving.len() >= still.len(), "a seed took dots away");
        assert_eq!(
            &moving[..still.len()],
            &still[..],
            "the heap is drawn first, the sparks over it"
        );
        for d in &moving {
            if still.contains(d) {
                continue;
            }
            sparked += 1;
            assert!(
                lit_columns.contains(&(d.center[0].round() as i32)),
                "a spark over a dark column: {d:?}"
            );
            let top = still
                .iter()
                .filter(|o| (o.center[0] - d.center[0]).abs() < 1e-3)
                .map(|o| o.center[1])
                .fold(f32::MAX, f32::min);
            assert!(d.center[1] < top, "a spark inside the heap: {d:?}");
            assert!(
                top - d.center[1] <= f32::from(s.sparks) * s.pitch + 1e-3,
                "a spark flew too far: {d:?}"
            );
        }
        assert_eq!(
            moving,
            dots(&a, &s, Some(seed)),
            "the same seed draws the same sparks"
        );
        differs |= moving != dots(&a, &s, Some(seed + 100));
    }
    assert!(sparked > 0, "no spark in eight seeds");
    assert!(differs, "the sparks never change with the seed");
    let quiet = Halftone { sparks: 0, ..s };
    assert_eq!(
        dots(&a, &quiet, Some(5)),
        dots(&a, &quiet, None),
        "sparks: 0 draws none"
    );
}

#[test]
fn the_thinking_beam_gathers_the_dots() {
    let s = Halftone::LED;
    let spread = |d: &[Dot]| {
        d.iter().map(|d| d.center[0]).fold(f32::MIN, f32::max)
            - d.iter().map(|d| d.center[0]).fold(f32::MAX, f32::min)
    };
    let heard = dots(&aura(0.6), &s, None);
    let beam = beam();
    let thinking = dots(&beam, &s, None);
    assert!(!thinking.is_empty(), "the beam draws dots in silence");
    assert!(
        spread(&thinking) < spread(&heard),
        "the beam is no narrower than the voice: {} against {}",
        spread(&thinking),
        spread(&heard)
    );
}

/// A screen finer than two px would ask a quad per pixel; it is drawn at two.
#[test]
fn a_pitch_under_two_px_screens_at_two() {
    for pitch in [0.5_f32, 1.0, 0.0, -3.0, f32::NAN] {
        let s = Halftone {
            pitch,
            ..Halftone::LED
        };
        let p = s.pitch_for(HOST[0], HOST[1]);
        assert!(p >= MIN_PITCH, "{pitch}: drawn at {p}");
        let d = dots(&aura(0.8), &s, None);
        assert!(!d.is_empty(), "{pitch}: a fine screen still draws");
        let mut xs: Vec<f32> = d.iter().map(|d| d.center[0]).collect();
        xs.sort_by(f32::total_cmp);
        xs.dedup();
        for pair in xs.windows(2) {
            assert!(
                pair[1] - pair[0] >= MIN_PITCH - 1e-3,
                "{pitch}: columns {pair:?}"
            );
        }
    }
    assert_eq!(
        Halftone::LED.pitch_for(HOST[0], HOST[1]),
        Halftone::LED.pitch,
        "a usual screen keeps its pitch"
    );
}

/// A box of any size samples at most `MAX_CELLS` cells (a coarser pitch past it, the dots still apart), as the
/// dot-matrix pass caps its board.
#[test]
fn a_huge_box_keeps_its_cells_under_the_cap() {
    let host = [8000.0_f32, 4000.0];
    let s = Halftone {
        pitch: MIN_PITCH,
        ..Halftone::LED
    };
    let p = s.pitch_for(host[0], host[1]);
    let cells = (host[0] / p).floor() * (host[1] / p).floor();
    assert!(cells <= MAX_CELLS as f32, "{cells} cells at pitch {p}");
    let big = Aura::new(&voice(0.8), &BeamPose::REST, &Dress::default(), host);
    let d = dots(&big, &s, None);
    assert!(!d.is_empty() && d.len() <= MAX_CELLS, "{} dots", d.len());
    assert!(
        d.iter().all(|d| d.radius < 0.5 * p),
        "dots touch at pitch {p}"
    );
}

/// A host painting every frame keeps one buffer: `dots_into` refills it (cleared first) with what `dots`
/// returns, and never grows it past what it holds.
#[test]
fn dots_into_refills_a_kept_buffer() {
    let a = aura(0.8);
    let junk = Dot {
        center: [1.0, 1.0],
        radius: 9.0,
        color: [1.0; 4],
        square: true,
    };
    let mut buf = vec![junk; 4096];
    let room = buf.capacity();
    for seed in [None, Some(3), Some(4)] {
        dots_into(&a, &Halftone::LED, seed, &mut buf);
        assert!(!buf.is_empty(), "{seed:?}: nothing drawn");
        assert_eq!(buf, dots(&a, &Halftone::LED, seed), "{seed:?}");
    }
    assert_eq!(buf.capacity(), room, "the buffer was grown");
    let dark = Aura::new(&Voice::silent(), &BeamPose::REST, &Dress::default(), HOST);
    dots_into(&dark, &Halftone::LED, Some(1), &mut buf);
    assert!(buf.is_empty(), "a dark glow leaves dots behind");
}

/// The first and last x (every px, rows every 2 px) where `a` lights a pixel at all.
fn lit_across(a: &Aura) -> Option<[f32; 2]> {
    let [w, h] = a.params.host;
    let mut lit: Option<[f32; 2]> = None;
    for x in 0..w as usize {
        let x = x as f32 + 0.5;
        let any = (0..(h / 2.0) as usize).any(|k| a.shade([x, k as f32 * 2.0 + 1.0])[3] > 0.0);
        if any {
            lit = Some(lit.map_or([x, x], |[l, _]| [l, x]));
        }
    }
    lit
}

/// The dots sample only the columns the glow can light (`Aura::span`): it holds every lit pixel, and the
/// gathered beam's is well inside the box.
#[test]
fn the_glows_span_holds_every_lit_pixel_and_the_beam_is_narrower_than_its_box() {
    for (name, a) in [("quiet", aura(0.2)), ("loud", aura(0.8)), ("beam", beam())] {
        let [lo, hi] = a.span();
        assert!(
            0.0 <= lo && lo <= hi && hi <= HOST[0],
            "{name}: span {lo}..{hi}"
        );
        if let Some([l0, l1]) = lit_across(&a) {
            assert!(
                lo <= l0 && l1 <= hi,
                "{name}: lit {l0}..{l1} outside the span {lo}..{hi}"
            );
        }
    }
    let [lo, hi] = beam().span();
    assert!(
        hi - lo < HOST[0] * 0.9,
        "the beam's span {lo}..{hi} is the whole box"
    );
}

/// The fill is a share of the pitch under 1, so even a full fill leaves the dots apart.
#[test]
fn a_full_fill_still_keeps_the_dots_apart() {
    let s = Halftone {
        fill: 1.0,
        ..Halftone::LED
    };
    assert!(
        s.max_radius() < 0.5 * s.pitch,
        "dots touch: radius {} at pitch {}",
        s.max_radius(),
        s.pitch
    );
    assert!(s.max_radius() >= 0.45 * s.pitch, "{}", s.max_radius());
}

/// The screen's cost per frame on the CPU (the glow's shade at every lit cell, the sparks), into one kept buffer.
#[test]
#[ignore = "prints the screen's cost per frame: run by name, in release"]
fn paint_cost() {
    for host in [[440.0_f32, 140.0], [440.0, 600.0], [1280.0, 800.0]] {
        let scenes = [
            (
                "listening",
                Aura::new(&voice(0.8), &BeamPose::REST, &Dress::default(), host),
            ),
            (
                "thinking",
                Aura::new(&Voice::silent(), &gathered(), &Dress::default(), host),
            ),
        ];
        for (name, a) in scenes {
            for (look, screen) in [("led", Halftone::LED), ("pixels", Halftone::PIXELS)] {
                let mut buf = Vec::new();
                let frames = 300_u32;
                let started = std::time::Instant::now();
                for seed in 0..frames {
                    dots_into(&a, &screen, Some(seed), &mut buf);
                    std::hint::black_box(&buf);
                }
                let per = started.elapsed().as_secs_f64() * 1e6 / f64::from(frames);
                eprintln!(
                    "aura-dots paint-cost {}x{} {name} {look}: {per:.1} us a frame, {} dots, span {:?}",
                    host[0],
                    host[1],
                    buf.len(),
                    a.span()
                );
            }
        }
    }
}

/// Tuning (toward the reference film): the dots keep off the side rims, light like LEDs, may be square cells, and a
/// light-ordered scatter breaks the heap's edge.
#[test]
fn no_dot_sits_on_the_boxs_side_rims() {
    let s = Halftone {
        inset: 12.0,
        ..Halftone::LED
    };
    let all = dots(&aura(0.9), &s, Some(4));
    assert!(!all.is_empty());
    for d in &all {
        assert!(
            d.center[0] >= s.inset && d.center[0] <= HOST[0] - s.inset,
            "a dot on a side rim: {d:?}"
        );
    }
    let open = Halftone { inset: 0.0, ..s };
    let near_side = dots(&aura(0.9), &open, None)
        .iter()
        .filter(|d| d.center[0] < 12.0)
        .count();
    assert!(
        near_side > 0,
        "the glow lights its sides (the inset has work)"
    );
}

#[test]
fn a_vivid_screen_lights_its_dots_like_leds() {
    let soft = Halftone {
        vivid: 0.0,
        ..Halftone::LED
    };
    let led = Halftone {
        vivid: 1.0,
        ..Halftone::LED
    };
    let a = aura(0.7);
    let (s, l) = (dots(&a, &soft, None), dots(&a, &led, None));
    assert_eq!(s.len(), l.len(), "vivid changes colour, not where dots sit");
    let saturation = |c: [f32; 4]| {
        let max = c[0].max(c[1]).max(c[2]);
        let min = c[0].min(c[1]).min(c[2]);
        if max <= 0.0 {
            0.0
        } else {
            (max - min) / max
        }
    };
    for (a, b) in s.iter().zip(&l) {
        assert_eq!(a.center, b.center);
        assert_eq!(a.radius, b.radius, "vivid changes colour, not size");
        let peak = b.color[0].max(b.color[1]).max(b.color[2]);
        assert!(
            (peak - 1.0).abs() < 1e-4,
            "an LED dot at full brightness: {b:?}"
        );
        assert!(
            saturation(b.color) >= saturation(a.color) - 1e-4,
            "a vivid dot paler than its glow: {a:?} {b:?}"
        );
        if hue(a.color).is_some() {
            assert!(
                hue(b.color).is_some(),
                "a vivid dot lost its hue: {a:?} {b:?}"
            );
        }
    }
}

#[test]
fn a_square_screen_draws_square_cells() {
    let square = Halftone {
        square: true,
        ..Halftone::LED
    };
    let all = dots(&aura(0.8), &square, Some(2));
    assert!(!all.is_empty());
    assert!(
        all.iter().all(|d| d.square),
        "a round dot on a square screen"
    );
    assert!(dots(&aura(0.8), &Halftone::LED, Some(2))
        .iter()
        .all(|d| !d.square));
}

#[test]
fn a_dithered_screen_scatters_the_heap_by_its_light() {
    let a = aura(0.8);
    let plain = Halftone {
        dither: 0.0,
        sparks: 0,
        ..Halftone::LED
    };
    let scattered = Halftone {
        dither: 1.0,
        ..plain
    };
    let all = dots(&a, &plain, Some(9));
    let kept = dots(&a, &scattered, Some(9));
    assert!(kept.len() < all.len(), "a dithered screen lit every cell");
    assert!(
        kept.iter().all(|d| all.contains(d)),
        "a dithered cell that the plain screen does not light"
    );
    // a bright cell is kept far more often than a dim one
    let share = |lo: f32, hi: f32| {
        let cells: Vec<&Dot> = all
            .iter()
            .filter(|d| {
                let l = plain.light(a.shade(d.center)[3]);
                l >= lo && l < hi
            })
            .collect();
        let n = cells.iter().filter(|d| kept.contains(d)).count();
        (n as f32 / cells.len().max(1) as f32, cells.len())
    };
    let (dim, dim_n) = share(0.0, 0.35);
    let (bright, bright_n) = share(0.8, 1.01);
    assert!(
        dim_n > 10 && bright_n > 10,
        "too few cells to judge: {dim_n} dim, {bright_n} bright"
    );
    assert!(
        bright > dim + 0.3,
        "kept {bright} of the bright cells and {dim} of the dim"
    );
    assert_eq!(
        kept,
        dots(&a, &scattered, Some(9)),
        "the same seed, the same scatter"
    );
    assert_ne!(
        kept,
        dots(&a, &scattered, Some(10)),
        "the scatter never moves"
    );
}

/// Tuning: the pixel screen, the reference film's look: square cells, finer than the LEDs, lit like LEDs, kept off the
/// side rims, its heap's edge scattered by its light.
#[test]
fn the_pixel_screen_is_square_fine_bright_inset_and_scattered() {
    let s = Halftone::PIXELS;
    let a = aura(0.8);
    let all = dots(&a, &s, Some(5));
    assert!(all.len() > 40, "a loud glow draws a heap: {}", all.len());
    assert!(
        all.iter().all(|d| d.square),
        "a round dot on the pixel screen"
    );
    assert!(
        s.pitch < Halftone::LED.pitch,
        "no finer than the LEDs: {}",
        s.pitch
    );
    assert!(s.inset > 0.0, "nothing keeps the dots off the side rims");
    for d in &all {
        assert!(
            d.center[0] >= s.inset && d.center[0] <= HOST[0] - s.inset,
            "a dot on a side rim: {d:?}"
        );
        let peak = d.color[0].max(d.color[1]).max(d.color[2]);
        assert!(
            (peak - 1.0).abs() < 1e-3,
            "a dot under full brightness: {d:?}"
        );
    }
    let heap = dots(&a, &Halftone { sparks: 0, ..s }, Some(5));
    let plain = dots(
        &a,
        &Halftone {
            sparks: 0,
            dither: 0.0,
            ..s
        },
        Some(5),
    );
    assert!(
        heap.len() < plain.len(),
        "the heap's edge is not scattered: {} of {}",
        heap.len(),
        plain.len()
    );
}
