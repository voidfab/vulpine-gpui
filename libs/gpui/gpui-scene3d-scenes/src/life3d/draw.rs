//! The living lattice's drawing (split from `life3d.rs` for the file ceiling): the board fitted to the view, the draw
//! block (the turn, the eye, the board's grid, the look), the board and the points into a target, a frame straight into
//! the target or under what it holds, and the blocking read-back a test takes.

use super::*;

impl Life3d {
    /// The board for a view of `size` px at `scale`, set on the dot matrix when it changed; its grid in px.
    fn fit_board(&mut self, size: (u32, u32), scale: f32) -> (Grid, [u16; 2]) {
        let key = (size.0, size.1, scale.to_bits(), self.config.look.clone());
        if self.board_key.as_ref() == Some(&key)
            && let Some(grid) = self.grid
        {
            return grid;
        }
        let look = &self.config.look;
        let scale = scale.max(0.01);
        let (w, h) = (size.0 as f32 / scale, size.1 as f32 / scale);
        let mut pitch = look.pitch_pt.max(1.0);
        while (w / pitch).floor() * (h / pitch).floor() > dotmatrix::MAX_CELLS as f32 {
            pitch *= 1.05;
        }
        let cols = ((w / pitch).floor() as u16).max(1);
        let rows = ((h / pitch).floor() as u16).max(1);
        let at = [
            (w - f32::from(cols) * pitch) * 0.5,
            (h - f32::from(rows) * pitch) * 0.5,
        ];
        let ink = dotmatrix::DotColors {
            lit: look.ink.ramp.first().copied().unwrap_or([1.0; 3]),
            unlit: look.ink.unlit,
        };
        let panel = Panel::new(Board::new(cols, rows), at, pitch, ink).dot_pt(pitch * look.dot);
        let grid = Grid::new(at, pitch, pitch * look.dot, scale, Snap::Device);
        self.board.set(Layout {
            panels: vec![panel],
            glow: 0.0,
            peak: look.peak,
            zoom: 1.0,
            ground: look.ink.ground,
        });
        self.board_key = Some(key);
        self.grid = Some((grid, [cols, rows]));
        (grid, [cols, rows])
    }

    /// The draw block: the turn, the eye, the board's grid, the look.
    fn draw_block(&self, size: (u32, u32), grid: Grid, board: [u16; 2]) -> Vec<u8> {
        let look = &self.config.look;
        let yaw = YAW0 + look.turn * self.cadence.generation() as f32;
        let (sy, cy) = yaw.sin_cos();
        let (st, ct) = look.tilt.sin_cos();
        // Rx(tilt) * Ry(yaw), as columns
        let rot = [
            [cy, st * sy, -ct * sy, 0.0],
            [0.0, ct, st, 0.0],
            [sy, -st * cy, ct * cy, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ];
        let short = size.0.min(size.1) as f32;
        let focal = look.fill * short * 0.5 * (EYE - 1.25) / 1.25;
        let encode = if dotmatrix::encodes(self.format) {
            1.0
        } else {
            0.0
        };
        let mut v: Vec<f32> = rot.iter().flatten().copied().collect();
        v.extend([EYE, focal, size.0 as f32, size.1 as f32]);
        v.extend([grid.origin[0], grid.origin[1], grid.pitch, grid.dot]);
        v.extend([
            f32::from(board[0]),
            f32::from(board[1]),
            self.config.side as f32,
            encode,
        ]);
        v.extend([look.peak, look.glow, 1.0, 0.24]);
        let stops = look.ink.ramp.len().clamp(1, MAX_STOPS);
        v.extend([
            look.ink.unlit[0],
            look.ink.unlit[1],
            look.ink.unlit[2],
            stops as f32,
        ]);
        for k in 0..MAX_STOPS {
            let c = look
                .ink
                .ramp
                .get(k.min(stops - 1))
                .copied()
                .unwrap_or([1.0; 3]);
            v.extend([c[0], c[1], c[2], 0.0]);
        }
        f32_bytes(&v)
    }

    /// The board and the points into `target` (`size` px at `scale`).
    fn render(&mut self, f: &mut Frame<'_>, target: &wgpu::TextureView, size: (u32, u32)) {
        let (grid, board) = self.fit_board(size, f.scale);
        f.gpu
            .queue
            .write_buffer(&self.draw_u, 0, &self.draw_block(size, grid, board));
        {
            let mut frame = Frame {
                gpu: f.gpu,
                encoder: &mut *f.encoder,
                target,
                format: self.format,
                size,
                scale: f.scale,
                now: f.now,
            };
            self.board.draw(&mut frame);
        }
        if self.depth.as_ref().is_none_or(|(s, _)| *s != size) {
            let texture = f.gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("life3d depth"),
                size: wgpu::Extent3d {
                    width: size.0.max(1),
                    height: size.1.max(1),
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: DEPTH,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            });
            self.depth = Some((size, texture.create_view(&Default::default())));
        }
        let Some((_, depth)) = &self.depth else {
            return;
        };
        let instances = self.config.side.pow(3);
        let mut pass = f.encoder.profiled_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("life3d points"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: depth,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Discard,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_bind_group(0, &self.draw_bind[self.now], &[]);
        pass.set_pipeline(&self.halo);
        pass.draw(0..6, 0..instances);
        pass.set_pipeline(&self.core);
        pass.draw(0..6, 0..instances);
    }

    /// One frame straight into the frame's target (the board cleared first): what the scene draws on its own.
    pub fn draw_into(&mut self, f: &mut Frame<'_>) -> Wake {
        self.advance(f);
        let target = f.target;
        let size = f.size;
        self.render(f, target, size);
        self.dirty = false;
        self.frames += 1;
        self.wake()
    }

    /// One frame under what the frame's target holds: the lattice's own picture is drawn again only when a seed, a
    /// generation, the look or the size changed, then put under the target (premultiplied: the target's alpha covers
    /// it). For a host that draws a face first and the lattice behind it.
    pub fn draw_under(&mut self, f: &mut Frame<'_>) -> Wake {
        let changed = self.advance(f);
        let size = (f.size.0.max(1), f.size.1.max(1));
        if self.cache.as_ref().is_none_or(|(s, _, _)| *s != size) {
            let texture = f.gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("life3d picture"),
                size: wgpu::Extent3d {
                    width: size.0,
                    height: size.1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: self.format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            let view = texture.create_view(&Default::default());
            let bind = f.gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("life3d under"),
                layout: &self.under.get_bind_group_layout(0),
                entries: &[wgpu::BindGroupEntry {
                    binding: 8,
                    resource: wgpu::BindingResource::TextureView(&view),
                }],
            });
            self.cache = Some((size, view, bind));
            self.dirty = true;
        }
        if changed || self.dirty {
            let view = self.cache.as_ref().map(|(_, v, _)| v.clone());
            if let Some(view) = view {
                self.render(f, &view, size);
            }
            self.dirty = false;
        }
        if let Some((_, _, bind)) = &self.cache {
            let mut pass = f.encoder.profiled_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("life3d under"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: f.target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.under);
            pass.set_bind_group(0, bind, &[]);
            pass.draw(0..3, 0..1);
        }
        self.frames += 1;
        self.wake()
    }

    /// This generation's cells, read back (blocking: for a test or a gate, never a window's frame).
    pub fn read_cells(&self, gpu: &Gpu) -> Lattice {
        let size = (self.words * 4) as u64;
        let read = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("life3d cells read"),
            size,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        encoder.copy_buffer_to_buffer(&self.cells[self.now], 0, &read, 0, size);
        gpu.queue.submit([encoder.finish()]);
        let slice = read.slice(..);
        slice.map_async(wgpu::MapMode::Read, |_| {});
        let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
        let words: Vec<u32> = slice
            .get_mapped_range()
            .map(|data| {
                data.as_chunks::<4>()
                    .0
                    .iter()
                    .map(|b| u32::from_le_bytes(*b))
                    .collect()
            })
            .unwrap_or_default();
        Lattice::from_words(self.config.side, words)
            .unwrap_or_else(|| Lattice::new(self.config.side))
    }
}
