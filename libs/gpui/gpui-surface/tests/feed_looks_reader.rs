//! The feed looks on the AVFoundation reader (macOS, feature `video-feed`), over the synthetic temperature clip
//! (`tests/fixtures/video-feed/heat.mp4`, made by `make-heat.sh` beside it from numbers alone): with a look picked each
//! frame comes back twice, as decoded and as looked, both NV12 640 x 360 from the reader's thread (the looked one from
//! its pool), the heat look's hot spot on the frame and the frame's cost on the reader's thread named; with plain
//! picked no looked frame is made. Reading back a looked buffer's planes gives the heat ramp's luma.
//!
//!     cargo test --manifest-path libs/gpui/gpui-surface/Cargo.toml --features video-feed --test feed_looks_reader
#![cfg(all(target_os = "macos", feature = "video-feed"))]

use std::path::PathBuf;
use std::time::{Duration, Instant};

use vulpine_gpui_surface::feed_looks::pixel::{self, LookedFeed};
use vulpine_gpui_surface::feed_looks::{LookKind, LookPick, LookSet, LookSwitch, Planes};
use vulpine_gpui_surface::video_feed::{FrameSource, Pull, Timed};

fn heat_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/video-feed/heat.mp4")
}

/// The next frame (bounded: 5 s).
fn next(
    source: &mut LookedFeed,
) -> Timed<
    vulpine_gpui_surface::feed_looks::Developed<
        vulpine_gpui_surface::video_feed::reader::PixelBuffer,
    >,
> {
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        match source.pull() {
            Pull::Frame(f) => return f,
            Pull::NotYet => source.wait(Duration::from_millis(5)),
            Pull::End => panic!("the clip ended"),
            Pull::Failed(why) => panic!("the reader failed: {why}"),
        }
    }
    panic!("no frame in 5 s");
}

#[test]
fn a_looked_feed_draws_each_frame_in_the_switchs_look_on_the_reader_thread() {
    let switch = LookSwitch::new(LookPick::one(LookKind::Heat));
    let looks = LookSet::default();
    let ramp = looks.heat.ramp.clone();
    let mut source = pixel::open(heat_path(), looks, switch.clone(), 7);
    let mut ms = vec![];
    for _ in 0..30 {
        let f = next(&mut source);
        let d = &f.picture;
        assert_eq!(d.pick, LookPick::one(LookKind::Heat));
        let looked = d.looked.as_ref().expect("a looked frame");
        assert_eq!((looked.width(), looked.height()), (640, 360));
        assert!(looked.is_nv12(), "the pool's buffers are NV12");
        let hot = d.marks.hot.expect("a hot spot");
        assert!(
            (0.0..640.0).contains(&hot.x) && (0.0..360.0).contains(&hot.y),
            "{hot:?}"
        );
        // the looked buffer's luma is the ramp's at the decoded luma
        let (l, out) = (
            d.plain
                .read(|y| y.luma(hot.x as usize, hot.y as usize))
                .expect("decoded planes"),
            looked
                .read(|y| y.luma(hot.x as usize, hot.y as usize))
                .expect("looked planes"),
        );
        assert_eq!(out, ramp.yuv(l)[0]);
        ms.push(d.ms);
    }
    ms.sort_by(f32::total_cmp);
    println!(
        "heat on the reader thread, 30 frames: median {:.3} ms, max {:.3} ms",
        ms[15], ms[29]
    );
    // plain: the decoded frame alone (frames already decoded ahead keep the look they were drawn in)
    switch.set(LookPick::one(LookKind::Plain));
    source.seek(0.0);
    for _ in 0..10 {
        let f = next(&mut source);
        assert!(f.picture.looked.is_none(), "plain makes no looked frame");
        assert_eq!(f.picture.ms, 0.0);
    }
}
