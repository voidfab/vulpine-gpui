//! The border beam as plain numbers. The spec decodes (Libraries.dev border-beam's own BeamSpecTests, ported), the
//! border's arc length closes on itself, its point and its coordinate are inverses, the CSS filter chain is the
//! identity at rest, and a frame's three layers read the spec.

use super::maths::{
    border_path, border_point, conic_fraction, css_ease, matrix, perimeter, ping_pong,
    rounded_rect_sdf, stops_alpha,
};
use super::spec::{parse_percent_pair, parse_pixel_pair, CssColor};
use super::*;

const SHAPES: [([f32; 2], f32); 6] = [
    ([174.0, 61.0], 20.0),
    ([100.0, 100.0], 16.0),
    ([220.0, 400.0], 14.0),
    ([35.0, 18.0], 18.0),
    ([50.0, 30.0], 0.0),
    ([80.0, 40.0], 40.0),
];

fn close(a: f32, b: f32, eps: f32) -> bool {
    (a - b).abs() <= eps
}

#[test]
fn the_spec_decodes() {
    let spec = BeamSpec::bundled();
    assert_eq!(spec.spec_version, "1.0.0");
    assert_eq!(spec.palettes.border.len(), 4);
    assert_eq!(spec.palettes.border["colorful"].border.len(), 9);
    assert_eq!(spec.palettes.small["colorful"].inner.len(), 8);
    assert!(spec.size_theme_presets["md"].contains_key("dark"));
    assert!(spec.size_theme_presets["sm"].contains_key("light"));
    assert_eq!(spec.defaults.duration.rotate, 1.96);
    assert_eq!(spec.rotate.beam_mask_stops.len(), 10);
    assert_eq!(spec.rotate.inner_edge_mask_px, 28.0);
    assert_eq!(spec.rotate.bloom_blur_px, 8.0);
    assert_eq!(spec.rotate.inner_gradient_derivation.size_scale, 0.9);
    // the decoder reads the whole upstream file, the families the beam does not draw included
    assert_eq!(
        BeamSpec::from_json(SPEC_JSON)
            .expect("decodes")
            .spec_version,
        "1.0.0"
    );
    assert!(BeamSpec::from_json("{}").is_err(), "an empty spec refused");
}

#[test]
fn css_values_parse() {
    let rgb = CssColor::css("rgb(255, 50, 100)").expect("rgb");
    assert_eq!(rgb.r, 1.0);
    assert!(close(rgb.g, 50.0 / 255.0, 1e-6));
    assert_eq!(rgb.a, 1.0);
    assert_eq!(
        CssColor::css("rgba(40, 140, 255, 0.5)").expect("rgba").a,
        0.5
    );
    assert_eq!(CssColor::css("transparent"), Some(CssColor::CLEAR));
    assert_eq!(CssColor::css("hsl(1, 2%, 3%)"), None);
    let p = parse_percent_pair("33% -7.4%");
    assert!(
        close(p[0], 0.33, 1e-6) && close(p[1], -0.074, 1e-6),
        "{p:?}"
    );
    assert_eq!(parse_pixel_pair("70px 40px"), [70.0, 40.0]);
}

/// The first test: the arc-length point at s = 0 and at s = the perimeter coincide (the border closes), for
/// pills, squares, a tall window and a sharp rectangle.
#[test]
fn the_border_closes_on_itself() {
    for (half, r) in SHAPES {
        let p = perimeter(half, r);
        let a = border_point(0.0, half, r);
        let b = border_point(p, half, r);
        assert!(
            close(a[0], b[0], 1e-3) && close(a[1], b[1], 1e-3),
            "{half:?} r {r}: {a:?} vs {b:?}"
        );
        // s = 0 is the top centre, as the CSS conic's 12 o'clock
        assert!(
            close(a[0], 0.0, 1e-4) && close(a[1], -half[1], 1e-4),
            "{a:?}"
        );
    }
}

/// The point at arc length s lies on the border (its SDF is 0, its inside distance 0) and reads back as s: the
/// coordinate and the point are inverses, and the points are evenly spaced (constant speed round the corners).
#[test]
fn the_arc_length_is_the_inverse_of_the_point() {
    for (half, r) in SHAPES {
        let p = perimeter(half, r);
        let n = 400;
        let mut last = border_point(0.0, half, r);
        let step = p / n as f32;
        for i in 0..n {
            let s = (i as f32 + 0.5) * step;
            let q = border_point(s, half, r);
            let sdf = rounded_rect_sdf(q, half, r);
            assert!(sdf.abs() < 2e-3, "{half:?} r {r} s {s}: sdf {sdf}");
            let c = border_path(q, half, r);
            assert!(close(c.perimeter, p, 1e-3));
            assert!(c.d.abs() < 2e-3, "{half:?} r {r} s {s}: d {}", c.d);
            assert!(
                close(c.s, s, 2e-3 * p.max(1.0)),
                "{half:?} r {r}: s {s} read back {}",
                c.s
            );
            // a sharp corner cuts its chord short; round ones keep it within a hair of the step
            let least = if r > 0.0 { 0.99 } else { 0.7 };
            if i > 0 {
                let chord = ((q[0] - last[0]).powi(2) + (q[1] - last[1]).powi(2)).sqrt();
                assert!(
                    chord <= step + 1e-3 && chord >= step * least,
                    "{half:?} r {r}: chord {chord} step {step}"
                );
            }
            last = q;
        }
    }
}

/// Inside, the coordinate's d is the distance in from the border (the rounded rect's SDF negated, near the edges).
#[test]
fn inside_distance_is_the_sdf_near_the_edge() {
    let (half, r) = ([174.0, 61.0], 20.0);
    for q in [[0.0, -55.0], [170.0, 0.0], [-100.0, 58.0], [160.0, -50.0]] {
        let c = border_path(q, half, r);
        let sdf = rounded_rect_sdf(q, half, r);
        assert!(close(c.d, -sdf, 1e-3), "{q:?}: d {} sdf {sdf}", c.d);
    }
}

/// The CSS conic's fraction: 0 at 12 o'clock, a quarter at 3, clockwise in a y-down space; on a square the arc
/// fraction at the border runs with it at the edges' midpoints.
#[test]
fn conic_and_arc_agree_at_the_midpoints() {
    let c = [0.0, 0.0];
    assert!(close(conic_fraction([0.0, -10.0], c), 0.0, 1e-6));
    assert!(close(conic_fraction([10.0, 0.0], c), 0.25, 1e-6));
    assert!(close(conic_fraction([0.0, 10.0], c), 0.5, 1e-6));
    assert!(close(conic_fraction([-10.0, 0.0], c), 0.75, 1e-6));
    let (half, r) = ([100.0, 100.0], 16.0);
    let p = perimeter(half, r);
    for (q, want) in [
        ([0.0, -100.0], 0.0),
        ([100.0, 0.0], 0.25),
        ([0.0, 100.0], 0.5),
        ([-100.0, 0.0], 0.75),
    ] {
        let s = border_path(q, half, r).s / p;
        assert!(close(s, want, 1e-4), "{q:?}: {s}");
    }
}

#[test]
fn stops_and_curves() {
    let stops = [
        [0.0, 0.0],
        [0.3, 0.0],
        [0.52, 1.0],
        [0.8, 1.0],
        [0.95, 0.0],
        [1.0, 0.0],
    ];
    assert_eq!(stops_alpha(&stops, 0.1), 0.0);
    assert!(close(stops_alpha(&stops, 0.41), 0.5, 1e-5));
    assert_eq!(stops_alpha(&stops, 0.6), 1.0);
    assert_eq!(stops_alpha(&[], 0.5), 1.0);
    assert!(ping_pong(0.0).abs() < 1e-7);
    assert!(close(ping_pong(0.5), 1.0, 1e-7));
    assert!(close(ping_pong(0.25), 0.5, 1e-6));
    assert_eq!(css_ease(0.0), 0.0);
    assert_eq!(css_ease(1.0), 1.0);
    let mid = css_ease(0.5);
    assert!(mid > 0.7 && mid < 0.9, "{mid}");
}

#[test]
fn the_filter_chain_is_the_identity_at_rest() {
    let m = matrix::composed(0.0, 1.0, 1.0);
    let id = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
    for (a, b) in m.iter().zip(id) {
        assert!(close(*a, b, 1e-5), "{m:?}");
    }
}

// ------------------------------------------------------------------------------------------------ a frame

fn md(palette: Spectrum) -> Beam {
    Beam {
        palette,
        ..Beam::default()
    }
}

/// A frame's three layers read the spec: md on a dark ground (`sizeThemePresets.md.dark`), mono at half strength
/// with no filter, a light ground's stops on black.
#[test]
fn a_frame_reads_the_spec() {
    let (card, r) = REFERENCE_CARD;
    let f = md(Spectrum::Colorful).paint(card, r, 0.0);
    let [inner, stroke, bloom] = &f.layers;
    assert_eq!(
        (inner.kind, stroke.kind, bloom.kind),
        (Kind::Inner, Kind::Stroke, Kind::Bloom)
    );
    assert!(
        close(stroke.opacity, 0.26, 1e-6)
            && close(inner.opacity, 0.42, 1e-6)
            && close(bloom.opacity, 0.24, 1e-6)
    );
    assert_eq!(stroke.blobs.len(), 9);
    assert_eq!(inner.blobs.len(), 9);
    // the inner glow's blobs are the border's at 0.9 size (rounded) and alpha 0.45
    assert_eq!(inner.blobs[0].geo[0], 63.0);
    assert_eq!(inner.blobs[0].color[3], 0.45);
    assert_eq!(inner.edge_mask, 28.0);
    assert_eq!(inner.shadow_blur, 9.0);
    assert_eq!(bloom.blur, 8.0);
    assert_eq!(stroke.mask.len(), 10);
    assert!(close(stroke.mask[4][0], 0.52, 1e-6));
    assert!(!stroke.bg_black);
    // a blob's centre: "33% -7.4%" of 348 x 122
    assert!(close(stroke.blobs[0].geo[2], 0.33 * 348.0, 1e-3));
    assert!(close(stroke.blobs[0].geo[3], -0.074 * 122.0, 1e-3));
    let mono = md(Spectrum::Mono).paint(card, r, 0.0);
    assert!(close(mono.layers[1].opacity, 0.13, 1e-6), "mono at half");
    assert_eq!(
        mono.layers[1].matrix,
        maths::matrix::IDENTITY,
        "mono has no filter"
    );
    assert_eq!(mono.layers[0].blobs[0].color[3], 0.225);
    let light = Beam {
        lightness: Lightness::Light,
        ..Beam::default()
    }
    .paint(card, r, 0.0);
    assert!(light.layers[1].bg_black);
    assert!(close(light.layers[1].opacity, 0.12, 1e-6));
    let sm = Beam {
        size: Size::Sm,
        ..Beam::default()
    }
    .paint([70.0, 36.0], 32.0, 0.0);
    assert_eq!(sm.radius, 18.0, "the radius clamps to half the short side");
    assert_eq!(sm.layers[0].edge_mask, 0.0);
    assert_eq!(sm.layers[0].blobs.len(), 8);
}

/// Opal keeps colorful's blobs where they are and colours each from the spectrum by where it sits round the card.
#[test]
fn opal_recolours_colorfuls_blobs() {
    let (card, r) = REFERENCE_CARD;
    let colorful = md(Spectrum::Colorful).paint(card, r, 0.0);
    let opal = md(Spectrum::Opal).paint(card, r, 0.0);
    for (c, o) in colorful.layers[1].blobs.iter().zip(&opal.layers[1].blobs) {
        assert_eq!(c.geo, o.geo, "the same place and size");
        let at = maths::conic_fraction([o.geo[2], o.geo[3]], [card[0] / 2.0, card[1] / 2.0]);
        let want = opal_at(at);
        assert_eq!([o.color[0], o.color[1], o.color[2]], want);
    }
    assert_ne!(
        colorful.layers[1].blobs[0].color,
        opal.layers[1].blobs[0].color
    );
}

#[test]
fn the_window_turns_with_time_and_the_hue_drifts() {
    let (card, r) = REFERENCE_CARD;
    let beam = md(Spectrum::Colorful);
    assert!(
        close(beam.angle_at(0.49, card, r), 0.25, 1e-5),
        "upstream's snapshot frame"
    );
    assert!(close(beam.hue_at(0.0), -30.0, 1e-4));
    assert!(close(beam.hue_at(6.0), 30.0, 1e-3));
    assert_eq!(
        md(Spectrum::Mono).hue_at(6.0),
        0.0,
        "mono holds its colours"
    );
    // by arc length the lap keeps the reference card's speed: a card twice as long all round takes twice as long
    let arc = Beam {
        travel: Travel::ArcLength,
        ..Beam::default()
    };
    assert!(close(arc.lap_seconds(card, r), 1.96, 1e-4));
    let big = arc.lap_seconds([440.0, 640.0], 14.0);
    let ratio = perimeter([220.0, 320.0], 14.0) / perimeter([174.0, 61.0], 20.0);
    assert!(close(big, 1.96 * ratio, 1e-3), "{big}");
    assert_eq!(
        md(Spectrum::Colorful).lap_seconds([440.0, 640.0], 14.0),
        1.96
    );
}

/// The twin: nothing at fade 0; light on the border where the window is open and none where it is shut; the card's
/// middle dark; every pixel it lights inside the strips the painter draws.
#[test]
fn the_twin_lights_the_border_inside_the_strips() {
    let (card, r) = REFERENCE_CARD;
    let beam = md(Spectrum::Colorful);
    let dark = beam.frame(card, r, 0.25, 0.0, 0.0);
    assert!(dark.is_dark());
    assert_eq!(dark.shade([0.5, 61.0]), [0.0; 4]);
    let f = beam.paint(card, r, 0.49);
    assert!(!f.is_dark());
    // the window at a quarter turn is open from 0.77 to 1.05 of the turn: the top left lit, the right side shut
    let lit = f.shade([20.0, 0.5]);
    assert!(lit[3] > 0.02, "{lit:?}");
    let shut = f.shade([347.5, 61.0]);
    assert!(shut[3] < lit[3] * 0.2, "{shut:?} vs {lit:?}");
    assert_eq!(f.shade([174.0, 61.0])[3], 0.0, "the middle");
    let strips = f.strips();
    assert_eq!(strips.len(), 4);
    let pad = f.pad();
    assert_eq!(pad, 24.0);
    let inside = |q: [f32; 2]| {
        strips
            .iter()
            .any(|[x, y, w, h]| q[0] >= *x && q[0] <= x + w && q[1] >= *y && q[1] <= y + h)
    };
    let mut lit_px = 0;
    let mut y = -pad;
    while y < card[1] + pad {
        let mut x = -pad;
        while x < card[0] + pad {
            let c = f.shade([x, y]);
            if c[3] > 1.0 / 512.0 {
                lit_px += 1;
                assert!(inside([x, y]), "lit outside the strips at {x},{y}: {c:?}");
            }
            x += 1.5;
        }
        y += 1.5;
    }
    assert!(lit_px > 500, "{lit_px}");
}

/// The GPU buffers say what the layers say: counts and first indices, the matrix by rows.
#[test]
fn the_packed_buffers_index_the_layers() {
    let (card, r) = REFERENCE_CARD;
    let f = md(Spectrum::Ocean).paint(card, r, 0.3);
    let p = f.packed();
    assert_eq!(p.blobs.len(), 18);
    let [inner, stroke, bloom] = p.layers;
    assert_eq!(inner.b[..2], [0.0, 9.0]);
    assert_eq!(stroke.b[..2], [9.0, 9.0]);
    assert_eq!(bloom.b[1], 0.0);
    assert_eq!(stroke.b[3], 11.0, "the white stops");
    assert_eq!(stroke.c[1], 10.0, "the window's stops");
    assert_eq!(bloom.b[3], 13.0, "the bloom's stops");
    assert_eq!(bloom.c[3], 8.0);
    assert_eq!(p.stops.len(), 10 + 11 + 10 + 13);
    assert_eq!(
        bloom.d[..2],
        [0.58, 0.82],
        "the bloom is lit from 58 % to 82 % of a turn"
    );
    assert_eq!(f.layers[0].lit_span(), (0.0, 1.0), "no stops: everywhere");
    let m = f.layers[1].matrix;
    assert_eq!(stroke.m[1], [m[3], m[4], m[5], 0.0]);
    assert_eq!(
        std::mem::size_of::<Params>(),
        64 + 3 * 128,
        "beam.metal's BeamParams"
    );
}

/// The WGSL twin is valid WGSL (naga, the kit's wgpu), its functions called from a fragment.
#[cfg(all(feature = "glamour", target_os = "macos"))]
#[test]
fn the_wgsl_maths_validate() {
    use vulpine_gpui_surface::wgpu::naga;
    let src = format!(
        "{}\n@fragment fn fs(@builtin(position) p: vec4f) -> @location(0) vec4f {{\n  let c = beam_border_path(p.xy, vec2f(100.0, 50.0), 12.0);\n  let q = beam_border_point(c.x, vec2f(100.0, 50.0), 12.0);\n  let a = beam_conic_fraction(q, vec2f(0.0)) + beam_rounded_rect_sdf(q, vec2f(100.0, 50.0), 12.0);\n  return beam_src_over(vec4f(a), vec4f(c, 1.0));\n}}\n",
        WGSL
    );
    let module =
        naga::front::wgsl::parse_str(&src).unwrap_or_else(|e| panic!("{}", e.emit_to_string(&src)));
    naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::default(),
    )
    .validate(&module)
    .unwrap_or_else(|e| panic!("{e:?}"));
}
