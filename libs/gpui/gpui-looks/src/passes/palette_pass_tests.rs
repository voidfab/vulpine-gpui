//! The palette pass drawn headless on a Metal device of its own (nothing on screen): every panel pixel is the color
//! `Sheet::shade` (the CPU twin) gives, the ground fills between the panels, the scene draws once at a panel's size,
//! the tables upload once a sheet, and the pass answers its scene's wake.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

use super::{Layout, PaletteControl, PalettePass, Panel, Sheet, MAX_PANELS};
use crate::dither::Pattern;
use crate::lut::{Lut, Sampling};
use crate::palette::{Colormap, Grade, PeriodPalette, Space};
use crate::passes::{wgpu, Frame, Gpu, Scene3d, Wake, FORMAT};
use vulpine_gpui_surface::offscreen::{render, Picture};

const SIZE: (u32, u32) = (200, 120);

fn gpu() -> Gpu {
    Gpu::headless().expect("a Metal device")
}

/// A scene that fills its target with one opaque color (stored as written), records the size it was asked to draw
/// at and counts its draws.
struct Flat {
    color: [f64; 3],
    wake: Wake,
    draws: Arc<AtomicU64>,
    sizes: Arc<Mutex<Vec<(u32, u32)>>>,
}

impl Flat {
    fn new(color: [f64; 3]) -> Flat {
        Flat {
            color,
            wake: Wake::Idle,
            draws: Arc::default(),
            sizes: Arc::default(),
        }
    }
}

impl Scene3d for Flat {
    fn draw(&mut self, f: &mut Frame<'_>) -> Wake {
        self.draws.fetch_add(1, Relaxed);
        self.sizes.lock().expect("sizes").push(f.size);
        let [r, g, b] = self.color;
        let _pass = f.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("flat"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: f.target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a: 1.0 }),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        self.wake
    }
}

fn byte(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// The color as the 8-bit target stores it, back as 0..1.
fn stored(c: [f64; 3]) -> [f32; 3] {
    c.map(|v| f32::from(byte(v as f32)) / 255.0)
}

/// Every look the sheet compares: a snap, two posterizes, a smooth and a banded map, a duotone, a `.cube`-shaped
/// table read trilinear and the same table nearest.
fn sheet() -> Sheet {
    let grade = Lut::from_fn(17, |[r, g, b]| [r * 0.8 + 0.1, g * g, (b + r) * 0.5]);
    Sheet::new(vec![
        Panel::of(&Grade::Snap(PeriodPalette::Cga), 32),
        Panel::of(
            &Grade::Posterize {
                space: Space::Rgb,
                levels: 4,
            },
            32,
        ),
        Panel::of(
            &Grade::Posterize {
                space: Space::Oklch,
                levels: 4,
            },
            32,
        ),
        Panel::of(
            &Grade::Colormap {
                map: Colormap::Magma,
                steps: 0,
            },
            32,
        ),
        Panel::of(
            &Grade::Colormap {
                map: Colormap::Turbo,
                steps: 8,
            },
            32,
        ),
        Panel::of(
            &Grade::Duotone {
                ground: [0.0; 3],
                ink: [1.0, 0.69, 0.0],
            },
            32,
        ),
        Panel::table(grade.clone(), Sampling::Trilinear),
        Panel::table(grade, Sampling::Nearest),
    ])
}

fn draw(gpu: &Gpu, sheet: &Sheet, color: [f64; 3]) -> Picture {
    let control = PaletteControl::new(Some(sheet.clone()));
    let mut pass = PalettePass::new(gpu, FORMAT, Flat::new(color), control);
    render(gpu, &mut pass, SIZE, 1.0, 0.0).expect("drawn")
}

/// Pixels in `layout`'s panels whose color is more than a byte from the twin's.
fn wrong(pic: &Picture, sheet: &Sheet, layout: &Layout, tone: [f32; 3]) -> Vec<String> {
    let mut out = Vec::new();
    for (i, r) in layout.rects.iter().enumerate() {
        for y in 0..r[3] {
            for x in 0..r[2] {
                let got = pic.pixel(r[0] + x, r[1] + y);
                let want = sheet.shade(i, tone, x, y).map(byte);
                if (0..3).any(|c| got[c].abs_diff(want[c]) > 1) {
                    out.push(format!("panel {i} ({x}, {y}): {got:?} want {want:?}"));
                }
            }
        }
    }
    out
}

#[test]
fn every_panel_pixel_is_the_color_the_cpu_twin_gives() {
    let gpu = gpu();
    for dither in [None, Some(Pattern::Bayer4), Some(Pattern::BlueNoise)] {
        let sheet = sheet().dither(dither);
        let layout = sheet.layout(SIZE, 1.0);
        // No channel at a half byte (0.9 is 229.5: the CPU's f32 rounds it down, the GPU's store up).
        for tone in [[0.5, 0.45, 0.4], [0.88, 0.5, 0.2], [0.15, 0.2, 0.35]] {
            let pic = draw(&gpu, &sheet, tone);
            let bad = wrong(&pic, &sheet, &layout, stored(tone));
            assert!(
                bad.is_empty(),
                "{dither:?} {tone:?}: {} wrong, first {:?}",
                bad.len(),
                &bad[..bad.len().min(4)]
            );
        }
    }
}

#[test]
fn a_dithered_flat_area_mixes_two_steps_and_an_undithered_one_holds_one() {
    let gpu = gpu();
    let look = Grade::Posterize {
        space: Space::Rgb,
        levels: 4,
    };
    // Halfway between two of the four levels, so the mix is half and half.
    let tone = [0.5, 0.5, 0.5];
    let count = |dither| {
        let sheet = Sheet::new(vec![Panel::of(&look, 32)]).dither(dither);
        let layout = sheet.layout(SIZE, 1.0);
        let pic = draw(&gpu, &sheet, tone);
        let r = layout.rects[0];
        let mut seen: Vec<[u8; 4]> = (0..r[3])
            .flat_map(|y| (0..r[2]).map(move |x| (x, y)))
            .map(|(x, y)| pic.pixel(r[0] + x, r[1] + y))
            .collect();
        seen.sort_unstable();
        seen.dedup();
        seen.len()
    };
    assert_eq!(count(None), 1);
    assert_eq!(count(Some(Pattern::Bayer4)), 2);
}

#[test]
fn the_ground_fills_between_panels_and_the_scene_draws_at_a_panels_size() {
    let gpu = gpu();
    let sheet = sheet().ground([0.2, 0.4, 0.6]);
    let layout = sheet.layout(SIZE, 1.0);
    assert_eq!(layout.rects.len(), MAX_PANELS);
    for (i, a) in layout.rects.iter().enumerate() {
        assert!(a[0] + a[2] <= SIZE.0 && a[1] + a[3] <= SIZE.1, "{a:?}");
        assert_eq!((a[2], a[3]), layout.panel);
        for b in &layout.rects[i + 1..] {
            let apart = a[0] + a[2] <= b[0]
                || b[0] + b[2] <= a[0]
                || a[1] + a[3] <= b[1]
                || b[1] + b[3] <= a[1];
            assert!(apart, "{a:?} overlaps {b:?}");
        }
    }
    let flat = Flat::new([0.9, 0.9, 0.9]);
    let sizes = flat.sizes.clone();
    let mut pass = PalettePass::new(&gpu, FORMAT, flat, PaletteControl::new(Some(sheet)));
    let pic = render(&gpu, &mut pass, SIZE, 1.0, 0.0).expect("drawn");
    assert_eq!(*sizes.lock().expect("sizes"), vec![layout.panel]);
    assert_eq!(
        pic.pixel(0, 0),
        [51, 102, 153, 255],
        "the gutter is the ground"
    );
    let bottom = layout.rects[4][1] + layout.panel.1 + 2;
    assert_eq!(
        pic.pixel(SIZE.0 / 2, bottom)[..3],
        [51, 102, 153],
        "so is a caption's room"
    );
}

#[test]
fn tables_upload_once_a_sheet_and_the_pass_answers_its_scenes_wake() {
    let gpu = gpu();
    let control = PaletteControl::new(None);
    let mut flat = Flat::new([0.3, 0.3, 0.3]);
    flat.wake = Wake::Frame;
    let draws = flat.draws.clone();
    let mut pass = PalettePass::new(&gpu, FORMAT, flat, control.clone());
    let off = render(&gpu, &mut pass, SIZE, 1.0, 0.0).expect("drawn");
    assert_eq!(off.wake, Wake::Frame);
    assert_eq!(
        off.pixel(100, 60)[..3],
        [77, 77, 77],
        "off: the scene as itself"
    );
    control.set(Some(sheet()));
    for _ in 0..3 {
        let pic = render(&gpu, &mut pass, SIZE, 1.0, 0.0).expect("drawn");
        assert_eq!(pic.wake, Wake::Frame);
    }
    control.set(Some(sheet().cols(2)));
    render(&gpu, &mut pass, SIZE, 1.0, 0.0).expect("drawn");
    let counts = control.counts();
    assert_eq!((counts.plain, counts.passes, counts.uploads), (1, 4, 2));
    assert_eq!(draws.load(Relaxed), 5);
    assert!(control.is_on());
    assert_eq!(
        control.layout(SIZE, 1.0).map(|l| l.rects.len()),
        Some(MAX_PANELS)
    );
}

#[test]
fn dark_metal_pixels_match_direct_colormaps_not_an_rgb_cube() {
    let gpu = gpu();
    let sheet = Sheet::new(
        Colormap::ALL
            .iter()
            .map(|&map| Panel::of(&Grade::Colormap { map, steps: 0 }, 32))
            .collect(),
    );
    let layout = sheet.layout(SIZE, 1.0);
    for rgb in [[0, 0, 0], [1, 1, 1], [0, 1, 3], [8, 1, 0], [10, 11, 12]] {
        let tone = rgb.map(|b| f64::from(b) / 255.0);
        let pic = draw(&gpu, &sheet, tone);
        for (map, r) in Colormap::ALL.into_iter().zip(&layout.rects) {
            let want = Grade::Colormap { map, steps: 0 }
                .apply(stored(tone))
                .map(byte);
            let got = pic.pixel(r[0], r[1]);
            assert!(
                (0..3).all(|c| got[c].abs_diff(want[c]) <= 1),
                "{map:?} {rgb:?} got {got:?} want {want:?}"
            );
        }
    }
}
