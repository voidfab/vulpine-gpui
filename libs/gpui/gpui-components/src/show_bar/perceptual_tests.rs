//! The perceptual compare's cases: Sharma's CIEDE2000 reference pairs, a half-pixel edge shift tolerated as
//! anti-aliasing, a one-glyph change still caught, a hue shift a per-channel compare at 8 of 255 misses.

use super::*;

const W: u32 = 100;
const H: u32 = 40;

fn picture(paint: impl Fn(u32, u32) -> [u8; 3]) -> Vec<u8> {
    let mut out = Vec::with_capacity((W * H * 4) as usize);
    for y in 0..H {
        for x in 0..W {
            let c = paint(x, y);
            out.extend([c[0], c[1], c[2], 255]);
        }
    }
    out
}

/// A dark block on white whose right edge sits at `edge` (a fractional column, its pixel blended by coverage).
fn block(edge: f32) -> Vec<u8> {
    picture(|x, y| {
        if !(10..30).contains(&y) {
            return [255; 3];
        }
        let coverage = (edge - x as f32).clamp(0.0, 1.0);
        let v = (255.0 - 235.0 * coverage).round() as u8;
        [v; 3]
    })
}

fn pic(rgba: &[u8]) -> Picture<'_> {
    Picture::new(rgba, W, H)
}

/// The native gate's per-channel compare (gate.rs `compare`): pixels with a channel moved by more than 8.
fn per_channel_differing(a: &[u8], b: &[u8]) -> usize {
    a.as_chunks::<4>()
        .0
        .iter()
        .zip(b.as_chunks::<4>().0)
        .filter(|(p, q)| p.iter().zip(q.iter()).any(|(u, v)| u.abs_diff(*v) > 8))
        .count()
}

#[test]
fn sharma_reference_pairs() {
    // Sharma, Wu and Dalal (2005), table 1: pairs 1, 7, 17 and 25
    let pairs = [
        ([50.0, 2.6772, -79.7751], [50.0, 0.0, -82.7485], 2.0425),
        ([50.0, 0.0, 0.0], [50.0, -1.0, 2.0], 2.3669),
        ([50.0, 2.5, 0.0], [73.0, 25.0, -18.0], 27.1492),
        (
            [60.2574, -34.0099, 36.2677],
            [60.4626, -34.1751, 39.4387],
            1.2644,
        ),
    ];
    for (p, q, want) in pairs {
        let got = delta_e2000(p, q);
        assert!((got - want).abs() < 1e-4, "{p:?} {q:?}: {got} want {want}");
    }
}

#[test]
fn identical_pictures_differ_nowhere() {
    let a = block(50.5);
    let s = compare(pic(&a), pic(&a), Threshold::default(), &[]).expect("same size");
    assert_eq!(
        (s.different, s.antialiased, s.compared),
        (0, 0, u64::from(W * H))
    );
}

#[test]
fn a_half_pixel_edge_shift_is_antialiasing_not_change() {
    let (a, b) = (block(50.5), block(51.0));
    assert!(
        per_channel_differing(&a, &b) > 0,
        "the per-channel compare fails it"
    );
    let s = compare(pic(&a), pic(&b), Threshold::default(), &[]).expect("same size");
    assert_eq!(s.different, 0, "{s:?}");
    assert!(s.antialiased > 0, "{s:?}");
    let counted = Threshold {
        antialiasing: Antialiasing::Counted,
        ..Threshold::default()
    };
    let strict = compare(pic(&a), pic(&b), counted, &[]).expect("same size");
    assert_eq!(strict.different, s.antialiased, "{strict:?}");
}

#[test]
fn a_one_glyph_change_is_still_caught() {
    let a = block(50.5);
    let b = picture(|x, y| {
        // a 3 × 5 red stroke beside the block: a new glyph
        if (70..73).contains(&x) && (15..20).contains(&y) {
            [200, 30, 30]
        } else {
            let i = ((y * W + x) * 4) as usize;
            [a[i], a[i + 1], a[i + 2]]
        }
    });
    let s = compare(pic(&b), pic(&a), Threshold::default(), &[]).expect("same size");
    assert_eq!(s.different, 15, "{s:?}");
    assert_eq!(s.bbox, Some((70, 15, 73, 20)));
    // a mask over the stroke hides it
    let mask = PixelRect {
        x: 68,
        y: 12,
        w: 8,
        h: 10,
    };
    let masked = compare(pic(&b), pic(&a), Threshold::default(), &[mask]).expect("same size");
    assert_eq!(masked.different, 0, "{masked:?}");
    assert_eq!(masked.compared, u64::from(W * H) - 80);
}

#[test]
fn a_hue_shift_under_eight_levels_is_seen() {
    let gray = picture(|_, _| [128, 128, 128]);
    let bluer = picture(|_, _| [124, 128, 136]);
    assert_eq!(
        per_channel_differing(&gray, &bluer),
        0,
        "8 of 255 passes it"
    );
    let s = compare(pic(&bluer), pic(&gray), Threshold::default(), &[]).expect("same size");
    assert_eq!(s.different, u64::from(W * H), "{s:?}");
    assert!(s.max_delta_e > DEFAULT_DELTA_E, "{s:?}");
}

#[test]
fn the_diff_image_paints_change_red_antialiasing_yellow_and_masks_blue() {
    let (a, b) = (block(50.5), block(51.0));
    let mask = PixelRect {
        x: 0,
        y: 0,
        w: 2,
        h: 2,
    };
    let (s, diff) =
        compare_with_diff(pic(&a), pic(&b), Threshold::default(), &[mask]).expect("same size");
    assert_eq!(diff.len(), (W * H * 4) as usize);
    assert_eq!(&diff[0..3], &MASK);
    let yellow = diff
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| p[0..3] == YELLOW)
        .count();
    assert_eq!(yellow as u64, s.antialiased);
    assert!(diff.as_chunks::<4>().0.iter().all(|p| p[0..3] != RED));
}

#[test]
fn mismatched_pictures_are_refused() {
    let a = block(50.5);
    let small = Picture::new(&a, W - 1, H);
    let err = compare(small, pic(&a), Threshold::default(), &[]).expect_err("sizes differ");
    assert!(matches!(err, CompareError::Size { .. }), "{err}");
    let short = Picture::new(&a[..100], W, H);
    let err = compare(short, pic(&a), Threshold::default(), &[]).expect_err("short");
    assert!(err.to_string().contains("holds 100 bytes"), "{err}");
}
