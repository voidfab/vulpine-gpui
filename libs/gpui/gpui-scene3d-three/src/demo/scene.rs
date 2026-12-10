//! The demo as a `Scene3d`: the stage drawn at the transport's time. A film draws the [`Stage`] itself, frame by frame.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use vulpine_gpui_surface::surface3d::{wgpu, Frame, Gpu, Scene3d, Wake};

use super::stage::Stage;
use super::timeline::{self, CLOCK, SPANS};
use super::transport::Transport;

/// What the window reads back.
#[derive(Debug, Default)]
pub struct DrawStats {
    /// Frames drawn.
    pub draws: AtomicU64,
    /// CPU time inside the draws, ns, summed.
    pub draw_ns: AtomicU64,
    /// The build on the producer (every part compiled), ns.
    pub build_ns: AtomicU64,
    /// The demo's time at the last draw, ms.
    pub at_ms: AtomicU64,
    /// The first validation error, in words.
    pub error: Mutex<Option<String>>,
}

pub struct DemoScene {
    stage: Stage,
    transport: Arc<Transport>,
    meter: Arc<DrawStats>,
}

impl DemoScene {
    /// Builds the stage on the caller's thread (the producer) and draws every part once off screen, so no part
    /// compiles its shaders on its first beat.
    pub fn new(gpu: &Gpu, transport: Arc<Transport>, meter: Arc<DrawStats>) -> DemoScene {
        let start = Instant::now();
        let mut stage = Stage::new(gpu);
        {
            let _quiet = gpu.submitting();
            for span in SPANS {
                let at = CLOCK.bar_start(span.first_bar) + 0.5;
                stage.render(&timeline::cue(at), (320, 180));
            }
        }
        meter
            .build_ns
            .store(start.elapsed().as_nanos() as u64, Relaxed);
        DemoScene {
            stage,
            transport,
            meter,
        }
    }
}

impl Scene3d for DemoScene {
    fn draw(&mut self, frame: &mut Frame<'_>) -> Wake {
        let start = Instant::now();
        let shot = self.transport.shot(start);
        let wake = shot.wake();
        let cue = timeline::cue(shot.t);
        let failure = {
            // three-rs submits its own encoders; honor the shared device's lock.
            let _quiet = frame.gpu.submitting();
            let scope = frame
                .gpu
                .device
                .push_error_scope(wgpu::ErrorFilter::Validation);
            self.stage.render(&cue, frame.size);
            let presented = self.stage.present(frame.target, frame.format);
            pollster::block_on(scope.pop())
                .map(|e| e.to_string())
                .or_else(|| (!presented).then(|| "three-rs has no canvas".to_owned()))
        };
        self.meter.draws.fetch_add(1, Relaxed);
        self.meter
            .draw_ns
            .fetch_add(start.elapsed().as_nanos() as u64, Relaxed);
        self.meter.at_ms.store((cue.t * 1000.0) as u64, Relaxed);
        if let Some(error) = failure {
            let mut slot = self
                .meter
                .error
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            slot.get_or_insert(error);
            return Wake::Idle;
        }
        wake
    }
}
