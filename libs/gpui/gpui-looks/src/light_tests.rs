//! The light's CPU half: the error function, the closed-form blurs (exact and linear, so a split mark sums to the
//! whole), the kernel's reach, the raster, the trail's decay, the uniforms' layout and the glyph skeletons. The GPU
//! half (the shader drawing the same sums) is held by `vulpine_gpui_components::light`'s headless test.

use super::*;

fn rgba(r: f32, g: f32, b: f32) -> Rgba {
    Rgba { r, g, b, a: 1.0 }
}

const LIT: Rgba = Rgba {
    r: 0.77,
    g: 0.93,
    b: 0.30,
    a: 1.0,
};

fn close(a: f32, b: f32, tol: f32) -> bool {
    (a - b).abs() <= tol
}

#[test]
fn the_error_function_matches_its_table() {
    for (x, want) in [
        (0.0, 0.0),
        (0.5, 0.520_499_9),
        (1.0, 0.842_700_8),
        (2.0, 0.995_322_3),
        (-1.0, -0.842_700_8),
    ] {
        assert!(
            close(erf(x), want, 2e-6),
            "erf({x}) = {} want {want}",
            erf(x)
        );
    }
}

#[test]
fn a_blurred_box_keeps_its_light_and_halves_at_its_edge() {
    // Deep inside a wide box the blur changes nothing; on its edge half the light reaches; its total is its width.
    assert!(close(band(0.0, 50.0, 2.0), 1.0, 1e-6));
    assert!(close(band(50.0, 50.0, 2.0), 0.5, 1e-4));
    assert!(band(60.0, 50.0, 2.0) < 1e-4);
    let (h, sigma, step) = (3.0, 1.5, 0.01);
    let total: f32 = (-2000..2000)
        .map(|i| band(i as f32 * step, h, sigma) * step)
        .sum();
    assert!(close(total, 2.0 * h, 1e-3), "{total}");
}

#[test]
fn a_bar_split_in_two_lights_as_the_whole_bar() {
    // Blur is linear: the two halves' light sums to the whole's at every point (what lets a ramp or a row split).
    let whole = Light::new(
        vec![Emitter::segment([10.0, 20.0], [70.0, 50.0], 4.0, LIT)],
        Bloom::CELL,
    );
    let halves = Light::new(
        vec![
            Emitter::segment([10.0, 20.0], [40.0, 35.0], 4.0, LIT),
            Emitter::segment([40.0, 35.0], [70.0, 50.0], 4.0, LIT),
        ],
        Bloom::CELL,
    );
    for (x, y) in [
        (40.0, 35.0),
        (41.0, 37.0),
        (12.0, 18.0),
        (72.0, 55.0),
        (40.0, 40.0),
    ] {
        let (a, b) = (whole.radiance(x, y), halves.radiance(x, y));
        for c in 0..3 {
            assert!(
                close(a[c], b[c], 1e-4),
                "({x}, {y}) channel {c}: {} vs {}",
                a[c],
                b[c]
            );
        }
    }
}

#[test]
fn an_arc_split_in_two_lights_as_the_whole_arc() {
    let (c, r) = ([100.0, 100.0], 60.0);
    let (from, to) = (160f32.to_radians(), 340f32.to_radians());
    let mid = (from + to) / 2.0;
    let whole = Light::new(
        vec![Emitter::arc(c, r, 16.0, from, to, [LIT, LIT])],
        Bloom::FIGURE,
    );
    let halves = Light::new(
        vec![
            Emitter::arc(c, r, 16.0, from, mid, [LIT, LIT]),
            Emitter::arc(c, r, 16.0, mid, to, [LIT, LIT]),
        ],
        Bloom::FIGURE,
    );
    for deg in [165.0f32, 200.0, 250.0, 251.0, 300.0, 345.0] {
        let a = deg.to_radians();
        for rr in [r - 10.0, r, r + 9.0] {
            let (x, y) = (c[0] + rr * a.cos(), c[1] + rr * a.sin());
            let (p, q) = (whole.radiance(x, y), halves.radiance(x, y));
            assert!(
                close(p[1], q[1], 1e-4),
                "{deg} deg r {rr}: {} vs {}",
                p[1],
                q[1]
            );
        }
    }
    // The ramp runs from the first color at `from` to the second at `to`.
    let red = rgba(1.0, 0.0, 0.0);
    let green = rgba(0.0, 1.0, 0.0);
    let ramp = Light::new(
        vec![Emitter::arc(c, r, 16.0, from, to, [red, green])],
        Bloom::FIGURE,
    );
    let at = |deg: f32| {
        let a = deg.to_radians();
        ramp.radiance(c[0] + r * a.cos(), c[1] + r * a.sin())
    };
    assert!(at(175.0)[0] > at(175.0)[1], "red near the start");
    assert!(at(325.0)[1] > at(325.0)[0], "green near the end");
    // Past the arc's ends (round the open bottom) the light falls away.
    assert!(at(90.0)[0] + at(90.0)[1] < 1e-3);
}

#[test]
fn a_small_disc_stays_faint_and_a_big_one_is_a_plateau() {
    let small = Light::new(vec![Emitter::disc(0.0, 0.0, 1.0, LIT)], Bloom::CORE);
    let big = Light::new(vec![Emitter::disc(0.0, 0.0, 40.0, LIT)], Bloom::CORE);
    let peak = |l: &Light| l.radiance(0.0, 0.0)[1] / LIT.g;
    let full = Bloom::CORE.tight_gain + Bloom::CORE.wide_gain;
    assert!(peak(&small) < 0.2 * full, "{}", peak(&small));
    assert!(close(peak(&big), full, 0.02), "{} vs {full}", peak(&big));
    // And it falls off with distance, to nothing past the pad.
    assert!(small.radiance(5.0, 0.0)[1] < small.radiance(1.0, 0.0)[1]);
    let pad = small.pad();
    assert!(small.radiance(pad + 1.0, 0.0)[1] < 0.02 * small.radiance(0.0, 0.0)[1]);
}

#[test]
fn the_pad_reaches_past_the_wide_lobe() {
    let l = Light::new(
        vec![Emitter::rect(0.0, 0.0, 10.0, 10.0, LIT)],
        Bloom::FIGURE,
    );
    assert_eq!(l.pad(), (REACH * Bloom::FIGURE.wide).ceil());
    // Past the pad from the box's edge the light is under 2 % of the edge's.
    let edge = l.radiance(10.0, 5.0)[1];
    let past = l.radiance(10.0 + l.pad(), 5.0)[1];
    assert!(past < 0.02 * edge, "{past} vs {edge}");
    let trailing = l.clone().trail(
        Trail {
            sigma: 9.0,
            ..Trail::P31
        },
        1,
        0.0,
    );
    assert_eq!(trailing.pad(), 27.0);
}

#[test]
fn the_raster_darkens_its_lines_only_and_rests_at_one_without_depth() {
    let r = Scanlines::CRT;
    assert!(close(r.at(0.0), 1.0 - r.depth, 1e-6), "on a line");
    assert!(close(r.at(r.pitch / 2.0), 1.0, 1e-6), "between lines");
    assert_eq!(
        Scanlines {
            pitch: 3.0,
            depth: 0.0
        }
        .at(0.0),
        1.0
    );
    assert_eq!(
        Scanlines {
            pitch: 0.0,
            depth: 0.5
        }
        .at(0.0),
        1.0
    );
}

#[test]
fn a_trail_decays_on_the_elements_clock() {
    let t = Trail::P31;
    assert_eq!(
        t.decay(0.0),
        1.0,
        "a frame at the same instant keeps it all"
    );
    assert!(close(t.decay(f64::from(t.tau)), (-1.0f32).exp(), 1e-5));
    assert_eq!(t.decay(-0.1), 0.0, "a clock that ran back starts afresh");
    assert_eq!(t.decay(f64::NAN), 0.0);
    // Gone (under 1 %) well inside half a second, the gap past which a trail starts afresh.
    assert!(t.decay(Trail::GAP) < 0.01);
}

#[test]
fn the_uniforms_keep_the_shaders_layout() {
    assert_eq!(std::mem::size_of::<Params>(), 80);
    assert_eq!(std::mem::offset_of!(Params, scale), 16);
    assert_eq!(std::mem::offset_of!(Params, count), 24);
    assert_eq!(std::mem::offset_of!(Params, lobes), 32);
    assert_eq!(std::mem::offset_of!(Params, raster), 48);
    assert_eq!(std::mem::offset_of!(Params, trail), 64);
    // The shader declares the same members in the same order.
    let order = [
        "float2 origin",
        "float2 size",
        "float scale",
        "float opacity",
        "uint count",
        "uint clips",
        "float4 lobes",
        "float4 raster",
        "float4 trail",
    ];
    let mut at = 0;
    for member in order {
        let found = MSL[at..]
            .find(member)
            .unwrap_or_else(|| panic!("{member} after byte {at}"));
        at += found + member.len();
    }
    for f in [
        "light_vertex",
        "light_glow",
        "light_trail_vertex",
        "light_trail",
        "light_erf",
        "light_band",
    ] {
        assert!(MSL.contains(f), "{f}");
    }
    // At most 48 emitters of 64 bytes, under Metal's 4 KB of inline bytes with the clips.
    const { assert!(MAX_EMITTERS * EMITTER_FLOATS * 4 + 8 * 48 <= 4096) };
}

#[test]
fn the_params_carry_the_kernel_raster_and_trail() {
    let light = Light::new(vec![Emitter::disc(4.0, 4.0, 2.0, LIT)], Bloom::CORE)
        .raster(Scanlines::CRT)
        .trail(Trail::P31, 7, 1.5);
    let p = Params::new(&light, [10.0, 20.0], [30.0, 40.0], 2.0, 0.5, 1, 0.8);
    assert_eq!(p.count, 1);
    assert_eq!(p.lobes, [3.0, 11.0, 0.85, 0.45]);
    assert_eq!(p.raster, [3.0, 0.45, 1.0, Trail::P31.gain]);
    assert_eq!(p.trail[1], 0.8);
    let bare = Params::new(
        &Light::new(vec![], Bloom::CELL),
        [0.0; 2],
        [1.0; 2],
        f32::NAN,
        9.0,
        0,
        1.0,
    );
    assert_eq!(
        (bare.scale, bare.opacity, bare.count, bare.raster[2]),
        (1.0, 1.0, 0, 0.0)
    );
}

#[test]
fn packing_caps_the_emitters_and_drops_the_dark_ones() {
    let many: Vec<Emitter> = (0..80)
        .map(|i| Emitter::rect(i as f32 * 4.0, 0.0, 3.0, 3.0, LIT))
        .collect();
    let mut light = Light::new(many, Bloom::CELL);
    assert_eq!(light.packed().len(), MAX_EMITTERS);
    light.emitters = vec![Emitter::rect(0.0, 0.0, 3.0, 3.0, LIT).gain(0.0)];
    assert!(light.packed().is_empty());
    assert!(light.is_dark());
    // A rect is a bar along its longer side, its half-width half the shorter.
    let p = Emitter::rect(2.0, 4.0, 10.0, 6.0, LIT).pack();
    assert_eq!(&p[..7], &[0.0, 7.0, 7.0, 1.0, 0.0, 5.0, 3.0]);
    let tall = Emitter::rect(0.0, 0.0, 2.0, 8.0, LIT).pack();
    assert_eq!((tall[3], tall[4], tall[5], tall[6]), (0.0, 1.0, 4.0, 1.0));
    assert_eq!(
        Emitter::rect(0.0, 0.0, 2.0, 2.0, LIT)
            .offset(3.0, 1.0)
            .extent(),
        [3.0, 1.0, 5.0, 3.0]
    );
}

#[test]
fn every_digit_has_a_skeleton_inside_its_cell_and_other_characters_light_their_box() {
    for d in '0'..='9' {
        let strokes = glyph::strokes(d).unwrap_or_else(|| panic!("{d}"));
        assert!(!strokes.is_empty());
        for (a, b) in strokes {
            for p in [a, b] {
                assert!(
                    (0.0..=1.0).contains(&p[0]) && (0.0..=1.0).contains(&p[1]),
                    "{d}: {p:?}"
                );
            }
        }
    }
    let ink = [10.0, 20.0, 30.0, 60.0];
    let eight = glyph::emit('8', ink, 3.0, LIT);
    assert_eq!(eight.len(), 7);
    for e in &eight {
        let [x0, y0, x1, y1] = e.extent();
        assert!(
            x0 >= ink[0] - 1.5 && x1 <= ink[2] + 1.5 && y0 >= ink[1] - 1.5 && y1 <= ink[3] + 1.5,
            "{e:?}"
        );
    }
    assert!(glyph::emit(' ', ink, 3.0, LIT).is_empty());
    assert_eq!(
        glyph::emit('.', [0.0, 0.0, 4.0, 4.0], 3.0, LIT),
        vec![Emitter::disc(2.0, 2.0, 2.0, LIT)]
    );
    assert_eq!(glyph::emit(':', [0.0, 0.0, 4.0, 20.0], 3.0, LIT).len(), 2);
    let k = glyph::emit('k', ink, 3.0, LIT);
    assert_eq!(k.len(), 1);
    assert!(matches!(k[0], Emitter::Bar { gain, .. } if gain < 0.5));
}

#[test]
fn a_figures_light_is_brightest_on_its_strokes() {
    // The glow of an '8' is brighter on its middle stroke than in its counters, and dark past its pad.
    let light = Light::new(
        glyph::emit('8', [0.0, 0.0, 24.0, 30.0], 3.6, LIT),
        Bloom::FIGURE,
    );
    let on = light.radiance(12.0, 15.0)[1];
    let counter = light.radiance(12.0, 8.0)[1];
    assert!(on > counter, "{on} vs {counter}");
    assert!(light.radiance(24.0 + light.pad() + 2.0, 15.0)[1] < 0.02 * on);
}
