//! The pixel look over the 2D fox (vulpine-gpui-scene3d-live2d's `puppet2d`, a dev-dependency), drawn headless on a
//! Metal device of its own: the fox through the pass holds only ramp colors in whole squares at three drawable sizes,
//! sharp-bilinear blends only at texel edges, and off draws the scene itself while a clear ground keeps the art on the
//! card. They stayed with the renderer they draw (the kit's `surface3d`) moved the renderer below the looks; now they
//! sit beside the pass (`super::pixel`), as its other tests do.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::Arc;

use super::pixel::{
    canvas_for, place, Canvas, Ground, PixelControl, PixelLook, PixelPass, Ramp, Scaling,
};
use vulpine_gpui_scene3d_live2d::puppet2d::{self, Puppet2d};
use vulpine_gpui_surface::offscreen::{render, Picture};
use vulpine_gpui_surface::{wgpu, Frame, Gpu, Wake, FORMAT};

fn gpu() -> Gpu {
    Gpu::headless().expect("a Metal device")
}

/// The pixels of `pic` that are not ramp colors.
fn off_ramp(pic: &Picture, ramp: &Ramp) -> Vec<(u32, u32)> {
    let mut off = Vec::new();
    for y in 0..pic.height {
        for x in 0..pic.width {
            if !ramp.holds(pic.pixel(x, y)) {
                off.push((x, y));
            }
        }
    }
    off
}

fn fox_pass(gpu: &Gpu, look: PixelLook) -> PixelPass<Puppet2d> {
    let fox = Puppet2d::fox(gpu, FORMAT).expect("the fox rig");
    PixelPass::new(
        gpu,
        FORMAT,
        fox,
        PixelControl::new(Some(look), Ramp::ember()),
    )
}

#[test]
fn the_pixel_fox_holds_only_ramp_colors_in_whole_squares_at_three_sizes() {
    let gpu = gpu();
    let look = PixelLook {
        canvas: Canvas::Rows(48),
        present: Scaling::Nearest,
        snap: true,
        ground: Ground::Ramp,
    };
    let ramp = Ramp::ember();
    for size in [(200, 150), (333, 257), (640, 480)] {
        let mut pass = fox_pass(&gpu, look);
        let pic = render(&gpu, &mut pass, size, 1.0, 0.0).expect("drawn");
        assert_eq!(off_ramp(&pic, &ramp), Vec::<(u32, u32)>::new(), "{size:?}");
        let canvas = canvas_for(size, look.canvas);
        assert_eq!(pass.control().canvas(), canvas);
        let at = place(size, canvas, Scaling::Nearest);
        let k = at.scale as u32;
        let (ox, oy) = (at.offset[0] as u32, at.offset[1] as u32);
        let mut colors = std::collections::BTreeSet::new();
        for ty in 0..canvas.1 {
            for tx in 0..canvas.0 {
                let first = pic.pixel(ox + tx * k, oy + ty * k);
                colors.insert(first);
                for dy in 0..k {
                    for dx in 0..k {
                        assert_eq!(
                            pic.pixel(ox + tx * k + dx, oy + ty * k + dy),
                            first,
                            "{size:?}: texel ({tx}, {ty}) is not one square"
                        );
                    }
                }
            }
        }
        assert!(
            colors.len() >= 4,
            "the fox is drawn: {} colors",
            colors.len()
        );
    }
}

#[test]
fn sharp_bilinear_blends_only_across_a_texel_edge() {
    let gpu = gpu();
    let look = PixelLook {
        canvas: Canvas::Rows(48),
        present: Scaling::Sharp,
        snap: true,
        ground: Ground::Ramp,
    };
    let size = (333, 257);
    let mut pass = fox_pass(&gpu, look);
    let pic = render(&gpu, &mut pass, size, 1.0, 0.0).expect("drawn");
    let canvas = canvas_for(size, look.canvas);
    let at = place(size, canvas, Scaling::Sharp);
    let edge = |p: u32, o: f32| {
        let t = (p as f32 + 0.5 - o) / at.scale;
        (t - t.round()).abs() * at.scale <= 1.01
    };
    let off = off_ramp(&pic, &Ramp::ember());
    assert!(!off.is_empty(), "sharp bilinear blends some edges");
    for (x, y) in &off {
        assert!(
            edge(*x, at.offset[0]) || edge(*y, at.offset[1]),
            "({x}, {y}) is blended away from a texel edge"
        );
    }
    // linear blurs far more than sharp does
    let mut soft = fox_pass(
        &gpu,
        PixelLook {
            present: Scaling::Linear,
            ..look
        },
    );
    let blur = render(&gpu, &mut soft, size, 1.0, 0.0).expect("drawn");
    assert!(off_ramp(&blur, &Ramp::ember()).len() > 2 * off.len());
}

/// A scene that counts its draws and answers `wake`.
fn counted(wake: Wake, draws: Arc<AtomicU64>) -> impl FnMut(&mut Frame<'_>) -> Wake {
    move |f: &mut Frame<'_>| {
        draws.fetch_add(1, Relaxed);
        let _pass = f.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("counted"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: f.target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        r: 0.93,
                        g: 0.47,
                        b: 0.16,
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

#[test]
fn off_draws_the_scene_itself_and_a_clear_ground_keeps_the_art_on_the_card() {
    let gpu = gpu();
    let draws = Arc::new(AtomicU64::new(0));
    let control = PixelControl::new(None, Ramp::ember());
    let mut pass = PixelPass::new(&gpu, FORMAT, counted(Wake::Idle, draws), control.clone());
    let plain = render(&gpu, &mut pass, (64, 48), 1.0, 0.0).expect("drawn");
    // the scene's own orange, at full resolution, and the pass counted it as plain
    assert_eq!(plain.pixel(10, 10), [237, 120, 41, 255]);
    assert_eq!(control.counts().plain, 1);
    assert_eq!(control.counts().frames, 0);
    control.pulse();
    let again = render(&gpu, &mut pass, (64, 48), 1.0, 1.0).expect("drawn");
    assert_eq!(again.wake, Wake::Idle, "off ignores a pulse");
    // the fox on a clear ground: every pixel is clear or an opaque ramp color, and the letterbox is clear
    let look = PixelLook::rows(48).ground(Ground::Clear);
    let fox = Puppet2d::new(
        &gpu,
        FORMAT,
        puppet2d::fox::fox(),
        puppet2d::ClearColor { ground: [0.0; 4] },
    )
    .expect("the fox rig");
    let mut clear = PixelPass::new(
        &gpu,
        FORMAT,
        fox,
        PixelControl::new(Some(look), Ramp::ember()),
    );
    let size = (333, 257);
    let pic = render(&gpu, &mut clear, size, 1.0, 0.0).expect("drawn");
    let ramp = Ramp::ember();
    let (mut transparent, mut opaque) = (0, 0);
    for y in 0..pic.height {
        for x in 0..pic.width {
            let p = pic.pixel(x, y);
            match p[3] {
                0 => {
                    assert_eq!(p, [0, 0, 0, 0], "({x}, {y})");
                    transparent += 1;
                }
                255 => {
                    assert!(ramp.holds(p), "({x}, {y}): {p:?}");
                    opaque += 1;
                }
                a => panic!("({x}, {y}) is partly covered: {a}"),
            }
        }
    }
    assert!(
        transparent > 0 && opaque > 0,
        "{transparent} clear, {opaque} drawn"
    );
    assert_eq!(pic.pixel(0, 0), [0, 0, 0, 0], "the letterbox is clear");
}
