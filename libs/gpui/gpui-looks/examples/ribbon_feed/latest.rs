use std::sync::{Condvar, Mutex};

struct State<T> {
    pending: Option<T>,
    replaced: u32,
    closed: bool,
}

/// The consumer can own one in-flight frame; the producer can retain only
/// the latest pending frame. No lock is held across consumer I/O.
pub struct Latest<T> {
    state: Mutex<State<T>>,
    ready: Condvar,
}

impl<T> Default for Latest<T> {
    fn default() -> Self {
        Self {
            state: Mutex::new(State {
                pending: None,
                replaced: 0,
                closed: false,
            }),
            ready: Condvar::new(),
        }
    }
}

impl<T> Latest<T> {
    pub fn publish(&self, frame: T) -> Result<bool, &'static str> {
        let mut state = self.state.lock().expect("mailbox lock");
        if state.closed {
            return Err("raw writer has closed");
        }
        let replaced = state.pending.replace(frame).is_some();
        if replaced {
            state.replaced += 1;
        }
        self.ready.notify_one();
        Ok(replaced)
    }

    pub fn take(&self) -> Option<T> {
        let state = self.state.lock().expect("mailbox lock");
        self.ready
            .wait_while(state, |s| s.pending.is_none() && !s.closed)
            .expect("mailbox lock")
            .pending
            .take()
    }

    pub fn close(&self) -> u32 {
        let mut state = self.state.lock().expect("mailbox lock");
        state.closed = true;
        self.ready.notify_all();
        state.replaced
    }
}

#[cfg(test)]
mod tests {
    use super::Latest;

    #[test]
    fn stalled_consumer_keeps_only_latest_and_drains_at_close() {
        let latest = Latest::default();
        latest.publish(0).unwrap();
        // The writer is now busy with frame 0 and not calling take().
        let in_flight = latest.take();
        for number in 1..600 {
            latest.publish(number).unwrap();
        }
        assert_eq!(latest.close(), 598);
        assert_eq!(in_flight, Some(0));
        assert_eq!(latest.take(), Some(599));
        assert_eq!(latest.take(), None);
        assert!(latest.publish(600).is_err());
    }

    #[test]
    fn closing_an_empty_mailbox_releases_a_waiting_writer() {
        let latest = Latest::<u32>::default();
        std::thread::scope(|scope| {
            let writer = scope.spawn(|| latest.take());
            assert_eq!(latest.close(), 0);
            assert_eq!(writer.join().unwrap(), None);
        });
    }
}
