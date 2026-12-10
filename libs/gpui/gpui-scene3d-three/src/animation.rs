//! Opt-in robot clip exercise. No renderer or timer is active at rest.

use std::sync::Mutex;
use std::time::Instant;

pub const SLOT_S: f64 = 2.0;
pub const MAX_SECONDS: u32 = 120;

/// What the stress control was last asked: run the clips for a while, or stop.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StressRequest {
    Cycle {
        seconds: u32,
        blend: bool,
        requested_at: Instant,
    },
    Stop,
}

/// Latest request wins, so Stop never waits behind a queue of runs.
#[derive(Debug, Default)]
pub struct Control(Mutex<Option<StressRequest>>);

impl Control {
    pub fn cycle(&self, seconds: u32, blend: bool) -> Result<(), &'static str> {
        if !(1..=MAX_SECONDS).contains(&seconds) {
            return Err("stress: seconds must be 1..=120");
        }
        *self.0.lock().map_err(|_| "stress control unavailable")? = Some(StressRequest::Cycle {
            seconds,
            blend,
            requested_at: Instant::now(),
        });
        Ok(())
    }

    pub fn stop(&self) {
        if let Ok(mut request) = self.0.lock() {
            *request = Some(StressRequest::Stop);
        }
    }

    pub(crate) fn take(&self) -> Option<StressRequest> {
        self.0.lock().ok()?.take()
    }
}

/// Every clip gets two seconds, looping short clips. The end is exclusive.
pub fn slot(elapsed: f64, seconds: u32, clips: usize) -> Option<usize> {
    if clips == 0 || elapsed >= seconds as f64 {
        None
    } else {
        Some((elapsed / SLOT_S) as usize % clips)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_plan_visits_every_clip_then_repeats_and_stops() {
        for i in 0..28 {
            assert_eq!(slot(i as f64 * SLOT_S, 56, 14), Some(i % 14));
        }
        assert_eq!(slot(56.0, 56, 14), None);
        assert_eq!(slot(0.0, 30, 0), None);
    }

    #[test]
    fn stop_replaces_pending_run_and_duration_is_bounded() {
        let c = Control::default();
        assert!(c.cycle(0, false).is_err());
        assert!(c.cycle(121, false).is_err());
        c.cycle(56, true).unwrap();
        c.stop();
        assert_eq!(c.take(), Some(StressRequest::Stop));
        assert_eq!(c.take(), None);
    }

    #[test]
    fn a_hidden_window_does_not_restart_an_expired_request() {
        let c = Control::default();
        let before = Instant::now();
        c.cycle(1, false).unwrap();
        let Some(StressRequest::Cycle {
            seconds,
            requested_at,
            ..
        }) = c.take()
        else {
            panic!("missing request")
        };
        assert!(requested_at >= before);
        assert_eq!(
            slot(2.0, seconds, 14),
            None,
            "an expired request has no first slot"
        );
    }
}
