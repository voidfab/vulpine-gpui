//! The halo's two alternating fields. The history target is unblended,
//! even if this face is painted under an existing foreground.

use std::cell::{RefCell, RefMut};

use super::{bind_field, pipeline, OrbStyle, StyleRenderer, Uniforms, FLOAT_FORMAT};

#[derive(Debug)]
pub(super) struct Petals {
    device: wgpu::Device,
    pipeline: wgpu::RenderPipeline,
    weights: [usize; 3],
    fields: RefCell<Option<Fields>>,
}

#[derive(Debug)]
struct Fields {
    size: [u32; 2],
    clock: f32,
    read: usize,
    pair: [(wgpu::TextureView, wgpu::BindGroup); 2],
}

impl Petals {
    pub(super) fn for_style(
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        format: wgpu::TextureFormat,
        style: &OrbStyle,
        under: bool,
    ) -> Option<Box<Self>> {
        (style.id == "petal-halo").then(|| {
            Box::new(Self {
                device: device.clone(),
                pipeline: pipeline(device, layout, format, style, under, true),
                weights: ["listen", "think", "talk"]
                    .map(|k| style.param_index(k).expect("preset weight")),
                fields: RefCell::default(),
            })
        })
    }

    pub(super) fn frame<'a>(&'a self, renderer: &StyleRenderer, u: &Uniforms) -> Option<Frame<'a>> {
        let mut slot = self.fields.borrow_mut();
        if u.still() || self.weights.iter().all(|&i| u.param(i) <= 0.001) {
            *slot = None;
            return None;
        }
        let size = [u.0[0] as u32, u.0[1] as u32];
        let clock = u.clocks_and_levels()[0];
        if slot
            .as_ref()
            .is_some_and(|f| f.size != size || f.clock > clock)
        {
            *slot = None;
        }
        let fields = slot.get_or_insert_with(|| self.allocate(renderer, size, clock));
        // An expose / duplicate redraw must see exactly the same previous sample.
        if fields.clock != clock {
            fields.clock = clock;
            fields.read ^= 1;
        }
        Some(Frame {
            pipeline: &self.pipeline,
            fields: RefMut::map(slot, |s| s.as_mut().expect("allocated above")),
        })
    }

    fn allocate(&self, renderer: &StyleRenderer, size: [u32; 2], clock: f32) -> Fields {
        let sampler = self.device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let wave = renderer.wave.create_view(&Default::default());
        let pair = std::array::from_fn(|_| {
            // WebGPU initializes untouched texels to transparent black.
            let tex = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("petal halo wake"),
                size: wgpu::Extent3d {
                    width: size[0],
                    height: size[1],
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: FLOAT_FORMAT,
                usage: wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            });
            let view = tex.create_view(&Default::default());
            let bind = bind_field(
                &self.device,
                &renderer.layout,
                &renderer.uniforms,
                &view,
                &sampler,
                &wave,
            );
            (view, bind)
        });
        Fields {
            size,
            clock,
            read: 0,
            pair,
        }
    }
}

pub(super) struct Frame<'a> {
    pipeline: &'a wgpu::RenderPipeline,
    fields: RefMut<'a, Fields>,
}

impl Frame<'_> {
    pub(super) fn resources(&self) -> (&wgpu::RenderPipeline, &wgpu::BindGroup) {
        (self.pipeline, &self.fields.pair[self.fields.read].1)
    }

    pub(super) fn attachment(&self) -> wgpu::RenderPassColorAttachment<'_> {
        wgpu::RenderPassColorAttachment {
            view: &self.fields.pair[self.fields.read ^ 1].0,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                store: wgpu::StoreOp::Store,
            },
        }
    }
}
