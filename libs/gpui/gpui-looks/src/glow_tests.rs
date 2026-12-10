//! The glow resolve's CPU twin: a lone faint strand is unchanged to first order, a dense bundle of the signal
//! filaments' red stays red where the per-channel curve and the clip both wash it white, the hue is kept exactly at
//! desaturation 0, the result is valid premultiplied, it brightens with density and never passes 1; and the WGSL parses
//! and validates.

use super::{glow_tonemap, GlowResolve, Resolve};
use crate::wgsl;

/// The signal filaments' eye red (`surface3d::filaments`' `INK_RED`), the strand the design names.
const RED: [f32; 3] = [1.0, 0.16, 0.20];
/// One filament line's light (`0.16 * gain`, gain 1, the eye's 1.6 boost).
const STRAND: f32 = 0.16 * 1.6;

fn bundle(n: f32) -> [f32; 3] {
    RED.map(|c| c * STRAND * n)
}

fn red_lead(c: [f32; 3]) -> f32 {
    c[0] - c[1].max(c[2])
}

#[test]
fn a_lone_faint_strand_is_k_times_itself_to_first_order() {
    for k in [0.5_f32, 1.0, 2.4] {
        for d in [0.0_f32, 0.35, 1.0] {
            let e = RED.map(|c| c * 1e-3);
            let out = glow_tonemap(e, k, d);
            for i in 0..3 {
                let want = k * e[i];
                // the second-order term is k m / 2 of the first, m the brightest channel (1e-3)
                assert!(
                    (out[i] - want).abs() <= want * k * 1e-3,
                    "k {k} d {d} channel {i}: {} vs {want}",
                    out[i]
                );
            }
        }
    }
    let one = GlowResolve::MAPS.tonemap(RED.map(|c| c * 1e-4));
    assert!((one[0] - 1e-4).abs() < 1e-7, "at k = 1 the strand itself");
}

#[test]
fn a_dense_red_bundle_stays_red_where_the_clip_and_the_curve_go_white() {
    let n = 40.0;
    let sum = bundle(n);
    // today's looks: an 8-bit sum cut at 1, and the filaments' per-channel curve at k = 2.4
    let clip = Resolve::Clip.apply([sum[0], sum[1], sum[2], 1.0]);
    assert!(
        clip[..3].iter().all(|&c| c >= 0.99),
        "the clip washes it white: {clip:?}"
    );
    let curve = GlowResolve::per_channel(2.4).tonemap(sum);
    assert!(
        curve.iter().all(|&c| c >= 0.95),
        "the curve washes it white: {curve:?}"
    );
    // the resolve keeps it red at gpui-maps' share, and exactly red at none
    let glow = GlowResolve::new(2.4, 0.35).tonemap(sum);
    assert!(glow[0] > 0.99, "it glows: {glow:?}");
    assert!(red_lead(glow) > 0.45, "it stays red: {glow:?}");
    let kept = GlowResolve::new(2.4, 0.0).tonemap(sum);
    assert!(red_lead(kept) > 0.75, "hue kept: {kept:?}");
}

#[test]
fn at_no_desaturation_the_hue_is_kept_at_every_density() {
    for n in [1.0_f32, 4.0, 16.0, 64.0, 512.0] {
        let out = GlowResolve::new(1.0, 0.0).tonemap(bundle(n));
        for i in 1..3 {
            let want = RED[i] / RED[0];
            assert!(
                (out[i] / out[0] - want).abs() < 1e-5,
                "n {n}: ratio {} vs {want}",
                out[i] / out[0]
            );
        }
    }
}

#[test]
fn it_brightens_with_density_and_never_passes_one() {
    for d in [0.0_f32, 0.35, 1.0] {
        let mut last = [0.0_f32; 3];
        for n in 1..400 {
            let out = glow_tonemap(bundle(n as f32 * 0.25), 1.0, d);
            for i in 0..3 {
                assert!(out[i] >= last[i] - 1e-6, "d {d} n {n} channel {i} fell");
                assert!(out[i] <= 1.0 + 1e-6, "d {d} n {n} channel {i} past 1");
            }
            last = out;
        }
    }
}

#[test]
fn the_per_channel_share_is_the_plain_curve() {
    let sum = [0.3, 1.7, 4.0];
    let out = GlowResolve::per_channel(2.4).tonemap(sum);
    for i in 0..3 {
        let want = 1.0 - (-2.4_f32 * sum[i]).exp();
        assert!((out[i] - want).abs() < 1e-6, "{i}: {} vs {want}", out[i]);
    }
}

#[test]
fn nothing_in_is_nothing_out_and_negatives_are_dark() {
    assert_eq!(GlowResolve::MAPS.resolve([0.0; 4]), [0.0; 4]);
    assert_eq!(GlowResolve::MAPS.tonemap([-1.0, -0.5, 0.0]), [0.0; 3]);
    assert_eq!(
        Resolve::Clip.apply([-1.0, 2.0, 0.5, 3.0]),
        [0.0, 1.0, 0.5, 1.0]
    );
}

#[test]
fn the_resolve_is_valid_premultiplied() {
    for n in [0.5_f32, 2.0, 10.0, 100.0] {
        for a in [0.01_f32, 0.2, 1.0, 8.0] {
            let s = bundle(n);
            let out = GlowResolve::MAPS.resolve([s[0], s[1], s[2], a]);
            assert!(out[3] <= 1.0 && out[3] >= 0.0);
            assert!(out[..3].iter().all(|&c| c <= out[3] + 1e-7), "{out:?}");
        }
    }
}

#[test]
fn the_choices_are_the_glow_first_and_round_trip() {
    assert_eq!(Resolve::ALL[0], Resolve::default());
    assert!(
        Resolve::ALL.contains(&Resolve::Clip),
        "the cut stays a choice"
    );
    for r in Resolve::ALL {
        assert_eq!(Resolve::parse(r.id()), Some(r));
        assert!(!r.word().is_empty());
    }
    assert_eq!(Resolve::parse("nope"), None);
    assert_eq!(Resolve::Clip.uniforms()[0], 0.0);
    assert_eq!(
        Resolve::Glow(GlowResolve::new(2.0, 0.5)).uniforms(),
        [1.0, 2.0, 0.5, 0.0]
    );
    assert_eq!(
        GlowResolve::new(2.4, 0.35).wgsl_call("t"),
        "glow_hue(t, 2.4000, 0.3500)"
    );
}

/// The default resolves to the hue-kept glow at gpui-maps' numbers.
#[test]
fn the_default_resolves_to_the_glow() {
    assert_eq!(Resolve::default(), Resolve::Glow(GlowResolve::MAPS));
    assert_eq!(
        Resolve::default().uniforms()[0],
        1.0,
        "the pass's glow mode"
    );
    let sum = [9.6, 1.5, 1.9, 4.0];
    assert_eq!(
        Resolve::default().apply(sum),
        GlowResolve::MAPS.resolve(sum)
    );
}

/// The copies of `glow_hue` in crates that link no gpui (vulpine-gpui-orb-styles' Scope,
/// `styles/scope.wgsl`) pin this FNV-1a 64 digest of the function's text in their own tests; a change here moves them
/// together.
#[test]
fn the_glow_hue_text_is_pinned_for_its_copies() {
    const GLOW_HUE_FNV: u64 = 0xc395a8e018d899d7;
    let src = wgsl::GLOW_FN;
    let at = src.find("fn glow_hue").expect("glow_hue");
    let end = at + src[at..].find("\n}\n").expect("its end") + 3;
    let digest = src[at..end]
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
        });
    assert_eq!(
        digest, GLOW_HUE_FNV,
        "glow_hue moved: update vulpine-gpui-orb-styles' copy (styles/scope.wgsl) and both pins"
    );
}

fn validate(label: &str, source: &str) {
    let module = naga::front::wgsl::parse_str(source)
        .unwrap_or_else(|e| panic!("{label}: {}", e.emit_to_string(source)));
    naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::all(),
    )
    .validate(&module)
    .unwrap_or_else(|e| panic!("{label}: {}", e.emit_to_string(source)));
}

#[test]
fn the_wgsl_parses_and_validates_alone_and_as_the_pass() {
    validate("glow_fn", wgsl::GLOW_FN);
    validate("glow pass", wgsl::GLOW);
    assert!(wgsl::GLOW.starts_with(wgsl::GLOW_FN));
    // a one-pass shader calls it in place of its clamp
    let call = GlowResolve::MAPS.wgsl_call("sum");
    let user = format!(
        "{}\n@fragment fn fs(@builtin(position) p: vec4f) -> @location(0) vec4f {{ let sum = p.xyz; return vec4f({call}, 1.0); }}\n",
        wgsl::GLOW_FN
    );
    validate("a caller", &user);
}
