//! Offline measurement only. One isolated pass per submission: consecutive
//! passes can overlap on a tile renderer. Excludes the CPU and the copy.
use super::common::Gpu;

pub struct Stamps {
    queries: wgpu::QuerySet,
    resolve: wgpu::Buffer,
    read: wgpu::Buffer,
}

impl Stamps {
    pub fn new(gpu: &Gpu) -> Self {
        let queries = gpu.device.create_query_set(&wgpu::QuerySetDescriptor {
            label: Some("style draws"),
            ty: wgpu::QueryType::Timestamp,
            count: 2,
        });
        let buffer = |usage| {
            gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("style stamps"),
                size: 16,
                usage,
                mapped_at_creation: false,
            })
        };
        use wgpu::BufferUsages as Use;
        Self {
            queries,
            resolve: buffer(Use::QUERY_RESOLVE | Use::COPY_SRC),
            read: buffer(Use::COPY_DST | Use::MAP_READ),
        }
    }

    pub fn pass(&self) -> wgpu::RenderPassTimestampWrites<'_> {
        wgpu::RenderPassTimestampWrites {
            query_set: &self.queries,
            beginning_of_pass_write_index: Some(0),
            end_of_pass_write_index: Some(1),
        }
    }

    pub fn measure(&self, gpu: &Gpu, draws: wgpu::CommandEncoder) -> Result<f64, String> {
        // As in surface3d::GpuTimer, resolve in a later submission. The
        // final Metal end stamp can still be zero in the draw's own buffer.
        gpu.queue.submit([draws.finish()]);
        gpu.device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|e| e.to_string())?;
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        encoder.resolve_query_set(&self.queries, 0..2, &self.resolve, 0);
        encoder.copy_buffer_to_buffer(&self.resolve, 0, &self.read, 0, self.read.size());
        gpu.queue.submit([encoder.finish()]);
        let slice = self.read.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = tx.send(result);
        });
        gpu.device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|e| e.to_string())?;
        rx.recv()
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?;
        let ms = slice
            .get_mapped_range()
            .map_err(|e| e.to_string())
            .and_then(|data| elapsed_ms(&data, gpu.queue.get_timestamp_period()));
        self.read.unmap();
        ms
    }
}

fn elapsed_ms(bytes: &[u8], ns: f32) -> Result<f64, String> {
    let ([start, finish], []) = bytes.as_chunks::<8>() else {
        return Err("expected exactly one GPU timestamp pair".into());
    };
    let begin = u64::from_ne_bytes(*start);
    let end = u64::from_ne_bytes(*finish);
    if begin == 0 || end <= begin || !ns.is_finite() || ns <= 0. {
        return Err(format!("invalid GPU interval {begin}..{end} at {ns} ns"));
    }
    Ok((end - begin) as f64 * f64::from(ns) / 1e6)
}

#[test]
fn style_stamps_measure_only_one_isolated_pass() {
    let bytes = |words: &[u64]| {
        words
            .iter()
            .flat_map(|w| w.to_ne_bytes())
            .collect::<Vec<_>>()
    };
    let pair = bytes(&[1, 21]);
    assert!((elapsed_ms(&pair, 2.).unwrap() - 0.00004).abs() < 1e-10);
    for words in [
        &[0, 3][..],
        &[10, 3],
        &[1, 2, 3],
        &[4, 4],
        &[],
        &[1, 11, 5, 25],
    ] {
        assert!(elapsed_ms(&bytes(words), 1.).is_err());
    }
}
