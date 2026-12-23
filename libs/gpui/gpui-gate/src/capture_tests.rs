//! The capture kit's timeline, reel and stills, with no GPU (a fake source answers the shots).

use std::path::PathBuf;

use image::{Rgba, RgbaImage};
use serde_json::Value;

use super::*;

fn scratch(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("capture-{name}-{}", std::process::id()))
}

/// A 2x shot whose red channel is its frame number and whose green is its level (x 100).
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn shot(step: &Step<'_>, size: (u32, u32)) -> Shot {
    let g = step.level.map_or(0, |l| (l * 100.).round() as u8);
    Shot {
        image: RgbaImage::from_pixel(size.0, size.1, Rgba([step.index as u8, g, 7, 255])),
        scale: 2,
    }
}

fn read(dir: &std::path::Path, index: usize) -> RgbaImage {
    decode_png(&std::fs::read(dir.join(format!("frame-{index:05}.png"))).expect("the frame"))
        .expect("png")
}

#[test]
fn a_timeline_counts_its_frames_and_rounds_seconds() {
    let timeline = Timeline::new(60)
        .frames("rest", 30, Track::Rest)
        .seconds("speak", 0.5, Track::Hold(0.4))
        .until("settle", 240, Track::Rest)
        .labeled("settling");
    assert_eq!(timeline.fps(), 60);
    assert!((timeline.dt() - 1. / 60.).abs() < 1e-9);
    assert_eq!(timeline.planned(), 30 + 30 + 240);
    let names: Vec<_> = timeline
        .segments()
        .iter()
        .map(|s| s.name.as_str())
        .collect();
    assert_eq!(names, ["rest", "speak", "settle"]);
    assert_eq!(timeline.segments()[2].label.as_deref(), Some("settling"));
    assert_eq!(timeline.segments()[2].length, Length::Until(240));
    assert_eq!(Timeline::new(0).fps(), 1);
}

#[test]
fn a_track_answers_a_level_per_frame() {
    assert_eq!(Track::Rest.level(3), None);
    assert_eq!(Track::Hold(0.25).level(9), Some(0.25));
    #[allow(clippy::cast_precision_loss)]
    let ramp = Track::curve(|n| (n % 2 == 0).then_some(n as f32));
    assert_eq!(
        (ramp.level(0), ramp.level(1), ramp.level(4)),
        (Some(0.), None, Some(4.))
    );
}

#[test]
fn a_reel_writes_one_numbered_png_a_frame_and_its_manifest() {
    let dir = scratch("reel");
    let mut reel = Reel::create(&dir, Options::default()).expect("the reel");
    let timeline = Timeline::new(30).frames("rest", 3, Track::Rest).frames(
        "speak",
        4,
        Track::curve(|n| Some(0.1 * (n + 1) as f32)),
    );
    let mut seen = Vec::new();
    reel.play(&timeline, |step| {
        seen.push((step.index, step.local, step.segment.to_string(), step.level));
        Ok(Some(shot(step, (8, 6))))
    })
    .expect("plays");
    assert_eq!(reel.frames(), 7);
    assert_eq!(seen[3], (3, 0, "speak".to_string(), Some(0.1)));
    assert_eq!(seen[6].0, 6);
    for i in 0..7 {
        let frame = read(&dir, i);
        assert_eq!(frame.dimensions(), (8, 6));
        #[allow(clippy::cast_possible_truncation)]
        let index = i as u8;
        assert_eq!(
            frame.get_pixel(0, 0).0[0],
            index,
            "frame {i} is the {i}th shot"
        );
    }
    assert_eq!(
        read(&dir, 4).get_pixel(1, 1).0[1],
        20,
        "the level reached the source"
    );
    assert!(!dir.join("frame-00007.png").exists());
    let manifest: Value = serde_json::from_str(
        &std::fs::read_to_string(reel.finish().expect("finishes")).expect("reads"),
    )
    .expect("json");
    assert_eq!(manifest["schema"], REEL_SCHEMA);
    assert_eq!(manifest["fps"], 30);
    assert_eq!(manifest["frames"], 7);
    assert_eq!(
        (manifest["width"].clone(), manifest["height"].clone()),
        (8.into(), 6.into())
    );
    assert_eq!(manifest["scale"], 2);
    assert_eq!(manifest["pattern"], "frame-%05d.png");
    assert_eq!(manifest["segments"][1]["first"], 3);
    assert_eq!(manifest["segments"][1]["frames"], 4);
    assert_eq!(manifest["frame_ms"].as_array().map(Vec::len), Some(3));
    let _ = std::fs::remove_dir_all(&dir);
}

/// What a process-wide motion switch is to a capture (the kit's fades' clock, `presence::hold_clock`, and
/// `land_at_once`): one value every test thread in the binary shares. Only [`two_reels_side_by_side_never_film_each_others_clock`]
/// touches it.
static PINNED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// How many times a reel pinned [`PINNED`], so a frame can wait for the other reel to pin its own.
static PINS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Two capture tests in one process once ran side by side and one filmed the other's clock (a mid-pass still
/// caught the wrong part). Here two reels, each pinning the shared clock to its own frame's moment and
/// drawing what the clock says, play on two threads at once; each frame waits (up to 20 ms) for the other reel to pin,
/// so without a lock the wrong frame is filmed every time, and with the reel holding the capture lock while it records
/// the other reel waits its turn and every frame is its own.
#[test]
fn two_reels_side_by_side_never_film_each_others_clock() {
    use std::sync::atomic::Ordering::SeqCst;
    use std::sync::{Arc, Barrier};
    use std::time::{Duration, Instant};

    let start = Arc::new(Barrier::new(2));
    let film = |who: u64, start: Arc<Barrier>| {
        std::thread::spawn(move || {
            let dir = scratch(&format!("lock-{who}"));
            start.wait();
            let mut reel = Reel::create(&dir, Options::default()).expect("the reel");
            let timeline = Timeline::new(60).frames("pinned", 10, Track::Rest);
            let mut wrong = Vec::new();
            reel.play(&timeline, |step| {
                let mine = who * 100 + step.index as u64;
                PINNED.store(mine, SeqCst);
                let pins = PINS.fetch_add(1, SeqCst) + 1;
                let until = Instant::now() + Duration::from_millis(20);
                while PINS.load(SeqCst) == pins && Instant::now() < until {
                    std::thread::yield_now();
                }
                let drawn = PINNED.load(SeqCst);
                if drawn != mine {
                    wrong.push((step.index, drawn));
                }
                #[allow(clippy::cast_possible_truncation)]
                let red = drawn as u8;
                Ok(Some(Shot {
                    image: RgbaImage::from_pixel(4, 4, Rgba([red, 0, 0, 255])),
                    scale: 2,
                }))
            })
            .expect("plays");
            reel.finish().expect("finishes");
            let _ = std::fs::remove_dir_all(&dir);
            wrong
        })
    };
    let a = film(1, start.clone());
    let b = film(2, start);
    let (a, b) = (a.join().expect("reel 1"), b.join().expect("reel 2"));
    assert!(
        a.is_empty() && b.is_empty(),
        "a reel filmed the other's clock: reel 1 {a:?}, reel 2 {b:?}"
    );
}

#[test]
fn a_reel_empties_its_folder_first() {
    let dir = scratch("empties");
    std::fs::create_dir_all(&dir).expect("made");
    std::fs::write(dir.join("frame-00099.png"), b"an old take").expect("writes");
    let reel = Reel::create(&dir, Options::default()).expect("the reel");
    assert!(!dir.join("frame-00099.png").exists());
    assert_eq!(reel.frames(), 0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_until_segment_ends_when_the_drive_is_done_and_a_fixed_one_may_not() {
    let dir = scratch("until");
    let mut reel = Reel::create(&dir, Options::default()).expect("the reel");
    let timeline =
        Timeline::new(60)
            .until("settle", 100, Track::Rest)
            .frames("after", 2, Track::Rest);
    reel.play(&timeline, |step| {
        Ok((step.segment != "settle" || step.local < 5).then(|| shot(step, (4, 4))))
    })
    .expect("plays");
    assert_eq!(reel.written("settle"), Some(5));
    assert_eq!(reel.written("after"), Some(2));
    assert_eq!(reel.segments()[1].first, 5);
    assert_eq!(reel.frames(), 7);

    let capped = Timeline::new(60).until("never rests", 3, Track::Rest);
    reel.play(&capped, |step| Ok(Some(shot(step, (4, 4)))))
        .expect("plays");
    assert_eq!(
        reel.written("never rests"),
        Some(3),
        "an until segment stops at its cap"
    );

    let fixed = Timeline::new(60).frames("fixed", 3, Track::Rest);
    let refused = reel.play(&fixed, |step| {
        Ok((step.local < 1).then(|| shot(step, (4, 4))))
    });
    assert!(refused.expect_err("refused").contains("a fixed segment"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_reel_refuses_a_second_rate_and_a_size_change_without_a_canvas() {
    let dir = scratch("refuses");
    let mut reel = Reel::create(&dir, Options::default()).expect("the reel");
    reel.play(&Timeline::new(60).frames("a", 1, Track::Rest), |s| {
        Ok(Some(shot(s, (4, 4))))
    })
    .expect("plays");
    let rate = reel.play(&Timeline::new(30).frames("b", 1, Track::Rest), |s| {
        Ok(Some(shot(s, (4, 4))))
    });
    assert!(rate.expect_err("refused").contains("30 fps"));
    let size = reel.play(&Timeline::new(60).frames("c", 1, Track::Rest), |s| {
        Ok(Some(shot(s, (6, 4))))
    });
    assert!(size.expect_err("refused").contains("canvas"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_steps_clock_runs_across_segments() {
    let dir = scratch("clock");
    let mut reel = Reel::create(&dir, Options::default()).expect("the reel");
    let mut clocks = Vec::new();
    let timeline = Timeline::new(50)
        .frames("a", 2, Track::Rest)
        .frames("b", 2, Track::Rest);
    reel.play(&timeline, |step| {
        clocks.push((step.clock, step.t));
        Ok(Some(shot(step, (2, 2))))
    })
    .expect("plays");
    let want = [(0., 0.), (0.02, 0.02), (0.04, 0.), (0.06, 0.02)];
    for ((clock, t), (wc, wt)) in clocks.iter().zip(want) {
        assert!(
            (clock - wc).abs() < 1e-6 && (f64::from(*t) - wt).abs() < 1e-6,
            "{clocks:?}"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_1x_reel_halves_a_views_2x_shot_and_centres_it_on_its_canvas() {
    let dir = scratch("one-x");
    let options = Options {
        scale: Scale::X1,
        canvas: Some((10, 8)),
        ..Options::default()
    };
    let mut reel = Reel::create(&dir, options).expect("the reel");
    let mut two_x = RgbaImage::from_pixel(8, 4, Rgba([200, 0, 0, 255]));
    two_x.put_pixel(0, 0, Rgba([0, 0, 0, 255]));
    reel.put(
        &Shot {
            image: two_x,
            scale: 2,
        },
        None,
    )
    .expect("puts");
    let frame = read(&dir, 0);
    assert_eq!(frame.dimensions(), (10, 8));
    assert_eq!(frame.get_pixel(0, 0).0, GROUND, "the canvas is the ground");
    // The 4 x 2 shot sits at (3, 3); its first pixel is the mean of a block with one black pixel.
    assert_eq!(frame.get_pixel(3, 3).0, [150, 0, 0, 255]);
    assert_eq!(frame.get_pixel(6, 4).0, [200, 0, 0, 255]);
    assert_eq!(frame.get_pixel(7, 4).0, GROUND);
    let options = Options {
        scale: Scale::X2,
        ..Options::default()
    };
    let mut two = Reel::create(scratch("one-x-up"), options).expect("the reel");
    let refused = two.put(
        &Shot {
            image: RgbaImage::new(2, 2),
            scale: 1,
        },
        None,
    );
    assert!(refused
        .expect_err("refused")
        .contains("a 1x shot on a 2x reel"));
    let _ = std::fs::remove_dir_all(two.dir());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_label_overlay_stamps_the_segments_words_only_when_asked() {
    for labels in [false, true] {
        let dir = scratch(&format!("labels-{labels}"));
        let options = Options {
            labels,
            ..Options::default()
        };
        let mut reel = Reel::create(&dir, options).expect("the reel");
        let timeline = Timeline::new(60)
            .frames("halo", 1, Track::Rest)
            .labeled("today");
        reel.play(&timeline, |_| {
            Ok(Some(Shot {
                image: RgbaImage::from_pixel(200, 80, Rgba([100, 100, 100, 255])),
                scale: 2,
            }))
        })
        .expect("plays");
        let frame = read(&dir, 0);
        let inked = frame.pixels().filter(|p| p.0 == INK).count();
        let plated = frame.pixels().filter(|p| p.0 == [25, 25, 25, 255]).count();
        if labels {
            assert!(
                inked > 40 && plated > 100,
                "labeled: {inked} inked, {plated} plated"
            );
        } else {
            assert_eq!((inked, plated), (0, 0));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn stack_lays_cells_out_with_gaps_of_ground() {
    let a = RgbaImage::from_pixel(3, 2, Rgba([1, 1, 1, 255]));
    let b = RgbaImage::from_pixel(2, 4, Rgba([2, 2, 2, 255]));
    let row = stack(&[a.clone(), b.clone()], true, 1, [9, 9, 9, 255]);
    assert_eq!(row.dimensions(), (6, 4));
    assert_eq!(row.get_pixel(3, 0).0, [9, 9, 9, 255], "the gap");
    assert_eq!(
        row.get_pixel(0, 3).0,
        [9, 9, 9, 255],
        "under the shorter cell"
    );
    assert_eq!(row.get_pixel(4, 3).0, [2, 2, 2, 255]);
    let column = stack(&[a, b], false, 2, [9, 9, 9, 255]);
    assert_eq!(column.dimensions(), (3, 8));
    assert_eq!(column.get_pixel(0, 4).0, [2, 2, 2, 255]);
}

#[test]
fn side_by_side_labels_each_panel_at_its_own_corner() {
    let today = RgbaImage::from_pixel(80, 40, Rgba([0, 0, 0, 255]));
    let new = RgbaImage::from_pixel(80, 40, Rgba([0, 0, 0, 255]));
    let style = LabelStyle {
        inset: 4,
        dot: 2,
        ink: [255, 0, 0, 255],
    };
    let pair = side_by_side(
        &[("today", &today), ("new", &new)],
        10,
        [5, 5, 5, 255],
        style,
    );
    assert_eq!(pair.dimensions(), (170, 40));
    let inked = |x0: u32, x1: u32| {
        (x0..x1)
            .flat_map(|x| (0..40).map(move |y| (x, y)))
            .filter(|&(x, y)| pair.get_pixel(x, y).0 == style.ink)
            .count()
    };
    assert!(
        inked(0, 60) > 0 && inked(70, 130) > 0,
        "both panels are labeled"
    );
    assert_eq!(inked(80, 90), 0, "nothing in the gap");
    // The T of TODAY: its top bar starts at the inset.
    assert_eq!(pair.get_pixel(4, 4).0, style.ink);
    assert_eq!(pair.get_pixel(3, 4).0, [0, 0, 0, 255]);
    // The N of NEW starts at the second panel's inset.
    assert_eq!(pair.get_pixel(94, 4).0, style.ink);
}

#[test]
fn stamp_is_glw1s_dot_font_and_cuts_at_the_edge() {
    let mut image = RgbaImage::from_pixel(20, 12, Rgba([0, 0, 0, 255]));
    stamp(&mut image, 1, 1, "i", 2, [255, 255, 255, 255]);
    // I's first row is .###. : dots 1 to 3, each 1 px at a 2 px pitch.
    let row: Vec<bool> = (0..11).map(|x| image.get_pixel(x, 1).0[0] == 255).collect();
    assert_eq!(
        row,
        [false, false, false, true, false, true, false, true, false, false, false]
    );
    stamp(&mut image, 18, 10, "WWW", 3, [255, 255, 255, 255]);
    assert_eq!(stamp_width("ab", 3), (2 * 6 - 1) * 3);
}

#[test]
fn over_ground_composites_premultiplied_pixels() {
    let out = over_ground(
        &[0, 0, 0, 0, 255, 0, 0, 255, 64, 0, 0, 128],
        [10, 20, 30, 255],
    );
    assert_eq!(out, [10, 20, 30, 255, 255, 0, 0, 255, 68, 9, 14, 255]);
}

#[test]
fn downscale_averages_blocks_and_percentile_takes_the_nearest_rank() {
    let mut image = RgbaImage::from_pixel(4, 2, Rgba([10, 20, 30, 255]));
    image.put_pixel(2, 0, Rgba([50, 20, 30, 255]));
    let half = downscale(&image, 2);
    assert_eq!(half.dimensions(), (2, 1));
    assert_eq!(half.get_pixel(0, 0).0, [10, 20, 30, 255]);
    assert_eq!(half.get_pixel(1, 0).0, [20, 20, 30, 255]);
    assert_eq!(percentile(&mut [], 0.5), 0.);
    assert_eq!(percentile(&mut [3., 1., 2.], 0.5), 2.);
    assert_eq!(percentile(&mut [3., 1., 2.], 1.), 3.);
}

#[test]
fn save_png_writes_the_folder_and_the_file() {
    let dir = scratch("save");
    let path = save_png(&dir.join("deep"), "still.png", &RgbaImage::new(3, 3)).expect("saves");
    assert_eq!(
        decode_png(&std::fs::read(path).expect("reads"))
            .expect("png")
            .dimensions(),
        (3, 3)
    );
    let _ = std::fs::remove_dir_all(&dir);
}

// ------------------------------------------------------------------------------------------------ a scene (Metal)

/// A scene that floods its frame: red the level the drive set, green a tenth of its clock, alpha `alpha`.
#[cfg(all(feature = "scene", target_os = "macos"))]
struct Flood {
    level: f64,
    alpha: f64,
}

#[cfg(all(feature = "scene", target_os = "macos"))]
impl vulpine_gpui_surface::Scene3d for Flood {
    fn draw(&mut self, frame: &mut vulpine_gpui_surface::Frame<'_>) -> vulpine_gpui_surface::Wake {
        use vulpine_gpui_surface::wgpu;
        let a = self.alpha;
        let color = wgpu::Color {
            r: self.level * a,
            g: frame.now / 10. * a,
            b: 0.,
            a,
        };
        let _ = frame
            .encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("flood"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: frame.target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(color),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
        vulpine_gpui_surface::Wake::Frame
    }
}

#[cfg(all(feature = "scene", target_os = "macos"))]
#[test]
fn a_scene_is_filmed_off_screen_at_the_reels_scale_on_the_steps_clock() {
    let gpu = vulpine_gpui_surface::Gpu::headless().expect("a Metal device");
    for (scale, px) in [(Scale::X1, (8, 6)), (Scale::X2, (16, 12))] {
        let dir = scratch(&format!("scene-{}", scale.factor()));
        let options = Options {
            scale,
            ..Options::default()
        };
        let mut reel = Reel::create(&dir, options).expect("the reel");
        let mut scene = Flood {
            level: 0.,
            alpha: 1.,
        };
        let timeline =
            Timeline::new(10)
                .frames("dark", 2, Track::Rest)
                .frames("lit", 2, Track::Hold(0.8));
        reel.record_scene(&gpu, &mut scene, (8, 6), &timeline, |scene, step| {
            scene.level = f64::from(step.level.unwrap_or(0.));
            Flow::Go
        })
        .expect("films the scene");
        assert_eq!(reel.frames(), 4);
        let frame = read(&dir, 3);
        assert_eq!(frame.dimensions(), px, "{scale:?}");
        let [r, g, _, a] = frame.get_pixel(1, 1).0;
        assert_eq!(a, 255);
        assert!(r.abs_diff(204) <= 1, "the level reached the scene: {r}");
        assert!(g.abs_diff(8) <= 1, "the clock at frame 3 is 0.3 s: {g}");
        assert_eq!(read(&dir, 0).get_pixel(0, 0).0[0], 0);
        let _ = std::fs::remove_dir_all(&dir);
    }
    // A transparent scene sits on the ground.
    let mut clear = Flood {
        level: 0.,
        alpha: 0.,
    };
    let still = scene_still(&gpu, &mut clear, (4, 4), 2, 0., GROUND).expect("a still");
    assert_eq!(still.dimensions(), (8, 8));
    assert_eq!(still.get_pixel(3, 3).0, GROUND);
}
