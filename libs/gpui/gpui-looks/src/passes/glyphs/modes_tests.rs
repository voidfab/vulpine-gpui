//! The glyph modes drawn headless on a Metal device of their own (nothing on screen): the shape matcher picks the glyph
//! a cell's shape asks for and skips an unchanged cell exactly, braille lights its dithered dots, edges draw a line
//! along a boundary, and every mode answers its scene's wake (a fox at rest draws nothing).

use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::Arc;

use super::table::{glyph, index_of};
use super::{bits, step_of, GlyphControl, GlyphMethod, GlyphPass, GlyphStyle, Ink};
use crate::passes::{wgpu, Frame, Gpu, Scene3d, Wake, FORMAT};
use vulpine_gpui_surface::offscreen::{render, Picture};

/// 10 x 10 cells of 10 x 12 px at scale 1 (the shape mode samples it at full size: a 10 px cell's divisor is 1).
const SIZE: (u32, u32) = (100, 120);
const CW: u32 = 10;
const CH: u32 = 12;

/// A scene that draws one of its WGSL patterns over the whole target (a function of `uv` in 0..1, so the same at any
/// source size) and answers `wake`; `which` picks the pattern.
pub(super) struct Pattern {
    pipelines: Vec<wgpu::RenderPipeline>,
    which: Arc<AtomicUsize>,
    wake: Wake,
}

impl Pattern {
    pub(super) fn new(gpu: &Gpu, bodies: &[&str], wake: Wake) -> (Pattern, Arc<AtomicUsize>) {
        let which = Arc::new(AtomicUsize::new(0));
        let pipelines = bodies
            .iter()
            .map(|body| {
                let wgsl = format!(
                    r#"
struct Out {{ @builtin(position) pos: vec4f, @location(0) uv: vec2f }};
@vertex fn vs(@builtin(vertex_index) i: u32) -> Out {{
    let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    var o: Out;
    o.pos = vec4f(p * 2.0 - 1.0, 0.0, 1.0);
    o.uv = vec2f(p.x, 1.0 - p.y);
    return o;
}}
@fragment fn fs(o: Out) -> @location(0) vec4f {{
    let uv = o.uv;
    let l = fract(uv * 10.0);
    {body}
}}
"#
                );
                let module = gpu
                    .device
                    .create_shader_module(wgpu::ShaderModuleDescriptor {
                        label: Some("pattern"),
                        source: wgpu::ShaderSource::Wgsl(wgsl.into()),
                    });
                gpu.device
                    .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                        label: Some("pattern"),
                        layout: None,
                        vertex: wgpu::VertexState {
                            module: &module,
                            entry_point: Some("vs"),
                            buffers: &[],
                            compilation_options: Default::default(),
                        },
                        fragment: Some(wgpu::FragmentState {
                            module: &module,
                            entry_point: Some("fs"),
                            targets: &[Some(FORMAT.into())],
                            compilation_options: Default::default(),
                        }),
                        primitive: wgpu::PrimitiveState::default(),
                        depth_stencil: None,
                        multisample: wgpu::MultisampleState::default(),
                        multiview_mask: None,
                        cache: None,
                    })
            })
            .collect();
        (
            Pattern {
                pipelines,
                which: which.clone(),
                wake,
            },
            which,
        )
    }
}

impl Scene3d for Pattern {
    fn draw(&mut self, f: &mut Frame<'_>) -> Wake {
        let mut pass = f.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("pattern"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: f.target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&self.pipelines[self.which.load(Relaxed) % self.pipelines.len()]);
        pass.draw(0..3, 0..1);
        self.wake
    }
}

const WHITE: &str = "vec4f(1.0)";

/// A pattern: white where `cond` holds (on `l`, the position inside a cell, and `uv`), else nothing.
pub(super) fn white_where(cond: &str) -> String {
    format!("if ({cond}) {{ return {WHITE}; }} return vec4f(0.0);")
}

pub(super) fn gpu() -> Gpu {
    Gpu::headless().expect("a Metal device")
}

fn look(mode: GlyphMethod) -> GlyphStyle {
    GlyphStyle::new(Ink::Phosphor).cell(CW as f32).mode(mode)
}

fn pass_of(
    gpu: &Gpu,
    bodies: &[&str],
    mode: GlyphMethod,
) -> (GlyphPass<Pattern>, Arc<AtomicUsize>) {
    let (pattern, which) = Pattern::new(gpu, bodies, Wake::Idle);
    let pass = GlyphPass::new(gpu, FORMAT, pattern, GlyphControl::new(Some(look(mode))));
    (pass, which)
}

/// Whether glyph `g`'s dot covers pixel (x, y) of its cell (the composite's floor at the pixel's center).
fn glyph_inks(g: usize, x: u32, y: u32) -> bool {
    let gx = ((x as f32 + 0.5) / CW as f32 * 5.0) as u32;
    let gy = ((y as f32 + 0.5) / CH as f32 * 6.0) as u32;
    bits(&glyph(g).1) >> (gy.min(5) * 5 + gx.min(4)) & 1 == 1
}

/// The pixels of cell (cx, cy) whose ink disagrees with glyph `g` (inked: alpha over half).
fn misdrawn(p: &Picture, cx: u32, cy: u32, g: usize) -> u32 {
    let mut wrong = 0;
    for y in 0..CH {
        for x in 0..CW {
            let inked = p.pixel(cx * CW + x, cy * CH + y)[3] > 128;
            if inked != glyph_inks(g, x, y) {
                wrong += 1;
            }
        }
    }
    wrong
}

fn ch(g: u32) -> char {
    glyph(g as usize).0
}

#[test]
fn the_shape_mode_picks_the_glyph_a_cells_shape_asks_for() {
    let gpu = gpu();
    let bodies = [
        white_where("abs(l.x - 0.5) < 0.15"),
        white_where("l.y > 0.8"),
        white_where("l.x < 0.5"),
        white_where("abs(l.x + l.y - 1.0) < 0.12"),
    ];
    let refs: Vec<&str> = bodies.iter().map(String::as_str).collect();
    let (mut pass, which) = pass_of(&gpu, &refs, GlyphMethod::Shape);
    let mut picks = Vec::new();
    for (at, want) in [(0, Some('|')), (1, Some('_')), (2, None), (3, Some('/'))] {
        which.store(at, Relaxed);
        let picture = render(&gpu, &mut pass, SIZE, 1.0, 0.0).expect("render");
        let cells = pass.shape_cells(&gpu).expect("the shape cells");
        assert_eq!(cells.len(), 100);
        let first = cells[0].glyph;
        assert!(
            cells.iter().all(|c| c.glyph == first),
            "pattern {at}: every cell alike"
        );
        picks.push(ch(first));
        if let Some(want) = want {
            assert_eq!(ch(first), want, "pattern {at}");
        }
        // the composite draws the picked glyph, dot for dot, in every cell
        for cy in 0..10 {
            for cx in 0..10 {
                assert_eq!(
                    misdrawn(&picture, cx, cy, first as usize),
                    0,
                    "cell {cx},{cy}"
                );
            }
        }
    }
    // the left half covered: a glyph inked on its left
    let left = mask_sides(picks[2]);
    assert!(left.0 > left.1, "{} leans left: {left:?}", picks[2]);
    eprintln!("shape picks: {picks:?}");
}

/// A glyph's 8 x 8 ink on its left and right halves.
fn mask_sides(c: char) -> (u32, u32) {
    let m = super::table::mask8(&glyph(index_of(c).unwrap()).1);
    let left = (0..8).map(|j| (m >> (j * 8) & 0x0f).count_ones()).sum();
    let right = (0..8).map(|j| (m >> (j * 8 + 4) & 0x0f).count_ones()).sum();
    (left, right)
}

#[test]
fn a_flat_cell_takes_the_ramps_step() {
    let gpu = gpu();
    for gray in [0.0f32, 0.2, 0.5, 0.9] {
        let body = format!("return vec4f({gray:?}, {gray:?}, {gray:?}, 1.0);");
        let (mut pass, _) = pass_of(&gpu, &[&body], GlyphMethod::Shape);
        render(&gpu, &mut pass, SIZE, 1.0, 0.0).expect("render");
        let cells = pass.shape_cells(&gpu).expect("cells");
        // as the texture stores it (8 bits)
        let q = (gray * 255.0).round() / 255.0;
        let want = step_of([q, q, q, 1.0]) as u32;
        assert!(
            cells.iter().all(|c| c.glyph == want),
            "gray {gray}: the ramp's step {want}, got {:?}",
            cells[0]
        );
    }
}

#[test]
fn an_unchanged_cell_is_skipped_exactly() {
    let gpu = gpu();
    let a = white_where("abs(l.x - 0.5) < 0.15");
    let b = white_where("uv.x < 0.3 && l.y > 0.8");
    let (mut pass, which) = pass_of(&gpu, &[&a, &b], GlyphMethod::Shape);
    let first = render(&gpu, &mut pass, SIZE, 1.0, 0.0).expect("render");
    assert_eq!(
        pass.take_matched(&gpu),
        Some(100),
        "the first frame matches every cell"
    );
    let again = render(&gpu, &mut pass, SIZE, 1.0, 1.0).expect("render");
    assert_eq!(
        pass.take_matched(&gpu),
        Some(0),
        "an unchanged picture matches none"
    );
    assert_eq!(first.rgba, again.rgba, "and draws the same");
    which.store(1, Relaxed);
    let changed = render(&gpu, &mut pass, SIZE, 1.0, 2.0).expect("render");
    assert_eq!(pass.take_matched(&gpu), Some(100), "every cell changed");
    assert_ne!(changed.rgba, first.rgba);
    // three columns of cells hold the line; the rest are blank
    let cells = pass.shape_cells(&gpu).unwrap();
    assert_eq!(ch(cells[0].glyph), '_');
    assert_eq!(cells[5].glyph, 0, "a blank cell");
}

/// The dot centers of cell (cx, cy) whose ink is full (alpha over half), of 8.
fn lit_dots(p: &Picture, cx: u32, cy: u32) -> usize {
    let mut n = 0;
    for row in 0..4 {
        for col in 0..2 {
            let x = cx * CW + col * CW / 2 + CW / 4;
            let y = cy * CH + row * CH / 4 + CH / 8;
            if p.pixel(x, y)[3] > 128 {
                n += 1;
            }
        }
    }
    n
}

#[test]
fn braille_lights_its_dithered_dots_and_fills_the_gaps() {
    let gpu = gpu();
    // white: level 1, every dot; level 0.3 (a dark gray, covered): the three dots whose threshold is under it
    let dark = 0.05f32 / 1.1;
    let bodies = [
        format!("return {WHITE};"),
        format!("return vec4f({dark:?}, {dark:?}, {dark:?}, 1.0);"),
        "return vec4f(0.0);".to_string(),
    ];
    let refs: Vec<&str> = bodies.iter().map(String::as_str).collect();
    let (mut pass, which) = pass_of(&gpu, &refs, GlyphMethod::Braille);
    let white = render(&gpu, &mut pass, SIZE, 1.0, 0.0).expect("render");
    assert_eq!(lit_dots(&white, 4, 4), 8);
    which.store(1, Relaxed);
    let gray = render(&gpu, &mut pass, SIZE, 1.0, 0.0).expect("render");
    assert_eq!(lit_dots(&gray, 4, 4), 3);
    // the gaps are drawn dim, not empty
    let gap = gray.pixel(4 * CW + CW / 4 + CW / 2, 4 * CH + CH / 8);
    assert!(gap[3] > 0 && gap[3] < 128, "a dim gap dot: {gap:?}");
    which.store(2, Relaxed);
    let none = render(&gpu, &mut pass, SIZE, 1.0, 0.0).expect("render");
    assert!(
        none.rgba.as_chunks::<4>().0.iter().all(|p| p[3] == 0),
        "nothing covered, nothing drawn"
    );
}

#[test]
fn edges_draw_a_line_along_a_boundary() {
    let gpu = gpu();
    let top = white_where("uv.y < 0.5");
    let left = white_where("uv.x < 0.5");
    let (mut pass, which) = pass_of(&gpu, &[&top, &left], GlyphMethod::Edges);
    let dash = index_of('-').unwrap();
    let bar = index_of('|').unwrap();
    let picture = render(&gpu, &mut pass, SIZE, 1.0, 0.0).expect("render");
    for cx in 1..9 {
        assert_eq!(
            misdrawn(&picture, cx, 4, dash),
            0,
            "- above the boundary, cell {cx}"
        );
        assert_eq!(misdrawn(&picture, cx, 2, 9), 0, "@ inside, cell {cx}");
        assert_eq!(misdrawn(&picture, cx, 6, 0), 0, "blank below, cell {cx}");
    }
    which.store(1, Relaxed);
    let picture = render(&gpu, &mut pass, SIZE, 1.0, 0.0).expect("render");
    for cy in 1..9 {
        assert_eq!(
            misdrawn(&picture, 4, cy, bar),
            0,
            "| left of the boundary, row {cy}"
        );
    }
}

#[test]
fn every_mode_answers_its_scenes_wake() {
    let gpu = gpu();
    let body = white_where("l.x < 0.5");
    for mode in GlyphMethod::ALL {
        for wake in [Wake::Idle, Wake::Frame] {
            let (pattern, _) = Pattern::new(&gpu, &[&body], wake);
            let control = GlyphControl::new(Some(look(mode)));
            let mut pass = GlyphPass::new(&gpu, FORMAT, pattern, control.clone());
            let picture = render(&gpu, &mut pass, SIZE, 1.0, 0.0).expect("render");
            // A flow draws every frame until it lands (styles_tests: then it rests as its scene does)
            let want = if mode == GlyphMethod::Flow {
                Wake::Frame
            } else {
                wake
            };
            assert_eq!(picture.wake, want, "{mode:?}");
            assert!(
                picture.rgba.as_chunks::<4>().0.iter().any(|p| p[3] > 128),
                "{mode:?} inks"
            );
            assert_eq!(control.counts().passes, 1);
        }
    }
}

#[test]
fn the_modes_shaders_parse_and_validate() {
    for (label, wgsl) in super::modes::sources() {
        let module = wgpu::naga::front::wgsl::parse_str(&wgsl)
            .map_err(|e| e.emit_to_string(&wgsl))
            .unwrap_or_else(|e| panic!("{label}: {e}"));
        wgpu::naga::valid::Validator::new(
            wgpu::naga::valid::ValidationFlags::all(),
            wgpu::naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .unwrap_or_else(|e| panic!("{label}: {e:?}"));
    }
}
