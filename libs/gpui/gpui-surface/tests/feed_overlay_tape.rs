//! The overlay and the picture read one clock: vulpine-gpui-motion's `feed_overlay` over a real [`Tape`], played on a
//! jittered 120 Hz host clock through pauses, seeks and laps. The picture is the frame number it was made for, so the
//! box the overlay draws can be held against the box that is in that very picture.
#![cfg(target_os = "macos")]

use vulpine_gpui_motion::feed_overlay::{FeedFit, FeedOverlay, OverlaySpec, TrackSheet};
use vulpine_gpui_surface::video_feed::{Footage, Synthetic, Tape};

/// The committed clip's ground truth (make-watch.py beside it).
fn watch() -> TrackSheet {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/video-feed/watch.tracks"
    );
    TrackSheet::parse(&std::fs::read_to_string(path).expect("watch.tracks"))
        .expect("the sidecar reads")
}

/// The clip's own sidecar: seven tracks, one lost in mid-picture, its tags apart for the whole clip.
#[test]
fn the_clips_sidecar_reads_and_its_tags_stay_apart() {
    let sheet = watch();
    assert_eq!((sheet.clip.width, sheet.clip.height), (640.0, 360.0));
    assert_eq!((sheet.clip.fps, sheet.clip.frames), (30.0, 300));
    assert_eq!(sheet.tracks.len(), 7);
    let tile = [0.0, 0.0, 448.0, 214.0];
    let fit = FeedFit::contain((640.0, 360.0), tile);
    let mut overlay = FeedOverlay::new(sheet, OverlaySpec::default());
    let (mut most, mut lost) = (0, 0);
    for n in 0..300 {
        let marks = overlay.marks(f64::from(n) / 30.0, &fit, [0.0, 22.0, 448.0, 168.0], 1.0);
        assert_eq!(marks.untagged, 0);
        assert!(marks.view.is_some());
        most = most.max(marks.boxes.len());
        lost = lost.max(marks.gone.len());
        for (i, a) in marks.tags.iter().enumerate() {
            for b in &marks.tags[i + 1..] {
                assert!(!a.placed.tag.overlaps(&b.placed.tag), "frame {n}");
            }
        }
    }
    assert!(most >= 5 && lost >= 1, "{most} at once, {lost} lost");
}

#[test]
fn overlay_and_picture_never_differ_by_a_frame() {
    let sheet = watch();
    let clip = Footage {
        width: 640,
        height: 360,
        fps: 30.0,
        duration: 10.0,
    };
    let mut tape = Tape::new(Synthetic::new(clip, |_, n| n)).looping(true);
    let mut overlay = FeedOverlay::new(sheet.clone(), OverlaySpec::default());
    let fit = FeedFit::contain((640.0, 360.0), [0.0, 0.0, 640.0, 360.0]);
    let (mut boxes, mut would_drift) = (0, 0);
    tape.play(0.0);
    for n in 0..3000u32 {
        // 120 Hz, a millisecond or two early or late
        let now = f64::from(n) / 120.0 + f64::from((n * 7) % 5) * 0.0007;
        match n {
            700 => tape.pause(now),
            820 => tape.seek(8.4, now),
            900 => tape.play(now),
            1500 => tape.seek(1.0, now),
            _ => {}
        }
        tape.tick(now);
        let Some(shown) = tape.shown() else { continue };
        let (pts, frame) = (shown.pts, shown.picture as u32);
        let marks = overlay.marks(pts, &fit, [0.0, 0.0, 640.0, 360.0], 1.0);
        for b in &marks.boxes {
            let truth = sheet.tracks[b.index]
                .samples
                .iter()
                .find(|s| s.frame == frame)
                .expect("the thing is in this picture");
            assert_eq!(b.bounds, truth.bounds, "tick {n}, frame {frame}");
            boxes += 1;
        }
        let in_picture = sheet
            .tracks
            .iter()
            .filter(|t| t.samples.iter().any(|s| s.frame == frame))
            .count();
        assert_eq!(marks.boxes.len(), in_picture, "tick {n}, frame {frame}");
        // the host's own clock instead would put boxes off the picture
        let drifted = overlay.sheet.tracks_at(tape.position(now));
        would_drift += usize::from(drifted.iter().any(|t| {
            sheet.tracks[t.index]
                .samples
                .iter()
                .find(|s| s.frame == frame)
                .is_none_or(|s| s.bounds != t.bounds)
        }));
    }
    assert!(boxes > 5000, "{boxes} boxes held");
    assert!(
        would_drift > 1000,
        "the check can see a drift: {would_drift}"
    );
}
