//! The starfield's made field, its exposure ramp and the drawn frames (half floats read back): bright stars past white
//! at the ramp's end, the coverage term keeping sub-pixel stars' energy, rest after the drift.

use super::{exposure_at, field, Starfield, StarsControl, DRIFT_S, EXPOSURE, SEED, STARS};
use vulpine_gpui_looks::passes::edr_pass::SOURCE_FORMAT;
use vulpine_gpui_surface::offscreen::{render_float, FloatPicture};
use vulpine_gpui_surface::{Gpu, Wake};

const SIZE: (u32, u32) = (160, 100);

#[test]
fn the_field_is_fixed_and_has_a_few_bright_stars() {
    let a = field(SEED, STARS);
    assert_eq!(a.len(), STARS as usize);
    assert_eq!(a, field(SEED, STARS), "the same seed, the same field");
    let bright = a
        .iter()
        .filter(|s| s.color[0].max(s.color[2]) > 1.0)
        .count();
    assert!(
        bright > 50 && bright < 2_000,
        "a few bright stars: {bright}"
    );
}

#[test]
fn the_exposure_ramps_from_a_quarter_to_four() {
    assert!((exposure_at(0.0) - EXPOSURE.0).abs() < 1e-6);
    assert!((exposure_at(DRIFT_S) - EXPOSURE.1).abs() < 1e-5);
    assert!(
        (exposure_at(DRIFT_S / 2.0) - 1.0).abs() < 1e-5,
        "geometric: SDR white halfway"
    );
}

fn total(pic: &FloatPicture) -> f64 {
    pic.rgba.iter().map(|p| f64::from(p[0] + p[1] + p[2])).sum()
}

#[test]
fn bright_stars_pass_white_at_the_ramps_end_and_the_field_rests() {
    let gpu = Gpu::headless().expect("a Metal device");
    let control = StarsControl::new();
    let mut stars = Starfield::new(&gpu, SOURCE_FORMAT, control.clone());
    let first = render_float(&gpu, &mut stars, SIZE, 1.0, 0.0).expect("drawn");
    assert_eq!(first.wake, Wake::Frame, "the drift plays");
    let end = render_float(&gpu, &mut stars, SIZE, 1.0, DRIFT_S + 0.5).expect("drawn");
    assert_eq!(end.wake, Wake::Idle, "at rest after the drift");
    let peak = |p: &FloatPicture| {
        p.rgba
            .iter()
            .map(|c| c[0].max(c[1]).max(c[2]))
            .fold(0.0f32, f32::max)
    };
    assert!(
        peak(&end) > 1.5,
        "stars past white at exposure 4: {}",
        peak(&end)
    );
    assert!(
        total(&end) > total(&first) * 4.0,
        "the ramp brightens the field"
    );
    // The coverage term: sub-pixel stars keep their energy instead of their peak, so the field is dimmer with it on.
    control.set_coverage(false);
    let off = render_float(&gpu, &mut stars, SIZE, 1.0, DRIFT_S + 1.0).expect("drawn");
    assert!(
        total(&off) > total(&end) * 1.2,
        "without the term sub-pixel stars burn: {} vs {}",
        total(&off),
        total(&end)
    );
}
