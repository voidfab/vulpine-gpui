//! Sharp text and vectors in a surface3d frame, off screen on a wgpu device of its own, held against the blessed set
//! `tests/visual/sharp/metal-darwin` (suite `native-kit-sharp`, the native gate's shape):
//!
//! - `labels`: one bold label tilted 55 degrees and one on a plane zoomed 3x, each by its default route (Slug), over
//!   the same two by the coverage mask;
//! - `vectors`: lyon's fills and strokes ([`VectorPass`]) flat and tilted 50 degrees, over a ground;
//! - `vello` (feature `vello`): the same paths through vello_gpu 0.3.0, flat, over the same ground.
//!
//! Besides the baselines, each route's edges are read off the picture's alpha ([`sharpness::edges`]: the 10-90 % ramp's
//! width in device pixels) and held to [`SHARP_PX`]; each pass loads the frame and draws over it, so the ground outside
//! the shapes is the ground's own, byte for byte. The native gate runs it; `VULPINE_NATIVE_GATE=update` blesses the
//! set. The captures land in `.t/native-gate/sharp`.

use std::path::PathBuf;

use vulpine_gpui_components::view3d::labels::{Align, Label, LabelPass};
use vulpine_gpui_components::view3d::mesh_paths::{sample_shapes, PlanePath, VectorPass};
use vulpine_gpui_components::view3d::sharp_labels::{
    tilted_label, LabelMode, PlacedLabel, Plane, SharpLabelPass,
};
use vulpine_gpui_components::view3d::sharpness::{edges, EdgeReading};
use vulpine_gpui_gate::gate::{out_dir, BaselinePolicy, BaselineSet, Outcome};
use vulpine_gpui_surface::offscreen::{self, Picture};
use vulpine_gpui_surface::{wgpu, Frame, Gpu, Scene3d, Wake, FORMAT};

/// The frame, points, and the display's scale.
const FRAME_PT: (u32, u32) = (480, 240);
const SCALE: f32 = 2.0;
/// The widest 10-90 % ramp a sharp route may draw, device pixels (one pixel of box-filtered antialiasing reads 0.8).
const SHARP_PX: f32 = 1.3;
/// The tilt the labels and vectors are read at, degrees, and the eye's distance, points.
const TILT_DEG: f32 = 55.0;
const EYE_PT: f32 = 260.0;

fn crate_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn size_px() -> (u32, u32) {
    (
        (FRAME_PT.0 as f32 * SCALE) as u32,
        (FRAME_PT.1 as f32 * SCALE) as u32,
    )
}

/// A ground under the drawing: transparent (the alpha is the coverage) or a two-tone backdrop.
#[derive(Clone, Copy, PartialEq)]
enum Ground {
    Clear,
    Backdrop,
}

/// What a frame draws over its ground.
enum Layer {
    Nothing,
    Labels(Vec<PlacedLabel>),
    Flat(Vec<Label>),
    Vectors(Vec<PlanePath>),
    #[cfg(feature = "vello")]
    Vello(Vec<PlanePath>),
}

struct Drawn {
    ground: Ground,
    layer: Layer,
    sharp: SharpLabelPass,
    flat: LabelPass,
    vectors: VectorPass,
    #[cfg(feature = "vello")]
    vello: vulpine_gpui_components::view3d::vello_layer::VelloLayer,
}

impl Drawn {
    fn new(gpu: &Gpu, ground: Ground, layer: Layer) -> Drawn {
        Drawn {
            ground,
            layer,
            sharp: SharpLabelPass::new(gpu, FORMAT),
            flat: LabelPass::new(gpu, FORMAT),
            vectors: VectorPass::new(gpu, FORMAT),
            #[cfg(feature = "vello")]
            vello: vulpine_gpui_components::view3d::vello_layer::VelloLayer::new(
                gpu,
                FORMAT,
                size_px(),
            ),
        }
    }
}

/// One color: the scene under a layer.
fn backdrop(f: &mut Frame<'_>) {
    let _ = f.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("backdrop"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: f.target,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color {
                    r: 0.07,
                    g: 0.09,
                    b: 0.2,
                    a: 1.0,
                }),
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
}

impl Scene3d for Drawn {
    fn draw(&mut self, f: &mut Frame<'_>) -> Wake {
        if self.ground == Ground::Backdrop {
            backdrop(f);
        }
        match &self.layer {
            Layer::Nothing => {}
            Layer::Labels(labels) => self.sharp.draw(f, labels),
            Layer::Flat(labels) => self.flat.draw(f, labels),
            Layer::Vectors(shapes) => self.vectors.draw(f, shapes),
            #[cfg(feature = "vello")]
            Layer::Vello(shapes) => self.vello.draw_shapes(f, shapes),
        }
        Wake::Idle
    }
}

fn draw(gpu: &Gpu, ground: Ground, layer: Layer) -> Picture {
    let mut scene = Drawn::new(gpu, ground, layer);
    offscreen::render(gpu, &mut scene, size_px(), SCALE, 1.0).expect("drawn and read back")
}

fn whole() -> [u32; 4] {
    let (w, h) = size_px();
    [0, 0, w, h]
}

/// The label the routes are compared on: bold, at the frame's middle.
fn word() -> Label {
    Label::new("Fox HILL vulpi", [240.0, 120.0])
        .align(Align::Center)
        .size(20.0)
        .strong()
}

/// A plane zoomed `k` times about `pivot` (a label seen close).
fn zoomed(k: f32, pivot: [f32; 2]) -> Plane {
    let flat = Plane::flat(size_px(), SCALE).clip_from_points;
    let mut m = flat;
    for c in 0..2 {
        for r in 0..4 {
            m[c][r] = flat[c][r] * k;
        }
    }
    for r in 0..4 {
        m[3][r] =
            flat[3][r] + flat[0][r] * pivot[0] * (1.0 - k) + flat[1][r] * pivot[1] * (1.0 - k);
    }
    Plane::from_matrix(m)
}

fn tilted(mode: Option<LabelMode>) -> PlacedLabel {
    let p = tilted_label(word(), size_px(), SCALE, TILT_DEG, EYE_PT);
    match mode {
        Some(m) => p.mode(m),
        None => p,
    }
}

/// The tilt seen 2.5x nearer (a label on a 3D object close to the camera): the plane's points are 2.5x as many
/// device pixels, so the mask, rasterized at the frame's scale, is magnified as well as tilted.
fn near(mode: Option<LabelMode>) -> PlacedLabel {
    let k = 2.5;
    let mut label = word();
    label.at = [label.at[0] / k, label.at[1] / k];
    let plane = Plane::tilted(size_px(), SCALE * k, label.at, TILT_DEG, 0.0, EYE_PT);
    let p = PlacedLabel::new(label, plane);
    match mode {
        Some(m) => p.mode(m),
        None => p,
    }
}

fn zoom(mode: Option<LabelMode>) -> PlacedLabel {
    let label = word().size(14.0);
    let p = PlacedLabel::new(label.clone(), zoomed(3.0, label.at));
    match mode {
        Some(m) => p.mode(m),
        None => p,
    }
}

fn read(gpu: &Gpu, layer: Layer) -> EdgeReading {
    let shot = draw(gpu, Ground::Clear, layer);
    edges(&shot.rgba, shot.width, whole())
}

#[test]
fn a_tilted_or_zoomed_label_draws_sharp_by_default() {
    let gpu = Gpu::headless().expect("a Metal device");
    let flat = read(&gpu, Layer::Flat(vec![word()]));
    let mut rows = vec![("flat atlas (today's flat label)", flat)];
    let mut findings = Vec::new();
    for (name, default, coverage, sharp) in [
        (
            "tilted 55",
            tilted(None),
            tilted(Some(LabelMode::Coverage)),
            tilted(Some(LabelMode::Sharp)),
        ),
        (
            "tilted 55, 2.5x near",
            near(None),
            near(Some(LabelMode::Coverage)),
            near(Some(LabelMode::Sharp)),
        ),
        (
            "zoomed 3x",
            zoom(None),
            zoom(Some(LabelMode::Coverage)),
            zoom(Some(LabelMode::Sharp)),
        ),
    ] {
        let d = read(&gpu, Layer::Labels(vec![default]));
        let c = read(&gpu, Layer::Labels(vec![coverage]));
        let s = read(&gpu, Layer::Labels(vec![sharp]));
        if d.width_px > SHARP_PX || d.solid == 0 {
            findings.push(format!(
                "{name}: the default route's edges are {:.2} px wide (sharp is <= {SHARP_PX}): {d:?}",
                d.width_px
            ));
        }
        // the two routes ink the same words: their inked areas (solid, and half the ramp) agree within a sixth
        let area = |r: &EdgeReading| r.solid as f32 + r.ramp as f32 * 0.5;
        let ratio = area(&s) / area(&c).max(1.0);
        if !(0.85..=1.18).contains(&ratio) {
            findings.push(format!(
                "{name}: sharp inks {:.0} pixels, the mask {:.0}",
                area(&s),
                area(&c)
            ));
        }
        rows.push((name, d));
        rows.push(("  coverage mask", c));
        rows.push(("  sharp (Slug)", s));
    }
    for (name, r) in &rows {
        eprintln!(
            "{name:34} edge {:.2} px  (ramp {} solid {} crossings {})",
            r.width_px, r.ramp, r.solid, r.crossings
        );
    }
    assert!(findings.is_empty(), "{}", findings.join("\n"));
}

fn flat_shapes() -> Vec<PlanePath> {
    sample_shapes([20.0, 60.0], Plane::flat(size_px(), SCALE))
}

fn tilted_shapes() -> Vec<PlanePath> {
    let plane = Plane::tilted(size_px(), SCALE, [350.0, 120.0], 50.0, -20.0, EYE_PT);
    sample_shapes([250.0, 60.0], plane)
}

/// Pixels that differ between `a` and `b` outside `keep` (x, y, w, h device pixels).
fn stray(a: &Picture, b: &Picture, keep: &[[u32; 4]]) -> usize {
    let mut n = 0;
    for y in 0..a.height {
        for x in 0..a.width {
            let inside = keep
                .iter()
                .any(|k| x >= k[0] && x < k[0] + k[2] && y >= k[1] && y < k[1] + k[3]);
            if !inside && a.pixel(x, y) != b.pixel(x, y) {
                n += 1;
            }
        }
    }
    n
}

/// The sample paths' box on the flat plane, device pixels, two pixels out.
fn flat_box() -> [u32; 4] {
    let s = SCALE;
    [
        ((20.0 + 5.0) * s) as u32,
        ((60.0 + 5.0) * s) as u32,
        (200.0 * s) as u32,
        (115.0 * s) as u32,
    ]
}

#[test]
fn vectors_draw_sharp_into_the_frame_over_the_scene() {
    let gpu = Gpu::headless().expect("a Metal device");
    let mut findings = Vec::new();
    let routes = vec![
        ("lyon flat", Layer::Vectors(flat_shapes())),
        ("lyon tilted 50", Layer::Vectors(tilted_shapes())),
        #[cfg(feature = "vello")]
        ("vello flat", Layer::Vello(flat_shapes())),
    ];
    for (name, layer) in routes {
        let r = {
            let shot = draw(&gpu, Ground::Clear, layer);
            edges(&shot.rgba, shot.width, whole())
        };
        eprintln!(
            "{name:16} edge {:.2} px  (ramp {} solid {} crossings {})",
            r.width_px, r.ramp, r.solid, r.crossings
        );
        if r.width_px > SHARP_PX || r.solid < 1000 {
            findings.push(format!("{name}: {r:?}"));
        }
    }
    // over a backdrop, nothing outside the paths' box moves: the passes load the frame and copy nothing
    let ground = draw(&gpu, Ground::Backdrop, Layer::Nothing);
    let lyon = draw(&gpu, Ground::Backdrop, Layer::Vectors(flat_shapes()));
    let n = stray(&ground, &lyon, &[flat_box()]);
    if n != 0 {
        findings.push(format!("lyon: {n} pixels moved outside the paths"));
    }
    #[cfg(feature = "vello")]
    {
        let vello = draw(&gpu, Ground::Backdrop, Layer::Vello(flat_shapes()));
        let n = stray(&ground, &vello, &[flat_box()]);
        if n != 0 {
            findings.push(format!("vello: {n} pixels moved outside the paths"));
        }
    }
    assert!(findings.is_empty(), "{}", findings.join("\n"));
}

#[test]
fn a_known_frame_tessellates_and_shapes_nothing_new() {
    let gpu = Gpu::headless().expect("a Metal device");
    let mut scene = Drawn::new(
        &gpu,
        Ground::Clear,
        Layer::Vectors(flat_shapes().into_iter().chain(tilted_shapes()).collect()),
    );
    let first = offscreen::render(&gpu, &mut scene, size_px(), SCALE, 1.0).expect("drawn");
    let after_one = scene.vectors.counts();
    let second = offscreen::render(&gpu, &mut scene, size_px(), SCALE, 2.0).expect("drawn");
    let after_two = scene.vectors.counts();
    // three paths on two planes at their own points: a fill and three strokes each, tessellated once
    assert_eq!(after_one.tessellated, 8, "{after_one:?}");
    assert_eq!(after_two.tessellated, after_one.tessellated);
    assert_eq!(after_two.uploaded_bytes, after_one.uploaded_bytes);
    assert_eq!(first.rgba, second.rgba);
    let mut labels = Drawn::new(&gpu, Ground::Clear, Layer::Labels(vec![tilted(None)]));
    let _ = offscreen::render(&gpu, &mut labels, size_px(), SCALE, 1.0).expect("drawn");
    let one = labels.sharp.counts();
    let _ = offscreen::render(&gpu, &mut labels, size_px(), SCALE, 2.0).expect("drawn");
    let two = labels.sharp.counts();
    assert_eq!(one.shaped, 1);
    assert!(one.glyphs >= 9, "{one:?}");
    assert_eq!(
        (two.shaped, two.glyphs, two.uploaded_bytes),
        (one.shaped, one.glyphs, one.uploaded_bytes)
    );
}

#[test]
fn sharp_labels_and_vectors_match_their_baselines() {
    let policy = BaselinePolicy::from_env().expect("VULPINE_NATIVE_GATE");
    let mut set = BaselineSet::open(
        crate_dir().join("tests/visual/sharp/metal-darwin"),
        out_dir(std::path::Path::new(env!("CARGO_TARGET_TMPDIR")), "sharp"),
        "native-kit-sharp",
        policy,
    )
    .expect("the set opens");
    let gpu = Gpu::headless().expect("a Metal device");
    let ink = [1.0, 0.86, 0.6, 1.0];
    // three rows: the near tilt by Slug, the same by the coverage mask, the 3x zoom by Slug
    let k = 2.5;
    let row = |y: f32, mode: LabelMode| {
        let mut label = word().ink(ink);
        label.at = [240.0 / k, y / k];
        let plane = Plane::tilted(size_px(), SCALE * k, label.at, TILT_DEG, 0.0, EYE_PT);
        PlacedLabel::new(label, plane).mode(mode)
    };
    let mut zoomed_row = zoom(None);
    zoomed_row.label.at[1] = 190.0;
    zoomed_row.label.ink = ink;
    zoomed_row.plane = zoomed(3.0, zoomed_row.label.at);
    let labels = vec![
        row(45.0, LabelMode::Sharp),
        row(115.0, LabelMode::Coverage),
        zoomed_row,
    ];
    let states = vec![
        ("labels", Layer::Labels(labels)),
        (
            "vectors",
            Layer::Vectors(flat_shapes().into_iter().chain(tilted_shapes()).collect()),
        ),
        #[cfg(feature = "vello")]
        ("vello", Layer::Vello(flat_shapes())),
    ];
    let mut findings = Vec::new();
    for (name, layer) in states {
        let shot = draw(&gpu, Ground::Backdrop, layer);
        let image = image::RgbaImage::from_raw(shot.width, shot.height, shot.rgba)
            .expect("a whole picture");
        let state = format!("{name}@{}", FRAME_PT.0);
        match set.apply(&state, &image) {
            Ok(Outcome::Matched(c)) => eprintln!("{state}: matched ({} pixels moved)", c.differing),
            Ok(other) => eprintln!("{state}: {other:?}"),
            Err(e) => findings.push(e),
        }
    }
    if let Err(e) = set.finish() {
        findings.push(e);
    }
    assert!(findings.is_empty(), "{}", findings.join("\n"));
}
