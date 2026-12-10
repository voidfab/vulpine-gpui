//! The diorama post drawn headless on a Metal device of its own (nothing on screen): a fully covered flat color is
//! graded and snapped as the CPU twin says, nothing covered is paper, a keyed ground is paper, and the pass answers its
//! scene's wake.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::Arc;

use super::{DioramaControl, DioramaPass};
use crate::diorama::{Diorama, SnapSet};
use crate::passes::{wgpu, Frame, Gpu, Wake, FORMAT};
use vulpine_gpui_surface::offscreen::{render, Picture};

const SIZE: (u32, u32) = (48, 40);

fn gpu() -> Gpu {
    Gpu::headless().expect("a Metal device")
}

/// A scene that clears the target to one premultiplied color and answers `wake`; it counts its draws.
fn flat(color: [f64; 4], wake: Wake, draws: Arc<AtomicU64>) -> impl FnMut(&mut Frame<'_>) -> Wake {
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
                        a: color[3],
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

fn draw(gpu: &Gpu, look: Diorama, color: [f64; 4]) -> Picture {
    let control = DioramaControl::new(Some(look));
    let draws = Arc::new(AtomicU64::new(0));
    let mut pass = DioramaPass::new(gpu, FORMAT, flat(color, Wake::Idle, draws), control);
    render(gpu, &mut pass, SIZE, 1.0, 0.0).expect("drawn")
}

fn share(pic: &Picture, want: [u8; 3]) -> f32 {
    let mut same = 0;
    for y in 0..SIZE.1 {
        for x in 0..SIZE.0 {
            if (0..3).all(|c| pic.pixel(x, y)[c].abs_diff(want[c]) <= 1) {
                same += 1;
            }
        }
    }
    same as f32 / (SIZE.0 * SIZE.1) as f32
}

#[test]
fn a_covered_flat_color_is_graded_and_snapped_as_the_cpu_twin_says() {
    let gpu = gpu();
    for palette in SnapSet::ALL {
        for tone in [[0.9, 0.5, 0.2], [0.3, 0.45, 0.5], [0.85, 0.82, 0.75]] {
            let look = Diorama::new().palette(palette).dither(0.0);
            let stored = tone.map(|v: f64| f32::from(byte(v as f32)) / 255.0);
            let want = look.interior(stored).map(byte);
            let pic = draw(&gpu, look, [tone[0], tone[1], tone[2], 1.0]);
            let s = share(&pic, want);
            assert!(
                s >= 0.99,
                "{palette:?} {tone:?}: {s:.3} of the pixels are {want:?}"
            );
            // Flat fur stays calm: with the dither on, a flat area barely moves (0.12 % offsets, no edge).
            let pic = draw(&gpu, look.dither(1.0), [tone[0], tone[1], tone[2], 1.0]);
            let s = share(&pic, want);
            assert!(s >= 0.9, "{palette:?} {tone:?} dithered: {s:.3}");
        }
    }
}

#[test]
fn nothing_covered_is_paper_and_a_keyed_ground_is_paper() {
    let gpu = gpu();
    let look = Diorama::new();
    let paper = SnapSet::Fox.colors()[0].map(byte);
    let pic = draw(&gpu, look, [0.0; 4]);
    assert_eq!(share(&pic, paper), 1.0, "transparent is paper");
    let ground = [0.055f32, 0.063, 0.082];
    let stored = ground.map(|v| f32::from(byte(v)) / 255.0);
    let pic = draw(&gpu, look.key(Some(stored)), [0.055, 0.063, 0.082, 1.0]);
    assert_eq!(share(&pic, paper), 1.0, "the keyed ground is paper");
    let pic = draw(&gpu, look, [0.055, 0.063, 0.082, 1.0]);
    assert!(
        share(&pic, paper) < 0.01,
        "unkeyed, the same ground is subject"
    );
}

#[test]
fn the_pass_answers_its_scenes_wake_and_off_draws_the_scene_plain() {
    let gpu = gpu();
    let draws = Arc::new(AtomicU64::new(0));
    let control = DioramaControl::new(Some(Diorama::new()));
    let mut pass = DioramaPass::new(
        &gpu,
        FORMAT,
        flat([0.2, 0.6, 0.9, 1.0], Wake::Idle, draws.clone()),
        control.clone(),
    );
    let pic = render(&gpu, &mut pass, SIZE, 2.0, 0.0).expect("drawn");
    assert_eq!(pic.wake, Wake::Idle);
    assert_eq!(control.counts().passes, 1);
    assert!(control.set(None));
    assert!(!control.set(None));
    let pic = render(&gpu, &mut pass, SIZE, 2.0, 0.0).expect("drawn");
    let plain = pic.pixel(5, 5);
    assert!(
        (0..4).all(|c| plain[c].abs_diff([51u8, 153, 230, 255][c]) <= 1),
        "{plain:?}"
    );
    assert_eq!(control.counts().plain, 1);
    assert_eq!(draws.load(Relaxed), 2);
}

/// The cut's thresholds and the ink reach the shader through its uniform, from crate::diorama's constants, and the
/// shader reads them there (it holds no copy of them to drift).
#[test]
fn the_cut_thresholds_and_the_ink_come_from_the_rust_constants() {
    use crate::diorama::{Pose, CUT_FLOOR, CUT_INSIDE, CUT_SOLID, INK, INK_STRENGTH};
    let u = super::uniforms(&Diorama::new().cut(true), Pose::REST, SIZE, 2.0);
    assert_eq!(u[3], [CUT_INSIDE, CUT_SOLID, CUT_FLOOR, INK_STRENGTH]);
    assert_eq!(u[4][..3], INK);
    for read in ["u.cut.x", "u.cut.y", "u.cut.z", "u.cut.w", "u.ink.rgb"] {
        assert!(super::SHADER.contains(read), "the shader reads {read}");
    }
    let shader: String = super::SHADER
        .lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .collect();
    for literal in [
        "0.085, 0.082, 0.076",
        "(disc - 0.03)",
        "0.30 - 0.03",
        "disc < 0.62",
    ] {
        assert!(!shader.contains(literal), "the shader repeats {literal}");
    }
}

/// On a clear ground nothing covered is clear (no paper, no shadow), and a pose reaches the uniform in device pixels
/// about the view's foot.
#[test]
fn on_a_clear_ground_nothing_covered_is_clear_and_the_pose_is_in_device_pixels() {
    use crate::diorama::{Backdrop, Pose};
    let gpu = gpu();
    let look = Diorama::window(SnapSet::Fox);
    assert_eq!(look.backdrop, Backdrop::Clear);
    let pic = draw(&gpu, look, [0.0; 4]);
    let clear = (0..SIZE.1)
        .flat_map(|y| (0..SIZE.0).map(move |x| (x, y)))
        .filter(|&(x, y)| pic.pixel(x, y)[3] == 0)
        .count();
    assert_eq!(clear as u32, SIZE.0 * SIZE.1, "nothing covered is clear");
    let pose = Pose {
        lift: 10.0,
        sway: 0.1,
        squash: 0.05,
    };
    let u = super::uniforms(&look, pose, (200, 100), 2.0);
    assert_eq!(u[6][..3], [20.0, 0.1, 0.05]);
    // The shadow falls more down than right (SHADOW_OFFSET 1, 5 pt), its blur and the border in device px
    assert_eq!(u[7], [100.0, 84.0, 2.0, 10.0]);
    assert_eq!(u[6][3], crate::diorama::SHADOW_BLUR_PT * 2.0);
    assert_eq!(u[2][3], look.border_px(2.0));
    assert_eq!(u[5][0], 1.0);
    let control = DioramaControl::new(Some(look));
    assert!(control.set_pose(pose));
    assert!(!control.set_pose(pose), "the same pose is no change");
    assert_eq!(control.pose(), pose);
}

/// A scene that draws an opaque disc of `radius_pt` about `centre_pt` with no antialiasing (a silhouette as a mesh
/// draws it), clear around.
fn disc_scene(centre_pt: [f32; 2], radius_pt: f32) -> impl FnMut(&mut Frame<'_>) -> Wake {
    move |f: &mut Frame<'_>| {
        let s = f.scale;
        let source = format!(
            "@vertex fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {{
                let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
                return vec4f(p * 2.0 - 1.0, 0.0, 1.0);
            }}
            @fragment fn fs(@builtin(position) pos: vec4f) -> @location(0) vec4f {{
                if (length(pos.xy - vec2f({cx:.3}, {cy:.3})) < {r:.3}) {{ return vec4f(0.8, 0.45, 0.2, 1.0); }}
                return vec4f(0.0);
            }}",
            cx = centre_pt[0] * s,
            cy = centre_pt[1] * s,
            r = radius_pt * s,
        );
        let device = &f.gpu.device;
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("disc"),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("disc"),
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
                targets: &[Some(wgpu::ColorTargetState {
                    format: f.format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        let mut pass = f.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("disc"),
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
        pass.set_pipeline(&pipeline);
        pass.draw(0..3, 0..1);
        Wake::Idle
    }
}

/// The disc's centre and radius (points) and the picture (points) the sticker tests draw.
const DISC_CENTRE: [f32; 2] = [64.0, 56.0];
const DISC_RADIUS: f32 = 28.0;
const DISC_PICTURE: (u32, u32) = (128, 128);

fn sticker(gpu: &Gpu, scale: f32) -> Picture {
    sticker_as(gpu, scale, Diorama::window(SnapSet::Fox))
}

fn sticker_as(gpu: &Gpu, scale: f32, look: Diorama) -> Picture {
    let control = DioramaControl::new(Some(look));
    let mut pass = DioramaPass::new(gpu, FORMAT, disc_scene(DISC_CENTRE, DISC_RADIUS), control);
    let size = (
        (DISC_PICTURE.0 as f32 * scale) as u32,
        (DISC_PICTURE.1 as f32 * scale) as u32,
    );
    render(gpu, &mut pass, size, scale, 0.0).expect("drawn")
}

fn luma(p: [u8; 4]) -> f32 {
    0.299 * f32::from(p[0]) + 0.587 * f32::from(p[1]) + 0.114 * f32::from(p[2])
}

/// The fox palette's paper (its first color), as luma.
fn paper_luma() -> f32 {
    let [r, g, b] = SnapSet::Fox.colors()[0].map(byte);
    luma([r, g, b, 255])
}

/// The paper border's outer edge, sub-pixel: from outside inward along each row (left and right sides) and each
/// column (top and bottom) through the disc's middle, where the light paper first reaches half its luma; the edge's
/// distances from the disc's centre (device px).
fn border_edge(pic: &Picture, scale: f32) -> Vec<f32> {
    let half = paper_luma() * 0.5;
    let (cx, cy) = (DISC_CENTRE[0] * scale, DISC_CENTRE[1] * scale);
    let band = (DISC_RADIUS * 0.7 * scale) as i32;
    let mut radii = Vec::new();
    let at = |x: i32, y: i32| luma(pic.pixel(x as u32, y as u32));
    let (w, h) = (pic.width as i32, pic.height as i32);
    for k in -band..=band {
        let y = (cy as i32) + k;
        let yc = y as f32 + 0.5;
        // the right side, then the left, inward
        for (from, step) in [(w - 1, -1i32), (0, 1)] {
            let mut x = from;
            while (0..w).contains(&(x + step)) && at(x, y) < half {
                x += step;
            }
            let (outer, inner) = (at(x - step, y), at(x, y));
            let t = ((half - outer) / (inner - outer).max(1e-3)).clamp(0.0, 1.0);
            let xe = (x - step) as f32 + 0.5 + t * step as f32;
            radii.push(((xe - cx).powi(2) + (yc - cy).powi(2)).sqrt());
        }
        let x = (cx as i32) + k;
        let xc = x as f32 + 0.5;
        for (from, step) in [(h - 1, -1i32), (0, 1)] {
            let mut y = from;
            while (0..h).contains(&(y + step)) && at(x, y) < half {
                y += step;
            }
            let (outer, inner) = (at(x, y - step), at(x, y));
            let t = ((half - outer) / (inner - outer).max(1e-3)).clamp(0.0, 1.0);
            let ye = (y - step) as f32 + 0.5 + t * step as f32;
            radii.push(((xc - cx).powi(2) + (ye - cy).powi(2)).sqrt());
        }
    }
    radii
}

/// The sticker's paper border is a distance field's edge: round about a round subject (no stepping along the
/// silhouette: every sub-pixel edge within half a device pixel of the mean) at 1x and 2x, the same width in points.
#[test]
fn the_paper_border_is_smooth_and_the_same_width_at_1x_and_2x() {
    let gpu = gpu();
    let mut widths = Vec::new();
    for scale in [1.0f32, 2.0] {
        let pic = sticker(&gpu, scale);
        let radii = border_edge(&pic, scale);
        let mean = radii.iter().sum::<f32>() / radii.len() as f32;
        let worst = radii
            .iter()
            .map(|r| (r - mean).abs())
            .fold(0.0f32, f32::max);
        let width_pt = mean / scale - DISC_RADIUS;
        println!(
            "{scale}x: {} edge points, border {width_pt:.2} pt, worst step {worst:.2} px",
            radii.len()
        );
        assert!(
            worst <= 0.5,
            "{scale}x: the border's edge steps {worst:.2} px off round"
        );
        widths.push(width_pt);
    }
    assert!(widths[0] > 4.0, "a paper border shows: {widths:?}");
    assert!(
        (widths[0] - widths[1]).abs() <= 0.75,
        "the border's width in points at 1x and 2x: {widths:?}"
    );
}

/// The shadow reads on the window's card: just under the sticker's paper its alpha is over a floor, it reaches on (a
/// wider blur), and composited it darkens the fox window's dark card and a light one visibly.
#[test]
fn the_shadow_under_the_sticker_reads_on_a_dark_and_a_light_card() {
    let gpu = gpu();
    for scale in [1.0f32, 2.0] {
        let pic = sticker(&gpu, scale);
        let paper = paper_luma();
        let x = (DISC_CENTRE[0] * scale) as u32;
        // the paper's lowest row under the disc's centre
        let foot = (0..pic.height)
            .rev()
            .find(|&y| luma(pic.pixel(x, y)) >= paper * 0.5)
            .expect("the sticker's paper");
        let alpha = |pt: f32| {
            let y = (foot as f32 + pt * scale).round() as u32;
            f32::from(pic.pixel(x, y.min(pic.height - 1))[3]) / 255.0
        };
        let near = (1..=4).map(|k| alpha(k as f32)).fold(0.0f32, f32::max);
        let far = alpha(8.0);
        println!("{scale}x: shadow alpha under the foot {near:.2}, 8 pt on {far:.2}");
        assert!(
            near >= 0.55,
            "{scale}x: the shadow under the sticker is {near:.2}"
        );
        assert!(
            far >= 0.05,
            "{scale}x: the shadow's blur gives out by 8 pt ({far:.2})"
        );
        // over the fox window's card (slate 900) and a light one: premultiplied black over the card
        for (card, floor) in [([15u8, 23, 42], 10.0), ([236, 236, 236], 100.0)] {
            let card_l = luma([card[0], card[1], card[2], 255]);
            let shaded = card_l * (1.0 - near);
            assert!(
                card_l - shaded >= floor,
                "{scale}x on {card:?}: the shadow darkens the card by {:.1}",
                card_l - shaded
            );
        }
    }
}

/// The flood's strides reach past the field's reach, halve to 1 and end with 1 again.
#[test]
fn the_flood_strides_cover_the_reach() {
    use super::flood_strides;
    assert_eq!(flood_strides(1.0), [0, 0]);
    assert_eq!(flood_strides(20.0), [4, 3, 2, 1, 0, 0]);
    assert_eq!(flood_strides(32.0), [4, 3, 2, 1, 0, 0]);
    assert_eq!(flood_strides(33.0), [5, 4, 3, 2, 1, 0, 0]);
    assert_eq!(flood_strides(0.0), [0, 0]);
    // every reach is covered: the first stride s carries a seed 2s - 1 away
    for reach in [3.0f32, 17.0, 40.0, 64.0] {
        let s = 1u32 << flood_strides(reach)[0];
        assert!((2 * s - 1) as f32 >= reach - 1.0, "{reach}: from {s}");
    }
}

/// 1: a clear ground without the die-cut still has its shadow under the subject (the distance field is drawn for it),
/// never one read from an unwritten field (it landed at the picture's top-left).
#[test]
fn without_the_die_cut_a_clear_grounds_shadow_falls_under_the_subject() {
    let gpu = gpu();
    for scale in [1.0f32, 2.0] {
        let pic = sticker_as(&gpu, scale, Diorama::window(SnapSet::Fox).cut(false));
        let corner = (0..(12.0 * scale) as u32)
            .flat_map(|y| (0..(12.0 * scale) as u32).map(move |x| (x, y)))
            .filter(|&(x, y)| pic.pixel(x, y)[3] > 0)
            .count();
        assert_eq!(
            corner, 0,
            "{scale}x: nothing is drawn in the top-left corner"
        );
        let x = (DISC_CENTRE[0] * scale) as u32;
        let below = ((DISC_CENTRE[1] + DISC_RADIUS + 2.0) * scale) as u32;
        let a = f32::from(pic.pixel(x, below)[3]) / 255.0;
        assert!(a >= 0.3, "{scale}x: the shadow under the subject is {a:.2}");
    }
}
