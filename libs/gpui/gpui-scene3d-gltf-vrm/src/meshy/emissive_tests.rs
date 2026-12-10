//! KHR_materials_emissive_strength honored into linear light past SDR white (the fox made emissive in code from the CC0
//! sample), and the 8-bit path tone-mapping the same emissive into white.

use std::sync::Arc;

use super::{Control, MeshyScene, Source, TextureBudget};
use crate::fixture::{with_emissive, FOX};
use crate::glb;
use vulpine_gpui_surface::offscreen::render_float;
use vulpine_gpui_surface::{Gpu, OutputColor};

const SIZE: (u32, u32) = (160, 120);
const FACTOR: [f32; 3] = [0.5, 0.25, 0.1];

#[test]
fn the_reader_applies_the_files_emissive_strength() {
    let bytes = with_emissive(FOX, FACTOR, 2.0);
    let model = glb::read(&bytes).expect("the fox reads");
    assert!(
        model.findings.iter().all(|f| !f.contains("emissive")),
        "{:?}",
        model.findings
    );
    let m = &model.materials[0];
    assert_eq!(m.emissive, [1.0, 0.5, 0.2], "factor x strength 2");
    assert!(m.textures.emissive.is_some(), "the base texture lights it");
}

/// The fox's brightest channel anywhere, drawn as linear light (`light`) or tone-mapped and encoded, at `scale`.
fn peak(gpu: &Gpu, light: bool, scale: f32) -> f32 {
    let control = Arc::new(Control::default());
    control.set_light(light);
    control.set_emissive_scale(scale);
    let mut scene = MeshyScene::new(
        gpu,
        OutputColor::EdrLinear.format(),
        Source::Bytes(with_emissive(FOX, FACTOR, 2.0).into()),
        TextureBudget::default(),
        control,
    );
    let pic = render_float(gpu, &mut scene, SIZE, 1.0, 0.0).expect("drawn");
    pic.rgba
        .iter()
        .map(|p| p[0].max(p[1]).max(p[2]))
        .fold(0.0, f32::max)
}

#[test]
fn emissive_x4_glows_past_white_as_light_and_tone_maps_into_white_on_8_bit() {
    let gpu = Gpu::headless().expect("a Metal device");
    let one = peak(&gpu, true, 1.0);
    let four = peak(&gpu, true, 4.0);
    assert!(four > 1.0, "x4 passes SDR white as linear light: {four}");
    assert!(four > one * 1.5, "x4 is brighter than x1: {four} vs {one}");
    let sdr = peak(&gpu, false, 4.0);
    assert!(
        sdr <= 1.0 + 1e-3,
        "the 8-bit path tone-maps it into white: {sdr}"
    );
}
