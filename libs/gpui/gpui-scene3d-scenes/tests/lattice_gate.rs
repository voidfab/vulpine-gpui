//! The thinking lattice's visual states: `vulpine_gpui_scene3d_scenes::lattice` drawn off screen at half resolution,
//! one capture per kind of work (at rest, waiting on the model, a tool call, the reply streaming), held against the
//! blessed set `tests/visual/lattice/metal-darwin` (suite `native-kit-lattice`, the native gate's manifest shape). The
//! lattice is a CAMetalLayer the headless GPUI gate cannot see, so its pixels are read here, from a wgpu device of
//! their own with no window: what the conversation window's band draws, at the band's size (440 x 48 pt at 2x), on a
//! fixed clock.
//!
//! Besides the baselines, the states must differ the way the work does: the still lattice at rest is the darkest, and
//! each working state lights more of it. The native gate runs it with the kit's other gate tests;
//! `VULPINE_NATIVE_GATE=update` blesses the set (refused under CI). The captures land in `.t/native-gate/lattice`.

use std::path::PathBuf;

use vulpine_gpui_gate::gate::{out_dir, BaselinePolicy, BaselineSet, Outcome};
use vulpine_gpui_scene3d_scenes::lattice::{self, LatticeColors, Renderer, RESOLUTION};
use vulpine_gpui_surface::wgpu;

/// The conversation window's band, points, and the display's scale.
const BAND_PT: (u32, u32) = (440, 48);
const SCALE: f32 = 2.0;

fn crate_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// The mean of the picture's brightest channel, 0..255.
fn lit(rgba: &[u8]) -> f64 {
    let px = rgba.as_chunks::<4>().0.iter();
    let n = px.len().max(1) as f64;
    px.map(|p| f64::from(p[0].max(p[1]).max(p[2]))).sum::<f64>() / n
}

#[test]
fn the_lattice_states_match_their_baselines_and_light_with_the_work() {
    let policy = BaselinePolicy::from_env().expect("VULPINE_NATIVE_GATE");
    let mut set = BaselineSet::open(
        crate_dir().join("tests/visual/lattice/metal-darwin"),
        out_dir(std::path::Path::new(env!("CARGO_TARGET_TMPDIR")), "lattice"),
        "native-kit-lattice",
        policy,
    )
    .expect("the set opens");
    let (device, queue) = lattice::offscreen_gpu().expect("a Metal device");
    let mut renderer = Renderer::new(&device, wgpu::TextureFormat::Rgba8Unorm);
    let size = (
        (BAND_PT.0 as f32 * SCALE) as u32,
        (BAND_PT.1 as f32 * SCALE) as u32,
    );
    let mut findings = Vec::new();
    let mut brightness = Vec::new();
    for (name, look) in lattice::states() {
        let rgba = lattice::render_offscreen(
            &device,
            &queue,
            &mut renderer,
            size,
            SCALE,
            &look,
            &LatticeColors::signal(),
            RESOLUTION,
        )
        .expect("drawn and read back");
        brightness.push((name, lit(&rgba)));
        let shot = image::RgbaImage::from_raw(size.0, size.1, rgba).expect("a whole picture");
        let state = format!("{name}@{}", BAND_PT.0);
        match set.apply(&state, &shot) {
            Ok(Outcome::Matched(c)) => eprintln!("{state}: matched ({} pixels moved)", c.differing),
            Ok(other) => eprintln!("{state}: {other:?}"),
            Err(e) => findings.push(e),
        }
    }
    eprintln!("lattice brightness: {brightness:?}");
    let rest = brightness[0].1;
    for (name, mean) in &brightness[1..] {
        if *mean <= rest * 1.15 {
            findings.push(format!(
                "{name}: mean {mean:.1} is not brighter than the lattice at rest ({rest:.1})"
            ));
        }
    }
    if let Err(e) = set.finish() {
        findings.push(e);
    }
    assert!(
        findings.is_empty(),
        "lattice findings:\n{}",
        findings.join("\n")
    );
}
