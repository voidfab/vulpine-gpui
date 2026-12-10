use std::time::{Duration, Instant};

use vulpine_gpui_looks::passes::{wgpu, Frame, Gpu, Scene3d, Wake, FORMAT};
use vulpine_gpui_surface::offscreen::Readback;

use crate::latest::Latest;

const SIZE: (u32, u32) = (1280, 720);
const FPS: u32 = 30;
const PERIOD: Duration = Duration::from_nanos(1_000_000_000 / FPS as u64);
const READ_POLL: Duration = Duration::from_millis(4);
const SEED: u32 = 0x7c93_a206;

struct Ribbon {
    pipeline: wgpu::RenderPipeline,
    uniform: wgpu::Buffer,
    bind: wgpu::BindGroup,
    number: u32,
}

impl Ribbon {
    fn new(gpu: &Gpu) -> Self {
        let device = &gpu.device;
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ribbon feed"),
            source: wgpu::ShaderSource::Wgsl(
                format!(
                    "{}\n{}",
                    vulpine_gpui_looks::wgsl::BAYER,
                    include_str!("ribbon.wgsl")
                )
                .into(),
            ),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("ribbon feed"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(FORMAT.into())],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("ribbon time and frame number"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ribbon feed"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform.as_entire_binding(),
            }],
        });
        Self {
            pipeline,
            uniform,
            bind,
            number: 0,
        }
    }
}

impl Scene3d for Ribbon {
    fn draw(&mut self, f: &mut Frame<'_>) -> Wake {
        let mut bytes = [0; 16];
        bytes[..4].copy_from_slice(&(f.now as f32).to_le_bytes());
        bytes[4..8].copy_from_slice(&self.number.to_le_bytes());
        bytes[8..12].copy_from_slice(&SEED.to_le_bytes());
        f.gpu.queue.write_buffer(&self.uniform, 0, &bytes);
        let mut pass = f.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("ribbon feed"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: f.target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind, &[]);
        pass.draw(0..3, 0..1);
        Wake::Idle // The headless producer, not a window, owns the clock.
    }
}

pub struct Feed<'a> {
    target: Readback<'a>,
    scene: Ribbon,
}

impl<'a> Feed<'a> {
    pub fn new(gpu: &'a Gpu) -> Self {
        Self {
            target: Readback::new(gpu, SIZE),
            scene: Ribbon::new(gpu),
        }
    }

    pub fn prime(&mut self, output: &mut impl std::io::Write) -> Result<(), String> {
        // These IDs are outside the paced take. Leave a small fixed allowance
        // for VideoToolbox's asynchronous packet startup.
        for number in 1020..=1023 {
            self.submit(number, 0.0)?;
            let deadline = Instant::now() + Duration::from_secs(3);
            let frame = loop {
                if let Some(frame) = self.target.try_read()? {
                    break frame;
                }
                if Instant::now() >= deadline {
                    return Err("GPU did not finish the priming readback".into());
                }
                std::thread::sleep(READ_POLL);
            };
            output
                .write_all(&frame.bgra)
                .map_err(|err| format!("write priming frame: {err}"))?;
            if number < 1023 {
                std::thread::sleep(Duration::from_millis(200));
            }
        }
        Ok(())
    }

    fn submit(&mut self, number: u32, now: f64) -> Result<(), String> {
        self.scene.number = number;
        if !self.target.submit(&mut self.scene, number, now) {
            return Err(format!(
                "both GPU readback slots were busy at frame {number}"
            ));
        }
        Ok(())
    }
}

pub fn render(
    feed: &mut Feed<'_>,
    frames: u32,
    latest: &Latest<Vec<u8>>,
) -> Result<Option<u32>, String> {
    let start = Instant::now();
    let mut received = 0;
    let mut first_replacement = None;
    let mut drain = |target: &mut Readback<'_>| -> Result<u32, String> {
        while let Some(frame) = target.try_read()? {
            if frame.number != received {
                return Err(format!(
                    "readback out of order: wanted {received}, got {}",
                    frame.number
                ));
            }
            if latest.publish(frame.bgra)? {
                first_replacement.get_or_insert(frame.number);
            }
            received += 1;
        }
        Ok(received)
    };
    for number in 0..frames {
        let scene_time = Duration::from_secs_f64(f64::from(number) / f64::from(FPS));
        let due = start + scene_time;
        drain(&mut feed.target)?;
        while let Some(wait) = due.checked_duration_since(Instant::now()) {
            std::thread::sleep(wait.min(READ_POLL));
            drain(&mut feed.target)?;
        }
        if due.elapsed() > PERIOD {
            return Err(format!(
                "render fell a frame behind the clock at frame {number}"
            ));
        }
        feed.submit(number, scene_time.as_secs_f64())?;
    }
    let end = Instant::now() + PERIOD * 2;
    while drain(&mut feed.target)? < frames {
        if Instant::now() >= end {
            return Err("last GPU readback did not finish before its deadline".into());
        }
        std::thread::sleep(READ_POLL);
    }
    Ok(first_replacement)
}
