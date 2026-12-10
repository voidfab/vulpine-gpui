//! The gain map's rule on the CPU (the weight, the 8-bit round trip of the made sunrise) and its WGSL twin headless on
//! a Metal device of its own, half floats read back unclipped.

use super::{sunrise, GainMapScene, GainMapped, GainParams, HdrView, ModeControl, SUN};
use vulpine_gpui_looks::edr::Headroom;
use vulpine_gpui_looks::passes::edr_pass::{EdrControl, Fit};
use vulpine_gpui_surface::offscreen::render_float;
use vulpine_gpui_surface::{Gpu, OutputColor};

fn meta() -> GainParams {
    GainParams {
        min_log2: -1.0,
        max_log2: 3.5,
        gamma: 1.0,
        offset_sdr: 1.0 / 64.0,
        offset_hdr: 1.0 / 64.0,
        capacity_min: 0.0,
        capacity_max: 3.5,
    }
}

#[test]
fn the_weight_rises_from_no_headroom_to_the_maps_capacity() {
    let m = meta();
    assert_eq!(m.weight(1.0), 0.0, "an SDR screen shows the base");
    assert_eq!(m.weight(0.5), 0.0, "never under SDR");
    assert_eq!(m.weight(3.5f32.exp2()), 1.0);
    assert_eq!(m.weight(100.0), 1.0);
    let mut last = 0.0;
    for step in 1..=40 {
        let w = m.weight(1.0 + step as f32 * 0.25);
        assert!(w >= last, "monotonic");
        last = w;
    }
}

#[test]
fn the_made_sunrise_round_trips_through_8_bits() {
    let hdr = sunrise(240, 135);
    assert!(
        hdr.peak() >= SUN - 0.01,
        "the sun is {SUN}x white: {}",
        hdr.peak()
    );
    let image = GainMapped::encode(&hdr);
    assert!(
        image.meta.max_log2 > 3.0,
        "the map holds the sun's gain: {:?}",
        image.meta
    );
    let mut worst = 0.0f32;
    for y in 0..hdr.height {
        for x in 0..hdr.width {
            let want = hdr.rgb[(y * hdr.width + x) as usize];
            let got = image.decode_at(x, y, 1.0);
            for c in 0..3 {
                let err = (got[c] - want[c]).abs() / want[c].max(0.05);
                worst = worst.max(err);
            }
            let base = image.decode_at(x, y, 0.0);
            assert!(
                base.iter().all(|v| *v <= 1.0 + 1e-4),
                "weight 0 is the SDR base: {base:?}"
            );
        }
    }
    assert!(
        worst < 0.06,
        "8-bit base + 8-bit gain within 6% of the source: {worst}"
    );
}

fn draw(
    headroom: f32,
    mode: HdrView,
) -> (GainMapped, vulpine_gpui_surface::offscreen::FloatPicture) {
    let gpu = Gpu::headless().expect("a Metal device");
    let image = GainMapped::encode(&sunrise(64, 36));
    let control = EdrControl::new(Fit::default(), image.peak());
    control.set_headroom(Headroom {
        current: headroom,
        potential: 16.0,
        reference: None,
    });
    let modes = ModeControl::default();
    modes.set(mode);
    let mut scene = GainMapScene::new(
        &gpu,
        vulpine_gpui_looks::passes::edr_pass::SOURCE_FORMAT,
        image.clone(),
        control,
        OutputColor::EdrLinear,
        modes,
    );
    let pic = render_float(&gpu, &mut scene, (64, 36), 1.0, 0.0).expect("drawn");
    (image, pic)
}

#[test]
fn the_shader_rebuilds_what_the_cpu_twin_does_at_the_live_headroom() {
    for headroom in [1.0f32, 2.0, 4.0, 16.0] {
        let (image, pic) = draw(headroom, HdrView::Hdr);
        let weight = image.meta.weight(headroom);
        let mut brightest = 0.0f32;
        for y in 0..36 {
            for x in 0..64 {
                let got = pic.rgba[(y * 64 + x) as usize];
                let want = image.decode_at(x, y, weight);
                for c in 0..3 {
                    let tol = 0.02 * want[c].max(1.0);
                    assert!(
                        (got[c] - want[c]).abs() <= tol,
                        "headroom {headroom} at ({x},{y}) channel {c}: {got:?} against {want:?}"
                    );
                }
                brightest = brightest.max(got[0]);
            }
        }
        if headroom <= 1.0 {
            assert!(
                brightest <= 1.0 + 1e-3,
                "no headroom: the SDR base ({brightest})"
            );
        } else {
            assert!(
                brightest > 1.5,
                "headroom {headroom}: the sun past white ({brightest})"
            );
        }
    }
}

#[test]
fn the_split_shows_the_base_left_and_the_rebuild_right() {
    let (_, pic) = draw(16.0, HdrView::Split);
    let top = |x: u32, y: u32| {
        let p = pic.rgba[(y * 64 + x) as usize];
        p[0].max(p[1]).max(p[2])
    };
    let left = (0..32)
        .flat_map(|x| (0..36).map(move |y| (x, y)))
        .map(|(x, y)| top(x, y))
        .fold(0.0f32, f32::max);
    let right = (33..64)
        .flat_map(|x| (0..36).map(move |y| (x, y)))
        .map(|(x, y)| top(x, y))
        .fold(0.0f32, f32::max);
    assert!(left <= 1.0 + 1e-3, "left: the SDR base ({left})");
    assert!(right > 4.0, "right: the rebuilt sun ({right})");
}
