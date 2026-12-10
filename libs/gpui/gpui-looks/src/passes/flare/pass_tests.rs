//! The flare pass drawn headless on a Metal device of its own. The shader is valid; a sprite lights its square and
//! nothing outside it; the fade goes from the sprite before to the newest; the light's glare is brightest at its
//! source; a ground makes the picture opaque and no ground leaves the target's own picture under it.

use super::super::f32_to_f16;
use super::*;
use crate::passes::{Gpu, FORMAT};
use vulpine_gpui_surface::offscreen::Offscreen;

const SIZE: (u32, u32) = (64, 40);

fn gpu() -> Gpu {
    Gpu::headless().expect("a Metal device")
}

/// A sprite of one flat linear level.
fn flat(side: u32, level: f32) -> FlareSprite {
    let v = f32_to_f16(level);
    FlareSprite {
        size: side,
        rgba: [v, v, v, v].repeat((side * side) as usize),
    }
}

/// One frame of `draw` over a target cleared to `under` first (or left as made), read back as RGBA rows.
fn picture(gpu: &Gpu, pass: &FlarePass, draw: &FlareDraw, under: Option<wgpu::Color>) -> Vec<u8> {
    let target = Offscreen::new(gpu, SIZE);
    let mut encoder = gpu
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
    if let Some(color) = under {
        let _clear = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("under"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target.view(),
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(color),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
    }
    pass.draw(&mut encoder, &gpu.queue, target.view(), SIZE, draw);
    gpu.queue.submit([encoder.finish()]);
    let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
    target.read_rgba(gpu)
}

fn at(rgba: &[u8], x: u32, y: u32) -> [u8; 4] {
    let i = ((y * SIZE.0 + x) * 4) as usize;
    [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
}

#[test]
fn the_flare_shader_is_valid() {
    let module = naga::front::wgsl::parse_str(SHADER)
        .unwrap_or_else(|e| panic!("flare: {}", e.emit_to_string(SHADER)));
    naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::all(),
    )
    .validate(&module)
    .unwrap_or_else(|e| panic!("flare: {}", e.emit_to_string(SHADER)));
}

#[test]
fn the_uniform_block_is_what_the_shader_reads() {
    let draw = FlareDraw {
        center: [10.0, 20.0],
        side: 30.0,
        fade: 1.4,
        exposure: 2.0,
        glare: 3.0,
        streaks: 8.0,
        tint: [1.0, 0.5, 0.25],
        scale: 2.0,
        ..FlareDraw::default()
    };
    let u = draw.floats((64, 40));
    assert_eq!(
        &u[..4],
        &[10.0, 20.0, 15.0, 1.0],
        "the fade is kept in 0..1"
    );
    assert_eq!(u[6], 0.0, "no source, no glare");
    assert_eq!(u[7], 2.0);
    assert_eq!(&u[8..16], &[1.0, 0.5, 0.25, 8.0, 64.0, 40.0, 2.0, 0.0]);
    let lit = FlareDraw {
        source: Some([5.0, 6.0]),
        ground: Some(([0.1, 0.2, 0.3], [0.0, 0.0, 0.05])),
        ..draw
    };
    let u = lit.floats((64, 40));
    assert_eq!(&u[4..7], &[5.0, 6.0, 3.0]);
    assert_eq!(u[15], 1.0);
    assert_eq!(
        &u[16..20],
        &[0.1, 0.2, 0.3, 1.0],
        "the ground's top, then the saturation"
    );
    assert_eq!(&u[20..23], &[0.0, 0.0, 0.05]);
    assert_eq!(u[23], 0.0, "no black point unless asked");
    assert_eq!(FlareDraw { black: 0.25, ..lit }.floats((64, 40))[23], 0.25);
    assert_eq!(u.len() * 4, 96, "the buffer's size");
}

#[test]
fn a_sprite_lights_its_square_and_the_fade_goes_from_the_last_to_the_newest() {
    let gpu = gpu();
    let mut pass = FlarePass::new(&gpu.device, &gpu.queue, FORMAT);
    let draw = FlareDraw {
        center: [20.0, 20.0],
        side: 20.0,
        ..FlareDraw::default()
    };
    // no bake yet: nothing is added
    let dark = picture(&gpu, &pass, &draw, None);
    assert!(dark.iter().all(|b| *b == 0), "two dark sprites add nothing");
    pass.set_sprite(&gpu.device, &gpu.queue, &flat(8, 1.0));
    assert_eq!(pass.uploads(), 1);
    let lit = picture(&gpu, &pass, &draw, None);
    let inside = at(&lit, 20, 20);
    // 1 - e^-1 through the display's gamma: about 0.81
    let want = ((1.0 - (-1.0_f32).exp()).powf(1.0 / 2.2) * 255.0).round() as i32;
    assert!((i32::from(inside[0]) - want).abs() <= 2, "{inside:?}");
    assert_eq!(inside[0], inside[2], "a white light");
    assert_eq!(at(&lit, 45, 20), [0, 0, 0, 0], "nothing outside the square");
    assert_eq!(at(&lit, 20, 36), [0, 0, 0, 0]);
    // the fade: 0 is the sprite before (dark), a half is between
    let before = picture(&gpu, &pass, &FlareDraw { fade: 0.0, ..draw }, None);
    assert_eq!(at(&before, 20, 20), [0, 0, 0, 0]);
    let half = picture(&gpu, &pass, &FlareDraw { fade: 0.5, ..draw }, None);
    let mid = at(&half, 20, 20)[0];
    assert!(
        mid > 20 && mid < inside[0],
        "{mid} between 0 and {}",
        inside[0]
    );
    // a second bake of another size: the first is now the one before
    pass.set_sprite(&gpu.device, &gpu.queue, &flat(16, 0.2));
    let second = picture(&gpu, &pass, &draw, None);
    assert!(at(&second, 20, 20)[0] < inside[0]);
    let back = picture(&gpu, &pass, &FlareDraw { fade: 0.0, ..draw }, None);
    assert_eq!(
        at(&back, 20, 20),
        inside,
        "the sprite before is the first bake"
    );
    // a sprite whose rows do not fill its square is not uploaded
    pass.set_sprite(
        &gpu.device,
        &gpu.queue,
        &FlareSprite {
            size: 4,
            rgba: vec![0; 7],
        },
    );
    assert_eq!(pass.uploads(), 2);
    // the tint colors the light, the exposure scales it
    let warm = picture(
        &gpu,
        &pass,
        &FlareDraw {
            fade: 0.0,
            tint: [1.0, 0.5, 0.1],
            ..draw
        },
        None,
    );
    let p = at(&warm, 20, 20);
    assert!(p[0] > p[1] && p[1] > p[2], "{p:?}");
    let dim = picture(
        &gpu,
        &pass,
        &FlareDraw {
            fade: 0.0,
            exposure: 0.1,
            ..draw
        },
        None,
    );
    assert!(at(&dim, 20, 20)[0] < inside[0]);
    // a black point takes a level off the ghosts: all of a ghost under it, a part of one over it
    let cut = |black: f32| {
        let shot = picture(
            &gpu,
            &pass,
            &FlareDraw {
                fade: 0.0,
                black,
                ..draw
            },
            None,
        );
        at(&shot, 20, 20)[0]
    };
    assert_eq!(cut(1.5), 0);
    assert!(cut(0.5) > 0 && cut(0.5) < inside[0]);
}

#[test]
fn the_glare_is_brightest_at_its_source_and_a_ground_makes_the_picture_whole() {
    let gpu = gpu();
    let pass = FlarePass::new(&gpu.device, &gpu.queue, FORMAT);
    let draw = FlareDraw {
        center: [32.0, 20.0],
        side: 64.0,
        source: Some([40.5, 12.5]),
        glare: 0.6,
        ..FlareDraw::default()
    };
    // over a frame: the light is added to what is there, and far from the light the frame is nearly its own
    let under = wgpu::Color {
        r: 0.0,
        g: 0.2,
        b: 0.0,
        a: 1.0,
    };
    let over = picture(&gpu, &pass, &draw, Some(under));
    let hot = at(&over, 40, 12);
    assert!(hot[0] > 200, "the core: {hot:?}");
    let far = at(&over, 2, 38);
    assert!(
        far[0] < hot[0] / 2 && far[1] >= 50,
        "the frame under it: {far:?}"
    );
    // nothing in the picture is brighter than the light's own middle, and the light falls off away from it
    let level = |p: [u8; 4]| u32::from(p[0]) + u32::from(p[2]);
    let most = over
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| level(*p))
        .max()
        .unwrap_or(0);
    assert_eq!(level(hot), most);
    assert!(level(at(&over, 40, 30)) < most && level(at(&over, 60, 12)) < most);
    // no glare: the frame is untouched
    let none = picture(
        &gpu,
        &pass,
        &FlareDraw {
            source: None,
            ..draw
        },
        Some(under),
    );
    assert_eq!(at(&none, 40, 12), at(&none, 2, 38));
    assert_eq!(at(&none, 2, 38)[0], 0);
    // alone: its own ground, opaque everywhere, lighter where the ground says
    let alone = picture(
        &gpu,
        &pass,
        &FlareDraw {
            source: None,
            ground: Some(([0.0, 0.0, 0.3], [0.3, 0.0, 0.0])),
            ..draw
        },
        Some(under),
    );
    assert!(alone.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
    let (top, bottom) = (at(&alone, 32, 1), at(&alone, 32, 38));
    assert!(
        top[2] > top[0] && bottom[0] > bottom[2],
        "{top:?} {bottom:?}"
    );
    assert_eq!(top[1], 0, "the frame under a ground is cleared");
}
