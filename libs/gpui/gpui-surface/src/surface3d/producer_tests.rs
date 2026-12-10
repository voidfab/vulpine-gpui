//! The producer's own tests (moved beside it, when the file reached its size cap).

use super::*;
use std::sync::atomic::AtomicBool;

#[test]
fn failed_surface_replacement_stops_without_presenting_or_clearing_the_fault() {
    let shared = Shared::default();
    shared.inject_lost.store(true, Relaxed);
    assert!(!record_recreation(
        &shared,
        Err("replacement cannot honor output color".into())
    ));
    assert!(shared.stopped.load(Relaxed));
    assert!(shared.inject_lost.load(Relaxed));
    assert_eq!(shared.presents.load(Relaxed), 0);
    assert_eq!(shared.recreated.load(Relaxed), 0);
    assert_eq!(shared.configures.load(Relaxed), 0);
}

#[test]
fn only_a_rest_is_read_back_for_the_glass() {
    // A scene that ticks with Wake::At would pay a readback, a convert and a GPUI frame each tick
    assert!(rest_readback(Wake::Idle));
    assert!(!rest_readback(Wake::Frame));
    assert!(!rest_readback(Wake::At(0.5)));
}

#[test]
fn the_scene_says_what_comes_next() {
    let start = Instant::now();
    assert_eq!(after(Wake::Frame, start), (true, None));
    assert_eq!(after(Wake::Idle, start), (false, None));
    assert_eq!(
        after(Wake::At(0.5), start),
        (false, Some(start + Duration::from_millis(500)))
    );
    // a time that is not a time is rest, never a spin
    assert_eq!(after(Wake::At(f64::NAN), start), (false, None));
    assert_eq!(after(Wake::At(-1.0), start), (false, None));
}

#[test]
fn frames_keep_their_schedule_and_a_burst_after_rest_starts_a_new_one() {
    let now = Instant::now() + Duration::from_secs(1);
    let p = Duration::from_millis(16);
    assert_eq!(tick(None, now, p), now);
    let ahead = now + Duration::from_millis(5);
    assert_eq!(tick(Some(ahead), now, p), ahead);
    // a frame that waited for its drawable goes at once and keeps the schedule
    let late = now - Duration::from_millis(10);
    assert_eq!(tick(Some(late), now, p), late);
    // more than a period behind (after rest): a new schedule from now
    assert_eq!(tick(Some(now - Duration::from_millis(40)), now, p), now);
}

/// A state with a placed size, as the producer sees it after a placement.
fn placed(want: bool, hidden: bool) -> State {
    State {
        want,
        size: (296, 296),
        scale: 2.0,
        stop: false,
        hidden,
    }
}

#[test]
fn a_hidden_window_owes_its_frame_and_keeps_no_timer() {
    // Before, a frame owed to a hidden window found no drawable and was tried again every 100 ms
    let now = Instant::now();
    let soon = now + Duration::from_millis(100);
    let past = now - Duration::from_millis(1);
    let size = (296, 296);
    // a request (the scene's waker), the scene's Wake::Frame, its Wake::At (or a drawable's retry) due or not, a
    // new size: each waits for the show with no timer
    assert_eq!(
        next(&placed(true, true), false, None, size, now),
        Next::Wait
    );
    assert_eq!(
        next(&placed(false, true), true, None, size, now),
        Next::Wait
    );
    assert_eq!(
        next(&placed(false, true), false, Some(soon), size, now),
        Next::Wait
    );
    assert_eq!(
        next(&placed(false, true), false, Some(past), size, now),
        Next::Wait
    );
    assert_eq!(
        next(&placed(false, true), false, None, (0, 0), now),
        Next::Wait
    );
    // and each is still owed
    assert!(owes(&placed(true, true), false, None, size));
    assert!(owes(&placed(false, true), true, None, size));
    assert!(owes(&placed(false, true), false, Some(soon), size));
    assert!(owes(&placed(false, true), false, None, (0, 0)));
    assert!(!owes(&placed(false, true), false, None, size));
}

#[test]
fn seen_again_it_draws_what_it_owed_at_once() {
    let now = Instant::now();
    let soon = now + Duration::from_millis(100);
    let past = now - Duration::from_millis(1);
    let size = (296, 296);
    assert_eq!(
        next(&placed(true, false), false, None, size, now),
        Next::Draw
    );
    assert_eq!(
        next(&placed(false, false), true, None, size, now),
        Next::Draw
    );
    assert_eq!(
        next(&placed(false, false), false, Some(past), size, now),
        Next::Draw
    );
    assert_eq!(
        next(&placed(false, false), false, None, (0, 0), now),
        Next::Draw
    );
    // the scene's own time still sleeps until then, and nothing owed waits with no timer
    assert_eq!(
        next(&placed(false, false), false, Some(soon), size, now),
        Next::Until(soon)
    );
    assert_eq!(
        next(&placed(false, false), false, None, size, now),
        Next::Wait
    );
    // an unplaced view draws nothing, seen or not
    let unplaced = State::default();
    assert_eq!(next(&unplaced, true, Some(past), (0, 0), now), Next::Wait);
}

#[test]
fn the_window_s_visibility_keeps_a_request_and_wakes_only_on_a_change() {
    let shared = Shared::default();
    assert!(
        shared.seen(),
        "a view is seen until its window says otherwise"
    );
    shared.resize(296, 296, 2.0);
    shared.set_seen(false);
    assert!(!shared.seen());
    assert!(shared.state.lock().unwrap().want, "hiding drops no request");
    shared.wake();
    assert!(
        shared.state.lock().unwrap().hidden,
        "a request does not show the window"
    );
    shared.set_seen(true);
    assert!(shared.seen());
    assert!(
        shared.state.lock().unwrap().want,
        "the request waits for the show and is drawn then"
    );
}

#[test]
fn a_resize_asks_for_a_frame_only_when_it_changes() {
    let shared = Shared::default();
    shared.resize(800, 600, 2.0);
    assert!(shared.state.lock().unwrap().want);
    shared.state.lock().unwrap().want = false;
    shared.resize(800, 600, 2.0);
    assert!(!shared.state.lock().unwrap().want);
    shared.resize(800, 640, 2.0);
    assert!(shared.state.lock().unwrap().want);
}

#[test]
fn every_drawable_wgpu_can_answer_has_a_fix() {
    use wgpu::CurrentSurfaceTexture as C;
    // Lost makes the surface again (configuring the lost one again never ends), Outdated configures it again, a
    // timeout, a hidden window or a validation error waits 100 ms.
    assert_eq!(fix_for(&C::Lost), Some(Fix::Recreate));
    assert_eq!(fix_for(&C::Outdated), Some(Fix::Configure));
    for later in [C::Timeout, C::Occluded, C::Validation] {
        assert_eq!(fix_for(&later), Some(Fix::Later));
    }
}

#[test]
fn the_frame_thread_is_raised_to_user_interactive() {
    let (before, after) = std::thread::spawn(|| (thread_qos(), promote_frame_thread()))
        .join()
        .unwrap();
    if cfg!(target_os = "macos") {
        assert!(before.is_some(), "the class cannot be read");
        assert_ne!(
            before,
            Some(QOS_USER_INTERACTIVE),
            "a new thread starts below it"
        );
        assert_eq!(after, Some(QOS_USER_INTERACTIVE), "the raise did not hold");
    } else {
        assert_eq!(after, None);
    }
}

#[test]
fn a_panic_names_itself_in_the_log() {
    let caught = catch_unwind(|| panic!("frame {}", 30)).unwrap_err();
    assert_eq!(panic_text(caught.as_ref()), "frame 30");
    let caught = catch_unwind(|| std::panic::panic_any(7u8)).unwrap_err();
    assert_eq!(panic_text(caught.as_ref()), "a panic without a message");
}

/// A show always draws, even when nothing was owed (a scene at rest answers Idle to it): the layer may hold whatever
/// the system kept while the window was hidden.
#[test]
fn a_show_asks_for_a_frame_even_when_nothing_was_owed() {
    let shared = Shared::default();
    shared.resize(296, 296, 2.0);
    shared.state.lock().unwrap().want = false;
    shared.set_seen(false);
    assert!(!shared.state.lock().unwrap().want);
    shared.set_seen(true);
    assert!(
        shared.state.lock().unwrap().want,
        "the show asks for one frame"
    );
    // a report that changes nothing asks for nothing
    shared.state.lock().unwrap().want = false;
    shared.set_seen(true);
    assert!(!shared.state.lock().unwrap().want);
}

/// A producer's thread on a fake scene: the real wait (`wait_turn`) and `after`, drawing nothing but a count, a scene
/// that answers its quiet step (`Wake::At`, a twelfth of a second) or, while a voice is held, every frame (`Wake::Frame`,
/// paced by a 60 Hz sleep as the pacer paces it).
struct FakeProducer {
    shared: Arc<Shared>,
    draws: Arc<AtomicU64>,
    voice: Arc<AtomicBool>,
    idle: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

const QUIET_STEP: f64 = 1.0 / 12.0;

impl FakeProducer {
    fn start() -> FakeProducer {
        let shared = Arc::new(Shared::default());
        let (draws, voice, idle) = (
            Arc::new(AtomicU64::new(0)),
            Arc::new(AtomicBool::new(false)),
            Arc::new(AtomicBool::new(false)),
        );
        let (s, d, v, i) = (shared.clone(), draws.clone(), voice.clone(), idle.clone());
        let thread = std::thread::spawn(move || {
            let start = Instant::now();
            let (mut again, mut deadline, mut configured, mut parked) =
                (false, None, (0, 0), false);
            loop {
                match wait_turn(&s, again, deadline, configured, &mut parked, || {
                    Ok::<_, ()>(None)
                }) {
                    Waited::Draw(size, _) => configured = size,
                    _ => return,
                }
                d.fetch_add(1, Relaxed);
                let now = start.elapsed().as_secs_f64();
                let wake = if i.load(Relaxed) {
                    Wake::Idle
                } else if v.load(Relaxed) {
                    std::thread::sleep(Duration::from_millis(16));
                    Wake::Frame
                } else {
                    Wake::At(now + QUIET_STEP)
                };
                (again, deadline) = after(wake, start);
            }
        });
        shared.resize(296, 296, 2.0);
        FakeProducer {
            shared,
            draws,
            voice,
            idle,
            thread: Some(thread),
        }
    }

    /// Draws and wait passes over `length`.
    fn over(&self, length: Duration) -> (u64, u64) {
        let (d0, t0) = (self.draws.load(Relaxed), self.shared.turns.load(Relaxed));
        std::thread::sleep(length);
        (
            self.draws.load(Relaxed) - d0,
            self.shared.turns.load(Relaxed) - t0,
        )
    }
}

impl Drop for FakeProducer {
    fn drop(&mut self) {
        self.shared.stop();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// The producer's thread on its quiet step draws about twelve frames a second; hidden while a step is owed it draws
/// nothing and its thread does not wake; flipped shown and hidden fast it keeps that; shown again it draws at once; a
/// voice held for a second draws every frame, and the quiet step comes back after it.
#[test]
fn the_thread_parks_while_hidden_draws_on_the_show_and_a_held_voice_draws_every_frame() {
    let fake = FakeProducer::start();
    std::thread::sleep(Duration::from_millis(200));
    let (quiet, _) = fake.over(Duration::from_secs(1));
    assert!(
        (8..=16).contains(&quiet),
        "a quiet step draws about twelve frames a second ({quiet})"
    );
    // hidden while the next step is owed
    fake.shared.set_seen(false);
    std::thread::sleep(Duration::from_millis(30));
    let (drawn, turns) = fake.over(Duration::from_millis(500));
    assert_eq!(drawn, 0, "a hidden window draws nothing");
    assert!(turns <= 1, "and its thread does not wake ({turns} passes)");
    assert_eq!(fake.shared.parked.load(Relaxed), 1, "one park");
    // fast flips, ending hidden: nothing is lost and nothing spins
    for _ in 0..20 {
        fake.shared.set_seen(true);
        fake.shared.set_seen(false);
    }
    std::thread::sleep(Duration::from_millis(30));
    let (drawn, turns) = fake.over(Duration::from_millis(300));
    assert_eq!(drawn, 0, "still hidden after the flips");
    assert!(turns <= 1, "and still asleep ({turns} passes)");
    // shown: a frame at once
    let before = fake.draws.load(Relaxed);
    fake.shared.set_seen(true);
    let shown = Instant::now();
    while fake.draws.load(Relaxed) == before {
        assert!(
            shown.elapsed() < Duration::from_millis(50),
            "a show draws at once"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
    // a voice held for a second: every frame (the host's line wakes the producer, as feed does)
    fake.voice.store(true, Relaxed);
    fake.shared.wake();
    let (voiced, _) = fake.over(Duration::from_secs(1));
    assert!(
        voiced >= 40,
        "a held voice draws every frame ({voiced} a second)"
    );
    fake.voice.store(false, Relaxed);
    std::thread::sleep(Duration::from_millis(100));
    let (quiet, _) = fake.over(Duration::from_secs(1));
    assert!(
        (8..=16).contains(&quiet),
        "then the quiet step again ({quiet})"
    );
}

/// On the thread: a scene at rest (nothing owed) hidden and shown again draws one frame.
#[test]
fn the_thread_draws_a_resting_scene_once_when_it_is_shown() {
    let fake = FakeProducer::start();
    fake.idle.store(true, Relaxed);
    fake.shared.wake();
    std::thread::sleep(Duration::from_millis(100));
    let (drawn, _) = fake.over(Duration::from_millis(200));
    assert_eq!(drawn, 0, "at rest nothing is drawn");
    fake.shared.set_seen(false);
    std::thread::sleep(Duration::from_millis(50));
    let before = fake.draws.load(Relaxed);
    fake.shared.set_seen(true);
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(
        fake.draws.load(Relaxed) - before,
        1,
        "the show draws one frame, and the scene rests again"
    );
}
