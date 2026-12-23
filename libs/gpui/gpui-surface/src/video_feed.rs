//! A video feed as a library piece: a host hands it a source of frames and gets back the picture due now, and a paused,
//! hidden or finished feed costs nothing (no frame asked, no frame decoded).
//!
//! Two layers. The core here is pure and portable (std alone, every target): [`FrameSource`] (anything that yields
//! frames in presentation order), [`Playhead`] (which frame is due, never backwards while it plays), [`Tape`] (play,
//! pause, seek, loop, sleep while off screen, and [`Tape::needs_frame`] / [`Tape::wake_in`], so a host draws a new
//! picture only when one is due: a 30-a-second clip asks 30 draws, not the display's 120), [`Synthetic`] (frames made
//! from a function of time: a test card, a moving gradient, a feed with no file) and [`Ahead`] (a decoder on its own
//! thread behind a bounded channel: the channel is the pacing, so a feed nobody takes from decodes its depth and one
//! frame more, held in the thread's hand, and dropping it stops the thread). The second layer is a backend: [`reader`], AVFoundation's `AVAssetReader`
//! over a file's video track into NV12 pixel buffers that GPUI's `surface()` draws with no copy (macOS, feature
//! `video-feed`).
//!
//! A feed reads files and synthetic frames only: it never opens a camera, a microphone or any sensor, and it never reads
//! a clip's sound. A test looks for the names of Apple's capture types in these files.
//!
//! Time is the host's: every call takes `now`, seconds on any clock the host keeps (a window's, a film's), so a test or
//! a film steps it exactly.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, TryRecvError};
use std::sync::Arc;
use std::time::Duration;

#[cfg(all(target_os = "macos", feature = "video-feed"))]
pub mod reader;

/// How far past `now` a frame still counts as due (a host's timer wakes a hair early).
const DUE_SLACK: f64 = 1.0e-4;

/// The longest a feed asks a host to sleep, seconds: a frame further off is looked at again then.
const MAX_WAIT_S: f64 = 3600.0;

/// The shortest clip that loops, seconds: laps of less would never catch up with the clock.
const MIN_LAP_S: f64 = 1.0e-3;

/// What a source knows of its clip.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Footage {
    pub width: usize,
    pub height: usize,
    /// Frames a second as the clip names it.
    pub fps: f32,
    /// Seconds; 0 when the source has no end (a live or endless feed), which never loops.
    pub duration: f64,
}

impl Footage {
    /// Seconds a frame shows.
    pub fn frame_secs(&self) -> f64 {
        1.0 / f64::from(self.fps.max(1.0))
    }

    /// The clip's frame count (0: no end).
    pub fn frames(&self) -> u64 {
        if self.duration > 0.0 {
            (self.duration * f64::from(self.fps)).round() as u64
        } else {
            0
        }
    }
}

/// One decoded picture and when it shows, seconds into the clip.
#[derive(Clone, Debug, PartialEq)]
pub struct Timed<P> {
    pub pts: f64,
    pub picture: P,
}

/// A source's answer when asked for its next frame.
#[derive(Debug, PartialEq)]
pub enum Pull<P> {
    Frame(Timed<P>),
    /// None decoded yet (a reader thread behind): ask again later.
    NotYet,
    /// The clip ended; a [`FrameSource::seek`] starts it again.
    End,
    Failed(String),
}

/// Anything that yields a clip's frames in presentation order.
pub trait FrameSource {
    type Picture;

    /// The clip, once the source knows it.
    fn clip(&self) -> Option<Footage>;

    /// The next frame in presentation order. Never blocks.
    fn pull(&mut self) -> Pull<Self::Picture>;

    /// Starts again from `at` seconds: the next frame pulled is the first the source has at or after the point
    /// before `at` it can start from.
    fn seek(&mut self, at: f64);

    /// A hint: the frame wanted next is the one due at `at` seconds. A source that makes frames on demand skips the
    /// ones before it; a decoder (which must decode them anyway) ignores it. Never past the
    /// last frame: a clip that ends twice with no frame between counts as holding none.
    fn skip_to(&mut self, _at: f64) {}

    /// Waits up to `limit` for a frame to be ready (a film stepping its own clock faster than the decoder). The
    /// default waits for nothing.
    fn wait(&mut self, _limit: Duration) {}
}

/// The presentation clock: where in the feed it is, from the host's `now`. While it plays its position never goes
/// backwards, even when the host's clock does (a jittered timestamp); only [`Playhead::seek`] moves it back.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Playhead {
    /// Position at `since` (the host's seconds), and whether it runs from there.
    from: f64,
    since: f64,
    playing: bool,
    /// The furthest position answered while playing.
    high: f64,
}

impl Playhead {
    /// A clock paused at `at` seconds.
    pub fn paused(at: f64) -> Playhead {
        Playhead {
            from: at,
            since: 0.0,
            playing: false,
            high: at,
        }
    }

    pub fn is_playing(&self) -> bool {
        self.playing
    }

    /// Seconds into the feed at `now` (laps of a looping clip included), not lower than any earlier answer while it
    /// plays.
    pub fn position(&self, now: f64) -> f64 {
        if self.playing {
            (self.from + (now - self.since)).max(self.high)
        } else {
            self.from
        }
    }

    /// As [`Playhead::position`], and remembered as the floor of every later answer.
    pub fn advance(&mut self, now: f64) -> f64 {
        let at = self.position(now);
        self.high = self.high.max(at);
        at
    }

    /// Runs from where it is.
    pub fn play(&mut self, now: f64) {
        if !self.playing {
            self.since = now;
            self.playing = true;
            self.high = self.from;
        }
    }

    /// Stops where it is.
    pub fn pause(&mut self, now: f64) {
        if self.playing {
            self.from = self.advance(now);
            self.playing = false;
        }
    }

    /// Jumps to `at` seconds (back or forward), running on from there if it ran.
    pub fn seek(&mut self, at: f64, now: f64) {
        self.from = at;
        self.since = now;
        self.high = at;
    }

    /// Of `pts` (ascending), the latest not after the position at `now`: the frame to show (None: none is due yet).
    pub fn pick(&mut self, pts: &[f64], now: f64) -> Option<usize> {
        let at = self.advance(now) + DUE_SLACK;
        pts.iter().rposition(|&p| p <= at)
    }

    /// The host's seconds from `now` until position `at` is reached (0 when it has been; None while paused).
    pub fn until(&self, at: f64, now: f64) -> Option<f64> {
        self.playing.then(|| (at - self.position(now)).max(0.0))
    }
}

/// What a feed has done, for a cost line and a test.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TapeStats {
    /// Frames asked of the source (each [`FrameSource::pull`]).
    pub pulls: u64,
    /// Pictures that became the shown one.
    pub shown: u64,
    /// Times the clip began again.
    pub laps: u32,
}

/// A clip played against the host's clock: the picture due now, the controls, and whether a new picture is due.
pub struct Tape<S: FrameSource> {
    source: S,
    clock: Playhead,
    looping: bool,
    /// The viewer's wish (play or pause), apart from sleep and the end.
    wants_play: bool,
    asleep: bool,
    ended: bool,
    /// The source ran out (the last frame may still wait in `ahead`).
    drained: bool,
    error: Option<String>,
    shown: Option<Timed<S::Picture>>,
    /// The next frame, pulled and not yet due, with its key (laps × duration + pts).
    ahead: Option<(f64, Timed<S::Picture>)>,
    /// The source's lap: how many times it was started again from the top.
    lap: u32,
    /// A seek (or the first picture) waits for its frame, which shows even while paused.
    seeking: bool,
    /// The source stands at its top and has given no frame since: if it ends now, it holds none.
    fresh: bool,
    stats: TapeStats,
}

impl<S: FrameSource> Tape<S> {
    /// A feed of `source`, paused at its start; its first picture (the poster) is due at once.
    pub fn new(source: S) -> Tape<S> {
        Tape {
            source,
            clock: Playhead::paused(0.0),
            looping: false,
            wants_play: false,
            asleep: false,
            ended: false,
            drained: false,
            error: None,
            shown: None,
            ahead: None,
            lap: 0,
            seeking: true,
            fresh: true,
            stats: TapeStats::default(),
        }
    }

    /// Plays from the top again when the clip ends.
    pub fn looping(mut self, looping: bool) -> Tape<S> {
        self.looping = looping;
        self
    }

    pub fn set_looping(&mut self, looping: bool) {
        self.looping = looping;
    }

    pub fn source(&self) -> &S {
        &self.source
    }

    pub fn source_mut(&mut self) -> &mut S {
        &mut self.source
    }

    pub fn clip(&self) -> Option<Footage> {
        self.source.clip()
    }

    /// The viewer asked it to play (it may be asleep or at the end).
    pub fn is_playing(&self) -> bool {
        self.wants_play
    }

    pub fn is_asleep(&self) -> bool {
        self.asleep
    }

    pub fn ended(&self) -> bool {
        self.ended
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn stats(&self) -> TapeStats {
        self.stats
    }

    /// The picture shown now.
    pub fn shown(&self) -> Option<&Timed<S::Picture>> {
        self.shown.as_ref()
    }

    /// The shown frame's number in its clip (its pts at the clip's rate).
    pub fn frame_number(&self) -> Option<u64> {
        let fps = f64::from(self.clip()?.fps);
        self.shown.as_ref().map(|f| (f.pts * fps).round() as u64)
    }

    /// Seconds into the clip at `now` (within the lap), for a timecode.
    pub fn position(&self, now: f64) -> f64 {
        let at = self.clock.position(now);
        match self.duration() {
            Some(d) => at - d * (at / d).floor(),
            None => at,
        }
    }

    /// The clip's length, when it has an end to come back from.
    fn duration(&self) -> Option<f64> {
        self.clip()
            .map(|c| c.duration)
            .filter(|d| d.is_finite() && *d >= MIN_LAP_S)
    }

    /// The clock runs while the viewer wants play, the feed is awake and the clip has not ended.
    fn sync(&mut self, now: f64) {
        let run = self.wants_play && !self.asleep && !self.ended && self.error.is_none();
        if run {
            self.clock.play(now);
        } else {
            self.clock.pause(now);
        }
    }

    /// Plays from where it is (from the top once it has ended).
    pub fn play(&mut self, now: f64) {
        if self.ended {
            self.seek(0.0, now);
        }
        self.wants_play = true;
        self.sync(now);
    }

    pub fn pause(&mut self, now: f64) {
        self.wants_play = false;
        self.sync(now);
    }

    /// Play if paused, pause if playing; whether it now plays.
    pub fn toggle(&mut self, now: f64) -> bool {
        if self.wants_play && !self.ended {
            self.pause(now);
        } else {
            self.play(now);
        }
        self.wants_play
    }

    /// Jumps to `at` seconds into the clip; its frame shows even while paused.
    pub fn seek(&mut self, at: f64, now: f64) {
        let at = match self.duration() {
            Some(d) => at.clamp(0.0, d),
            None => at.max(0.0),
        };
        self.source.seek(at);
        self.fresh = at <= 0.0;
        self.clock.seek(at, now);
        self.lap = 0;
        self.ahead = None;
        self.drained = false;
        self.ended = false;
        self.seeking = true;
        self.sync(now);
    }

    /// Off screen: the clock holds and nothing is asked of the source until [`Tape::wake`].
    pub fn sleep(&mut self, now: f64) {
        self.asleep = true;
        self.sync(now);
    }

    pub fn wake(&mut self, now: f64) {
        self.asleep = false;
        self.sync(now);
    }

    /// The key a frame of the source's current lap sorts by.
    fn key(&self, pts: f64) -> f64 {
        f64::from(self.lap) * self.duration().unwrap_or(0.0) + pts
    }

    /// Whether a new picture is due at `now` (or the feed cannot know without asking: its decoder is behind). False
    /// while paused, asleep, ended or failed, with no seek waiting.
    pub fn needs_frame(&self, now: f64) -> bool {
        if self.error.is_some() || self.asleep {
            return false;
        }
        if self.seeking {
            return true;
        }
        if !self.clock.is_playing() {
            return false;
        }
        match &self.ahead {
            Some((key, _)) => *key <= self.clock.position(now) + DUE_SLACK,
            None => !self.drained,
        }
    }

    /// How long a host may sleep before the next picture is due, an hour at most (None: nothing will be due until the
    /// viewer acts).
    pub fn wake_in(&self, now: f64) -> Option<Duration> {
        if self.error.is_some() || self.asleep {
            return None;
        }
        let half = self.clip().map_or(1.0 / 60.0, |c| c.frame_secs() * 0.5);
        let wait = |secs: f64| {
            let secs = if secs.is_finite() { secs } else { half };
            Some(Duration::from_secs_f64(secs.clamp(0.0, MAX_WAIT_S)))
        };
        if self.seeking {
            return wait(half);
        }
        let secs = match &self.ahead {
            Some((key, _)) => self.clock.until(*key, now)?,
            None if self.drained => return None,
            // the decoder is behind: look again in half a frame
            None => self.clock.until(self.clock.position(now) + half, now)?,
        };
        wait(secs)
    }

    /// Brings the shown picture up to `now`: every frame due is taken (the newest shown), the next is kept back.
    /// Asks the source nothing while paused, asleep or ended. Whether the shown picture changed.
    pub fn tick(&mut self, now: f64) -> bool {
        self.sync(now);
        if self.error.is_some() || self.asleep || (!self.clock.is_playing() && !self.seeking) {
            return false;
        }
        let at = self.clock.advance(now);
        let mut changed = false;
        loop {
            if self.ahead.is_none() {
                if self.drained {
                    break;
                }
                let lap_start = f64::from(self.lap) * self.duration().unwrap_or(0.0);
                self.source.skip_to(at - lap_start);
                self.stats.pulls += 1;
                match self.source.pull() {
                    Pull::Frame(f) if !f.pts.is_finite() => {
                        self.error = Some(format!("a frame at {} seconds has no time", f.pts));
                        break;
                    }
                    Pull::Frame(f) => {
                        self.fresh = false;
                        self.ahead = Some((self.key(f.pts), f));
                    }
                    Pull::NotYet => break,
                    Pull::End => {
                        if self.looping && self.duration().is_some() {
                            if self.fresh {
                                self.error = Some("the clip holds no frame".into());
                                break;
                            }
                            self.fresh = true;
                            self.lap += 1;
                            self.stats.laps += 1;
                            self.source.seek(0.0);
                            continue;
                        }
                        self.drained = true;
                        break;
                    }
                    Pull::Failed(why) => {
                        self.error = Some(why);
                        break;
                    }
                }
            }
            let Some((key, _)) = &self.ahead else { break };
            if *key > at + DUE_SLACK && !self.seeking {
                break;
            }
            if let Some((_, frame)) = self.ahead.take() {
                self.shown = Some(frame);
                self.stats.shown += 1;
                self.seeking = false;
                changed = true;
            }
        }
        if self.drained && self.ahead.is_none() && self.clock.is_playing() {
            self.ended = true;
            self.sync(now);
        }
        if self.error.is_some() {
            self.sync(now);
        }
        changed
    }

    /// For a film or a test that steps its own clock: waits up to `limit` (in real time) until the picture due at
    /// `now` is in hand, then ticks. Whether the shown picture changed.
    pub fn settle(&mut self, now: f64, limit: Duration) -> bool {
        let deadline = std::time::Instant::now() + limit;
        let mut changed = self.tick(now);
        while self.needs_frame(now) && std::time::Instant::now() < deadline {
            self.source.wait(Duration::from_millis(2));
            changed |= self.tick(now);
        }
        changed
    }
}

/// Frames made on demand from a function of the frame's time (seconds) and number: a test card, a moving gradient, a
/// feed with no file. Each frame is made only when asked, and a feed that skips ahead skips making the frames between.
pub struct Synthetic<P, F: FnMut(f64, u64) -> P> {
    clip: Footage,
    make: F,
    picture: std::marker::PhantomData<fn() -> P>,
    /// The next frame's number.
    next: u64,
    /// Every pull answered.
    asks: u64,
    made: u64,
}

impl<P, F: FnMut(f64, u64) -> P> Synthetic<P, F> {
    /// A clip of `clip`'s size, rate and duration (0: endless), each frame `make(pts, number)`. A rate that is not a
    /// positive number makes no frame: every pull fails and says so.
    pub fn new(clip: Footage, make: F) -> Self {
        Synthetic {
            clip,
            make,
            picture: std::marker::PhantomData,
            next: 0,
            asks: 0,
            made: 0,
        }
    }

    /// Pulls answered so far (a frame, or the end).
    pub fn asks(&self) -> u64 {
        self.asks
    }

    /// Frames made so far.
    pub fn made(&self) -> u64 {
        self.made
    }

    fn number_at(&self, at: f64) -> u64 {
        (at.max(0.0) * f64::from(self.clip.fps) + 1.0e-6).floor() as u64
    }
}

impl<P, F: FnMut(f64, u64) -> P> FrameSource for Synthetic<P, F> {
    type Picture = P;

    fn clip(&self) -> Option<Footage> {
        Some(self.clip)
    }

    fn pull(&mut self) -> Pull<P> {
        self.asks += 1;
        let fps = self.clip.fps;
        if !(fps.is_finite() && fps > 0.0) {
            return Pull::Failed(format!("a synthetic clip of {fps} frames a second"));
        }
        let frames = self.clip.frames();
        if frames > 0 && self.next >= frames {
            return Pull::End;
        }
        let n = self.next;
        let pts = n as f64 / f64::from(self.clip.fps);
        self.next += 1;
        self.made += 1;
        Pull::Frame(Timed {
            pts,
            picture: (self.make)(pts, n),
        })
    }

    fn seek(&mut self, at: f64) {
        self.next = self.number_at(at);
    }

    fn skip_to(&mut self, at: f64) {
        let mut want = self.number_at(at);
        let frames = self.clip.frames();
        if frames > 0 {
            want = want.min(frames - 1);
        }
        self.next = self.next.max(want);
    }
}

/// A decoder [`Ahead`] runs on its thread: opened at a start time, it yields the clip's frames in order.
pub trait Decoder: Send + 'static {
    type Picture: Send + 'static;

    /// The clip, known once opened.
    fn clip(&self) -> Footage;

    /// The next frame (None: the end).
    fn next(&mut self) -> Option<Result<Timed<Self::Picture>, String>>;
}

/// Opens a decoder from a start time, on the reader's thread (opening may block on the file).
pub type Opener<P> = dyn Fn(f64) -> Result<Box<dyn Decoder<Picture = P>>, String> + Send + Sync;

enum Msg<P> {
    Footage(Footage),
    Frame(Timed<P>),
    End,
    Failed(String),
}

/// One reader thread's handle; dropping it stops the thread.
struct Run<P> {
    rx: Receiver<Msg<P>>,
    stop: Arc<AtomicBool>,
}

impl<P> Drop for Run<P> {
    fn drop(&mut self) {
        // the receiver goes with this handle, so a send the thread is blocked in returns at once
        self.stop.store(true, Ordering::Release);
    }
}

/// A decoder on its own thread, its frames handed over a channel `depth` deep. The channel is the pacing: once
/// `depth` messages wait, the thread blocks in its send and decodes nothing until a frame is taken, so a feed nobody
/// takes from (paused, asleep, off screen) costs no CPU. A seek stops the thread and the next pull starts a new one from
/// the seek point, so a run of seeks (a scrub) opens the clip once; dropping the source stops its thread.
pub struct Ahead<P: Send + 'static> {
    open: Arc<Opener<P>>,
    depth: usize,
    run: Option<Run<P>>,
    /// A message [`FrameSource::wait`] took off the channel early.
    held: Option<Msg<P>>,
    /// Where a seek asked to start from, until the next pull or wait starts there.
    pending: Option<f64>,
    clip: Option<Footage>,
}

impl<P: Send + 'static> Ahead<P> {
    /// Starts reading from the top with `open`, `depth` frames decoded ahead (at least 1).
    pub fn new(depth: usize, open: Arc<Opener<P>>) -> Self {
        let mut ahead = Ahead {
            open,
            depth: depth.max(1),
            run: None,
            held: None,
            pending: None,
            clip: None,
        };
        ahead.start(0.0);
        ahead
    }

    pub fn depth(&self) -> usize {
        self.depth
    }

    fn start(&mut self, from: f64) {
        self.run = None;
        self.held = None;
        let (tx, rx) = mpsc::sync_channel(self.depth);
        let stop = Arc::new(AtomicBool::new(false));
        let (open, stopped) = (Arc::clone(&self.open), Arc::clone(&stop));
        let spawned = std::thread::Builder::new()
            .name("video-feed-reader".into())
            .spawn(move || {
                let mut decoder = match open(from) {
                    Ok(d) => d,
                    Err(why) => {
                        let _ = tx.send(Msg::Failed(why));
                        return;
                    }
                };
                if tx.send(Msg::Footage(decoder.clip())).is_err() {
                    return;
                }
                while !stopped.load(Ordering::Acquire) {
                    let msg = match decoder.next() {
                        Some(Ok(frame)) => Msg::Frame(frame),
                        Some(Err(why)) => Msg::Failed(why),
                        None => Msg::End,
                    };
                    let last = !matches!(msg, Msg::Frame(_));
                    if tx.send(msg).is_err() || last {
                        return;
                    }
                }
            });
        match spawned {
            Ok(_) => self.run = Some(Run { rx, stop }),
            Err(e) => self.held = Some(Msg::Failed(format!("no reader thread: {e}"))),
        }
    }

    fn take(&mut self, wait: Option<Duration>) -> Option<Msg<P>> {
        if let Some(from) = self.pending.take() {
            self.start(from);
        }
        if let Some(msg) = self.held.take() {
            return Some(msg);
        }
        let run = self.run.as_ref()?;
        let got = match wait {
            None => run
                .rx
                .try_recv()
                .map_err(|e| matches!(e, TryRecvError::Disconnected)),
            Some(limit) => run
                .rx
                .recv_timeout(limit)
                .map_err(|e| matches!(e, RecvTimeoutError::Disconnected)),
        };
        match got {
            Ok(msg) => Some(msg),
            Err(true) => {
                self.run = None;
                Some(Msg::Failed("the reader thread stopped".into()))
            }
            Err(false) => None,
        }
    }
}

impl<P: Send + 'static> FrameSource for Ahead<P> {
    type Picture = P;

    fn clip(&self) -> Option<Footage> {
        self.clip
    }

    fn pull(&mut self) -> Pull<P> {
        loop {
            match self.take(None) {
                None => return Pull::NotYet,
                Some(Msg::Footage(c)) => self.clip = Some(c),
                Some(Msg::Frame(f)) => return Pull::Frame(f),
                Some(Msg::End) => {
                    self.run = None;
                    return Pull::End;
                }
                Some(Msg::Failed(why)) => {
                    self.run = None;
                    return Pull::Failed(why);
                }
            }
        }
    }

    fn seek(&mut self, at: f64) {
        self.run = None;
        self.held = None;
        self.pending = Some(at);
    }

    fn wait(&mut self, limit: Duration) {
        if self.held.is_none() {
            match self.take(Some(limit)) {
                Some(Msg::Footage(c)) => self.clip = Some(c),
                other => self.held = other,
            }
        }
    }
}

#[cfg(test)]
#[path = "video_feed_tests.rs"]
mod tests;
