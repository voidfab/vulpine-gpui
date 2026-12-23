//! The video feed's AVFoundation file reader on the committed clip (`tests/fixtures/video-feed/loop.mp4`: 640 x 360,
//! 30 fps, 10 s, made by `make-loop.sh` beside it from ffmpeg's synthetic sources alone): it decodes to its known frame
//! count and size, as NV12 the renderer's `surface()` draws, in presentation order; a seek starts where it asked; a
//! played tape asks its frames at the clip's pace and a paused one asks nothing.
//!
//!     cargo test --manifest-path libs/gpui/gpui-surface/Cargo.toml --features video-feed --test video_feed_reader
#![cfg(all(target_os = "macos", feature = "video-feed"))]

use std::path::PathBuf;
use std::time::{Duration, Instant};

use vulpine_gpui_surface::video_feed::reader::{self, PixelBuffer};
use vulpine_gpui_surface::video_feed::{FrameSource, Pull, Tape};

fn clip_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/video-feed/loop.mp4")
}

/// Every frame the source gives until its end (bounded: 20 s): (pts, width, height, NV12).
fn read_all(source: &mut reader::FileFeed) -> Vec<(f64, usize, usize, bool)> {
    let mut frames = vec![];
    let deadline = Instant::now() + Duration::from_secs(20);
    while Instant::now() < deadline {
        match source.pull() {
            Pull::Frame(f) => frames.push((
                f.pts,
                f.picture.width(),
                f.picture.height(),
                f.picture.is_nv12(),
            )),
            Pull::NotYet => source.wait(Duration::from_millis(5)),
            Pull::End => return frames,
            Pull::Failed(why) => panic!("the reader failed: {why}"),
        }
    }
    panic!("no end after 20 s ({} frames)", frames.len());
}

#[test]
fn the_generated_clip_decodes_to_its_known_frame_count_and_size() {
    let mut source = reader::open(clip_path());
    let frames = read_all(&mut source);
    let clip = source.clip().expect("the clip is known once read");
    assert_eq!((clip.width, clip.height), (640, 360));
    assert!((clip.fps - 30.0).abs() < 0.5, "{clip:?}");
    assert!((clip.duration - 10.0).abs() < 0.05, "{clip:?}");
    assert_eq!(frames.len(), 300, "every frame of the clip");
    assert!(
        frames.iter().all(|f| (f.1, f.2, f.3) == (640, 360, true)),
        "every frame 640 x 360 NV12"
    );
    assert!(
        frames.windows(2).all(|w| w[1].0 > w[0].0),
        "frames come in presentation order"
    );
    assert!(frames[0].0.abs() < 1e-6, "the first frame at 0 s");

    // from 5 s: the second half only
    source.seek(5.0);
    let half = read_all(&mut source);
    assert!(
        (148..=151).contains(&half.len()) && half[0].0 >= 4.96,
        "from 5 s: {} frames, the first at {:?}",
        half.len(),
        half.first().map(|f| f.0)
    );
}

#[test]
fn a_played_clip_asks_its_frames_at_its_own_pace() {
    let mut feed = Tape::new(reader::open(clip_path())).looping(true);
    assert!(feed.settle(0.0, Duration::from_secs(5)), "the poster");
    let poster: &PixelBuffer = &feed.shown().expect("a picture").picture;
    let (rgba, w, h) = poster.to_rgba(4).expect("a CPU copy of the frame");
    assert_eq!((w, h), (160, 90));
    assert_eq!(rgba.len(), 160 * 90 * 4);
    assert!(
        rgba.as_chunks::<4>()
            .0
            .iter()
            .any(|p| p[0] > 200 && p[2] > 200),
        "the copy carries the clip's light (the pink ground)"
    );
    feed.play(0.0);
    // a 120 Hz host for 2 s (its own clock, stepped): a new picture on 60 of the 240 display frames
    let (mut asked, mut changed) = (0, 0);
    for i in 1..=240 {
        let now = f64::from(i) / 120.0;
        if feed.needs_frame(now) {
            asked += 1;
        }
        if feed.settle(now, Duration::from_secs(2)) {
            changed += 1;
        }
    }
    assert_eq!(changed, 60, "30 pictures a second");
    assert!(
        asked <= 64,
        "{asked} frames asked over 2 s of a 30 fps clip"
    );
    assert_eq!(feed.frame_number(), Some(60));
    // paused: nothing more is asked or decoded
    feed.pause(2.0);
    let pulls = feed.stats().pulls;
    std::thread::sleep(Duration::from_millis(300));
    for i in 0..240 {
        assert!(!feed.tick(2.0 + f64::from(i) / 120.0));
    }
    assert_eq!(feed.stats().pulls, pulls, "a paused feed asks nothing");
}
