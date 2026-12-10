//! A bar or line chart on its surface3d layer, its body replaced in place, moves once. Fed a new body
//! ([`ChartFeed::send`], what [`ChartView::refresh`] hands its scene), the scene slides from the picture it shows to
//! the new one over [`INTRO_S`], eased, asking a frame per step; then it rests on the new body's whole picture and asks
//! for none. A body of another shape wipes in afresh; Reduce Motion swaps at once. Drawn headless on a scripted clock
//! (`Offscreen`), so every step is the frame the layer would present.

use super::{
    ChartBody, ChartFeed, ChartScene, Mark, PlotColors, Tiling, UnitPlot, Unveil, INTRO_S,
};
use std::time::Instant;
use vulpine_gpui_surface::offscreen::Offscreen;
use vulpine_gpui_surface::{Gpu, Wake, FORMAT};

const SIZE: (u32, u32) = (240, 132);
/// A channel this far apart is another picture's pixel.
const FAR: u8 = 12;

fn palette() -> PlotColors {
    let rgb = PlotColors::rgb;
    PlotColors {
        ground: rgb(0x0b0d12),
        grid: rgb(0x262a33),
        ink: rgb(0xeef1f6),
        quiet: rgb(0x8a909c),
        cool: rgb(0x6aa8ff),
        mild: rgb(0x5ee0ac),
        warm: rgb(0xff7468),
        empty: rgb(0x1c1f26),
        heat: rgb(0xff9a3c),
        mark: rgb(0xff9a3c),
        series: [
            rgb(0xff9a3c),
            rgb(0x6aa8ff),
            rgb(0x5ee0ac),
            rgb(0xc4c8cf),
            rgb(0x8a909c),
            rgb(0x3a3d43),
        ],
    }
}

fn plot(mark: Mark, tops: &[f32]) -> ChartBody {
    ChartBody::Plot(UnitPlot {
        mark,
        count: tops.len(),
        tops: tops.to_vec(),
        floors: vec![0.0; tops.len()],
        stacked: false,
        highlight: None,
        forecast: None,
        threshold: None,
        band: None,
        ticks: vec![0.0, 0.5, 1.0],
    })
}

const OLD: [f32; 5] = [0.2, 0.55, 0.3, 0.45, 0.25];
const NEW: [f32; 5] = [0.85, 0.3, 0.9, 0.6, 0.7];

/// A scene of `chart` moving as `motion` says, fed through the handle it hands back, on its own target.
fn fed(gpu: &Gpu, chart: ChartBody, motion: Unveil) -> (ChartScene, ChartFeed, Offscreen) {
    let feed = ChartFeed::default();
    let scene = ChartScene::new(gpu, FORMAT, chart, palette(), Tiling::default(), motion)
        .fed_by(feed.clone());
    (scene, feed, Offscreen::new(gpu, SIZE))
}

/// One frame of `scene` at `now`: the scene's answer and the pixels.
fn frame(gpu: &Gpu, scene: &mut ChartScene, target: &Offscreen, now: f64) -> (Wake, Vec<u8>) {
    let wake = target.draw(gpu, scene, now, 1.0);
    (wake, target.read_rgba(gpu))
}

/// `chart`'s whole picture, drawn at rest by a scene of its own.
fn whole(gpu: &Gpu, chart: ChartBody) -> Vec<u8> {
    let (mut scene, _, target) = fed(gpu, chart, Unveil::Still);
    frame(gpu, &mut scene, &target, 0.0).1
}

/// A picture's pixels, RGBA.
fn px(rgba: &[u8]) -> &[[u8; 4]] {
    rgba.as_chunks::<4>().0
}

fn off(a: &[u8; 4], b: &[u8; 4]) -> u8 {
    a.iter()
        .zip(b)
        .take(3)
        .map(|(x, y)| x.abs_diff(*y))
        .max()
        .unwrap_or(0)
}

/// The largest channel difference between two pictures.
fn worst(a: &[u8], b: &[u8]) -> u8 {
    px(a)
        .iter()
        .zip(px(b))
        .map(|(x, y)| off(x, y))
        .max()
        .unwrap_or(0)
}

/// Where the old and the new whole pictures differ: how many pixels, and how many of the shot's are near the old,
/// near the new.
fn mix(shot: &[u8], old: &[u8], new: &[u8]) -> (u32, u32, u32) {
    let (mut differ, mut near_old, mut near_new) = (0, 0, 0);
    for ((s, o), n) in px(shot).iter().zip(px(old)).zip(px(new)) {
        if off(o, n) <= FAR {
            continue;
        }
        differ += 1;
        near_old += u32::from(off(s, o) <= FAR);
        near_new += u32::from(off(s, n) <= FAR);
    }
    (differ, near_old, near_new)
}

#[test]
fn a_refreshed_bar_or_line_chart_moves_once_from_the_old_values_to_the_new_then_rests() {
    let gpu = Gpu::headless().expect("a Metal device");
    for mark in [Mark::Bar, Mark::Line] {
        let (old, new) = (plot(mark, &OLD), plot(mark, &NEW));
        let (old_whole, new_whole) = (whole(&gpu, old.clone()), whole(&gpu, new.clone()));
        let (mut scene, feed, target) = fed(&gpu, old.clone(), Unveil::Intro);
        assert_eq!(
            frame(&gpu, &mut scene, &target, 0.0).0,
            Wake::Frame,
            "{mark:?}: it wipes in"
        );
        let (rest, at_rest) = frame(&gpu, &mut scene, &target, INTRO_S);
        assert_eq!(rest, Wake::Idle, "{mark:?}: then rests");
        assert!(
            worst(&at_rest, &old_whole) <= 2,
            "{mark:?}: at rest the old body's whole picture"
        );

        feed.send(new.clone());
        let (first, shown) = frame(&gpu, &mut scene, &target, 10.0);
        assert_eq!(first, Wake::Frame, "{mark:?}: a refresh asks for frames");
        assert!(
            worst(&shown, &old_whole) <= 2,
            "{mark:?}: the move starts from what was shown, no jump"
        );

        let (mid, at_mid) = frame(&gpu, &mut scene, &target, 10.0 + INTRO_S / 2.0);
        assert_eq!(mid, Wake::Frame, "{mark:?}: still moving half way");
        let (differ, near_old, near_new) = mix(&at_mid, &old_whole, &new_whole);
        assert!(differ > 500, "{mark:?}: the bodies differ ({differ} px)");
        assert!(
            near_new < differ * 4 / 5 && near_old < differ * 4 / 5,
            "{mark:?}: half way it is neither the old picture nor a snap to the new: {differ} px differ, \
             {near_old} near the old, {near_new} near the new"
        );

        let (end, at_end) = frame(&gpu, &mut scene, &target, 10.0 + INTRO_S);
        assert_eq!(end, Wake::Idle, "{mark:?}: it rests after one move");
        assert!(
            worst(&at_end, &new_whole) <= 2,
            "{mark:?}: at rest the new body's whole picture"
        );
        let (again, _) = frame(&gpu, &mut scene, &target, 60.0);
        assert_eq!(again, Wake::Idle, "{mark:?}: never again, never a loop");
    }
}

#[test]
fn another_shape_wipes_in_afresh_and_reduce_motion_swaps_at_once() {
    let gpu = Gpu::headless().expect("a Metal device");
    let (old, fewer) = (plot(Mark::Bar, &OLD), plot(Mark::Bar, &NEW[..4]));
    let fewer_whole = whole(&gpu, fewer.clone());
    let (mut scene, feed, target) = fed(&gpu, old.clone(), Unveil::Intro);
    frame(&gpu, &mut scene, &target, 0.0);
    frame(&gpu, &mut scene, &target, INTRO_S);
    feed.send(fewer.clone());
    let (wake, start) = frame(&gpu, &mut scene, &target, 10.0);
    assert_eq!(wake, Wake::Frame);
    let (differ, _, near) = mix(&start, &whole(&gpu, old), &fewer_whole);
    assert!(
        near < differ / 2,
        "four bars wipe in from the start: {near} of {differ} px drawn"
    );
    let (rest, end) = frame(&gpu, &mut scene, &target, 10.0 + INTRO_S);
    assert_eq!(rest, Wake::Idle);
    assert!(worst(&end, &fewer_whole) <= 2);

    let new = plot(Mark::Line, &NEW);
    let (mut still, feed, target) = fed(&gpu, plot(Mark::Line, &OLD), Unveil::Still);
    assert_eq!(frame(&gpu, &mut still, &target, 0.0).0, Wake::Idle);
    feed.send(new.clone());
    let (wake, swapped) = frame(&gpu, &mut still, &target, 1.0);
    assert_eq!(wake, Wake::Idle, "Reduce Motion: one frame");
    assert!(
        worst(&swapped, &whole(&gpu, new)) <= 2,
        "the new picture at once"
    );
}

#[test]
fn the_feed_says_when_the_scene_took_a_body_the_frame_its_move_starts_in() {
    // A host's words beside the picture start their move on this, so they end with the picture.
    let gpu = Gpu::headless().expect("a Metal device");
    let (mut scene, feed, target) = fed(&gpu, plot(Mark::Bar, &OLD), Unveil::Intro);
    frame(&gpu, &mut scene, &target, 0.0);
    frame(&gpu, &mut scene, &target, INTRO_S);
    assert_eq!(feed.taken_at(), None, "nothing sent yet");
    feed.send(plot(Mark::Bar, &NEW));
    assert_eq!(feed.taken_at(), None, "sent, not drawn yet");
    let before = Instant::now();
    let (wake, _) = frame(&gpu, &mut scene, &target, 10.0);
    let after = Instant::now();
    assert_eq!(wake, Wake::Frame, "the move starts in this frame");
    let taken = feed.taken_at().expect("taken in that frame");
    assert!(before <= taken && taken <= after);
    let (rest, _) = frame(&gpu, &mut scene, &target, 10.0 + INTRO_S);
    assert_eq!(
        rest,
        Wake::Idle,
        "the move ends INTRO_S after the frame it was taken in"
    );
    assert_eq!(
        feed.taken_at(),
        Some(taken),
        "a frame with nothing new keeps it"
    );
}
