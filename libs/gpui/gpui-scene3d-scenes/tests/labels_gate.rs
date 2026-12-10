//! Labels drawn into a surface3d frame: `vulpine_gpui_components::view3d::labels` off screen, on a wgpu device of its
//! own with no window, held against the blessed set `tests/visual/labels/metal-darwin` (suite `native-kit-labels`, the
//! native gate's manifest shape):
//!
//! - `lattice`: the thinking lattice (at a tool call) with its words on it, drawn by the same frame;
//! - `plates`: labels on plates over a transparent frame (a view over a card: the plates' alpha composited).
//!
//! Besides the baselines: the pass loads the scene's picture and draws over it, so every pixel outside the labels'
//! boxes is the scene's own, byte for byte (no clear, no copy); its words are inked; a frame whose labels were drawn
//! before rasterizes and uploads nothing; two passes on one device share one program. The native gate runs it;
//! `VULPINE_NATIVE_GATE=update` blesses the set (refused under CI). The captures land in `.t/native-gate/labels`.

use std::path::PathBuf;

use vulpine_gpui_components::view3d::labels::{Align, Label, LabelPass};
use vulpine_gpui_gate::gate::{out_dir, BaselinePolicy, BaselineSet, Outcome};
use vulpine_gpui_scene3d_scenes::lattice::{self, LatticeColors, Renderer, RESOLUTION};
use vulpine_gpui_surface::offscreen::{self, Picture};
use vulpine_gpui_surface::{wgpu, Frame, Gpu, Scene3d, Wake};

/// The frame, points, and the display's scale.
const FRAME_PT: (u32, u32) = (440, 160);
const SCALE: f32 = 2.0;

fn crate_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// What a scene under the labels draws.
#[derive(Clone, Copy, PartialEq)]
enum Ground {
    /// The thinking lattice at a tool call.
    Lattice,
    /// Nothing: the frame stays transparent.
    Clear,
}

/// A scene and its labels, drawn in one frame.
struct Labeled {
    ground: Ground,
    lattice: Renderer,
    labels: Vec<Label>,
    pass: Option<LabelPass>,
}

impl Labeled {
    fn new(gpu: &Gpu, ground: Ground, labels: Vec<Label>, with_pass: bool) -> Labeled {
        Labeled {
            ground,
            lattice: Renderer::new(&gpu.device, offscreen_format()),
            labels,
            pass: with_pass.then(|| LabelPass::new(gpu, offscreen_format())),
        }
    }
}

fn offscreen_format() -> wgpu::TextureFormat {
    vulpine_gpui_surface::FORMAT
}

impl Scene3d for Labeled {
    fn draw(&mut self, f: &mut Frame<'_>) -> Wake {
        if self.ground == Ground::Lattice {
            let tool = lattice::states()
                .into_iter()
                .find(|(name, _)| *name == "tool")
                .expect("the tool state")
                .1;
            self.lattice.encode(
                &f.gpu.device,
                &f.gpu.queue,
                f.encoder,
                f.target,
                f.size,
                f.scale,
                &tool,
                &LatticeColors::signal(),
                RESOLUTION,
            );
        }
        if let Some(pass) = self.pass.as_mut() {
            pass.draw(f, &self.labels);
        }
        Wake::Idle
    }
}

fn lattice_labels() -> Vec<Label> {
    let ink = [0.86, 0.95, 1.0, 1.0];
    vec![
        Label::new("tool call", [14.0, 12.0])
            .size(11.0)
            .ink([0.55, 1.0, 0.62, 1.0]),
        Label::new("weather.forecast", [220.0, 80.0])
            .align(Align::Left)
            .size(13.0)
            .strong()
            .ink(ink)
            .plate([0.02, 0.05, 0.12, 0.78]),
        Label::new("3 of 5 days", [392.0, 146.0])
            .align(Align::Center)
            .size(10.0)
            .ink([0.6, 0.7, 0.9, 1.0]),
    ]
}

fn plate_labels() -> Vec<Label> {
    vec![
        Label::new("vulpi", [220.0, 60.0])
            .align(Align::Bottom)
            .size(16.0)
            .strong()
            .plate([0.07, 0.11, 0.24, 0.92]),
        Label::new("drag me", [220.0, 100.0])
            .align(Align::Top)
            .size(11.0)
            .ink([0.75, 0.85, 1.0, 0.9])
            .plate([1.0, 1.0, 1.0, 0.12]),
    ]
}

fn size_px() -> (u32, u32) {
    (
        (FRAME_PT.0 as f32 * SCALE) as u32,
        (FRAME_PT.1 as f32 * SCALE) as u32,
    )
}

fn draw(gpu: &Gpu, scene: &mut Labeled) -> Picture {
    offscreen::render(gpu, scene, size_px(), SCALE, 1.0).expect("drawn and read back")
}

fn inside(b: &[f32; 4], x: u32, y: u32) -> bool {
    let (x, y) = (x as f32 + 0.5, y as f32 + 0.5);
    x >= b[0] && x < b[0] + b[2] && y >= b[1] && y < b[1] + b[3]
}

/// Pixels that differ between two pictures, and of those, the ones outside every box.
fn changed(a: &Picture, b: &Picture, boxes: &[[f32; 4]]) -> (usize, usize) {
    let (mut moved, mut stray) = (0, 0);
    for y in 0..a.height {
        for x in 0..a.width {
            if a.pixel(x, y) != b.pixel(x, y) {
                moved += 1;
                if !boxes.iter().any(|bx| inside(bx, x, y)) {
                    stray += 1;
                }
            }
        }
    }
    (moved, stray)
}

#[test]
fn labels_draw_into_the_frame_over_the_scene_and_match_their_baselines() {
    let policy = BaselinePolicy::from_env().expect("VULPINE_NATIVE_GATE");
    let mut set = BaselineSet::open(
        crate_dir().join("tests/visual/labels/metal-darwin"),
        out_dir(std::path::Path::new(env!("CARGO_TARGET_TMPDIR")), "labels"),
        "native-kit-labels",
        policy,
    )
    .expect("the set opens");
    let gpu = Gpu::headless().expect("a Metal device");
    let mut findings = Vec::new();
    let before = gpu.pipelines_compiled();
    for (name, ground, labels) in [
        ("lattice", Ground::Lattice, lattice_labels()),
        ("plates", Ground::Clear, plate_labels()),
    ] {
        let mut plain = Labeled::new(&gpu, ground, Vec::new(), false);
        let mut labeled = Labeled::new(&gpu, ground, labels.clone(), true);
        let scene = draw(&gpu, &mut plain);
        let shot = draw(&gpu, &mut labeled);
        let pass = labeled.pass.as_mut().expect("a pass");
        let first = pass.counts();
        let boxes = pass.boxes(&gpu.queue, &labels, SCALE);
        // the pass loads the scene's picture: outside the labels every pixel is the scene's own
        let (moved, stray) = changed(&scene, &shot, &boxes);
        eprintln!(
            "{name}: {moved} pixels under {} labels, {stray} outside them; {first:?}",
            labels.len()
        );
        if moved == 0 {
            findings.push(format!("{name}: the labels drew nothing"));
        }
        if stray != 0 {
            findings.push(format!(
                "{name}: {stray} pixels changed outside the labels' boxes (a clear or a copy)"
            ));
        }
        // every string was rasterized once and uploaded once
        if first.rasterized != labels.len() as u64 || first.uploaded_bytes == 0 {
            findings.push(format!("{name}: first frame {first:?}"));
        }
        // a frame of the same labels uploads nothing and draws the same picture
        let again = draw(&gpu, &mut labeled);
        let second = labeled.pass.as_ref().expect("a pass").counts();
        if second.rasterized != first.rasterized || second.uploaded_bytes != first.uploaded_bytes {
            findings.push(format!(
                "{name}: the second frame uploaded again: {first:?} -> {second:?}"
            ));
        }
        // a frame's labels fit the atlas: nothing freed, nothing left out, no reset
        if (second.evictions, second.unplaced, second.atlas_resets) != (0, 0, 0) {
            findings.push(format!(
                "{name}: the atlas freed or dropped strings: evictions {} unplaced {} atlas_resets {}",
                second.evictions, second.unplaced, second.atlas_resets
            ));
        }
        if again.rgba != shot.rgba {
            findings.push(format!("{name}: the second frame drew another picture"));
        }
        let image = image::RgbaImage::from_raw(shot.width, shot.height, shot.rgba)
            .expect("a whole picture");
        let state = format!("{name}@{}", FRAME_PT.0);
        match set.apply(&state, &image) {
            Ok(Outcome::Matched(c)) => eprintln!("{state}: matched ({} pixels moved)", c.differing),
            Ok(other) => eprintln!("{state}: {other:?}"),
            Err(e) => findings.push(e),
        }
    }
    // two label passes on one device compile the program once
    let compiled = gpu.pipelines_compiled() - before;
    if compiled != 1 {
        findings.push(format!(
            "{compiled} label programs compiled on one device, not 1"
        ));
    }
    if let Err(e) = set.finish() {
        findings.push(e);
    }
    assert!(
        findings.is_empty(),
        "label findings:\n{}",
        findings.join("\n")
    );
}

/// What a label costs on the CPU (the receipt's row): a new string's CoreText raster, and the layout of a frame of
/// labels already in the atlas (no raster, no upload). Loose bounds only: a 26 px string in under 20 ms.
#[test]
fn a_new_string_rasterizes_once_and_a_known_frame_only_lays_out() {
    use vulpine_gpui_components::view3d::labels::rasterize;
    let n = 40;
    let start = std::time::Instant::now();
    for i in 0..n {
        let mask = rasterize(&format!("stage x +0.{i:02}"), 24.0, false).expect("a mask");
        assert!(mask.width > 0);
    }
    let raster_ms = start.elapsed().as_secs_f64() * 1e3 / f64::from(n);
    let gpu = Gpu::headless().expect("a Metal device");
    let mut pass = LabelPass::new(&gpu, offscreen_format());
    let labels = lattice_labels();
    let _ = pass.boxes(&gpu.queue, &labels, SCALE);
    let start = std::time::Instant::now();
    for _ in 0..n {
        let _ = pass.boxes(&gpu.queue, &labels, SCALE);
    }
    let layout_us = start.elapsed().as_secs_f64() * 1e6 / f64::from(n);
    let c = pass.counts();
    eprintln!(
        "label costs: raster {raster_ms:.3} ms a new string (24 px), layout {layout_us:.1} us a frame of {} known \
         labels; rasterized {} uploaded {} bytes",
        labels.len(),
        c.rasterized,
        c.uploaded_bytes
    );
    assert!(raster_ms < 20.0, "a string took {raster_ms:.1} ms");
    assert_eq!(
        c.rasterized,
        labels.len() as u64,
        "a known frame rasterizes nothing"
    );
}

#[test]
fn a_labels_words_are_inked_where_it_stands() {
    let gpu = Gpu::headless().expect("a Metal device");
    let labels = vec![Label::new("MMMM", [20.0, 20.0]).size(24.0)];
    let mut labeled = Labeled::new(&gpu, Ground::Clear, labels.clone(), true);
    let shot = draw(&gpu, &mut labeled);
    let boxes = labeled
        .pass
        .as_mut()
        .expect("a pass")
        .boxes(&gpu.queue, &labels, SCALE);
    assert_eq!(boxes.len(), 1);
    let b = boxes[0];
    assert_eq!((b[0], b[1]), (40.0, 40.0), "at its point, in device pixels");
    let mut white = 0;
    for y in b[1] as u32..(b[1] + b[3]) as u32 {
        for x in b[0] as u32..(b[0] + b[2]) as u32 {
            let p = shot.pixel(x, y);
            if p[3] > 200 && p[0] > 200 && p[1] > 200 && p[2] > 200 {
                white += 1;
            }
        }
    }
    assert!(white > 200, "white ink pixels in the box: {white}");
}
