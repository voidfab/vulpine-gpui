//! The liquid-metal material's CPU half: the sheet's opacity mask, the same time giving the same bytes, the presets,
//! the rim's coverage, the dent and its pointer seam, and the glow's tracker.

use super::dent::{self, membrane, Dent, DentConfig};
use super::frame;
use super::hotspot::{self, GlowConfig, Hotspot};
use super::*;

#[test]
fn the_shader_names_its_entry_points_and_its_uniforms_match_the_struct() {
    for name in [
        "vertex MetalOut metal_vertex",
        "fragment float4 metal_fragment",
        "struct MetalParams",
    ] {
        assert!(MSL.contains(name), "{name}");
    }
    // Eight scalars (32 bytes) then eleven float4s, as MetalParams declares them.
    assert_eq!(std::mem::size_of::<Params>(), 32 + 18 * 16);
    let fields = [
        "float2 origin",
        "float2 size",
        "float scale",
        "float opacity",
        "uint clips",
        "float radius",
        "float4 ring",
        "float4 sheet",
        "float4 tint",
        "float4 back",
        "float4 look0",
        "float4 look1",
        "float4 dent0",
        "float4 dent1",
        "float4 glow0",
        "float4 glow1",
        "float4 glow2",
        "float4 mode",
        "float4 light",
        "float4 src",
        "float4 occ",
        "float4 refl",
        "float4 mask",
        "float4 ink",
    ];
    let mut at = 0;
    for f in fields {
        let found = MSL[at..].find(f).unwrap_or_else(|| panic!("{f} in order"));
        at += found + f.len();
    }
}

#[test]
fn the_sheets_outermost_sliver_is_clear_and_its_inside_opaque() {
    assert!(
        sheet_opacity([0.0005, 0.5]) < 0.01,
        "{}",
        sheet_opacity([0.0005, 0.5])
    );
    assert!(sheet_opacity([0.5, 0.9995]) < 0.01);
    for uv in [[0.5, 0.5], [0.2, 0.3], [0.8, 0.7], [0.1, 0.5]] {
        assert!(
            (sheet_opacity(uv) - 1.0).abs() < 1e-5,
            "{uv:?}: {}",
            sheet_opacity(uv)
        );
    }
}

#[test]
fn the_same_time_gives_the_same_bytes_and_time_moves_the_stripes() {
    let look = MetalLook::default();
    let grid: Vec<[f32; 2]> = (0..12)
        .flat_map(|j| (0..36).map(move |i| [0.05 + i as f32 * 0.025, 0.2 + j as f32 * 0.05]))
        .collect();
    let a: Vec<[u32; 4]> = grid
        .iter()
        .map(|uv| look.sample(*uv, 3.7).map(f32::to_bits))
        .collect();
    let b: Vec<[u32; 4]> = grid
        .iter()
        .map(|uv| look.sample(*uv, 3.7).map(f32::to_bits))
        .collect();
    assert_eq!(a, b, "paused: the same frame, bit for bit");
    let moved = grid
        .iter()
        .filter(|uv| (look.luminance(**uv, 3.7) - look.luminance(**uv, 4.2)).abs() > 0.05)
        .count();
    assert!(
        moved > grid.len() / 10,
        "half a second moves the stripes ({moved} of {})",
        grid.len()
    );
}

#[test]
fn the_material_is_bright_and_dark_stripes_inside_the_unit_range() {
    for preset in [Alloy::Chromatic, Alloy::Silver, Alloy::Gold] {
        for ground in [Ground::Dark, Ground::Light] {
            let look = MetalLook::preset(preset, ground);
            let (mut lo, mut hi) = (f32::MAX, f32::MIN);
            for j in 0..20 {
                for i in 0..60 {
                    let uv = [0.1 + i as f32 * 0.0133, 0.15 + j as f32 * 0.035];
                    let c = look.sample(uv, 1.3);
                    assert!(
                        c.iter()
                            .all(|v| v.is_finite() && (-1e-4..=1.0001).contains(v)),
                        "{preset:?} {uv:?} {c:?}"
                    );
                    let l = look.luminance(uv, 1.3);
                    lo = lo.min(l);
                    hi = hi.max(l);
                }
            }
            assert!(
                hi > 0.6 && lo < 0.25,
                "{preset:?} {ground:?}: stripes from {lo} to {hi}"
            );
        }
    }
}

#[test]
fn the_presets_are_metal_fxs_and_the_palette_hook_tints_alone() {
    let gold = MetalLook::preset(Alloy::Gold, Ground::Dark);
    assert_eq!(gold.speed, 0.85);
    assert!((gold.tint[0] - 1.0).abs() < 1e-6 && (gold.tint[3] - 0.8).abs() < 1e-6);
    assert_eq!(Alloy::parse("silver"), Some(Alloy::Silver));
    assert_eq!(Alloy::parse("opal"), None);
    let opal = MetalLook::default().tinted([0.62, 0.86, 0.94], 0.5);
    assert_eq!(opal.tint, [0.62, 0.86, 0.94, 0.5]);
    assert_eq!(
        MetalLook {
            tint: MetalLook::default().tint,
            ..opal
        },
        MetalLook::default()
    );
}

#[test]
fn a_rim_covers_its_edge_and_leaves_its_inside_clear() {
    let ring = Ring::new([80.0, 20.0], 10.0, 2.0, MetalLook::default());
    assert!((ring.cover([40.0, 1.0], 2.0) - 1.0).abs() < 1e-6);
    assert_eq!(ring.cover([40.0, 10.0], 2.0), 0.0);
    assert_eq!(ring.cover([40.0, -2.0], 2.0), 0.0);
    assert!((ring.cover([1.0, 10.0], 2.0) - 1.0).abs() < 1e-6);
    let fill = Ring::new([80.0, 20.0], 10.0, 0.0, MetalLook::default());
    assert!(
        (fill.cover([40.0, 10.0], 2.0) - 1.0).abs() < 1e-6,
        "width 0 fills"
    );
    assert_eq!(ring.pixel([40.0, 10.0], 2.0), [0.0; 4]);
    assert_eq!(ring.pad(), 1.0);
    // The pill's corner never exceeds half its height.
    assert_eq!(
        Ring::new([80.0, 20.0], 999.0, 2.0, MetalLook::default()).corner(),
        10.0
    );
}

#[test]
fn compact_rims_hold_a_continuous_mid_tone_under_the_specular() {
    for alloy in Alloy::ALL {
        let ring = Ring::new([96., 20.], 10., 1.5, MetalLook::preset(alloy, Ground::Dark));
        for x in 10..86 {
            let [r, g, b, a] = ring.pixel([x as f32, 0.75], 2.);
            let luma = (0.2126 * r + 0.7152 * g + 0.0722 * b) / a;
            assert!((0.14..=0.89).contains(&luma), "{alloy:?} {x}: {luma}");
        }
    }
}

#[test]
fn the_sheet_window_is_metal_fxs_mapping() {
    let s = Sheet::new([140.0, 40.0], 1.0);
    assert_eq!(s.uv([0.0, 0.0]), [0.0, 0.0]);
    assert_eq!(s.uv([140.0, 40.0]), [1.0, 1.0]);
    let small = Sheet::new([70.0, 20.0], 1.0);
    assert_eq!(small.uv([0.0, 0.0]), [0.25, 0.25]);
    assert_eq!(small.uv([35.0, 10.0]), [0.5, 0.5]);
}

#[test]
fn the_membrane_moves_a_point_toward_the_pointer_and_falls_off() {
    let near = membrane([10.0, 0.0], [12.0, 0.0], 4.0, 0.5);
    // Two px apart under sigma 4: 2 * 0.5 * exp(-4 / 32).
    let want = 2.0 * 0.5 * (-4.0f32 / 32.0).exp();
    assert!((near[0] - want).abs() < 1e-6 && near[1] == 0.0, "{near:?}");
    let far = membrane([10.0, 0.0], [40.0, 0.0], 4.0, 0.5);
    assert!(far[0].abs() < 1e-6, "{far:?}");
    assert_eq!(membrane([1.0, 2.0], [3.0, 4.0], 4.0, 0.0), [0.0, 0.0]);
    let away = membrane([10.0, 0.0], [12.0, 0.0], 4.0, -0.5);
    assert!(away[0] < 0.0);
}

#[test]
fn the_dent_rests_with_no_pointer_dents_toward_the_centre_and_springs_back() {
    let size = [96.0, 24.0];
    let cfg = DentConfig::for_size(size);
    let mut d = Dent::default();
    assert_eq!(
        d.step(1.0 / 60.0, None, false, size, 12.0, &cfg),
        None,
        "at rest: no field"
    );
    // A pointer just inside the top edge: the rim is pressed down, toward the centre.
    let mut field = None;
    for _ in 0..30 {
        field = d.step(1.0 / 60.0, Some([40.0, 2.0]), false, size, 12.0, &cfg);
    }
    let f = field.expect("a dent under the pointer");
    assert!(f.push[1] > 0.3, "pressed toward the centre: {f:?}");
    let moved = f.displacement([40.0, 0.0]);
    assert!(
        moved[1] > 0.3,
        "the top edge under the pointer moves down: {moved:?}"
    );
    let far = f.displacement([95.0, 23.0]);
    assert!(
        far[1].abs() < moved[1] / 4.0,
        "the far corner barely moves: {far:?}"
    );
    // The pointer leaves: back at rest within two seconds.
    let mut steps = 0;
    while d.step(1.0 / 60.0, None, false, size, 12.0, &cfg).is_some() {
        steps += 1;
        assert!(steps < 120, "springs back within two seconds");
    }
    assert!(d.at_rest());
}

#[test]
fn the_boundary_point_is_on_the_pills_outline() {
    let p = dent::boundary_point([96.0, 24.0], 12.0, [0.0, -1.0]);
    assert!((p[0] - 48.0).abs() < 1e-4 && p[1].abs() < 1e-4, "{p:?}");
    let q = dent::boundary_point([96.0, 24.0], 12.0, [1.0, 0.0]);
    assert!(
        (q[0] - 96.0).abs() < 1e-4 && (q[1] - 12.0).abs() < 1e-4,
        "{q:?}"
    );
}

#[test]
fn a_frozen_glow_reuses_its_samples_until_the_rim_changes() {
    let calls = std::cell::Cell::new(0);
    let sample = |_: [f32; 2]| {
        calls.set(calls.get() + 1);
        [0.6, 0.4, 0.2, 1.]
    };
    let mut rim = Hotspot::default();
    rim.configure([96., 24.], 12.);
    let first = rim.tick(250., &sample, None).unwrap();
    calls.set(0);
    rim.configure([96., 24.], 12.);
    assert_eq!(rim.tick(250., &sample, None), Some(first));
    assert_eq!(calls.get(), 0, "a parked rim must not resample the shader");
    rim.configure([56., 22.], 11.);
    rim.tick(250., &sample, None);
    assert_eq!(
        calls.get(),
        rim.points().len(),
        "fresh perimeter, one read per point"
    );
}

#[test]
fn the_glow_rests_on_the_brightest_point_dwells_then_moves() {
    let size = [96.0, 24.0];
    let mut h = Hotspot::new(GlowConfig::default());
    h.configure(size, 12.0);
    assert_eq!(h.points().len(), 16);
    let total = hotspot::perimeter([93.0, 21.0], 10.5);
    assert!((total - (2.0 * 72.0 + std::f32::consts::TAU * 10.5)).abs() < 1e-3);
    // Bright at the left end first.
    let left = |p: [f32; 2]| {
        if p[0] < 20.0 {
            [0.9, 0.9, 0.9, 1.0]
        } else {
            [0.1, 0.1, 0.1, 1.0]
        }
    };
    let g = h.tick(0.0, &left, None).expect("a glow");
    assert!(g.point[0] < 20.0, "{g:?}");
    // Brighter at the right end inside the dwell: it stays.
    let right = |p: [f32; 2]| {
        if p[0] > 76.0 {
            [1.0, 1.0, 1.0, 1.0]
        } else {
            [0.1, 0.1, 0.1, 1.0]
        }
    };
    let g = h.tick(500.0, &right, None).expect("a glow");
    assert!(g.point[0] < 20.0, "dwells: {g:?}");
    // After the dwell it fades out and comes back at the right end.
    let mut t = 1600.0;
    let mut last = g;
    while t < 3000.0 {
        last = h.tick(t, &right, None).expect("a glow");
        t += 16.0;
    }
    assert!(last.point[0] > 76.0, "relocated: {last:?}");
    assert!(!h.moving());
    // A frozen clock holds it.
    let held = h.tick(t - 16.0, &right, None);
    assert_eq!(held.map(|g| g.point), Some(last.point));
}

#[test]
fn mercury_is_opaque_chrome_with_bright_lobes_and_dark_creases_and_holds_still_when_paused() {
    let look = MetalLook::preset(Alloy::Mercury, Ground::Dark);
    assert_eq!(look.material, Material::Mercury);
    let (mut lo, mut hi) = (f32::MAX, f32::MIN);
    for j in 0..20 {
        for i in 0..60 {
            let uv = [0.05 + i as f32 * 0.015, 0.05 + j as f32 * 0.045];
            let c = look.sample(uv, 2.0);
            assert!(c.iter().all(|v| v.is_finite()), "{uv:?} {c:?}");
            assert_eq!(c[3], 1.0, "opaque");
            assert_eq!(c.map(f32::to_bits), look.sample(uv, 2.0).map(f32::to_bits));
            let l = look.luminance(uv, 2.0);
            lo = lo.min(l);
            hi = hi.max(l);
        }
    }
    assert!(hi > 0.7 && lo < 0.45, "chrome from {lo} to {hi}");
    assert_eq!(Alloy::parse("mercury"), Some(Alloy::Mercury));
}

#[test]
fn a_reflection_fades_with_distance_and_stops_behind_its_occluder() {
    let r = Reflect {
        source: [0.0, 0.0, 40.0, 20.0],
        occluder: None,
        sigma: 20.0,
        strength: 1.0,
    };
    assert!(
        (r.weight([20.0, 10.0]) - 1.0).abs() < 1e-6,
        "inside the source"
    );
    let near = r.weight([50.0, 10.0]);
    let far = r.weight([90.0, 10.0]);
    assert!(near > 0.8 && far < 0.05 && far < near, "{near} {far}");
    let blocked = Reflect {
        occluder: Some([44.0, 0.0, 46.0, 20.0]),
        ..r
    };
    assert_eq!(blocked.weight([50.0, 10.0]), 0.0, "behind the occluder");
    assert!(blocked.weight([42.0, 10.0]) > 0.9, "in front of it");
    assert!(frame::segment_hits(
        [0.0, 0.0],
        [10.0, 10.0],
        [4.0, 4.0, 6.0, 6.0]
    ));
    assert!(!frame::segment_hits(
        [0.0, 0.0],
        [10.0, 0.0],
        [4.0, 4.0, 6.0, 6.0]
    ));
}

#[test]
fn the_inner_shadow_darkens_inside_the_rim_and_the_light_brightens_the_metal_only() {
    let ring = Ring::new([80.0, 20.0], 10.0, 2.0, MetalLook::default()).at(1.0);
    let plain = ring.pixel([40.0, 4.0], 2.0);
    let shaded = ring.inner(1.0).pixel([40.0, 4.0], 2.0);
    assert_eq!(plain, [0.0; 4]);
    assert!(
        shaded[3] > 0.1 && shaded[0] == 0.0,
        "a soft shadow inside the rim: {shaded:?}"
    );
    let light = Light {
        at: [40.0, 1.0],
        sigma: 6.0,
        amount: 1.0,
    };
    let lit = ring.lit(Some(light)).pixel([40.0, 1.0], 2.0);
    let unlit = ring.pixel([40.0, 1.0], 2.0);
    assert!(lit[0] > unlit[0] && lit[3] == unlit[3], "{lit:?} {unlit:?}");
    assert_eq!(
        ring.lit(Some(light)).pixel([40.0, 10.0], 2.0)[0],
        0.0,
        "no light off the metal"
    );
}

#[test]
fn a_badge_is_a_white_pill_with_metal_toward_its_edge() {
    let badge = Ring::new([45.0, 25.0], 12.5, 0.0, MetalLook::default())
        .mode(Coverage::Badge)
        .at(1.0);
    let core = badge.pixel([22.5, 12.5], 2.0);
    assert!(
        core[3] == 1.0 && core[0] > 0.95 && core[1] > 0.95,
        "a clean white core: {core:?}"
    );
    assert_eq!(badge.pixel([-2.0, 12.5], 2.0), [0.0; 4], "nothing outside");
}

#[test]
fn a_text_twin_is_the_material_inside_the_glyphs_and_the_ink_where_nothing_reflects() {
    let cov = |p: [f32; 2]| {
        if p[0] > 10.0 && p[0] < 20.0 && p[1] > 4.0 && p[1] < 16.0 {
            1.0
        } else {
            0.0
        }
    };
    let text = Ring::new([40.0, 20.0], 0.0, 0.0, MetalLook::default())
        .mode(Coverage::Text)
        .inner(0.6)
        .at(1.0);
    assert!(text.pixel_masked([15.0, 10.0], 2.0, &cov)[3] > 0.9);
    assert_eq!(text.pixel_masked([30.0, 10.0], 2.0, &cov), [0.0; 4]);
    let ink = [0.5, 0.5, 0.5, 1.0];
    let far = text.inked(Some(ink)).reflecting(Some(Reflect {
        source: [1000.0, 0.0, 1040.0, 20.0],
        occluder: None,
        sigma: 10.0,
        strength: 1.0,
    }));
    let p = far.pixel_masked([15.0, 10.0], 2.0, &cov);
    assert!(
        (p[0] - 0.5).abs() < 1e-4 && (p[3] - 1.0).abs() < 1e-4,
        "the label's own ink: {p:?}"
    );
}
