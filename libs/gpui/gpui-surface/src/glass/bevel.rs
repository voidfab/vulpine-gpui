//! Analytic rim lens for host-owned pictures. The Snell displacement is
//! independent of pixel size; one small profile serves every corner and edge.
//! After quickLiquid and Glasswork (see NOTICE).

pub const TAPS: usize = 12;

/// Equal-area golden-angle disk. Rotate per pixel, not per frame.
pub fn spiral_taps(radius: f32, rotation: f32) -> [[f32; 2]; TAPS] {
    std::array::from_fn(|i| {
        let r = radius.max(0.) * ((i as f32 + 0.5) / TAPS as f32).sqrt();
        let (s, c) = (rotation + i as f32 * 2.399_963_1).sin_cos();
        [c * r, s * r]
    })
}

/// Displacements in bezel widths, from the outside edge to the flat center.
/// The quarter circle's normal makes an angle asin(1-depth) with the viewer.
pub fn snell_profile(thickness_over_bezel: f32, ior: f32) -> [f32; 513] {
    let ratio = thickness_over_bezel.clamp(0., 8.);
    let n = ior.clamp(1., 3.);
    std::array::from_fn(|i| {
        let sin = 1. - i as f32 / 512.;
        let bend = sin.asin() - (sin / n).asin();
        (ratio + (1. - sin * sin).sqrt()) * bend.tan()
    })
}

pub fn wants_dispersion(chroma: f32, strength: f32, blur: f32) -> bool {
    chroma.abs() * strength.abs() > 0.5 + blur.max(0.) * 0.25
}
