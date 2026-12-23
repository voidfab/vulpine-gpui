//! Text may differ by 0.5 % of its boxes' pixels, shapes by none; the boxes grow by one device pixel; a
//! still of another size is refused; the diff image outlines the boxes and colors a moved pixel by where it sits.

use image::{Rgba, RgbaImage};

use super::*;

const GROUND: Rgba<u8> = Rgba([16, 18, 24, 255]);

/// A 100 x 40 still with one 40 x 10 text box at (10, 10) (504 masked pixels once grown by one on every side).
fn still() -> (RgbaImage, TextMask) {
    let image = RgbaImage::from_pixel(100, 40, GROUND);
    let mask = TextMask::from_rects(
        100,
        40,
        &[TextBox {
            x: 10,
            y: 10,
            w: 40,
            h: 10,
        }],
    );
    (image, mask)
}

fn nudge(image: &mut RgbaImage, x: u32, y: u32) {
    let p = image.get_pixel_mut(x, y);
    p.0[0] = p.0[0].wrapping_add(1);
}

#[test]
fn a_box_grows_by_one_pixel_on_every_side_and_stops_at_the_edge() {
    let (_, mask) = still();
    assert_eq!(mask.text_pixels(), 42 * 12);
    assert!(mask.contains(9, 9), "the grown corner");
    assert!(mask.contains(50, 20), "one past the right and bottom edges");
    assert!(!mask.contains(8, 10), "two pixels out");
    assert!(!mask.contains(51, 21));
    let edge = TextMask::from_rects(
        20,
        10,
        &[TextBox {
            x: 0,
            y: 0,
            w: 30,
            h: 3,
        }],
    );
    assert_eq!(edge.text_pixels(), 20 * 4, "cut at the still's edge");
    assert!(!edge.contains(20, 0), "off the still is never text");
}

#[test]
fn text_may_differ_by_half_a_percent_and_a_shape_by_nothing() {
    let (reference, mask) = still();
    // 2 of 504 text pixels (0.40 %) pass.
    let mut got = reference.clone();
    nudge(&mut got, 12, 12);
    nudge(&mut got, 30, 15);
    let m = compare(&reference, &got, &mask).expect("same size");
    assert_eq!(
        (m.diff_px_inside, m.diff_px_outside, m.text_px),
        (2, 0, 504)
    );
    assert!((m.text_diff_ratio - 2.0 / 504.0).abs() < 1e-12);
    assert!(m.passes(), "{m:?}");
    // A third (0.60 %) does not.
    nudge(&mut got, 40, 18);
    let m = compare(&reference, &got, &mask).expect("same size");
    assert!(!m.passes(), "{m:?}");
    // One shape pixel moved by one level fails, however quiet the text is.
    let mut shape = reference.clone();
    nudge(&mut shape, 80, 30);
    let m = compare(&reference, &shape, &mask).expect("same size");
    assert_eq!((m.diff_px_inside, m.diff_px_outside), (0, 1));
    assert!(!m.passes(), "{m:?}");
    // The same stills pass.
    assert!(compare(&reference, &reference, &mask)
        .expect("same")
        .passes());
}

#[test]
fn a_still_of_another_size_or_a_mask_for_another_still_is_refused() {
    let (reference, mask) = still();
    let small = RgbaImage::from_pixel(99, 40, GROUND);
    assert!(compare(&reference, &small, &mask).is_err());
    let other = TextMask::from_rects(50, 40, &[]);
    assert!(compare(&reference, &reference, &other).is_err());
}

#[test]
fn no_text_means_a_ratio_of_zero_and_an_exact_compare() {
    let reference = RgbaImage::from_pixel(8, 8, GROUND);
    let mask = TextMask::from_rects(8, 8, &[]);
    let m = compare(&reference, &reference, &mask).expect("same size");
    assert_eq!((m.text_px, m.text_diff_ratio), (0, 0.0));
    assert!(m.passes());
}

#[test]
fn the_diff_image_outlines_the_boxes_and_colours_a_moved_pixel_by_where_it_sits() {
    let (reference, mask) = still();
    let mut got = reference.clone();
    nudge(&mut got, 30, 15);
    nudge(&mut got, 80, 30);
    let diff = diff_image(&reference, &got, &mask);
    assert_eq!(diff.dimensions(), reference.dimensions());
    assert_eq!(*diff.get_pixel(80, 30), OUTSIDE, "moved outside: red");
    assert_eq!(*diff.get_pixel(30, 15), INSIDE, "moved inside: amber");
    assert_eq!(*diff.get_pixel(9, 9), OUTLINE, "the grown box's corner");
    assert_eq!(*diff.get_pixel(50, 15), OUTLINE, "its right edge");
    let calm = *diff.get_pixel(70, 5);
    assert!(calm.0[0] < GROUND.0[0], "the rest dimmed: {calm:?}");
}

/// The still a reviewer sees (`--features gate,capture -- --ignored masked_diff_still`): a card with a value in the
/// capture kit's dot font, the same card with a sprinkle of glyph-edge noise and one corner moved, and the diff:
/// the text boxes in cyan, the noise amber (it passes: under 0.5 %), the corner red (it fails).
#[cfg(feature = "capture")]
#[test]
#[ignore = "writes the masked-diff still; run by hand"]
fn masked_diff_still() {
    use crate::capture::{side_by_side, stamp, stamp_width, LabelStyle, GROUND as KIT_GROUND, INK};

    let (w, h) = (360u32, 200u32);
    let mut reference = RgbaImage::from_pixel(w, h, Rgba(KIT_GROUND));
    // The card.
    for y in 40..170 {
        for x in 30..330 {
            reference.put_pixel(x, y, Rgba([30, 34, 44, 255]));
        }
    }
    let (title, value) = ("TURN P50", "420 MS");
    stamp(&mut reference, 50, 60, title, 3, [150, 160, 180, 255]);
    stamp(&mut reference, 50, 100, value, 6, INK);
    let rects = [
        TextBox {
            x: 50,
            y: 60,
            w: stamp_width(title, 3),
            h: 21,
        },
        TextBox {
            x: 50,
            y: 100,
            w: stamp_width(value, 6),
            h: 42,
        },
    ];
    let mask = TextMask::from_rects(w, h, &rects);
    let mut got = reference.clone();
    // Glyph-edge noise: every 251st text pixel one level off (about 0.4 %).
    let mut seen = 0usize;
    for y in 0..h {
        for x in 0..w {
            if mask.contains(x, y) {
                seen += 1;
                if seen.is_multiple_of(251) {
                    nudge(&mut got, x, y);
                }
            }
        }
    }
    // The card's corner moved by a few pixels: a shape change.
    for y in 160..170 {
        for x in 320..330 {
            got.put_pixel(x, y, Rgba(KIT_GROUND));
        }
    }
    let m = compare(&reference, &got, &mask).expect("same size");
    assert!(
        m.diff_px_outside > 0 && m.text_diff_ratio <= MAX_TEXT_DIFF_RATIO,
        "{m:?}"
    );
    let diff = diff_image(&reference, &got, &mask);
    let still = side_by_side(
        &[("reference", &reference), ("got", &got), ("diff", &diff)],
        12,
        KIT_GROUND,
        LabelStyle {
            inset: 8,
            dot: 2,
            ink: INK,
        },
    );
    let dir = super::super::out_dir(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")),
        "masked-diff",
    );
    let path = crate::capture::save_png(&dir, "masked-diff.png", &still).expect("the still");
    println!(
        "masked-diff still: {} (text {} px, {} moved inside = {:.3} %, {} moved outside)",
        path.display(),
        m.text_px,
        m.diff_px_inside,
        m.text_diff_ratio * 100.0,
        m.diff_px_outside
    );
}
