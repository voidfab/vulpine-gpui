//! Diorama's CPU rules: the two 64-color palettes, the grade, the weighted snap and the die-cut.

use super::*;

#[test]
fn both_palettes_hold_64_colors_with_the_paper_first() {
    for p in SnapSet::ALL {
        let colors = p.colors();
        assert_eq!(colors.len(), COLORS, "{p:?}");
        assert!(
            colors.iter().flatten().all(|v| (0.0..=1.0).contains(v)),
            "{p:?}"
        );
        let paper = luma(colors[0]);
        assert!(
            colors.iter().all(|c| luma(*c) <= paper + 1e-6),
            "{p:?}: the paper is the lightest"
        );
        assert_eq!(SnapSet::parse(p.id()), Some(p));
    }
    // diorama's own, byte for byte at the ends (templates/palette.js).
    let d = SnapSet::Diorama.colors();
    assert_eq!(d[0], [1.0, 1.0, 1.0]);
    assert_eq!(d[63].map(|v| (v * 255.0).round() as u8), [0x20, 0x28, 0x2c]);
}

/// The fox palette holds the fox's orange where diorama's (a pool scene's) does not.
#[test]
fn the_fox_palette_holds_the_foxs_orange() {
    let orange = [1.0, 0.54, 0.24];
    let dist = |p: SnapSet| {
        let colors = p.colors();
        let c = colors[snap(orange, &colors)];
        (0..3)
            .map(|k| ((orange[k] - c[k]) * WEIGHTS[k]).powi(2))
            .sum::<f32>()
            .sqrt()
    };
    assert!(dist(SnapSet::Fox) < 0.06, "fox {}", dist(SnapSet::Fox));
    assert!(
        dist(SnapSet::Diorama) > dist(SnapSet::Fox),
        "diorama {}",
        dist(SnapSet::Diorama)
    );
}

#[test]
fn a_palette_color_snaps_to_itself_and_gray_grades_to_gray() {
    for p in SnapSet::ALL {
        let colors = p.colors();
        for (i, c) in colors.iter().enumerate() {
            let k = snap(*c, &colors);
            assert_eq!(colors[k], *c, "{p:?} entry {i}");
        }
    }
    let g = grade([0.5, 0.5, 0.5]);
    assert!(g.iter().all(|v| (v - 0.5).abs() < 1e-6), "{g:?}");
    // Saturation and contrast push away from the middle and the gray.
    let c = grade([0.8, 0.4, 0.2]);
    assert!(c[0] > 0.8 && c[2] < 0.2, "{c:?}");
}

#[test]
fn the_pixel_is_at_least_one_device_pixel() {
    assert_eq!(Diorama::new().pixel_px(2.0), 2.0);
    assert_eq!(Diorama::new().pixel(3.0).pixel_px(2.0), 6.0);
    assert_eq!(Diorama::new().pixel(0.1).pixel_px(0.5), 1.0);
    assert_eq!(Diorama::new().pixel(f32::NAN).pixel_px(1.0), 1.0);
}

/// The cut line is ink whatever the rank and whatever the disc (a thin part's line is a line, not its fill); inside it
/// is the subject however thin the part (its disc low); outside the kept share of rim cells falls with coverage, from
/// every cell at the solid bound to none at the floor, and is never the subject (a narrow gap's disc is high, and it is
/// ink, not fur).
#[test]
fn the_die_cut_inks_its_line_and_dissolves_the_rim_by_rank() {
    let ranks: Vec<f32> = (0..16).map(|k| k as f32 / 16.0).collect();
    let kept = |disc: f32| {
        ranks
            .iter()
            .filter(|&&b| cut(0.0, false, disc, b) == DieCut::Ink)
            .count()
    };
    for disc in [0.0, 0.2, 0.5, 0.9] {
        assert!(ranks
            .iter()
            .all(|&b| cut(1.0, true, disc, b) == DieCut::Ink));
        assert!(ranks
            .iter()
            .all(|&b| cut(0.0, true, disc, b) == DieCut::Ink));
        // a thin part: inside, its disc low or high, the subject
        assert!(ranks
            .iter()
            .all(|&b| cut(1.0, false, disc, b) == DieCut::Subject));
    }
    assert!(ranks
        .iter()
        .all(|&b| cut(CUT_INSIDE, false, 0.1, b) == DieCut::Subject));
    assert!(ranks
        .iter()
        .all(|&b| cut(0.0, false, CUT_SOLID, b) == DieCut::Ink));
    // a narrow gap: outside, its disc high: ink, never the subject
    assert!(ranks
        .iter()
        .all(|&b| cut(0.2, false, 0.9, b) == DieCut::Ink));
    assert!(ranks
        .iter()
        .all(|&b| cut(0.0, false, CUT_FLOOR, b) == DieCut::Paper));
    assert_eq!(kept(0.0), 0);
    let falling: Vec<usize> = [0.28, 0.22, 0.16, 0.10, 0.05].map(kept).to_vec();
    assert!(falling.windows(2).all(|w| w[0] >= w[1]), "{falling:?}");
    assert!(falling[0] >= 13 && falling[4] <= 3, "{falling:?}");
    assert_eq!(Diorama::new().reach(9.0).reach_scale(), 4.0);
    assert_eq!(Diorama::new().reach(f32::NAN).reach_scale(), 1.0);
    let source = Diorama::new();
    assert!(
        !source.cut && source.reach == 1.0 && source.backdrop == Backdrop::Paper,
        "the source's rim and sheet by default"
    );
    assert!(source.grain == 0.0 && source.shadow == 0.0);
}

/// A pose moves where the post reads the sheet about the foot: at rest nowhere; a lift reads lower on the sheet (the
/// sticker shows higher); a sway turns about the pivot, which stays put; a squash reads wider.
#[test]
fn a_pose_moves_the_sticker_about_its_foot() {
    let pivot = [100.0, 180.0];
    let p = [130.0, 120.0];
    assert_eq!(Pose::REST.sheet_at(p, pivot), p);
    let lifted = Pose {
        lift: 12.0,
        ..Pose::REST
    }
    .sheet_at(p, pivot);
    assert!(
        (lifted[1] - 132.0).abs() < 1e-4 && (lifted[0] - 130.0).abs() < 1e-4,
        "{lifted:?}"
    );
    let swayed = Pose {
        sway: 0.2,
        ..Pose::REST
    };
    assert_eq!(swayed.sheet_at(pivot, pivot), pivot);
    let s = swayed.sheet_at(p, pivot);
    let r = |q: [f32; 2]| ((q[0] - pivot[0]).powi(2) + (q[1] - pivot[1]).powi(2)).sqrt();
    assert!((r(s) - r(p)).abs() < 1e-3 && s != p, "{s:?}");
    let wide = Pose {
        squash: 0.2,
        ..Pose::REST
    }
    .sheet_at(p, pivot);
    assert!(
        wide[0] < p[0] && wide[1] < p[1],
        "a squashed sticker reads nearer its foot sideways: {wide:?}"
    );
    let wild = Pose {
        lift: f32::NAN,
        sway: 9.0,
        squash: -3.0,
    }
    .clamped();
    assert_eq!((wild.lift, wild.sway, wild.squash), (0.0, 1.5, -0.5));
    let w = Diorama::window(SnapSet::Fox);
    assert!(
        w.cut && w.backdrop == Backdrop::Clear && w.shadow_scale() > 0.0 && w.grain_scale() > 0.0
    );
    assert_eq!(Diorama::new().grain(f32::NAN).grain_scale(), 0.0);
}

/// The cut line's rule, read from the eight neighbours: a pixel whose neighbours are all on its side is not
/// on it (deep inside, far outside, or a one-pixel-thick part's middle seen from its own side), one neighbour across
/// the silhouette puts it on the line from either side, and the threshold is CUT_INSIDE.
#[test]
fn the_cut_line_is_where_the_eight_neighbours_straddle_the_silhouette() {
    assert!(!straddles(1.0, [1.0; 8]), "deep inside");
    assert!(!straddles(0.0, [0.0; 8]), "far outside");
    let mut one_out = [1.0; 8];
    one_out[5] = 0.2;
    assert!(straddles(1.0, one_out), "inside, a neighbour outside");
    let mut one_in = [0.0; 8];
    one_in[2] = 0.9;
    assert!(straddles(0.1, one_in), "outside, a neighbour inside");
    assert!(
        !straddles(CUT_INSIDE, [CUT_INSIDE; 8]),
        "the threshold counts as inside"
    );
    let mut under = [CUT_INSIDE; 8];
    under[0] = CUT_INSIDE - 0.01;
    assert!(straddles(CUT_INSIDE, under));
    // a straddling pixel is ink whatever the disc, as cut() says
    assert_eq!(cut(1.0, straddles(1.0, one_out), 0.9, 0.0), DieCut::Ink);
    assert_eq!(
        cut(1.0, straddles(1.0, [1.0; 8]), 0.2, 0.0),
        DieCut::Subject
    );
}

/// The diorama pass's dither thresholds, read from `bayer.wgsl` since C5, are its old fract-based `bayer4` and `bayer8`
/// bit for bit in f32 (as the GPU computes them) over the blocks of a 4K picture. The old `bayer8`
/// (`bayer4(0.5 * a) * 0.25 + bayer4(a)`) counts the middle digit twice, so the pass adds that digit / 16 to the rank
/// (0..1.17, mean 0.586) and draws as it did.
#[test]
fn the_dither_thresholds_are_the_old_bayer4_and_bayer8_bit_for_bit() {
    let wgsl = crate::wgsl::DIORAMA;
    assert!(wgsl.contains(
        "let d = bayer_unit(vec2i(block), 3u) + f32(bayer(bc.x >> 1u, bc.y >> 1u, 1u)) / 16.0 - 0.5;"
    ));
    assert_eq!(wgsl.matches("bayer_unit(vec2i(block), 2u)").count(), 2);
    // the pass's own helpers until C5, as WGSL wrote them
    fn bayer2(a: [f32; 2]) -> f32 {
        let (x, y) = (a[0].floor(), a[1].floor());
        let v = x * 0.5 + y * y * 0.75;
        v - v.floor()
    }
    fn half(a: [f32; 2]) -> [f32; 2] {
        [a[0] * 0.5, a[1] * 0.5]
    }
    fn bayer4(a: [f32; 2]) -> f32 {
        bayer2(half(a)) * 0.25 + bayer2(a)
    }
    fn bayer8(a: [f32; 2]) -> f32 {
        bayer4(half(a)) * 0.25 + bayer4(a)
    }
    // bayer.wgsl's bayer_unit, on its CPU twin
    let unit =
        |x: u32, y: u32, k: u32| crate::dither::bayer(k, x, y) as f32 / (1u32 << (2 * k)) as f32;
    let (mut top, mut sum, mut n) = (0f32, 0f64, 0u32);
    for y in 0..2160u32 {
        for x in (0..3840u32).step_by(7).chain(0..64) {
            let a = [x as f32, y as f32];
            assert_eq!(
                bayer4(a).to_bits(),
                unit(x, y, 2).to_bits(),
                "bayer4 at block ({x}, {y})"
            );
            let new = unit(x, y, 3) + crate::dither::bayer(1, x >> 1, y >> 1) as f32 / 16.0 - 0.5;
            assert_eq!(
                (bayer8(a) - 0.5).to_bits(),
                new.to_bits(),
                "bayer8 at block ({x}, {y})"
            );
            top = top.max(bayer8(a));
            sum += f64::from(bayer8(a));
            n += 1;
        }
    }
    assert!(
        (top - 75.0 / 64.0).abs() < 1e-6,
        "the old bayer8 runs to 1.17: {top}"
    );
    assert!(
        (sum / f64::from(n) - 0.586).abs() < 0.001,
        "and averages 0.586"
    );
}
