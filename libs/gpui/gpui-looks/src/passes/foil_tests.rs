//! The foil's hue ramp past sRGB, its sweep, and the card drawn headless (half floats read back): glints past white, P3
//! hues outside sRGB's range, a level card at rest after the sweep.

use super::{ramp, sweep_tilt, Foil, FoilControl, Gamut, SWEEP_S};
use crate::passes::edr_pass::SOURCE_FORMAT;
use crate::passes::{Gpu, Wake};
use vulpine_gpui_surface::offscreen::render_float;

const SIZE: (u32, u32) = (120, 160);

#[test]
fn the_p3_ramp_leaves_srgb_and_the_srgb_ramp_stays_inside() {
    let p3 = ramp(Gamut::P3);
    let srgb = ramp(Gamut::Srgb);
    let outside = |c: &[f32; 3]| c.iter().any(|v| !(-1e-3..=1.0 + 1e-3).contains(v));
    let past = p3.iter().filter(|c| outside(c)).count();
    assert!(
        past * 2 >= p3.len(),
        "most P3 hues are past sRGB: {past} of {}",
        p3.len()
    );
    assert!(
        srgb.iter().all(|c| !outside(c)),
        "the sRGB ramp stays in sRGB"
    );
}

#[test]
fn the_sweep_starts_and_ends_level() {
    assert_eq!(sweep_tilt(0.0), (0.0, 0.0));
    let (x, y) = sweep_tilt(SWEEP_S);
    assert!(x.abs() < 1e-5 && y.abs() < 1e-5, "{x} {y}");
    let (x, _) = sweep_tilt(SWEEP_S * 0.25);
    assert!(x > 0.5, "it tilts mid-sweep: {x}");
}

#[test]
fn the_card_glints_past_white_shows_p3_and_rests_after_its_sweep() {
    let gpu = Gpu::headless().expect("a Metal device");
    let control = FoilControl::new();
    let mut foil = Foil::new(&gpu, SOURCE_FORMAT, control.clone());
    let first = render_float(&gpu, &mut foil, SIZE, 1.0, 0.0).expect("drawn");
    assert_eq!(first.wake, Wake::Frame, "the sweep plays");
    let mut brightest = 0.0f32;
    let mut extended = false;
    for t in [0.8, 1.6, 2.4, 3.2, 4.0, 4.8] {
        let pic = render_float(&gpu, &mut foil, SIZE, 1.0, t).expect("drawn");
        for p in &pic.rgba {
            brightest = brightest.max(p[0].max(p[1]).max(p[2]));
            extended |= p[..3].iter().any(|v| *v < -1e-3);
        }
    }
    assert!(
        brightest > 1.0,
        "a glint passes white during the sweep: {brightest}"
    );
    assert!(
        extended,
        "P3 hues past sRGB (a negative linear channel) on the card"
    );
    let rest = render_float(&gpu, &mut foil, SIZE, 1.0, SWEEP_S + 0.1).expect("drawn");
    assert_eq!(rest.wake, Wake::Idle, "at rest after the sweep");
    let corner = rest.rgba[0];
    assert!(corner[0] < 0.02, "the ground around the card: {corner:?}");
    let center = rest.rgba[(SIZE.1 / 2 * SIZE.0 + SIZE.0 / 2) as usize];
    assert!(
        center[0].max(center[1]).max(center[2]) > 0.1,
        "the card at the center: {center:?}"
    );
    // The sRGB ramp keeps the foil inside sRGB.
    control.set_gamut(Gamut::Srgb);
    control.set_tilt(0.4, -0.3);
    let srgb = render_float(&gpu, &mut foil, SIZE, 1.0, SWEEP_S + 1.0).expect("drawn");
    assert!(
        srgb.rgba.iter().all(|p| p[..3].iter().all(|v| *v >= -1e-3)),
        "no channel under 0 with the sRGB ramp"
    );
}
