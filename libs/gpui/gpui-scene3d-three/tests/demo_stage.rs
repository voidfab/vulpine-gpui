//! The stage on a real device: every part draws lit pixels with no validation error, a frame is a function of its time,
//! and each part's cost per frame is printed. Ignored: it needs Metal, so a build host runs it by name. It reads no
//! environment and writes no file: the stills and the film are the showcase's.
#![cfg(all(target_os = "macos", feature = "three", feature = "demo"))]

use std::time::Instant;

use vulpine_gpui_scene3d_three::demo::beat::{Tempo, BPM};
use vulpine_gpui_scene3d_three::demo::stage::Stage;
use vulpine_gpui_scene3d_three::demo::timeline::{self, SPANS};
use vulpine_gpui_surface::surface3d::{wgpu, Gpu};

const SIZE: (u32, u32) = (1280, 720);

fn lit(pixels: &[u8]) -> usize {
    pixels
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| u32::from(p[0]) + u32::from(p[1]) + u32::from(p[2]) > 96)
        .count()
}

#[test]
#[ignore = "needs a Metal device; run by name"]
fn every_part_draws_and_a_frame_is_a_function_of_its_time() {
    let gpu = Gpu::headless().expect("a Metal device");
    let scope = gpu.device.push_error_scope(wgpu::ErrorFilter::Validation);
    let built = Instant::now();
    let mut stage = Stage::new(&gpu);
    let clock = Tempo::new(BPM);
    let mut dark = Vec::new();
    for span in SPANS {
        let start = clock.bar_start(span.first_bar);
        let length = clock.bar_start(span.bars);
        let first = Instant::now();
        stage.render(&timeline::cue(start + 0.3), SIZE);
        let _ = stage.pixels();
        let first_ms = first.elapsed().as_secs_f64() * 1000.0;
        for along in [0.12, 0.5, 0.86] {
            let t = start + length * along;
            stage.render(&timeline::cue(t), SIZE);
            let (width, height, pixels) = stage.pixels().expect("the canvas reads back");
            assert_eq!((width, height), SIZE);
            let count = lit(&pixels);
            if count <= 2000 {
                dark.push(format!(
                    "{:?} at {along}: only {count} lit pixels",
                    span.part
                ));
            }
        }
        // the cost: sixty frames across the part, then one readback so the queue is drained
        let frames = 60;
        let timed = Instant::now();
        for frame in 0..frames {
            let t = start + length * (0.05 + 0.9 * f64::from(frame) / f64::from(frames));
            stage.render(&timeline::cue(t), SIZE);
        }
        let _ = stage.pixels();
        let ms = timed.elapsed().as_secs_f64() * 1000.0 / f64::from(frames);
        println!(
            "demo-cost {} {ms:.2} ms/frame (first frame {first_ms:.0} ms)",
            span.part.word()
        );
    }
    println!(
        "demo-built in {:.0} ms",
        built.elapsed().as_secs_f64() * 1000.0
    );
    let error = pollster::block_on(scope.pop()).map(|e| e.to_string());
    assert_eq!(error, None, "no validation error");
    assert!(dark.is_empty(), "{dark:#?}");
    // the same time is the same picture, whatever was drawn between
    let at = clock.bar_start(30) + 0.777;
    stage.render(&timeline::cue(at), SIZE);
    let (_, _, a) = stage.pixels().expect("the canvas reads back");
    stage.render(&timeline::cue(at + 40.0), SIZE);
    stage.render(&timeline::cue(at), SIZE);
    let (_, _, b) = stage.pixels().expect("the canvas reads back");
    assert!(a == b, "a frame is a function of its time");
    // the fades: black at both ends
    stage.render(&timeline::cue(0.0), SIZE);
    let (_, _, black) = stage.pixels().expect("the canvas reads back");
    assert_eq!(lit(&black), 0, "the first frame is black");
    stage.render(&timeline::cue(timeline::duration_s()), SIZE);
    let (_, _, black) = stage.pixels().expect("the canvas reads back");
    assert_eq!(lit(&black), 0, "the last frame is black");
}
