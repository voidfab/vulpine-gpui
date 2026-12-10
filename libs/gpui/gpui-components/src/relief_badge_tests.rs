//! The fox badge without a window: its face is the mark's (drawn inside the head only, each region in its fill),
//! plastic and Opal differ, the light turns the picture, and the view rests.

use super::*;

const N: usize = 96;

fn alpha(px: &[u8], x: usize, y: usize) -> u8 {
    px[(y * N + x) * 4 + 3]
}

#[test]
fn the_badge_is_the_marks_face() {
    let badge = Badge::new(N);
    let px = badge.pixels(Finish::Plastic, Light::default());
    assert_eq!(px.len(), N * N * 4);
    // The corners are outside the head; the middle of the face is inside.
    assert_eq!(alpha(&px, 1, 1), 0);
    assert_eq!(alpha(&px, N - 2, 1), 0);
    assert_eq!(alpha(&px, N / 2, N / 2), 255);
    // The visor's middle is lighter than the cheek beside the ear (a pale fill over the blue).
    let luma = |x: usize, y: usize| {
        let i = (y * N + x) * 4;
        u32::from(px[i]) + u32::from(px[i + 1]) + u32::from(px[i + 2])
    };
    assert!(luma(N / 2, N * 78 / 100) > luma(N * 22 / 100, N / 2));
    // The muzzle stands proud: the visor raises the height there.
    let form = badge.form();
    assert!(form.height[(N * 78 / 100) * N + N / 2] > 0.0);
}

#[test]
fn opal_and_plastic_differ_and_the_light_turns_the_picture() {
    let badge = Badge::new(N);
    let plastic = badge.pixels(Finish::Plastic, Light::default());
    assert_ne!(plastic, badge.pixels(Finish::Opal, Light::default()));
    let turned = badge.pixels(
        Finish::Plastic,
        Light::default().turned(std::f32::consts::PI),
    );
    assert_ne!(plastic, turned);
    // The outline does not move with the light.
    for (a, b) in plastic
        .as_chunks::<4>()
        .0
        .iter()
        .zip(turned.as_chunks::<4>().0)
    {
        assert_eq!(a[3], b[3]);
    }
    assert_eq!(Finish::from_key("opal"), Some(Finish::Opal));
}

/// The film (ignored, by name; feature `gate-capture`, vulpine-gpui-gate's capture kit): the badge's light turning once round, plastic
/// and Opal side by side on the window's dark ground, 2x (256 px a badge), 60 frames a second, into
/// the gate's output folder's `relief/turn`; and a frame's CPU cost (the matcap and the lookup).
#[cfg(all(target_os = "macos", feature = "gate-capture"))]
#[test]
#[ignore = "writes a film; run by name"]
fn relief_reel() {
    let out = vulpine_gpui_gate::gate::out_dir(std::path::Path::new("."), "relief").join("turn");
    std::fs::create_dir_all(&out).unwrap();
    let side = 256usize;
    let build = std::time::Instant::now();
    let badge = Badge::new(side);
    let built_ms = build.elapsed().as_secs_f64() * 1000.0;
    let (gap, ground) = (32usize, [0x0f_u8, 0x12, 0x16]);
    let (w, h) = (side * 2 + gap * 3, side + gap * 2);
    let frames = 240;
    let mut costs = Vec::new();
    for f in 0..frames {
        let t = f as f32 / frames as f32;
        let eased = t * t * (3.0 - 2.0 * t);
        let light = Light::default().turned(eased * std::f32::consts::TAU);
        let mut canvas = image::RgbaImage::from_pixel(
            w as u32,
            h as u32,
            image::Rgba([ground[0], ground[1], ground[2], 255]),
        );
        for (k, finish) in Finish::ALL.into_iter().enumerate() {
            let began = std::time::Instant::now();
            let px = badge.pixels(finish, light);
            costs.push(began.elapsed().as_secs_f64() * 1000.0);
            let x0 = gap + k * (side + gap);
            for (i, p) in px.as_chunks::<4>().0.iter().enumerate() {
                let (x, y) = (x0 + i % side, gap + i / side);
                let a = f32::from(p[3]) / 255.0;
                let dst = canvas.get_pixel_mut(x as u32, y as u32);
                // BGRA premultiplied over the ground
                for (c, s) in [(0usize, p[2]), (1, p[1]), (2, p[0])] {
                    dst.0[c] = (f32::from(s) + f32::from(dst.0[c]) * (1.0 - a))
                        .round()
                        .min(255.0) as u8;
                }
            }
        }
        canvas
            .save(out.join(format!("frame-{f:05}.png")))
            .expect("a frame");
    }
    costs.sort_by(f64::total_cmp);
    eprintln!(
        "relief cost: {{\"side\":{side},\"build_ms\":{built_ms:.2},\"frame_ms_p50\":{:.3},\"p95\":{:.3},\"frames\":{frames}}}",
        costs[costs.len() / 2],
        costs[costs.len() * 95 / 100]
    );
    eprintln!("relief: {}", out.display());
}

/// The full badge (44 ms at 256 px) is never built on the window's thread: the first draw shows a small still
/// at once, and the full badge arrives from the background.
#[test]
fn the_first_draw_builds_no_full_badge_on_the_windows_thread() {
    use gpui::AppContext;
    let before = full_builds_here();
    let kept: std::rc::Rc<std::cell::RefCell<Option<gpui::Entity<ReliefBadge>>>> =
        Default::default();
    let slot = kept.clone();
    let mut headless = crate::test_gate::headless();
    let window = headless
        .open("badge", 200.0, 200.0, move |_, cx| {
            let badge = cx.new(|_| ReliefBadge::new(128.0, 2.0));
            *slot.borrow_mut() = Some(badge.clone());
            badge
        })
        .expect("a headless window");
    assert_eq!(
        full_builds_here(),
        before,
        "the window's thread built a full badge for its first draw"
    );
    let badge = kept.borrow_mut().take().expect("the badge");
    let mut ready = false;
    for _ in 0..400 {
        headless.draw(window.into()).expect("a draw");
        ready = headless.app().update(|cx| badge.read(cx).ready());
        if ready {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(ready, "the full badge arrives from the background");
    assert_eq!(
        full_builds_here(),
        before,
        "and was built off the window's thread"
    );
}
