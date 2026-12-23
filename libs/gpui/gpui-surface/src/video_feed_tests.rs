//! The video feed's portable core: the playhead picks the latest frame not after now and never goes backwards while it
//! plays; a paused or sleeping tape asks its source for nothing; the reader channel never holds more than its depth and
//! dropping the tape stops its thread; the crate names no capture type. The generated clip decoded on macOS is
//! `tests/video_feed_reader.rs`.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::*;

const CLIP: Footage = Footage {
    width: 64,
    height: 36,
    fps: 30.0,
    duration: 10.0,
};

/// A synthetic feed whose picture is its frame number.
fn card() -> Synthetic<u64, impl FnMut(f64, u64) -> u64> {
    Synthetic::new(CLIP, |_, n| n)
}

/// A small, seeded generator (xorshift64*), so a run is the same run.
struct Rng(u64);

impl Rng {
    fn unit(&mut self) -> f64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 11) as f64 / (1u64 << 53) as f64
    }
}

#[test]
fn the_clock_picks_the_latest_frame_not_after_now() {
    let pts: Vec<f64> = (0..300).map(|i| f64::from(i) / 30.0).collect();
    let mut clock = Playhead::paused(0.0);
    clock.play(100.0);
    for (now, want) in [
        (100.0, Some(0)),
        (100.0 + 1.0 / 30.0 - 0.001, Some(0)),
        (100.0 + 1.0 / 30.0, Some(1)),
        (100.0 + 2.5, Some(75)),
        (100.0 + 9.99, Some(299)),
    ] {
        assert_eq!(clock.pick(&pts, now), want, "at {now}");
    }
    // before the first frame nothing is due
    let mut late = Playhead::paused(0.0);
    late.play(0.0);
    assert_eq!(late.pick(&[0.5, 0.6], 0.2), None);
    // paused: the position holds
    let mut held = Playhead::paused(0.0);
    held.play(0.0);
    held.pause(1.0);
    assert_eq!(held.pick(&pts, 50.0), Some(30));
    assert_eq!(held.until(2.0, 50.0), None, "a paused clock never wakes");
}

#[test]
fn the_clock_never_goes_backwards_while_it_plays() {
    let mut rng = Rng(20);
    let pts: Vec<f64> = (0..300).map(|i| f64::from(i) / 30.0).collect();
    let mut clock = Playhead::paused(0.0);
    clock.play(0.0);
    let (mut now, mut last_pick, mut last_at) = (0.0, 0usize, 0.0f64);
    for _ in 0..2000 {
        // a host's clock that mostly runs forward and sometimes steps back a little (a jittered timestamp)
        now += rng.unit() * 0.012 - 0.003;
        let at = clock.advance(now);
        assert!(at >= last_at, "the position went back: {last_at} then {at}");
        last_at = at;
        if let Some(pick) = clock.pick(&pts, now) {
            assert!(pick >= last_pick, "frame {pick} after {last_pick} at {now}");
            last_pick = pick;
        }
    }
    // a seek is the one way back
    clock.seek(1.0, now);
    assert_eq!(clock.pick(&pts, now), Some(30));
}

#[test]
fn a_playing_feed_shows_each_frame_in_order_and_asks_at_the_clips_pace() {
    let mut feed = Tape::new(card());
    assert!(feed.needs_frame(0.0), "the poster is due at once");
    assert!(feed.tick(0.0));
    assert_eq!(feed.shown().map(|f| f.picture), Some(0));
    feed.play(0.0);
    // a 120 Hz host: 240 display frames over 2 s, a new picture on only 60 of them
    let (mut changes, mut asked_frames, mut last) = (0, 0, 0);
    for i in 1..=240 {
        let now = f64::from(i) / 120.0;
        if feed.needs_frame(now) {
            asked_frames += 1;
        }
        if feed.tick(now) {
            changes += 1;
            let n = feed.shown().map(|f| f.picture).unwrap_or(0);
            assert!(n > last, "frame {n} after {last}");
            last = n;
        }
    }
    assert_eq!(changes, 60, "30 a second for 2 s");
    assert_eq!(
        asked_frames, 60,
        "a frame is asked only when a new picture is due"
    );
    // the wake a host sets is the next frame's time
    let wait = feed.wake_in(2.0).expect("playing: a wake");
    assert!((wait.as_secs_f64() - 1.0 / 30.0).abs() < 1.0e-3, "{wait:?}");
}

#[test]
fn a_paused_feed_asks_its_source_nothing() {
    let mut feed = Tape::new(card());
    feed.tick(0.0);
    feed.play(0.0);
    for i in 1..=30 {
        feed.tick(f64::from(i) / 60.0);
    }
    feed.pause(0.5);
    let (asks, shown) = (feed.source().asks(), feed.stats().shown);
    for i in 0..600 {
        let now = 0.5 + f64::from(i) / 120.0;
        assert!(!feed.needs_frame(now), "paused: no frame needed at {now}");
        assert!(!feed.tick(now), "paused: the picture holds");
        assert_eq!(feed.wake_in(now), None, "paused: no wake");
    }
    assert_eq!(feed.source().asks(), asks, "the source was asked nothing");
    assert_eq!(feed.stats().shown, shown);
    // asleep (off screen) the same, and it plays on from where it slept
    feed.play(10.0);
    feed.tick(10.0);
    let at = feed.position(10.0);
    feed.sleep(10.0);
    let asks = feed.source().asks();
    for i in 0..600 {
        let now = 10.0 + f64::from(i) / 120.0;
        assert!(!feed.needs_frame(now) && !feed.tick(now));
    }
    assert_eq!(
        feed.source().asks(),
        asks,
        "asleep: the source was asked nothing"
    );
    feed.wake(20.0);
    assert!(
        (feed.position(20.0) - at).abs() < 1.0e-9,
        "it slept where it was"
    );
}

#[test]
fn a_seek_shows_its_frame_even_while_paused_and_a_clip_loops() {
    let mut feed = Tape::new(card()).looping(true);
    feed.tick(0.0);
    feed.seek(5.0, 1.0);
    assert!(feed.needs_frame(1.0));
    assert!(feed.tick(1.0));
    assert_eq!(feed.shown().map(|f| f.picture), Some(150));
    assert_eq!(feed.frame_number(), Some(150));
    // play past the end: the clip begins again, and its frames still only go forward in feed time
    feed.play(1.0);
    let mut last = 150;
    let mut wrapped = false;
    for i in 1..=(60 * 8) {
        let now = 1.0 + f64::from(i) / 60.0;
        if feed.tick(now) {
            let n = feed.shown().map(|f| f.picture).unwrap_or(0);
            if n < last {
                wrapped = true;
            }
            last = n;
        }
    }
    assert!(wrapped, "the clip began again");
    assert_eq!(feed.stats().laps, 1);
    assert!(!feed.ended());
    // not looping: it rests on the last frame, then asks nothing
    let mut once = Tape::new(card());
    once.tick(0.0);
    once.play(0.0);
    for i in 1..=(60 * 11) {
        once.tick(f64::from(i) / 60.0);
    }
    assert!(once.ended());
    assert_eq!(once.shown().map(|f| f.picture), Some(299));
    assert!(!once.needs_frame(12.0));
    assert_eq!(once.wake_in(12.0), None);
}

/// A decoder that counts the frames it makes and says when it is dropped (its thread ended).
struct Counting {
    made: Arc<AtomicU64>,
    dropped: Arc<AtomicBool>,
    from: f64,
}

impl Decoder for Counting {
    type Picture = u64;

    fn clip(&self) -> Footage {
        CLIP
    }

    fn next(&mut self) -> Option<Result<Timed<u64>, String>> {
        let n = self.made.fetch_add(1, Ordering::SeqCst);
        Some(Ok(Timed {
            pts: self.from + n as f64 / 30.0,
            picture: n,
        }))
    }
}

impl Drop for Counting {
    fn drop(&mut self) {
        self.dropped.store(true, Ordering::SeqCst);
    }
}

fn counting(made: &Arc<AtomicU64>, dropped: &Arc<AtomicBool>) -> Arc<Opener<u64>> {
    let (made, dropped) = (Arc::clone(made), Arc::clone(dropped));
    Arc::new(move |from| {
        Ok(Box::new(Counting {
            made: Arc::clone(&made),
            dropped: Arc::clone(&dropped),
            from,
        }) as Box<dyn Decoder<Picture = u64>>)
    })
}

fn wait_for(mut what: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if what() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    what()
}

#[test]
fn the_reader_channel_never_holds_more_than_its_depth_and_a_dropped_feed_stops_its_thread() {
    let (made, dropped) = (
        Arc::new(AtomicU64::new(0)),
        Arc::new(AtomicBool::new(false)),
    );
    let depth = 3;
    let mut feed = Tape::new(Ahead::new(depth, counting(&made, &dropped)));
    // nothing taken: the thread fills the channel and waits (the clip message and `depth - 1` frames, or `depth`
    // frames, plus one frame in the thread's hand)
    std::thread::sleep(Duration::from_millis(300));
    let before = made.load(Ordering::SeqCst);
    assert!(
        before <= depth as u64 + 1,
        "{before} frames decoded with none taken (the channel holds {depth})"
    );
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(
        made.load(Ordering::SeqCst),
        before,
        "a full channel decodes nothing"
    );
    // take frames as a 30 a second feed does: the decoder stays at most depth + 2 ahead of the shown frame
    feed.settle(0.0, Duration::from_secs(2));
    feed.play(0.0);
    for i in 1..=90 {
        let now = f64::from(i) / 30.0;
        feed.settle(now, Duration::from_secs(2));
        std::thread::sleep(Duration::from_millis(1));
        let shown = feed.shown().map(|f| f.picture).unwrap_or(0);
        let made_now = made.load(Ordering::SeqCst);
        // made counts from 1: the shown frame, the feed's next, `depth` in the channel and one in the thread's hand
        assert!(
            made_now <= shown + depth as u64 + 3,
            "{made_now} made with frame {shown} shown (depth {depth})"
        );
    }
    assert_eq!(feed.shown().map(|f| f.picture), Some(90));
    // a seek drops the old thread for a new one
    feed.seek(1.0, 4.0);
    assert!(
        wait_for(|| dropped.load(Ordering::SeqCst)),
        "the old thread stopped on a seek"
    );
    dropped.store(false, Ordering::SeqCst);
    feed.settle(4.0, Duration::from_secs(2));
    assert!(wait_for(|| made.load(Ordering::SeqCst) > 0));
    drop(feed);
    assert!(
        wait_for(|| dropped.load(Ordering::SeqCst)),
        "dropping the feed stops its reader thread"
    );
}

#[test]
fn an_opener_that_fails_says_why() {
    let open: Arc<Opener<u64>> = Arc::new(|_| Err("no such clip".into()));
    let mut feed = Tape::new(Ahead::new(3, open));
    let failed = wait_for(|| {
        feed.tick(0.0);
        feed.error().is_some()
    });
    assert!(failed);
    assert_eq!(feed.error(), Some("no such clip"));
    assert!(!feed.needs_frame(1.0), "a failed feed asks nothing");
}

/// Every Rust source and the manifest of this crate, as text.
fn crate_sources() -> Vec<(std::path::PathBuf, String)> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = vec![root.join("Cargo.toml")];
    let mut dirs = vec![root.join("src"), root.join("tests"), root.join("examples")];
    while let Some(dir) = dirs.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                dirs.push(path);
            } else if path.extension().is_some_and(|e| e == "rs") {
                files.push(path);
            }
        }
    }
    files
        .into_iter()
        .filter_map(|p| std::fs::read_to_string(&p).ok().map(|s| (p, s)))
        .collect()
}

#[test]
fn the_crate_names_no_capture_type() {
    // the needles are built here so this file does not name them itself
    let needles = [
        concat!("AVCapture", "Session"),
        concat!("AVCapture", "Device"),
        concat!("AVCapture", "Input"),
        concat!("AVCapture", "VideoDataOutput"),
        concat!("AVAudio", "Recorder"),
        concat!("SCStream", "Configuration"),
    ];
    let sources = crate_sources();
    assert!(
        sources.iter().any(|(p, _)| p.ends_with("video_feed.rs")),
        "the scan reads the feed's own source"
    );
    let named: Vec<String> = sources
        .iter()
        .flat_map(|(path, text)| {
            needles
                .iter()
                .filter(|n| text.contains(**n))
                .map(move |n| format!("{} names {n}", path.display()))
        })
        .collect();
    assert!(named.is_empty(), "capture types named: {named:?}");
}

/// Runs `what` on a thread of its own: a loop that never ends fails the test instead of holding it.
fn within<T: Send + 'static>(what: impl FnOnce() -> T + Send + 'static) -> T {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(what());
    });
    rx.recv_timeout(Duration::from_secs(10))
        .expect("it returned")
}

#[test]
fn a_synthetic_clip_with_no_rate_fails_and_says_so() {
    for fps in [0.0, -30.0, f32::NAN, f32::INFINITY] {
        let mut feed = Tape::new(Synthetic::new(Footage { fps, ..CLIP }, |_, n| n));
        feed.play(0.0);
        for i in 0..4 {
            let now = f64::from(i) * 0.1;
            feed.tick(now);
            let _ = feed.wake_in(now);
        }
        let why = feed.error().expect("refused");
        assert!(why.contains("frames a second"), "{fps}: {why}");
    }
}

/// A source that hands out frames at the times it is given, then ends.
struct Times(std::vec::IntoIter<f64>, f64);

impl FrameSource for Times {
    type Picture = ();

    fn clip(&self) -> Option<Footage> {
        Some(Footage {
            duration: self.1,
            ..CLIP
        })
    }

    fn pull(&mut self) -> Pull<()> {
        self.0
            .next()
            .map_or(Pull::End, |pts| Pull::Frame(Timed { pts, picture: () }))
    }

    fn seek(&mut self, _at: f64) {}
}

#[test]
fn a_frame_far_off_or_with_no_time_never_breaks_the_wake() {
    let mut far = Tape::new(Times(vec![0.0, 1e300].into_iter(), 0.0));
    far.play(0.0);
    far.tick(0.0);
    let wait = far.wake_in(0.0).expect("a next frame");
    assert!(wait <= Duration::from_secs(3600), "{wait:?}");
    for pts in [f64::NAN, f64::INFINITY] {
        let mut feed = Tape::new(Times(vec![0.0, pts].into_iter(), f64::INFINITY));
        feed.play(0.0);
        feed.tick(0.0);
        let _ = feed.wake_in(0.0);
        assert!(feed.error().is_some(), "{pts}: a frame with no time");
    }
}

#[test]
fn a_looping_clip_with_no_frame_fails_instead_of_starting_over_for_ever() {
    let why = within(|| {
        let mut feed = Tape::new(Times(vec![].into_iter(), 1.0)).looping(true);
        feed.play(0.0);
        feed.tick(0.0);
        feed.error().map(str::to_string)
    });
    assert!(why.expect("refused").contains("no frame"));
    // a seek to the very end finds no frame either, and that one starts again from the top
    let mut feed = Tape::new(card()).looping(true);
    feed.tick(0.0);
    feed.play(0.0);
    feed.seek(10.0, 0.0);
    assert!(feed.tick(0.0) && feed.error().is_none());
}

#[test]
fn seeks_nobody_pulls_between_open_one_reader() {
    let opened = Arc::new(AtomicU64::new(0));
    let (made, dropped) = (
        Arc::new(AtomicU64::new(0)),
        Arc::new(AtomicBool::new(false)),
    );
    let (count, inner) = (Arc::clone(&opened), counting(&made, &dropped));
    let open: Arc<Opener<u64>> = Arc::new(move |from| {
        count.fetch_add(1, Ordering::SeqCst);
        inner(from)
    });
    let mut feed = Tape::new(Ahead::new(3, open));
    feed.settle(0.0, Duration::from_secs(2));
    // a scrub: twenty places in one turn of the window
    for i in 0..20 {
        feed.seek(f64::from(i) * 0.1, 0.0);
    }
    feed.settle(0.0, Duration::from_secs(2));
    assert!(feed.shown().is_some_and(|f| f.pts >= 1.9));
    assert_eq!(opened.load(Ordering::SeqCst), 2, "the first and the last");
}
