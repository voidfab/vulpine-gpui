//! The CRT pass drawn headless on a Metal device of its own (nothing on screen). A flat picture under the beam is the
//! lines `crate::crt`'s CPU twin draws at 160, 240 and 320, mask off and on; a sheet draws its scene once at a panel's
//! size and each screen in its place; a still screen answers its scene's wake and a broadcast sets a timer for its next
//! sync drop.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

use super::{uniforms, wake_for, CrtControl, CrtPass, Sheet, MAX_SCREENS, UNIFORM_VEC4S};
use crate::crt::{Beam, Classic, Feed, Screen, Tube, BURST_SECONDS, LINES};
use crate::passes::{wgpu, Frame, Gpu, Wake, FORMAT};
use vulpine_gpui_surface::offscreen::{render, Picture};

fn gpu() -> Gpu {
    Gpu::headless().expect("a Metal device")
}

/// What a scene was asked to draw: how often, and the size of its last frame.
#[derive(Default)]
struct Seen {
    draws: AtomicU64,
    size: Mutex<(u32, u32)>,
}

/// A scene that fills the target with one color (stored as written) and answers `wake`.
fn flat(color: [f64; 3], wake: Wake, seen: Arc<Seen>) -> impl FnMut(&mut Frame<'_>) -> Wake {
    move |f: &mut Frame<'_>| {
        seen.draws.fetch_add(1, Relaxed);
        *seen.size.lock().unwrap() = f.size;
        let _pass = f.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("flat"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: f.target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        r: color[0],
                        g: color[1],
                        b: color[2],
                        a: 1.0,
                    }),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        wake
    }
}

struct Drawn {
    pic: Picture,
    seen: Arc<Seen>,
    control: CrtControl,
}

fn draw(gpu: &Gpu, sheet: Option<Sheet>, color: [f64; 3], size: (u32, u32), now: f64) -> Drawn {
    let control = CrtControl::new(sheet);
    let seen = Arc::new(Seen::default());
    let mut pass = CrtPass::new(
        gpu,
        FORMAT,
        flat(color, Wake::Idle, seen.clone()),
        control.clone(),
    );
    let pic = render(gpu, &mut pass, size, 1.0, now).expect("drawn");
    Drawn { pic, seen, control }
}

/// A 0..1 value as an 8-bit unorm target stores it: the exact product rounded. In f32, 0.9 * 255 rounds up to 229.5
/// before `round` sees it and gives 230, where the GPU stores 229 (229.49999...).
fn byte(v: f32) -> u8 {
    (f64::from(v.clamp(0.0, 1.0)) * 255.0).round() as u8
}

/// The color as the 8-bit target stores it, back as 0..1.
fn stored(c: [f64; 3]) -> [f32; 3] {
    c.map(|v| f32::from(byte(v as f32)) / 255.0)
}

#[test]
fn a_flat_picture_under_the_beam_is_the_cpu_twins_lines() {
    let gpu = gpu();
    // 720 pixels down: 4.5, 3 and 2.25 pixels a line. At exactly two pixels a line (240 lines on 480) every pixel's
    // centre sits a quarter line from its line's centre, so a flat picture is evenly dimmed, the twin too, and no
    // column shows the lines this test is about.
    let size = (96, 720);
    let tone = [0.72, 0.55, 0.4];
    for lines in LINES {
        for mask in [false, true] {
            let beam = Beam::new(lines).mask(mask);
            let sheet = Sheet::one(Screen::tube(Tube::Beam(beam)));
            let d = draw(&gpu, Some(sheet), tone, size, 0.0);
            let mut wrong = Vec::new();
            // Away from the left and right edges, where the beam reaches off the picture into black.
            for y in 0..size.1 {
                for x in 24..size.0 - 24 {
                    let want = beam.flat(stored(tone), x, y, size).map(byte);
                    let got = d.pic.pixel(x, y);
                    if (0..3).any(|c| got[c].abs_diff(want[c]) > 2) {
                        wrong.push((x, y, got, want));
                    }
                }
            }
            assert!(
                wrong.is_empty(),
                "{lines} lines, mask {mask}: {} pixels off the twin, first {:?}",
                wrong.len(),
                wrong.first()
            );
            // The picture is lines: a column is not one flat value.
            let column: Vec<u8> = (0..size.1).map(|y| d.pic.pixel(40, y)[0]).collect();
            let (lo, hi) = (column.iter().min().unwrap(), column.iter().max().unwrap());
            assert!(hi - lo > 20, "{lines} lines: a column spans {lo}..{hi}");
            assert_eq!(d.control.counts().passes, 1);
        }
    }
}

#[test]
fn no_sheet_and_one_plain_screen_draw_the_scene_as_itself() {
    let gpu = gpu();
    let size = (48, 32);
    let tone = [0.3, 0.6, 0.9];
    for sheet in [None, Some(Sheet::one(Screen::PLAIN))] {
        let d = draw(&gpu, sheet, tone, size, 0.0);
        let want = stored(tone).map(byte);
        for (x, y) in [(0, 0), (20, 11), (47, 31)] {
            assert_eq!(&d.pic.pixel(x, y)[..3], &want);
        }
        assert_eq!(d.control.counts().plain, 1);
        assert_eq!(d.control.counts().passes, 0);
        assert_eq!(*d.seen.size.lock().unwrap(), size);
        assert_eq!(d.pic.wake, Wake::Idle);
    }
}

#[test]
fn a_sheet_draws_its_scene_once_at_a_panels_size_and_each_screen_in_place() {
    let gpu = gpu();
    let size = (400, 300);
    let tone = [0.5, 0.5, 0.5];
    let ground = [0.0, 0.0, 0.2];
    let sheet = Sheet::grid(
        2,
        [
            Screen::PLAIN,
            Screen::tube(Tube::Classic(Classic::DEFAULT)),
            Screen::tube(Tube::Beam(Beam::new(160))),
        ],
    )
    .ground(ground);
    let layout = sheet.layout(size, 1.0);
    assert_eq!(layout.pitch, (200, 150));
    assert_eq!(layout.gap, 8);
    assert_eq!(layout.panel, (192, 142));
    let d = draw(&gpu, Some(sheet.clone()), tone, size, 0.0);
    assert_eq!(
        d.seen.draws.load(Relaxed),
        1,
        "one scene draw for the sheet"
    );
    assert_eq!(*d.seen.size.lock().unwrap(), layout.panel);
    let grey = stored(tone).map(byte);
    let between = ground.map(byte);
    // The plain panel is the scene's own pixels from its first to its last.
    let [x, y, w, h] = sheet.panel_rect(0, size, 1.0).map(|v| v as u32);
    assert_eq!((x, y, w, h), (4, 4, 192, 142));
    for (px, py) in [(x, y), (x + w - 1, y + h - 1), (x + 90, y + 70)] {
        assert_eq!(&d.pic.pixel(px, py)[..3], &grey, "({px}, {py})");
    }
    // The gaps, and the fourth place (no screen), are the ground.
    for (px, py) in [(0, 0), (199, 70), (100, 149), (300, 220), (399, 299)] {
        assert_eq!(&d.pic.pixel(px, py)[..3], &between, "({px}, {py})");
    }
    // The classic panel has scanlines (rows differ) and the beam panel has lines.
    for index in [1, 2] {
        let [x, y, _, h] = sheet.panel_rect(index, size, 1.0).map(|v| v as u32);
        let column: Vec<u8> = (y + 20..y + h - 20)
            .map(|py| d.pic.pixel(x + 96, py)[1])
            .collect();
        let (lo, hi) = (column.iter().min().unwrap(), column.iter().max().unwrap());
        assert!(hi - lo > 8, "panel {index}: a column spans {lo}..{hi}");
    }
}

#[test]
fn a_still_screen_rests_with_its_scene_and_a_broadcast_waits_for_its_next_drop() {
    let gpu = gpu();
    let size = (64, 48);
    let tone = [0.4, 0.4, 0.4];
    // Still screens: the beam, the classic tube and a tape answer what the scene answers.
    for screen in [
        Screen::tube(Tube::Beam(Beam::new(240).mask(true))),
        Screen::tube(Tube::Classic(Classic::DEFAULT)),
        Screen::PLAIN.feed(Feed::VHS),
    ] {
        let d = draw(&gpu, Some(Sheet::one(screen)), tone, size, 3.0);
        assert_eq!(d.pic.wake, Wake::Idle, "{screen:?}");
    }
    // A broadcast between drops sets a timer for the next one and draws no burst.
    let feed = Feed::BROADCAST;
    let sheet = Sheet::one(Screen::PLAIN.feed(feed));
    let start = feed.next_burst(1.0).unwrap();
    let quiet = start - 0.01;
    assert!(feed.burst_at(quiet).is_none());
    let d = draw(&gpu, Some(sheet.clone()), tone, size, quiet);
    assert_eq!(d.pic.wake, Wake::At(start));
    assert_eq!(d.control.counts().bursts, 0);
    // In a drop it asks for frames, and the picture differs from the quiet one.
    let mid = start + BURST_SECONDS / 2.0;
    let b = draw(&gpu, Some(sheet.clone()), tone, size, mid);
    assert_eq!(b.pic.wake, Wake::Frame);
    assert_eq!(b.control.counts().bursts, 1);
    assert_ne!(b.pic.rgba, d.pic.rgba, "the drop shows");
    // Two quiet frames are the same picture: the static holds still between drops.
    let again = draw(&gpu, Some(sheet.clone()), tone, size, quiet - 0.05);
    assert_eq!(again.pic.rgba, d.pic.rgba);
    // Under Reduce Motion no drop plays and no timer is set.
    let control = CrtControl::new(Some(sheet));
    control.set_reduce_motion(true);
    let mut pass = CrtPass::new(
        &gpu,
        FORMAT,
        flat(tone, Wake::Idle, Arc::new(Seen::default())),
        control.clone(),
    );
    let still = render(&gpu, &mut pass, size, 1.0, mid).expect("drawn");
    assert_eq!(still.wake, Wake::Idle);
    assert_eq!(still.rgba, d.pic.rgba);
    assert_eq!(control.counts().bursts, 0);
}

#[test]
fn the_pass_never_answers_later_than_its_scene() {
    assert_eq!(wake_for(Wake::Frame, false, Some(9.0)), Wake::Frame);
    assert_eq!(wake_for(Wake::Idle, false, None), Wake::Idle);
    assert_eq!(wake_for(Wake::Idle, false, Some(9.0)), Wake::At(9.0));
    assert_eq!(wake_for(Wake::At(4.0), false, Some(9.0)), Wake::At(4.0));
    assert_eq!(wake_for(Wake::At(12.0), false, Some(9.0)), Wake::At(9.0));
    assert_eq!(wake_for(Wake::At(12.0), false, None), Wake::At(12.0));
    assert_eq!(wake_for(Wake::Idle, true, None), Wake::Frame);
}

#[test]
fn the_uniform_block_carries_every_screen_in_range() {
    let wild = Beam {
        lines: 1e9,
        ..Beam::new(160)
    };
    let screens = [
        Screen::tube(Tube::Beam(wild)),
        Screen::tube(Tube::Classic(Classic {
            scanlines: 9.0,
            curvature: -1.0,
            aberration: 99.0,
            vignette: 2.0,
            glow: 7.0,
        })),
        Screen::PLAIN.feed(Feed::TAPED_BROADCAST),
    ];
    let sheet = Sheet::grid(3, screens.into_iter().cycle().take(20));
    assert_eq!(sheet.screens.len(), MAX_SCREENS, "eight at most");
    let u = uniforms(&sheet, (1200, 800), 2.0, None);
    assert_eq!(u.len(), UNIFORM_VEC4S);
    assert_eq!(u[1], [3.0, 8.0, 16.0, 2.0], "columns, screens, gap, scale");
    assert_eq!(u[3], [0.0; 4], "no burst");
    assert_eq!(u[5][0], 2.0);
    assert_eq!(u[5][1], crate::crt::LINES_MAX);
    assert_eq!(u[10][0], 1.0);
    assert_eq!(u[12], [1.0, 0.0, 8.0, 1.0], "the classic tube, clamped");
    assert_eq!(u[13][0], 1.0);
    assert_eq!(u[15][0], 0.0, "plain under a feed");
    assert_eq!(&u[18][1..3], &[1.0, 1.0], "tape and sync");
    assert!(u.iter().flatten().all(|v| v.is_finite()));
}
