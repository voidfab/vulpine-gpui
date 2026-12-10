//! The dither sheet drawn headless on a Metal device of its own (nothing on screen): every ordered panel's cell is the
//! color `crate::dither_family::shade` picks, the Atkinson panel is the CPU twin's diffusion, the source panel is the
//! scene as drawn, and the pass answers its scene's wake.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::Arc;

use super::{DitherSheet, Family, SheetControl};
use crate::dither::{self, InkSet};
use crate::dither_family::{self, Technique};
use crate::passes::{wgpu, Frame, Gpu, Wake, FORMAT};
use vulpine_gpui_surface::offscreen::{render, Picture};

fn gpu() -> Gpu {
    Gpu::headless().expect("a Metal device")
}

/// A scene that fills the target with one color (stored as written) and answers `wake`; it counts its draws.
fn flat(color: [f64; 3], wake: Wake, draws: Arc<AtomicU64>) -> impl FnMut(&mut Frame<'_>) -> Wake {
    move |f: &mut Frame<'_>| {
        draws.fetch_add(1, Relaxed);
        let _pass = f.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("flat"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: f.target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        r: color[0],
                        g: color[1],
                        b: color[2],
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
        wake
    }
}

fn byte(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn stored(c: [f64; 3]) -> [f32; 3] {
    c.map(|v| f32::from(byte(v as f32)) / 255.0)
}

/// Four panels in a row, 1 pt cells at 1x (a cell is a pixel), no gutters to speak of.
fn family(panels: Vec<Technique>, palette: InkSet) -> Family {
    Family::new()
        .panels(panels)
        .palette(palette)
        .cell(1.0)
        .cols(4)
}

const SIZE: (u32, u32) = (4 * 40 + 5 * 8, 32 + 2 * 8 + 20);

fn draw(gpu: &Gpu, family: Family, color: [f64; 3]) -> (Picture, SheetControl) {
    draw_at(gpu, family, color, SIZE)
}

fn draw_at(
    gpu: &Gpu,
    family: Family,
    color: [f64; 3],
    size: (u32, u32),
) -> (Picture, SheetControl) {
    let control = SheetControl::new(Some(family));
    let draws = Arc::new(AtomicU64::new(0));
    let mut pass = DitherSheet::new(gpu, FORMAT, flat(color, Wake::Idle, draws), control.clone());
    (
        render(gpu, &mut pass, size, 1.0, 0.0).expect("drawn"),
        control,
    )
}

#[test]
fn every_ordered_cell_is_the_color_the_cpu_twin_picks() {
    let gpu = gpu();
    let tones = [[0.5, 0.45, 0.4], [0.9, 0.5, 0.2], [0.15, 0.2, 0.35]];
    let groups = [
        vec![
            Technique::Bayer2,
            Technique::Bayer4,
            Technique::Bayer8,
            Technique::BlueNoise,
        ],
        vec![Technique::Halftone],
    ];
    for palette in [InkSet::Two, InkSet::Sixteen, InkSet::Vivid] {
        for (tone, ordered) in tones
            .iter()
            .flat_map(|t| groups.iter().map(move |g| (*t, g)))
        {
            let f = family(ordered.clone(), palette);
            let layout = f.layout(SIZE, 1.0);
            let (pic, _) = draw(&gpu, f, tone);
            let colors = palette.colors();
            let lab = palette.lab();
            let c = dither::lab(stored(tone));
            for (t, r) in ordered.iter().zip(&layout.rects) {
                let mut wrong = 0;
                for y in 0..r[3] {
                    for x in 0..r[2] {
                        let want = colors[dither_family::shade(*t, c, x, y, &lab)].map(byte);
                        let got = pic.pixel(r[0] + x, r[1] + y);
                        if !(0..3).all(|i| got[i].abs_diff(want[i]) <= 1) {
                            wrong += 1;
                        }
                    }
                }
                let all = r[2] * r[3];
                assert!(
                    wrong * 100 <= all,
                    "{t:?} {palette:?} {tone:?}: {wrong} of {all} differ"
                );
            }
        }
    }
}

#[test]
fn the_atkinson_panel_is_the_cpu_diffusion_and_the_source_is_itself() {
    let gpu = gpu();
    let tone = [0.42, 0.3, 0.22];
    let f = family(vec![Technique::Source, Technique::Atkinson], InkSet::Two);
    let layout = f.layout(SIZE, 1.0);
    let (pic, control) = draw(&gpu, f, tone);
    assert_eq!(control.counts().diffusions, 1);
    let source = layout.rects[0];
    assert_eq!(
        pic.pixel(source[0] + 3, source[1] + 3)[..3],
        stored(tone).map(byte)
    );
    atkinson_matches(&pic, layout.rects[1], tone);
}

/// The Atkinson panel in `r` of `pic`, drawn from flat `tone` in two colors, against the CPU diffusion.
fn atkinson_matches(pic: &Picture, r: [u32; 4], tone: [f64; 3]) {
    let (w, h) = (r[2] as usize, r[3] as usize);
    let palette = InkSet::Two.lab();
    let cells = vec![dither::lab(stored(tone)); w * h];
    let want = dither_family::atkinson(&cells, w, h, &palette);
    let colors = InkSet::Two.colors();
    let mut same = 0usize;
    let mut ink = 0usize;
    for y in 0..h {
        for x in 0..w {
            let got = pic.pixel(r[0] + x as u32, r[1] + y as u32);
            let k = want[y * w + x];
            if got[..3] == colors[k].map(byte) {
                same += 1;
            }
            if got[..3] == colors[1].map(byte) {
                ink += 1;
            }
        }
    }
    // Error diffusion carries a float's last bit along a row; the GPU's cbrt and pow differ from the CPU's in it,
    // so a few cells may flip. The share of ink is the look: it must match.
    let n = w * h;
    assert!(
        same * 100 >= n * 90,
        "{same} of {n} cells match the CPU twin"
    );
    let cpu_ink = want.iter().filter(|k| **k == 1).count();
    assert!(
        ink.abs_diff(cpu_ink) * 100 <= n * 2,
        "ink {ink} vs the CPU's {cpu_ink} of {n}"
    );
}

/// A panel more than 256 cells tall: each of the wavefront's 256 invocations owns two or three rows (the
/// `y += 256u` stride), and the diffusion still matches the CPU's.
#[test]
fn a_panel_taller_than_the_workgroup_still_diffuses_as_the_cpu_does() {
    let gpu = gpu();
    let tone = [0.42, 0.3, 0.22];
    let f = Family::new()
        .panels(vec![Technique::Atkinson])
        .palette(InkSet::Two)
        .cell(1.0)
        .cols(1);
    let size = (48, 640);
    let layout = f.layout(size, 1.0);
    let r = layout.rects[0];
    assert!(r[3] > 512, "the panel is {} cells tall", r[3]);
    let (pic, control) = draw_at(&gpu, f, tone, size);
    assert_eq!(control.counts().diffusions, 1);
    atkinson_matches(&pic, r, tone);
}

#[test]
fn the_sheet_answers_its_scenes_wake_and_off_draws_the_scene_plain() {
    let gpu = gpu();
    let draws = Arc::new(AtomicU64::new(0));
    let control = SheetControl::new(Some(Family::new()));
    let mut pass = DitherSheet::new(
        &gpu,
        FORMAT,
        flat([0.2, 0.6, 0.9], Wake::Idle, draws.clone()),
        control.clone(),
    );
    let pic = render(&gpu, &mut pass, SIZE, 2.0, 0.0).expect("drawn");
    assert_eq!(pic.wake, Wake::Idle);
    assert_eq!(control.counts().passes, 1);
    assert!(control.set(None), "a change asks for a frame");
    assert!(!control.set(None), "no change, no frame");
    let pic = render(&gpu, &mut pass, SIZE, 2.0, 0.0).expect("drawn");
    let plain = pic.pixel(5, 5);
    let want = [51u8, 153, 230, 255];
    assert!(
        (0..4).all(|c| plain[c].abs_diff(want[c]) <= 1),
        "the scene as itself: {plain:?}"
    );
    assert_eq!(control.counts().plain, 1);
    assert_eq!(draws.load(Relaxed), 2);
}

/// The WGSL's halftone tile is the CPU's, number for number.
#[test]
fn the_shaders_halftone_tile_is_the_cpus() {
    let src = crate::wgsl::DITHER_SHEET;
    let start =
        src.find("array<u32, 64>(").expect("the HALFTONE literal") + "array<u32, 64>(".len();
    let end = start + src[start..].find(')').expect("its end");
    let wgsl: Vec<u8> = src[start..end]
        .split(',')
        .map(|v| v.trim().trim_end_matches('u').parse().expect("a rank"))
        .collect();
    assert_eq!(wgsl, dither_family::halftone_ranks().to_vec());
}

#[test]
fn every_panel_gets_its_rectangle_and_code() {
    let f = Family::new();
    let layout = f.layout((1680, 1040), 2.0);
    assert_eq!(layout.rects.len(), Technique::ALL.len());
    let u = super::uniforms(&f, &layout, 2.0);
    assert_eq!(u[0][0], Technique::ALL.len() as f32);
    assert_eq!(u[0][1], 4.0, "2 pt cells at 2x");
    for (i, t) in Technique::ALL.iter().enumerate() {
        assert_eq!(u[2 + super::MAX_PANELS + i][0], t.code() as f32);
    }
    let (gw, gh) = Family::grid(layout.panel, 4.0);
    assert_eq!(
        u[1],
        [
            layout.panel.0 as f32,
            layout.panel.1 as f32,
            gw as f32,
            gh as f32
        ]
    );
}
