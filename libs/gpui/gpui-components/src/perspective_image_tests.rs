//! Perspective images in a headless window (the native gate's Metal renderer, scale 2), a picture pixel a device pixel
//! unless a test tips it:
//!
//! - level 0 is the picture, byte for byte, and makes no soft level;
//! - levels 1 and 2 are the CPU's copies ([`Softness::copies`]) within 2 levels of 8 bits;
//! - a level gliding from 0 to 2, and a soft picture sliding an eighth of a pixel at a time, never pop;
//! - the strips lie where the tilt's own do, and draw close to the quad;
//! - in a rounded box it keeps the box's corners, as GPUI's own fill does; a clip that cuts nothing is not worked out;
//! - a picture's bytes are what the module says, and leave with it.

use std::sync::Arc;

use gpui::{
    div, px, rgb, AnyWindowHandle, AppContext, Context, IntoElement, ParentElement, Render,
    RenderImage, Styled, Window, WindowHandle,
};
use image::RgbaImage;
use vulpine_gpui_gate::gate::Headless;
use vulpine_gpui_motion::layer_tilt::{Homography, Tilt, TiltPose};

use super::{counts, strips, PerspectiveImage, Softness, STRIPS};

/// The picture, device pixels; the window is half of it.
const PIC: (u32, u32) = (640, 400);
const GROUND: [u8; 3] = [0x0a, 0x0c, 0x10];
/// LIFT's own softness on a 2x display.
const SOFT: Softness = Softness {
    radii: [2, 4],
    halved: true,
};

/// A page of cards with clear ground between them, and on each a row of strokes one to four pixels wide, the hardest
/// thing to soften: full contrast at the finest step.
fn page(opaque: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity((PIC.0 * PIC.1 * 4) as usize);
    let mut seed = 7u32;
    let mut strokes = vec![];
    while strokes.len() < PIC.0 as usize {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
        let (gap, wide) = (1 + (seed >> 16) % 9, 1 + (seed >> 24) % 4);
        strokes.extend(std::iter::repeat_n(false, gap as usize));
        strokes.extend(std::iter::repeat_n(true, wide as usize));
    }
    for y in 0..PIC.1 {
        for x in 0..PIC.0 {
            let card = (24..296).contains(&(x % 320)) && (20..180).contains(&(y % 200));
            let ink = card && (60..90).contains(&(y % 200)) && strokes[x as usize];
            out.extend_from_slice(&match (ink, card, opaque) {
                (true, ..) => [255, 250, 240, 255],
                (_, true, _) => [28, 60 + (x / 8) as u8, 90, 255],
                (_, _, true) => [GROUND[0], GROUND[1], GROUND[2], 255],
                _ => [0, 0, 0, 0],
            });
        }
    }
    out
}

/// An RGBA picture as GPUI holds one (blue first).
fn image(px: &[u8], w: u32, h: u32) -> Arc<RenderImage> {
    let mut px = px.to_vec();
    for p in px.as_chunks_mut::<4>().0 {
        p.swap(0, 2);
    }
    let buffer = RgbaImage::from_raw(w, h, px).expect("a picture");
    Arc::new(RenderImage::new([image::Frame::new(buffer)]))
}

/// The map that shows the picture pixel for pixel, slid by `dx` window px.
fn flat(dx: f32) -> Homography {
    Homography::affine((PIC.0 as f32 / 2.0, PIC.1 as f32 / 2.0), (dx, 0.0))
}

struct Shown(Option<PerspectiveImage>);

/// A rounded box that clips: the picture in it, or GPUI's own fill.
struct Boxed(Option<PerspectiveImage>);

impl Render for Boxed {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let g = GROUND.map(u32::from);
        let ground = rgb(g[0] << 16 | g[1] << 8 | g[2]);
        let inner = div().size_full().overflow_hidden().rounded(px(37.0));
        div()
            .size_full()
            .p(px(10.0))
            .bg(ground)
            .child(match &self.0 {
                // the ground under it is an ordinary quad: this gpui-fast calls no painter in a rounded clip group that
                // holds only GPU paints
                Some(p) => inner
                    .relative()
                    .child(div().absolute().inset_0().bg(ground))
                    .child(p.clone()),
                None => inner.bg(rgb(0xffffff)),
            })
    }
}

impl Render for Shown {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let g = GROUND.map(u32::from);
        div()
            .size_full()
            .bg(rgb(g[0] << 16 | g[1] << 8 | g[2]))
            .children(self.0.clone())
    }
}

struct Stage {
    gate: Headless,
    handle: WindowHandle<Shown>,
}

impl Stage {
    fn new() -> Stage {
        let mut gate = crate::test_gate::headless();
        let (w, h) = (PIC.0 as f32 / 2.0, PIC.1 as f32 / 2.0);
        let handle = gate
            .open("perspective image", w, h, |_, cx| cx.new(|_| Shown(None)))
            .expect("opens headless");
        Stage { gate, handle }
    }

    fn show(&mut self, p: PerspectiveImage) -> RgbaImage {
        self.handle
            .update(self.gate.app(), |view, _, cx| {
                view.0 = Some(p);
                cx.notify();
            })
            .expect("the view");
        let window: AnyWindowHandle = self.handle.into();
        let shot = self.gate.capture(window).expect("capture");
        assert_eq!(counts().errors, 0);
        assert_eq!((shot.width(), shot.height()), PIC);
        shot
    }
}

/// The worst channel between two pictures, the mean one, and where the worst is.
fn apart(a: &RgbaImage, b: &RgbaImage) -> (u8, f64, (u32, u32)) {
    let (mut worst, mut sum, mut place) = (0, 0u64, (0, 0));
    for (x, y, p) in a.enumerate_pixels() {
        let q = b.get_pixel(x, y);
        for c in 0..3 {
            let d = p.0[c].abs_diff(q.0[c]);
            sum += u64::from(d);
            if d > worst {
                (worst, place) = (d, (x, y));
            }
        }
    }
    (
        worst,
        sum as f64 / f64::from(a.width() * a.height() * 3),
        place,
    )
}

/// A CPU copy read back up to the picture's size (bilinear, its light weighted by its alpha) over the ground.
fn laid((px, w, h): &(Vec<u8>, u32, u32)) -> RgbaImage {
    let texel = |x: i64, y: i64| {
        let (x, y) = (x.clamp(0, i64::from(*w) - 1), y.clamp(0, i64::from(*h) - 1));
        let i = ((y * i64::from(*w) + x) * 4) as usize;
        let a = f32::from(px[i + 3]) / 255.0;
        [0, 1, 2, 3].map(|c| if c == 3 { a } else { f32::from(px[i + c]) * a })
    };
    RgbaImage::from_fn(PIC.0, PIC.1, |x, y| {
        let at = |v: u32, n: u32, of: u32| (v as f32 + 0.5) * n as f32 / of as f32 - 0.5;
        let (fx, fy) = (at(x, *w, PIC.0), at(y, *h, PIC.1));
        let (x0, y0) = (fx.floor(), fy.floor());
        let (tx, ty) = (fx - x0, fy - y0);
        let (x0, y0) = (x0 as i64, y0 as i64);
        let mut c = [0.0f32; 4];
        for (dx, dy, share) in [
            (0, 0, (1.0 - tx) * (1.0 - ty)),
            (1, 0, tx * (1.0 - ty)),
            (0, 1, (1.0 - tx) * ty),
            (1, 1, tx * ty),
        ] {
            let t = texel(x0 + dx, y0 + dy);
            for k in 0..4 {
                c[k] += t[k] * share;
            }
        }
        let over = |k: usize| (c[k] + f32::from(GROUND[k]) * (1.0 - c[3])).round() as u8;
        image::Rgba([over(0), over(1), over(2), 255])
    })
}

#[test]
fn level_0_is_the_picture_byte_for_byte_and_makes_no_soft_level() {
    let mut stage = Stage::new();
    let px = page(true);
    let picture = image(&px, PIC.0, PIC.1);
    let shown = PerspectiveImage::onto(picture.clone(), flat(0.0)).expect("a map");
    let before = counts();
    let sharp = stage.show(shown.soft(SOFT).level(0.0));
    let want = RgbaImage::from_raw(PIC.0, PIC.1, px).expect("the picture");
    assert!(sharp == want, "off by {:?}", apart(&sharp, &want));
    assert_eq!(counts().softened, before.softened);
    assert_eq!(counts().uploads, before.uploads + 1);

    // tipped, a picture that can go soft is at level 0 the one that cannot
    let tilt = Tilt::new((PIC.0 as f32 / 2.0, PIC.1 as f32 / 2.0));
    let map = tilt.homography(&LIFTED, 1).after(&flat(0.0));
    let tipped = PerspectiveImage::onto(picture, map).expect("a map");
    let plain = stage.show(tipped.clone());
    assert!(plain == stage.show(tipped.soft(SOFT).level(0.0)));
}

const LIFTED: TiltPose = TiltPose {
    progress: 1.0,
    sway: (0.3, -0.2),
    focus: 70.0,
};

#[test]
fn the_soft_levels_are_the_cpus_copies_within_2_grey_levels() {
    let mut stage = Stage::new();
    for opaque in [true, false] {
        let px = page(opaque);
        let copies = SOFT.copies(&px, PIC.0, PIC.1);
        let shown = PerspectiveImage::onto(image(&px, PIC.0, PIC.1), flat(0.0)).expect("a map");
        for (i, copy) in copies.iter().enumerate() {
            let shot = stage.show(shown.clone().soft(SOFT).level(i as f32 + 1.0));
            let (worst, mean, place) = apart(&shot, &laid(copy));
            eprintln!(
                "perspective image: opaque {opaque} level {}: worst {worst} at {place:?}, mean {mean:.3} grey levels",
                i + 1
            );
            assert!(
                worst <= 2,
                "opaque {opaque}, level {}: {worst} grey levels at {place:?}",
                i + 1
            );
        }
    }
}

#[test]
fn a_gliding_level_and_a_sliding_soft_picture_never_pop() {
    let mut stage = Stage::new();
    let shown = |dx: f32| {
        PerspectiveImage::onto(image(&page(false), PIC.0, PIC.1), flat(dx))
            .expect("a map")
            .soft(SOFT)
    };
    let picture = shown(0.0);
    // the mix is straight between two levels: a step of a sixteenth moves no pixel by more than a sixteenth of the way
    // between black and white, and a rounding each side
    let mut last = stage.show(picture.clone().level(0.0));
    let mut worst = 0;
    for i in 1..=32 {
        let next = stage.show(picture.clone().level(i as f32 / 16.0));
        worst = worst.max(apart(&last, &next).0);
        last = next;
    }
    eprintln!("perspective image: a level gliding by 1/16 moves a pixel by {worst} at most");
    assert!((1..=17).contains(&worst), "{worst}");
    // softest slope: the tent of radius 2 climbs a black to white edge by 1/5 a texel, 1/10 a device pixel, so an
    // eighth of a pixel moves it by 255 / 80, and a rounding each side
    let mut last = stage.show(shown(0.0).level(1.0));
    let mut worst = 0;
    for i in 1..=16 {
        let next = stage.show(shown(i as f32 / 16.0).level(1.0));
        worst = worst.max(apart(&last, &next).0);
        last = next;
    }
    eprintln!("perspective image: a soft picture sliding 1/8 px moves a pixel by {worst} at most");
    assert!((1..=5).contains(&worst), "{worst}");
}

#[test]
fn the_strips_are_the_tilts_and_draw_close_to_the_quad() {
    let size = (PIC.0 as f32 / 2.0, PIC.1 as f32 / 2.0);
    let tilt = Tilt::new(size);
    let map = tilt.homography(&LIFTED, 1).after(&flat(0.0));
    let ours = strips(&map, STRIPS);
    let theirs = tilt.strips(&LIFTED, 1, STRIPS);
    assert_eq!(ours.len(), theirs.len());
    for (a, b) in ours.iter().zip(&theirs) {
        assert!(!a.across);
        for (p, q) in [(a.x, b.x), (a.y, b.y), (a.w, b.w), (a.h, b.h)] {
            assert!((p - q).abs() < 0.01, "{a:?} {b:?}");
        }
    }
    // the same card tipped about an upright line: columns, the rows' picture turned over its diagonal
    let turn = Homography([0.0, 1.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0]);
    for (a, b) in strips(&turn.after(&map).after(&turn), STRIPS)
        .iter()
        .zip(&ours)
    {
        assert!(a.across);
        assert!(
            (a.x - b.y).abs() < 0.01 && (a.h - b.w).abs() < 0.01,
            "{a:?} {b:?}"
        );
    }

    let px = page(false);
    let shown = PerspectiveImage::onto(image(&px, PIC.0, PIC.1), map)
        .expect("a map")
        .soft(SOFT)
        .copies(Some(
            SOFT.copies(&px, PIC.0, PIC.1)
                .map(|(p, w, h)| image(&p, w, h)),
        ));
    let mut stage = Stage::new();
    for level in [1.0, 2.0] {
        let quad = stage.show(shown.clone().level(level));
        let before = counts().draws;
        let drawn = stage.show(shown.clone().level(level).strips(true));
        assert_eq!(counts().draws, before, "no quad under the strips");
        let (_, mean, _) = apart(&quad, &drawn);
        eprintln!("perspective image: strips at level {level}: {mean:.2} grey levels from the quad on the mean");
        assert!(mean < 3.0, "{mean}");
    }
}

#[test]
fn a_pictures_bytes_are_its_own_and_its_soft_levels_and_leave_with_it() {
    let mut stage = Stage::new();
    let whole = u64::from(PIC.0 * PIC.1 * 4);
    let shown = |px: &[u8]| {
        PerspectiveImage::onto(image(px, PIC.0, PIC.1), flat(0.0))
            .expect("a map")
            .soft(SOFT)
    };
    let picture = shown(&page(false));
    stage.show(picture.clone());
    assert_eq!(counts().bytes, whole);
    let soft = counts().softened;
    stage.show(picture.clone().level(0.5));
    assert_eq!(counts().bytes, whole * 3 / 2);
    stage.show(picture.level(1.5));
    assert_eq!(counts().softened, soft + 1, "the soft levels are made once");
    // two pictures on, and the first is gone (its last frame's scene may hold the one before)
    for _ in 0..3 {
        stage.show(shown(&page(true)));
    }
    assert!(counts().bytes <= 2 * whole, "{:?}", counts());
}

#[test]
fn a_picture_in_a_rounded_box_keeps_its_corners_as_gpuis_own_fill_does() {
    let mut gate = crate::test_gate::headless();
    let (w, h) = (PIC.0 as f32 / 2.0, PIC.1 as f32 / 2.0);
    let white = image(&vec![255; (PIC.0 * PIC.1 * 4) as usize], PIC.0, PIC.1);
    let mut shot = |p: Option<PerspectiveImage>| {
        let handle = gate
            .open("perspective image, boxed", w, h, |_, cx| {
                cx.new(|_| Boxed(p))
            })
            .expect("opens headless");
        gate.capture(handle.into()).expect("capture")
    };
    let (ours, fill) = (
        shot(Some(PerspectiveImage::through(
            white,
            flat(0.0).inverse().expect("a map"),
        ))),
        shot(None),
    );
    assert_eq!(counts().errors, 0);
    // the box is 20 device px in: its corner is the ground, its middle the picture
    assert_eq!(ours.get_pixel(22, 22).0[..3], GROUND);
    assert_eq!(ours.get_pixel(PIC.0 / 2, PIC.1 / 2).0[..3], [255; 3]);
    let (worst, mean, at) = apart(&ours, &fill);
    println!("perspective image in a rounded box against GPUI's fill: worst {worst} at {at:?}, mean {mean:.4}");
    assert!(worst <= 2, "{worst} grey levels at {at:?}");
}

#[test]
fn a_clip_cuts_only_where_a_side_or_a_corner_reaches_the_pixels() {
    let group = |r: f32| {
        let mut c = [r; 12];
        c[..4].copy_from_slice(&[0.0, 0.0, 2560.0, 1600.0]);
        c
    };
    let whole = [0, 0, 2560, 1600];
    assert!(
        !super::gpu::cuts(&group(0.02), whole),
        "a window's own group"
    );
    assert!(super::gpu::cuts(&group(12.0), whole), "real corners");
    assert!(
        !super::gpu::cuts(&group(12.0), [12, 12, 2536, 1576]),
        "clear of them"
    );
    assert!(
        super::gpu::cuts(&group(0.02), [0, 0, 2561, 1600]),
        "past a side"
    );
}
