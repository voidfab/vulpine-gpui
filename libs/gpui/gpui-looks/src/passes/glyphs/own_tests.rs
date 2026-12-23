//! The pass over a scene that hands out its own color target ([`Scene3d::draw_own`]): the pass samples that
//! target in place (no copy of the frame into the pass's texture, [`GlyphControl::copies`] 0) and draws exactly what it
//! draws over the same scene copied into its texture, in the ramp and in a mode, across a resize that gives the scene a
//! new target; with the look off the scene draws itself.

use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::Arc;

use super::modes_tests::{gpu, Pattern};
use super::{GlyphControl, GlyphMethod, GlyphPass, GlyphStyle, Ink};
use crate::passes::{wgpu, Frame, Gpu, OwnFrame, OwnTarget, Scene3d, Wake, FORMAT};
use vulpine_gpui_surface::offscreen::render;

/// A [`Pattern`] that renders into a texture of its own first (as three-rs renders its canvas) and hands it out; its
/// `draw` copies nothing and draws the pattern straight to the drawable. Counts each path.
struct Owned {
    pattern: Pattern,
    target: Option<((u32, u32), wgpu::Texture)>,
    own: Arc<AtomicUsize>,
    plain: Arc<AtomicUsize>,
}

impl Owned {
    fn new(gpu: &Gpu, body: &str) -> (Owned, Arc<AtomicUsize>, Arc<AtomicUsize>) {
        let (pattern, _) = Pattern::new(gpu, &[body], Wake::Idle);
        let (own, plain) = (Arc::default(), Arc::default());
        let owned = Owned {
            pattern,
            target: None,
            own: Arc::clone(&own),
            plain: Arc::clone(&plain),
        };
        (owned, own, plain)
    }
}

impl Scene3d for Owned {
    fn draw(&mut self, f: &mut Frame<'_>) -> Wake {
        self.plain.fetch_add(1, Relaxed);
        self.pattern.draw(f)
    }

    fn draw_own(&mut self, f: &mut OwnFrame<'_>) -> Option<OwnTarget> {
        self.own.fetch_add(1, Relaxed);
        if self.target.as_ref().is_none_or(|(size, _)| *size != f.size) {
            let texture = f.gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("owned target"),
                size: wgpu::Extent3d {
                    width: f.size.0,
                    height: f.size.1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            self.target = Some((f.size, texture));
        }
        let (_, texture) = self.target.as_ref().expect("made above");
        // a fresh view each frame, as three-rs's canvas_view() gives
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let wake = self.pattern.draw(&mut Frame {
            gpu: f.gpu,
            encoder: f.encoder,
            target: &view,
            format: FORMAT,
            size: f.size,
            scale: f.scale,
            now: f.now,
        });
        Some(OwnTarget { view, wake })
    }
}

const BODY: &str =
    "if (uv.x < 0.35 || (l.y > 0.7 && uv.y > 0.5)) { return vec4f(0.9, 0.8, 0.7, 1.0); } \
                    return vec4f(0.1, 0.2, 0.15, 1.0);";

fn look(mode: GlyphMethod) -> GlyphStyle {
    GlyphStyle::new(Ink::Phosphor).cell(10.0).mode(mode)
}

#[test]
fn the_pass_samples_a_scene_s_own_target_in_place_and_draws_what_a_copy_draws() {
    let gpu = gpu();
    for mode in [GlyphMethod::Ramp, GlyphMethod::Shape] {
        let (owned, own, plain) = Owned::new(&gpu, BODY);
        let in_place = GlyphControl::new(Some(look(mode)));
        let mut pass = GlyphPass::new(&gpu, FORMAT, owned, in_place.clone());
        let (pattern, _) = Pattern::new(&gpu, &[BODY], Wake::Idle);
        let copied = GlyphControl::new(Some(look(mode)));
        let mut copy = GlyphPass::new(&gpu, FORMAT, pattern, copied.clone());
        // the second size rebuilds the scene's target: the pass must bind the new one
        let sizes = [(200, 120), (200, 120), (160, 100)];
        for (frame, size) in sizes.into_iter().enumerate() {
            let a = render(&gpu, &mut pass, size, 1.0, frame as f64).expect("in place");
            let b = render(&gpu, &mut copy, size, 1.0, frame as f64).expect("copied");
            let wrong = a
                .rgba
                .chunks(4)
                .zip(b.rgba.chunks(4))
                .filter(|(x, y)| x != y)
                .count();
            assert_eq!(
                wrong, 0,
                "{mode:?} frame {frame} at {size:?}: {wrong} pixels differ from the copied scene's look"
            );
            assert!(
                a.rgba.chunks(4).any(|p| p[3] > 128),
                "{mode:?}: the look drew cells"
            );
        }
        let frames = sizes.len() as u64;
        assert_eq!(in_place.counts().passes, frames);
        assert_eq!(
            in_place.copies(),
            0,
            "{mode:?}: sampled in place, never copied"
        );
        assert_eq!(
            copied.copies(),
            frames,
            "{mode:?}: a scene with no target of its own is drawn into the pass's texture"
        );
        assert_eq!(own.load(Relaxed), sizes.len());
        assert_eq!(
            plain.load(Relaxed),
            0,
            "{mode:?}: draw() is not called under the look"
        );

        // the look off: the scene draws itself, straight to the drawable
        in_place.set(None);
        render(&gpu, &mut pass, (200, 120), 1.0, 9.0).expect("plain");
        assert_eq!(plain.load(Relaxed), 1);
        assert_eq!(own.load(Relaxed), sizes.len());
        assert_eq!(in_place.counts().plain, 1);
    }
}
