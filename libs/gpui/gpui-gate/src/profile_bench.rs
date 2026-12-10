//! The kit's scenes drawn off screen under the profile mode, for a profiling run and the
//! profile test (both at the app edge, which has a shader compiler). Not for windows.
//!
//! Each case is one scene on a headless device ([`vulpine_gpui_surface::Gpu::headless`]; a profiled build asks it for
//! timestamps), drawn frame after frame into an [`Offscreen`] target on a scripted clock (sixty frames a second), every
//! frame under one [`Profiler`]: prims, the filaments, the lattice at half resolution, and the glyph pass over prims in
//! its ramp and shape modes. [`dither_cases`] is the dither pass over prims in each pattern and palette;
//! [`edr_cases`] the EDR pass over the orbs on each surface and fit; [`hdr_cases`] the hdr chapter's scenes through it
//! (bloom, gain map, foil, stars).

use std::sync::Arc;

use vulpine_gpui_components::view3d::prims::{
    self, Movement, PrimScene, SceneSpec, Segment, Solid, SolidForm,
};
use vulpine_gpui_components::view3d::quality::Choice;
use vulpine_gpui_looks::dither::{Dither, InkSet, Pattern};
use vulpine_gpui_looks::edr::{Headroom, RollOff};
use vulpine_gpui_looks::passes::dither_pass::{DitherControl, DitherPass};
use vulpine_gpui_looks::passes::edr_orbs::{Orbs, PEAKS};
use vulpine_gpui_looks::passes::edr_pass::{self, EdrControl, EdrPass, Fit};
use vulpine_gpui_looks::passes::glyphs::{
    GlyphControl, GlyphMethod, GlyphPass, GlyphStyle as GlyphLook, Ink,
};
use vulpine_gpui_scene3d_scenes::filaments::{self, Filaments};
use vulpine_gpui_scene3d_scenes::lattice::{self, LatticeColors, Renderer};
use vulpine_gpui_surface::input::Input;
use vulpine_gpui_surface::offscreen::Offscreen;
use vulpine_gpui_surface::profile::{FrameProfile, Profiler};
use vulpine_gpui_surface::{Frame, Gpu, OutputColor, Scene3d, Wake, FORMAT};

/// One scene to profile: its name, the scene, the drawable's size in pixels, its scale and the drawable's output.
pub struct Case {
    pub name: &'static str,
    pub scene: Box<dyn Scene3d>,
    pub size: (u32, u32),
    pub scale: f32,
    /// What the drawable is (byte sRGB for every case but the EDR ones).
    pub color: OutputColor,
}

/// The size every case draws at: a showcase stage (840 x 520 pt) at scale 2.
pub const SIZE: (u32, u32) = (1680, 1040);

fn prims_spec() -> SceneSpec {
    let solid = |shape, at, size, color| Solid {
        shape,
        at,
        size,
        color,
    };
    SceneSpec {
        solids: vec![
            solid(
                SolidForm::Box,
                [0.0, 0.5, 0.0],
                [1.0, 1.0, 1.0],
                [0.9, 0.1, 0.1, 1.0],
            ),
            solid(
                SolidForm::Sphere,
                [1.5, 0.5, 0.0],
                [0.4, 0.4, 0.4],
                [0.1, 0.8, 0.2, 1.0],
            ),
            solid(
                SolidForm::Cylinder,
                [-1.5, 0.0, 0.0],
                [0.3, 1.2, 0.3],
                [0.1, 0.2, 0.9, 1.0],
            ),
        ],
        segments: vec![Segment {
            a: [-2.0, 0.0, 0.0],
            b: [2.0, 0.0, 0.0],
            color: [0.5, 0.5, 0.5, 1.0],
        }],
        camera: [0.0, 0.2, 1.0],
        spin: 0.5,
        orbit: true,
        ground: [0.05, 0.05, 0.06, 1.0],
    }
}

fn prims_scene(gpu: &Gpu) -> PrimScene {
    PrimScene::new(
        gpu,
        FORMAT,
        prims_spec(),
        Arc::new(prims::Link::default()),
        Input::new(),
        Movement::Live,
    )
}

fn glyphs(gpu: &Gpu, mode: GlyphMethod) -> Box<dyn Scene3d> {
    let look = GlyphLook::new(Ink::Phosphor).mode(mode);
    Box::new(GlyphPass::new(
        gpu,
        FORMAT,
        prims_scene(gpu),
        GlyphControl::new(Some(look)),
    ))
}

/// The lattice waiting on the model (its second state), drawn every frame at half resolution.
fn lattice_scene(gpu: &Gpu) -> Box<dyn Scene3d> {
    let mut renderer = Renderer::new(&gpu.device, FORMAT);
    let look = lattice::states()[1].1;
    Box::new(move |f: &mut Frame<'_>| {
        renderer.encode(
            &f.gpu.device,
            &f.gpu.queue,
            f.encoder,
            f.target,
            f.size,
            f.scale,
            &look,
            &LatticeColors::signal(),
            lattice::RESOLUTION,
        );
        Wake::Frame
    })
}

/// Every case, built on `gpu`. The two shader cases (one pass, buffers a to d) are the app edge's, beside the shader
/// host and its compiler (an application's own profile cases put them first).
pub fn cases(gpu: &Gpu) -> Vec<Case> {
    let case = |name, scene| Case {
        name,
        scene,
        size: SIZE,
        scale: 2.0,
        color: OutputColor::Srgb,
    };
    vec![
        case("prims", Box::new(prims_scene(gpu))),
        case(
            "filaments",
            Box::new(Filaments::new(
                gpu,
                FORMAT,
                Arc::new(filaments::Link::new(Choice::Fixed(0))),
                filaments::FilamentScene::default(),
            )),
        ),
        case("lattice", lattice_scene(gpu)),
        case(
            "glyph pass (ramp) over prims",
            glyphs(gpu, GlyphMethod::Ramp),
        ),
        case(
            "glyph pass (shape) over prims",
            glyphs(gpu, GlyphMethod::Shape),
        ),
    ]
}

fn dithered(gpu: &Gpu, look: Dither, text: usize) -> Box<dyn Scene3d> {
    let control = DitherControl::new(Some(look));
    // Text runs a card might hold: 200 x 30 px lines down the left side.
    control.set_text((0..text).map(|i| [40.0, 40.0 + 40.0 * i as f32, 200.0, 30.0]));
    Box::new(DitherPass::new(gpu, FORMAT, prims_scene(gpu), control))
}

/// The dither pass over prims, one case a variant: each pattern in two colors at 2 pt cells, the sixteen and Vivid
/// palettes, 1 pt and 6 pt cells, and eight crisp text runs.
pub fn dither_cases(gpu: &Gpu) -> Vec<Case> {
    let case = |name, look, text| Case {
        name,
        scene: dithered(gpu, look, text),
        size: SIZE,
        scale: 2.0,
        color: OutputColor::Srgb,
    };
    let d = Dither::new();
    vec![
        case("dither bayer 2, two colors", d.pattern(Pattern::Bayer2), 0),
        case("dither bayer 4, two colors", d, 0),
        case("dither bayer 8, two colors", d.pattern(Pattern::Bayer8), 0),
        case(
            "dither blue noise, two colors",
            d.pattern(Pattern::BlueNoise),
            0,
        ),
        case("dither bayer 4, sixteen", d.palette(InkSet::Sixteen), 0),
        case("dither bayer 4, vivid", d.palette(InkSet::Vivid), 0),
        case(
            "dither blue noise, sixteen",
            d.pattern(Pattern::BlueNoise).palette(InkSet::Sixteen),
            0,
        ),
        case(
            "dither bayer 4, sixteen, 1 pt cells",
            d.palette(InkSet::Sixteen).cell(1.0),
            0,
        ),
        case(
            "dither bayer 4, sixteen, 6 pt cells",
            d.palette(InkSet::Sixteen).cell(6.0),
            0,
        ),
        case(
            "dither bayer 4, sixteen, 8 text runs",
            d.palette(InkSet::Sixteen),
            8,
        ),
    ]
}

/// The EDR pass over the orbs (1x, 2x, 4x white), one case a surface and fit: the 8-bit and wide SDR fallbacks (rolled
/// into white), and EDR clipped, rolled and split at a 2.5x headroom, plus EDR at 16x (an XDR at low brightness: the
/// curve is the identity).
pub fn edr_cases(gpu: &Gpu) -> Vec<Case> {
    let case = |name, color: OutputColor, fit, current: f32| {
        let control = EdrControl::new(fit, 4.0);
        control.set_headroom(Headroom {
            current,
            potential: 16.0,
            reference: None,
        });
        let orbs = Orbs::new(gpu, edr_pass::SOURCE_FORMAT, &PEAKS);
        Case {
            name,
            scene: Box::new(EdrPass::new(gpu, color, orbs, control)),
            size: SIZE,
            scale: 2.0,
            color,
        }
    };
    let roll = Fit::One(RollOff::Bt2390);
    vec![
        case(
            "edr: 8-bit sRGB, rolled into white",
            OutputColor::Srgb,
            roll,
            2.5,
        ),
        case(
            "edr: wide sRGB, rolled into white",
            OutputColor::ExtendedSrgb,
            roll,
            2.5,
        ),
        case(
            "edr: EDR at 2.5x, clip",
            OutputColor::EdrLinear,
            Fit::One(RollOff::Clip),
            2.5,
        ),
        case(
            "edr: EDR at 2.5x, BT.2390 roll-off",
            OutputColor::EdrLinear,
            roll,
            2.5,
        ),
        case(
            "edr: EDR at 2.5x, split",
            OutputColor::EdrLinear,
            Fit::Split,
            2.5,
        ),
        case(
            "edr: EDR at 16x, identity",
            OutputColor::EdrLinear,
            roll,
            16.0,
        ),
    ]
}

/// The hdr chapter's scenes through the EDR pass on an EDR surface at a 2.5x headroom (the bloom over the orbs
/// past white and off, the gain map split, the foil sweeping, the stars drifting under a light bloom), at the showcase
/// stage's size.
pub fn hdr_cases(gpu: &Gpu) -> Vec<Case> {
    use vulpine_gpui_components::view3d::gainmap::{self, GainMapScene, GainMapped, ModeControl};
    use vulpine_gpui_looks::passes::bloom::{self, Bloom, BloomControl, BloomMode};
    use vulpine_gpui_looks::passes::foil::{Foil, FoilControl};
    use vulpine_gpui_scene3d_scenes::stars::{Starfield, StarsControl};
    let src = edr_pass::SOURCE_FORMAT;
    let color = OutputColor::EdrLinear;
    let control = |peak: f32| {
        let c = EdrControl::new(Fit::One(RollOff::Bt2390), peak);
        c.set_headroom(Headroom {
            current: 2.5,
            potential: 16.0,
            reference: None,
        });
        c
    };
    let case = |name, scene: Box<dyn Scene3d>| Case {
        name,
        scene,
        size: SIZE,
        scale: 2.0,
        color,
    };
    let glow = |glow| {
        BloomControl::new(bloom::Settings {
            glow,
            ..bloom::Settings::default()
        })
    };
    let image = GainMapped::encode(&gainmap::sunrise(960, 540));
    let gain_control = control(image.peak());
    vec![
        case(
            "hdr: bloom over the orbs, past white",
            Box::new(EdrPass::new(
                gpu,
                color,
                Bloom::new(gpu, src, Orbs::new(gpu, src, &PEAKS), glow(BloomMode::Edr)),
                control(7.2),
            )),
        ),
        case(
            "hdr: bloom off (the orbs alone)",
            Box::new(EdrPass::new(
                gpu,
                color,
                Bloom::new(gpu, src, Orbs::new(gpu, src, &PEAKS), glow(BloomMode::Off)),
                control(7.2),
            )),
        ),
        case(
            "hdr: gain map, split",
            Box::new(EdrPass::new(
                gpu,
                color,
                GainMapScene::new(
                    gpu,
                    src,
                    image,
                    gain_control.clone(),
                    color,
                    ModeControl::default(),
                ),
                gain_control,
            )),
        ),
        case(
            "hdr: foil, sweeping",
            Box::new(EdrPass::new(
                gpu,
                color,
                Foil::new(gpu, src, FoilControl::new()),
                control(6.0),
            )),
        ),
        case(
            "hdr: stars, drifting, light bloom",
            Box::new(EdrPass::new(
                gpu,
                color,
                Bloom::new(
                    gpu,
                    src,
                    Starfield::new(gpu, src, StarsControl::new()),
                    glow(BloomMode::Split),
                ),
                control(24.0),
            )),
        ),
    ]
}

/// The dot-matrix chapter's boards, each drawn every frame at the showcase stage's size at 2x: the readout's boards
/// with their halo, the gauges and leg bars, the readout through the bloom onto an EDR layer, the snapped and loose
/// grid zoomed, and a heatmap card smooth and as dots.
pub fn dots_cases(gpu: &Gpu) -> Vec<Case> {
    use vulpine_gpui_components::view3d::chart::{
        ChartBody, ChartScene, Dots, PlotColors, Tiling, Unveil,
    };
    use vulpine_gpui_looks::passes::bloom::{self, Bloom, BloomControl, BloomMode};
    use vulpine_gpui_looks::passes::dotmatrix::{
        board, readout, DotColors as DotInk, DotMatrix, Layout, Panel, Snap,
    };
    let wave = |cols: u16, rows: u16| {
        let mut b = board::Board::new(cols, rows);
        for r in 0..i32::from(rows) {
            for c in 0..i32::from(cols) {
                b.set(c, r, 0.5 + 0.5 * (c as f32 * 0.35 + r as f32 * 0.8).sin());
            }
        }
        b
    };
    let levels: Vec<f32> = (0..64)
        .map(|i| 0.5 + 0.5 * (i as f32 * 0.4).sin())
        .collect();
    let readout_panels = || {
        let twin = readout::board("LISTEN", &levels);
        vec![
            Panel::new(twin.clone(), [24.0, 24.0], 9.0, DotInk::signal()),
            Panel::new(
                board::history(&levels, 64, 16),
                [24.0, 115.0],
                10.0,
                DotInk::amber(),
            ),
            Panel::new(twin, [24.0, 303.0], 1.5, DotInk::amber()).dot_pt(1.0),
        ]
    };
    let boards = |gpu: &Gpu, format, panels: Vec<Panel>, glow: f32, peak: f32, zoom: f32| {
        let mut scene = DotMatrix::new(gpu, format);
        scene.set(Layout {
            panels,
            glow,
            peak,
            zoom,
            ..Layout::default()
        });
        scene
    };
    let gauges = vec![
        Panel::new(
            board::gauge(0.5, 22, 20, 7),
            [24.0, 24.0],
            7.0,
            DotInk::signal(),
        ),
        Panel::new(
            board::gauge(0.8, 22, 20, 9),
            [226.0, 24.0],
            7.0,
            DotInk::amber(),
        ),
        Panel::new(
            board::bars(&[0.97], 16, 5, 0),
            [30.0, 233.0],
            6.0,
            DotInk::signal(),
        ),
        Panel::new(
            board::bars(&[0.99], 16, 5, 0),
            [108.0, 233.0],
            6.0,
            DotInk::signal(),
        ),
        Panel::new(
            board::bars(&[0.95], 16, 5, 0),
            [186.0, 233.0],
            6.0,
            DotInk::signal(),
        ),
        Panel::new(
            board::bars(&[0.86], 16, 5, 0),
            [264.0, 233.0],
            6.0,
            DotInk::signal(),
        ),
    ];
    let grid = vec![
        Panel::new(wave(40, 8), [24.3, 24.3], 10.0, DotInk::phosphor()).dot_pt(4.0),
        Panel::new(wave(40, 8), [24.3, 192.3], 10.0, DotInk::phosphor())
            .dot_pt(4.0)
            .snap(Snap::Loose),
    ];
    let control = EdrControl::new(Fit::One(RollOff::Bt2390), 3.5);
    control.set_headroom(Headroom {
        current: 2.5,
        potential: 16.0,
        reference: None,
    });
    let src = edr_pass::SOURCE_FORMAT;
    let glow = BloomControl::new(bloom::Settings {
        glow: BloomMode::Edr,
        intensity: 0.45,
        ..bloom::Settings::default()
    });
    let palette = PlotColors {
        ground: PlotColors::rgb(0x0b1430),
        grid: PlotColors::rgb(0x1c2440),
        ink: PlotColors::rgb(0xffbe00),
        quiet: PlotColors::rgb(0x46506a),
        cool: PlotColors::rgb(0x46d9ff),
        mild: PlotColors::rgb(0x5dff8a),
        warm: PlotColors::rgb(0xff4d3a),
        empty: PlotColors::rgb(0x111a36),
        heat: PlotColors::rgb(0xffbe00),
        mark: PlotColors::rgb(0x7a6a3a),
        series: [PlotColors::rgb(0xffbe00); 6],
    };
    let heat = || ChartBody::Heatmap {
        rows: 7,
        cols: 24,
        values: (0..168).map(|i| ((i * 37) % 100) as f32 / 100.0).collect(),
        peak: None,
    };
    let chart = |gpu: &Gpu, dots: Option<Dots>| -> Box<dyn Scene3d> {
        let shape = Tiling {
            radius: 0.0,
            gap: 2.0,
            dots,
        };
        Box::new(ChartScene::new(
            gpu,
            FORMAT,
            heat(),
            palette,
            shape,
            Unveil::Canary,
        ))
    };
    let case = |name, scene: Box<dyn Scene3d>, color| Case {
        name,
        scene,
        size: SIZE,
        scale: 2.0,
        color,
    };
    vec![
        case(
            "dots: readout boards, halo",
            Box::new(boards(gpu, FORMAT, readout_panels(), 0.6, 1.0, 1.0)),
            OutputColor::Srgb,
        ),
        case(
            "dots: readout boards, no halo",
            Box::new(boards(gpu, FORMAT, readout_panels(), 0.0, 1.0, 1.0)),
            OutputColor::Srgb,
        ),
        case(
            "dots: gauges and leg bars, halo",
            Box::new(boards(gpu, FORMAT, gauges, 0.6, 1.0, 1.0)),
            OutputColor::Srgb,
        ),
        case(
            "dots: readout, bloom into EDR",
            Box::new(EdrPass::new(
                gpu,
                OutputColor::EdrLinear,
                Bloom::new(
                    gpu,
                    src,
                    boards(gpu, src, readout_panels(), 0.6, 2.2, 1.0),
                    glow,
                ),
                control,
            )),
            OutputColor::EdrLinear,
        ),
        case(
            "dots: grid snapped and loose at 160 %",
            Box::new(boards(gpu, FORMAT, grid, 0.6, 1.0, 1.6)),
            OutputColor::Srgb,
        ),
        case(
            "chart: heatmap 7 x 24, smooth",
            chart(gpu, None),
            OutputColor::Srgb,
        ),
        case(
            "chart: heatmap 7 x 24, dots",
            chart(gpu, Some(Dots::default())),
            OutputColor::Srgb,
        ),
    ]
}

/// Draws `frames` frames of `case` under `profiler`; the frames read back, in order.
pub fn run(gpu: &Gpu, profiler: &Profiler, case: &mut Case, frames: usize) -> Vec<FrameProfile> {
    let target = Offscreen::with_color(gpu, case.size, case.color);
    let mut out = Vec::new();
    for n in 0..frames {
        let now = n as f64 / 60.0;
        let (_, profile) =
            target.draw_profiled(gpu, case.scene.as_mut(), now, case.scale, profiler);
        out.extend(profile);
    }
    out
}

/// A pass's GPU ms over the frames read back: its name, its own time's median and 95th percentile, its span's
/// median (start stamp to end stamp, `PassTime::ms`), and how many times a frame drew it.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub path: String,
    pub median_ms: f64,
    pub p95_ms: f64,
    pub span_median_ms: f64,
    pub count: u32,
}

/// The rows of `frames` (the last frame's passes, in its order), each over every frame that drew it.
pub fn rows(frames: &[FrameProfile]) -> Vec<Row> {
    let Some(last) = frames.last() else {
        return Vec::new();
    };
    let quantile = |v: &mut Vec<f64>, q: f64| {
        v.sort_by(|a, b| a.total_cmp(b));
        v.get(((v.len().max(1) - 1) as f64 * q).round() as usize)
            .copied()
            .unwrap_or(f64::NAN)
    };
    last.passes
        .iter()
        .filter(|p| p.leaf)
        .map(|p| {
            let mine = frames
                .iter()
                .filter_map(|f| f.passes.iter().find(|q| q.path == p.path));
            let (mut own, mut span): (Vec<f64>, Vec<f64>) = mine.map(|q| (q.own_ms, q.ms)).unzip();
            Row {
                path: p.path.clone(),
                median_ms: quantile(&mut own, 0.5),
                p95_ms: quantile(&mut own, 0.95),
                span_median_ms: quantile(&mut span, 0.5),
                count: p.count,
            }
        })
        .collect()
}
