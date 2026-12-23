//! The shut hex shutter drawn on the GPU. A relaunch once showed a texture on the hexagons that nobody asked for; the shut blades should look as they did in the demos,
//! "so plain i guess". A shut blade is plain lit metal (its bevel and the orb's light on its rim), with no ordered
//! dither on it, whichever style sleeps under it, at any size and at any moment of a sleep.

use crate::alive_tests::{gpu, Gpu};
use crate::face::splitmix32;
use crate::render::{picture_with, shutter_picture, ShutterPass, StyleRenderer, PICTURE_FORMAT};
use crate::shutter::{ring_gone, seam_share, ShutterColors, CLOSE_S};
use crate::{
    find, sleeps_behind_shutter, FaceInputs, HexShutter, OrbFace, OrbStyle, ShutterLayout, CLASSIC,
    IRIS, STYLES,
};

/// The most a plain blade's interior moves between neighbouring pixels, levels of 255: a lit plate's bevel moves about
/// a level a pixel (0.00 measured); the ordered dither swapped whole tone steps, 16.5 to 17.6 on average.
const PLAIN: f64 = 3.0;

#[test]
fn mic_off_rest_resolves_stipple_at_a_small_size_and_retina() {
    let gpu = gpu();
    let pass = ShutterPass::new(&gpu.device, PICTURE_FORMAT);
    for side in [64, 128, 260] {
        let mut shutter = HexShutter::for_style(IRIS, false);
        let bare = shutter.frame(0., [side as f32; 2]);
        let hex = shutter_picture(&gpu.device, &gpu.queue, &pass, &bare.uniforms, (side, side));
        shutter.set_finish(crate::shutter::MicOffFinish::Hush);
        let frame = shutter.frame(0., [side as f32; 2]);
        let image = shutter_picture(
            &gpu.device,
            &gpu.queue,
            &pass,
            &frame.uniforms,
            (side, side),
        );
        let changed = image
            .as_chunks::<4>()
            .0
            .iter()
            .zip(hex.as_chunks::<4>().0)
            .filter(|(p, q)| p[1].abs_diff(q[1]) > 25)
            .count();
        assert!(
            changed > (side * side / 5) as usize,
            "the mic-off choice still draws hex"
        );
        let step = grain(&image, side, (side * 3 / 10, side * 3 / 10), side / 13);
        assert!(
            step > 9.,
            "the stippled moon is missing at {side}px: grain {step}"
        );
    }
}

#[test]
fn mic_off_rest_mark_has_landed_by_the_first_quarter_second() {
    use crate::shutter::MicOffFinish;
    let gpu = gpu();
    let pass = ShutterPass::new(&gpu.device, PICTURE_FORMAT);
    for finish in [MicOffFinish::Eclipse, MicOffFinish::Hush] {
        let mut shutter = HexShutter::for_style(IRIS, true);
        shutter.set_finish(finish);
        shutter.set_awake(false, 0., false);
        let mut draw = |t| {
            let frame = shutter.frame(t, [64.; 2]);
            shutter_picture(&gpu.device, &gpu.queue, &pass, &frame.uniforms, (64, 64))
        };
        let closing = draw(7. / 30.);
        let landed = draw(1.);
        for y in 23..41 {
            for x in 23..41 {
                let p = (y * 64 + x) * 4;
                assert_eq!(closing[p..p + 4], landed[p..p + 4], "{finish:?} at {x},{y}");
            }
        }
    }
}

#[test]
fn mic_off_rest_reduced_mid_close_matches_a_muted_relaunch() {
    let mut live = HexShutter::for_style(IRIS, true);
    live.set_awake(false, 0., false);
    assert!(!live.frame(0.2, [64.; 2]).settled);
    live.set_awake(false, 0.2, true);
    let stopped = live.frame(0.2, [64.; 2]);
    assert!(
        stopped.settled,
        "Reduce Motion did not park the in-flight close"
    );
    let launch = HexShutter::for_style(IRIS, false).frame(0., [64.; 2]);
    assert_eq!(stopped.uniforms, launch.uniforms);
}

/// The mean step between horizontal and vertical neighbours, in levels of 255 per channel, over the `2 * half + 1`
/// pixel square centred at `(cx, cy)` of a `side`-pixel square picture.
fn grain(rgba: &[u8], side: u32, (cx, cy): (u32, u32), half: u32) -> f64 {
    let px = |x: u32, y: u32| {
        let at = ((y * side + x) * 4) as usize;
        [rgba[at], rgba[at + 1], rgba[at + 2]]
    };
    let step = |a: [u8; 3], b: [u8; 3]| {
        a.iter()
            .zip(b)
            .map(|(p, q)| f64::from(p.abs_diff(q)))
            .sum::<f64>()
            / 3.0
    };
    let (mut sum, mut n) = (0.0, 0usize);
    for y in cy - half..=cy + half {
        for x in cx - half..=cx + half {
            sum += step(px(x, y), px(x + 1, y)) + step(px(x, y), px(x, y + 1));
            n += 2;
        }
    }
    sum / n as f64
}

/// The style's muted face with `shutter`'s frame at `now` drawn over it, as a host composes the two, on a `side`-pixel
/// target; and the frame's rings' progress.
fn drawn(
    gpu: &Gpu,
    style: &'static OrbStyle,
    shutter: &mut HexShutter,
    now: f64,
    side: u32,
) -> (Vec<u8>, f32) {
    let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, style);
    let pass = ShutterPass::new(&gpu.device, PICTURE_FORMAT);
    let inputs = FaceInputs {
        style,
        audio_enabled: false,
        reduced_motion: true,
        ..FaceInputs::default()
    };
    let res = [side as f32; 2];
    let face = OrbFace::new(&inputs, 0.0).step(&inputs, 0.0, res);
    let shut = shutter.frame(now, res);
    assert!(shut.draw, "{}: shutting, the pass draws", style.id);
    let picture = picture_with(
        &gpu.device,
        &gpu.queue,
        &renderer,
        &face.uniforms,
        Some((&pass, &shut.uniforms)),
        (side, side),
    );
    (picture, shut.uniforms.motion()[0])
}

/// The shut blades are plain: the centre blade's interior and its right-hand neighbour's are smooth metal, not a grid
/// of dither cells, for the Iris, the classic disc and a registry style alike (the defect seen, failing before the
/// change).
#[test]
fn the_shut_blades_are_plain_metal_not_a_dither() {
    const SIDE: u32 = 256;
    let gpu = gpu();
    let mut textured = Vec::new();
    for style in [IRIS, CLASSIC, find("dither").expect("Dither")] {
        let mut shutter = HexShutter::for_style(style, false);
        let (rgba, _) = drawn(&gpu, style, &mut shutter, 0.0, SIDE);
        let half_px = SIDE as f32 / 2.0;
        // The blade at axial (1, 0) sits one cell width (sqrt 3 x the cell's corner radius) right of the centre.
        let cell = ShutterLayout::for_style(style).cell();
        let right = (half_px + cell * 3f32.sqrt() * half_px).round() as u32;
        let centre = SIDE / 2;
        for (word, x) in [("centre", centre), ("next", right)] {
            let g = grain(&rgba, SIDE, (x, centre), 3);
            eprintln!("{} {word} blade: grain {g:.2}", style.id);
            if g > PLAIN {
                textured.push(format!("{} {word} ({g:.1})", style.id));
            }
        }
    }
    assert!(
        textured.is_empty(),
        "shut blades wearing a texture: {textured:?}"
    );
}

/// The same over the input space, seeded (the crate's `splitmix32`, so a failure replays): every style that sleeps
/// behind the shutter, at sizes from a small card to a large stage, at any moment of a sleep from the centre blade's
/// first appearance to rest. The centre blade's interior is measured wherever it is drawn large enough to hold a
/// window inside its bevel (a half-width of 45 % of the blade's inscribed radius, at least two pixels).
#[test]
fn the_blades_stay_plain_at_every_size_and_every_moment_of_a_sleep() {
    const CASES: usize = 40;
    const SIDES: [u32; 5] = [128, 200, 260, 384, 512];
    let gpu = gpu();
    let sleeping: Vec<&'static OrbStyle> = STYLES
        .iter()
        .copied()
        .filter(|s| sleeps_behind_shutter(s))
        .collect();
    let mut next = splitmix32(0x5c3);
    let mut textured = Vec::new();
    let mut measured = 0;
    for case in 0..CASES {
        let style = sleeping[(next() * sleeping.len() as f64) as usize];
        let side = SIDES[(next() * SIDES.len() as f64) as usize];
        // From 80 % of the close (the centre blade has begun to appear) to past its end (at rest).
        let t = CLOSE_S * (0.8 + 0.3 * next());
        let mut shutter = HexShutter::for_style(style, true);
        shutter.set_awake(false, 0.0, false);
        let (rgba, progress) = drawn(&gpu, style, &mut shutter, t, side);
        let layout = ShutterLayout::for_style(style);
        let gone = ring_gone(0, layout.rings_max(), progress, true);
        let blade = 1.0 - seam_share(layout.cell(), 2.0 / side as f32);
        let inscribed = layout.cell() * (1.0 - gone) * blade * 0.866 * side as f32 / 2.0;
        let half = (0.45 * inscribed).floor() as u32;
        if half < 2 {
            continue;
        }
        measured += 1;
        let g = grain(&rgba, side, (side / 2, side / 2), half);
        if g > PLAIN {
            textured.push(format!(
                "case {case}: {} at {side} px, {t:.3} s into the sleep ({g:.1})",
                style.id
            ));
        }
    }
    eprintln!("{measured} of {CASES} cases measured");
    assert!(measured >= CASES / 2, "too few cases measured: {measured}");
    assert!(
        textured.is_empty(),
        "blades wearing a texture: {textured:?}"
    );
}

/// The orb's clip is its stage's circle, the frame's inscribed circle (the Glyph's `.orb-face-stage`, border-radius
/// 50%). For every style that sleeps behind the shutter: while it closes and once it is shut, no pixel lies outside the
/// clip (beyond a pixel and a half of antialiasing), and shut, the shutter covers the whole clip (every pixel within
/// two pixels of its edge opaque), so no style's own face shows round it.
#[test]
fn the_mic_off_shutter_fills_the_clip_and_nothing_spills() {
    const SIDE: u32 = 192;
    let gpu = gpu();
    let half = f64::from(SIDE) / 2.0;
    let radius = |i: usize| {
        let (x, y) = (
            (i % SIDE as usize) as f64 + 0.5 - half,
            (i / SIDE as usize) as f64 + 0.5 - half,
        );
        (x * x + y * y).sqrt()
    };
    let mut wrong = Vec::new();
    for style in STYLES.iter().copied().filter(|s| sleeps_behind_shutter(s)) {
        let mut shutter = HexShutter::for_style(style, true);
        shutter.set_awake(false, 0.0, false);
        for now in [0.15, 0.3, 0.45, CLOSE_S + 0.2] {
            let (rgba, _) = drawn(&gpu, style, &mut shutter, now, SIDE);
            let px = rgba.as_chunks::<4>().0;
            let spill = (0..px.len())
                .filter(|i| px[*i][3] > 5 && radius(*i) > half + 1.5)
                .count();
            if spill > 0 {
                wrong.push(format!(
                    "{} at {now} s: {spill} px outside the clip",
                    style.id
                ));
            }
            if now > CLOSE_S {
                let bare = (0..px.len())
                    .filter(|i| radius(*i) < half - 2.0 && px[*i][3] < 250)
                    .count();
                if bare > 0 {
                    wrong.push(format!(
                        "{} shut: {bare} px of the clip not covered",
                        style.id
                    ));
                }
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "the mic-off shutter does not fill its clip: {wrong:?}"
    );
}

/// (His pick "Brighten the hex seams": keep the dark plate, lift the seam lines so mic-off reads at a glance from
/// across the room). On a 60 Hz 1080p screen the shut shutter read as a dark disc: the seams between the
/// blades were the backing plate, as dark as the blades (in `shutter-iris@260` the gap's centre is 12/255 against the
/// blades' 18/255, 0.94:1; the lit bevel beside it 1.3:1). Measured on the closed shutter at rest: the mean relative
/// luminance on the seams' centre lines (within 0.35 px of a cell boundary, inside the clip less two cells) against the
/// blades' flat interiors (deeper than a third of a cell), as a WCAG contrast ratio, clears [`SEAM_CONTRAST`] (the AA
/// floor for text) for every style that sleeps behind the shutter (the Iris, Classic and Storm, whose first colour is a
/// deep indigo, among them) at the Glyph's 260 px stage and at the small 128 px size.
const SEAM_CONTRAST: f64 = 4.5;

/// sRGB levels to WCAG relative luminance.
fn luminance(px: [u8; 4]) -> f64 {
    let lin = |c: u8| {
        let c = f64::from(c) / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(px[0]) + 0.7152 * lin(px[1]) + 0.0722 * lin(px[2])
}

/// A point's signed distance to the edge of its pointy-top hex cell of corner radius `size` (negative inside): the
/// fragment's `sh_round` then `sh_hex`, in f64.
fn cell_distance(p: [f64; 2], size: f64) -> f64 {
    let sq3 = 3f64.sqrt();
    let qf = (sq3 / 3.0 * p[0] - p[1] / 3.0) / size;
    let rf = (2.0 / 3.0 * p[1]) / size;
    let sf = -qf - rf;
    let (mut q, mut r, s) = (qf.round(), rf.round(), sf.round());
    let (dq, dr, ds) = ((q - qf).abs(), (r - rf).abs(), (s - sf).abs());
    if dq > dr && dq > ds {
        q = -r - s;
    } else if dr > ds {
        r = -q - s;
    }
    let l = [p[0] - size * sq3 * (q + r / 2.0), p[1] - size * 1.5 * r];
    let k = [-0.866_025_404, 0.5, 0.577_350_269];
    let inr = size * 0.866_025_404;
    let mut v = [l[1].abs(), l[0].abs()];
    let dot = (k[0] * v[0] + k[1] * v[1]).min(0.0);
    v = [v[0] - 2.0 * dot * k[0], v[1] - 2.0 * dot * k[1]];
    v = [v[0] - v[0].clamp(-k[2] * inr, k[2] * inr), v[1] - inr];
    (v[0] * v[0] + v[1] * v[1]).sqrt() * v[1].signum()
}

/// The seams' contrast against the blades on a closed shutter drawn at `side` px, and the two mean luminances.
fn seam_contrast(rgba: &[u8], side: u32, layout: ShutterLayout) -> (f64, f64, f64) {
    let px = rgba.as_chunks::<4>().0;
    let m = f64::from(side);
    let size = f64::from(layout.cell());
    let (mut seam, mut seams, mut plate, mut plates) = (0.0, 0usize, 0.0, 0usize);
    for (i, p) in px.iter().enumerate() {
        let (x, y) = (
            (i % side as usize) as f64 + 0.5,
            (i / side as usize) as f64 + 0.5,
        );
        let uv = [(2.0 * x - m) / m, (m - 2.0 * y) / m];
        if uv[0].hypot(uv[1]) > f64::from(layout.radius) - 2.0 * size {
            continue;
        }
        let d = cell_distance(uv, size);
        if d.abs() < 0.35 * 2.0 / m {
            seam += luminance(*p);
            seams += 1;
        } else if d < -size / 3.0 {
            plate += luminance(*p);
            plates += 1;
        }
    }
    assert!(
        seams > 50 && plates > 50,
        "{seams} seam px, {plates} plate px"
    );
    let (seam, plate) = (seam / seams as f64, plate / plates as f64);
    ((seam + 0.05) / (plate + 0.05), seam, plate)
}

#[test]
fn the_shut_seams_read_against_the_plate() {
    let gpu = gpu();
    let sleeping: Vec<&'static OrbStyle> = STYLES
        .iter()
        .copied()
        .filter(|s| sleeps_behind_shutter(s))
        .collect();
    for named in ["Iris", "Classic", "Storm"] {
        assert!(sleeping.iter().any(|s| s.name == named), "{named}");
    }
    let mut dim = Vec::new();
    for style in sleeping {
        for side in [260, 128] {
            let mut shutter = HexShutter::for_style(style, false);
            let (rgba, _) = drawn(&gpu, style, &mut shutter, 0.0, side);
            let (contrast, seam, plate) =
                seam_contrast(&rgba, side, ShutterLayout::for_style(style));
            eprintln!(
                "{} at {side} px: seams {seam:.4}, blades {plate:.4}, contrast {contrast:.2}:1",
                style.id
            );
            if contrast < SEAM_CONTRAST {
                dim.push(format!("{} at {side} px: {contrast:.2}:1", style.id));
            }
        }
    }
    assert!(
        dim.is_empty(),
        "shut seams under {SEAM_CONTRAST}:1 against the blades: {dim:?}"
    );
}

/// The LED faces' stages are rounded squares, not circles: the Glyph's `.scanner-face` (a 24 % corner) and the Bar's
/// `.scanner-led` (7 %). The lights are the hosts' accents' kind: a pure red, an orange, a deep indigo and white.
/// Corner shares, as CSS `border-radius` per cent over 100.
const SQUARE_CORNERS: [f32; 2] = [0.24, 0.07];
const SQUARE_LIGHTS: [[f32; 3]; 4] = [
    [1.0, 0.0, 0.0],
    [1.0, 0.478, 0.102],
    [0.17, 0.11, 0.42],
    [1.0, 0.96, 0.9],
];

/// A pixel centre's signed distance, pixels, to the edge of a `side`-pixel square stage whose corner radius is
/// `share` of its side (negative inside): the clip the page gives the face (`border-radius`, `overflow: hidden`).
fn stage_distance(i: usize, side: u32, share: f32) -> f64 {
    let half = f64::from(side) / 2.0;
    let corner = f64::from(share.min(0.5)) * f64::from(side);
    let (x, y) = (
        (i % side as usize) as f64 + 0.5 - half,
        (i / side as usize) as f64 + 0.5 - half,
    );
    let (qx, qy) = (x.abs() - (half - corner), y.abs() - (half - corner));
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - corner
}

/// The shutter alone (the LED faces' surface holds only the shutter) for `layout` lit by `light`, at `now` of a sleep
/// begun at 0 (or shut at rest when `now` is past its end), on a `side`-pixel target.
fn alone(gpu: &Gpu, layout: ShutterLayout, light: [f32; 3], now: f64, side: u32) -> Vec<u8> {
    let pass = ShutterPass::new(&gpu.device, PICTURE_FORMAT);
    let mut shutter = HexShutter::new(layout, ShutterColors::lit_by(light), true);
    shutter.set_awake(false, 0.0, false);
    let frame = shutter.frame(now, [side as f32; 2]);
    assert!(frame.draw, "a sleeping shutter draws");
    shutter_picture(
        &gpu.device,
        &gpu.queue,
        &pass,
        &frame.uniforms,
        (side, side),
    )
}

/// For every LED stage and light: while the shutter closes and once it is shut, no pixel lies outside the rounded
/// square (beyond a pixel and a half of antialiasing), and shut, it covers the whole stage, its corners included
/// (every pixel two pixels or more inside the edge opaque), so neither the speaker under it nor the page shows.
#[test]
fn the_led_shutter_fills_its_rounded_square_and_nothing_spills() {
    const SIDE: u32 = 192;
    let gpu = gpu();
    let mut wrong = Vec::new();
    for share in SQUARE_CORNERS {
        let layout = ShutterLayout::rounded_square(share);
        for light in SQUARE_LIGHTS {
            for now in [0.15, 0.3, 0.45, CLOSE_S + 0.2] {
                let rgba = alone(&gpu, layout, light, now, SIDE);
                let px = rgba.as_chunks::<4>().0;
                let spill = (0..px.len())
                    .filter(|i| px[*i][3] > 5 && stage_distance(*i, SIDE, share) > 1.5)
                    .count();
                if spill > 0 {
                    wrong.push(format!(
                        "{share} {light:?} at {now} s: {spill} px outside the stage"
                    ));
                }
                if now > CLOSE_S {
                    let bare = (0..px.len())
                        .filter(|i| stage_distance(*i, SIDE, share) < -2.0 && px[*i][3] < 250)
                        .count();
                    if bare > 0 {
                        wrong.push(format!(
                            "{share} {light:?} shut: {bare} px of the stage not covered"
                        ));
                    }
                }
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "the LED shutter does not fill its stage: {wrong:?}"
    );
}

/// The LED shutter keeps the orbs' seam floor: shut, its lit seams read against its blades at
/// [`SEAM_CONTRAST`] or more, whatever the light (a deep indigo included), at the Glyph's 260 px stage and at 128.
#[test]
fn the_led_shutters_seams_read_against_the_plate() {
    let gpu = gpu();
    let mut dim = Vec::new();
    for share in SQUARE_CORNERS {
        let layout = ShutterLayout::rounded_square(share);
        for light in SQUARE_LIGHTS {
            for side in [260, 128] {
                let rgba = alone(&gpu, layout, light, CLOSE_S + 0.2, side);
                let (contrast, ..) = seam_contrast(&rgba, side, layout);
                if contrast < SEAM_CONTRAST {
                    dim.push(format!("{share} {light:?} at {side} px: {contrast:.2}:1"));
                }
            }
        }
    }
    assert!(dim.is_empty(), "LED seams under {SEAM_CONTRAST}:1: {dim:?}");
}
