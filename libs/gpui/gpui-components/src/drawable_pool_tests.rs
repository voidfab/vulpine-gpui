use super::*;

const MIB: u64 = 1 << 20;
/// The Halo's drawable on a 3456 x 2234 px panel at 8 bytes a pixel.
const HALO: u64 = 3456 * 2234 * 8;

fn quiet(window: u64) -> Observation {
    Observation {
        window,
        quiet: true,
        inert: false,
        drawable_bytes: HALO,
    }
}

fn busy(window: u64) -> Observation {
    Observation {
        window,
        quiet: false,
        inert: false,
        drawable_bytes: HALO,
    }
}

fn inert(window: u64) -> Observation {
    Observation {
        window,
        quiet: false,
        inert: true,
        drawable_bytes: 0,
    }
}

#[test]
fn a_window_quiet_for_the_ticks_is_trimmed_once() {
    let mut release = IdleRelease::new(2);
    assert!(release.step(&[quiet(7)], None).is_empty());
    assert_eq!(release.step(&[quiet(7)], None), vec![7]);
    // still quiet: nothing more to give back
    assert!(release.step(&[quiet(7)], None).is_empty());
    assert!(release.step(&[quiet(7)], None).is_empty());
}

#[test]
fn drawing_again_rearms_the_window_and_restarts_its_count() {
    let mut release = IdleRelease::new(2);
    release.step(&[quiet(7)], None);
    assert_eq!(release.step(&[quiet(7)], None), vec![7]);
    assert!(release.step(&[busy(7)], None).is_empty());
    assert!(release.step(&[quiet(7)], None).is_empty());
    assert_eq!(release.step(&[quiet(7)], None), vec![7]);
}

#[test]
fn a_busy_tick_inside_the_stretch_starts_it_over() {
    let mut release = IdleRelease::new(3);
    release.step(&[quiet(1)], None);
    release.step(&[quiet(1)], None);
    assert!(release.step(&[busy(1)], None).is_empty());
    assert!(release.step(&[quiet(1)], None).is_empty());
    assert!(release.step(&[quiet(1)], None).is_empty());
    assert_eq!(release.step(&[quiet(1)], None), vec![1]);
}

#[test]
fn windows_are_counted_apart_and_a_gone_window_is_forgotten() {
    let mut release = IdleRelease::new(2);
    release.step(&[quiet(1), busy(2)], None);
    assert_eq!(release.step(&[quiet(1), quiet(2)], None), vec![1]);
    assert_eq!(release.step(&[quiet(2)], None), vec![2]);
    // window 1 closed and a new window reused its id: a fresh count
    assert!(release.step(&[quiet(1)], None).is_empty());
    assert_eq!(release.step(&[quiet(1)], None), vec![1]);
}

/// gpui-fast's `App::debug_state()` for one macOS window on the Metal link, the keys `observe` reads (gpui
/// window.rs `debug_state`, gpui_macos window.rs `debug_state` and `MetalFrames::debug_state`, tag vulpine-0.1.17-2).
fn state(
    attached: bool,
    paused: Option<bool>,
    dirty: bool,
    needs_present: bool,
) -> serde_json::Value {
    serde_json::json!({
        "windows": [{
            "id": 42,
            "frame": {"dirty": dirty, "needs_present": needs_present, "refreshing": false, "next_frame_callbacks": 0},
            "platform": {
                "window_number": 5150,
                "frame_source": {"kind": "CAMetalDisplayLink", "attached": attached, "paused": paused, "woken": false},
                "renderer": {"display_link_attached": attached},
            },
        }],
    })
}

#[test]
fn observe_reads_a_paused_link_with_nothing_to_draw_as_quiet() {
    assert_eq!(
        observe(&state(true, Some(true), false, false)),
        vec![Observation {
            drawable_bytes: 0,
            ..quiet(42)
        }]
    );
}

#[test]
fn observe_reads_a_running_link_or_pending_work_as_busy() {
    assert_eq!(
        observe(&state(true, Some(false), false, false)),
        vec![Observation {
            drawable_bytes: 0,
            ..busy(42)
        }]
    );
    assert_eq!(
        observe(&state(true, Some(true), true, false)),
        vec![Observation {
            drawable_bytes: 0,
            ..busy(42)
        }]
    );
    assert_eq!(
        observe(&state(true, Some(true), false, true)),
        vec![Observation {
            drawable_bytes: 0,
            ..busy(42)
        }]
    );
    // detached (hidden, or a synchronous draw in progress): no link to wait for
    assert_eq!(observe(&state(false, None, false, false)), vec![inert(42)]);
}

#[test]
fn observe_reads_an_unreadable_window_as_inert() {
    let mut moved = state(true, Some(true), false, false);
    moved["windows"][0]["platform"]["frame_source"]
        .as_object_mut()
        .unwrap()
        .remove("paused");
    assert_eq!(observe(&moved), vec![inert(42)]);
    let mut moved = state(true, Some(true), false, false);
    moved["windows"][0].as_object_mut().unwrap().remove("frame");
    assert_eq!(observe(&moved), vec![inert(42)]);
    assert!(observe(&serde_json::json!({"windows": "none"})).is_empty());
    // a window being updated is listed by id only
    let updating = serde_json::json!({"windows": [{"id": 3, "updating": true}]});
    assert_eq!(observe(&updating), vec![inert(3)]);
}

#[test]
fn a_burst_between_ticks_rearms_the_window_through_the_footprint() {
    let mut release = IdleRelease::new(2);
    release.step(&[quiet(7)], Some(400 * MIB));
    assert_eq!(release.step(&[quiet(7)], Some(400 * MIB)), vec![7]);
    // the trim lands: the footprint falls by four drawables
    assert!(release.step(&[quiet(7)], Some(160 * MIB)).is_empty());
    // a caption's burst drew between two ticks (still quiet at both): three drawables came back
    assert!(release.step(&[quiet(7)], Some(340 * MIB)).is_empty());
    assert_eq!(release.step(&[quiet(7)], Some(340 * MIB)), vec![7]);
}

#[test]
fn footprint_noise_under_half_a_drawable_does_not_rearm() {
    let mut release = IdleRelease::new(1);
    assert_eq!(release.step(&[quiet(7)], Some(400 * MIB)), vec![7]);
    assert!(release.step(&[quiet(7)], Some(100 * MIB)).is_empty());
    assert!(release
        .step(&[quiet(7)], Some(100 * MIB + HALO / 2 - 1))
        .is_empty());
    assert!(release
        .step(&[quiet(7)], Some(100 * MIB + HALO / 4))
        .is_empty());
    assert_eq!(
        release.step(&[quiet(7)], Some(100 * MIB + HALO / 2)),
        vec![7]
    );
}

#[test]
fn observe_reads_the_drawable_size_at_eight_bytes_a_pixel() {
    let mut s = state(true, Some(true), false, false);
    s["windows"][0]["platform"]["renderer"]["layer"] =
        serde_json::json!({"drawable_size": [3456.0, 2234.0], "contents_scale": 2.0});
    assert_eq!(observe(&s), vec![quiet(42)]);
}

#[test]
fn a_quiet_process_skips_the_frame_state_until_the_footprint_grows() {
    let mut release = IdleRelease::new(1);
    // nothing known yet: look
    assert!(release.wants_look(Some(400 * MIB)));
    assert_eq!(release.step(&[quiet(7)], Some(400 * MIB)), vec![7]);
    // the trim's release has not been read yet: look once more
    assert!(release.wants_look(Some(160 * MIB)));
    assert!(release.step(&[quiet(7)], Some(160 * MIB)).is_empty());
    // all trimmed, the footprint flat or falling: skip
    assert!(!release.wants_look(Some(160 * MIB)));
    assert!(!release.wants_look(Some(150 * MIB)));
    assert!(!release.wants_look(Some(150 * MIB + HALO / 2 - 1)));
    // a drawable's worth came back: look, and the window is trimmed again
    assert!(release.wants_look(Some(150 * MIB + HALO / 2)));
    assert_eq!(
        release.step(&[quiet(7)], Some(150 * MIB + HALO / 2)),
        vec![7]
    );
}

#[test]
fn a_window_not_yet_trimmed_or_an_unread_footprint_always_looks() {
    let mut release = IdleRelease::new(3);
    release.step(&[quiet(1)], Some(100 * MIB));
    assert!(release.wants_look(Some(100 * MIB)));
    assert!(release.wants_look(None));
}

#[test]
fn a_hidden_window_does_not_keep_the_process_looking() {
    let mut release = IdleRelease::new(1);
    assert_eq!(
        release.step(&[quiet(7), inert(9)], Some(400 * MIB)),
        vec![7]
    );
    assert!(release
        .step(&[quiet(7), inert(9)], Some(160 * MIB))
        .is_empty());
    assert!(!release.wants_look(Some(160 * MIB)));
}

#[test]
fn a_burst_before_the_next_look_is_seen_once_the_trim_has_settled() {
    let mut release = IdleRelease::new(1);
    assert_eq!(release.step(&[quiet(7)], Some(400 * MIB)), vec![7]);
    // read a moment after the trim: the pool is gone
    release.settle(Some(100 * MIB));
    // a burst drew before the next look: its growth is measured from the settled floor
    assert!(release.wants_look(Some(280 * MIB)));
    assert_eq!(release.step(&[quiet(7)], Some(280 * MIB)), vec![7]);
}

/// The same window on the CVDisplayLink fallback: no `paused` flag, `attached` false while it is parked.
fn cv_state(attached: bool, dirty: bool, needs_present: bool) -> serde_json::Value {
    serde_json::json!({
        "windows": [{
            "id": 42,
            "frame": {"dirty": dirty, "needs_present": needs_present, "refreshing": false, "next_frame_callbacks": 0},
            "platform": {
                "frame_source": {"kind": "CVDisplayLink", "attached": attached, "display_id": null},
                "renderer": {"display_link_attached": false, "layer": {"drawable_size": [880.0, 2104.0]}},
            },
        }],
    })
}

#[test]
fn observe_reads_a_parked_cv_link_with_nothing_to_draw_as_quiet() {
    let seen = observe(&cv_state(false, false, false));
    assert_eq!(seen.len(), 1);
    assert!(seen[0].quiet && !seen[0].inert);
    assert_eq!(seen[0].drawable_bytes, 880 * 2104 * 8);
}

#[test]
fn observe_reads_a_running_cv_link_or_pending_work_as_busy() {
    for state in [
        cv_state(true, false, false),
        cv_state(false, true, false),
        cv_state(false, false, true),
    ] {
        let seen = observe(&state);
        assert!(!seen[0].quiet && !seen[0].inert);
    }
}

#[test]
fn observe_reads_an_unreadable_cv_window_as_inert() {
    let mut state = cv_state(false, false, false);
    state["windows"][0]["frame"] = serde_json::json!({});
    assert!(observe(&state)[0].inert);
}

/// What [`release_hidden`] does to a hidden window's GPUI layer ([`trim_layer`]): nothing for a layer with no
/// size (false), and for a sized one its drawables dropped with its drawable size put back (the next frame draws at the
/// same size).
#[cfg(target_os = "macos")]
#[test]
fn release_hiddens_trim_refuses_an_empty_layer_and_keeps_a_sized_ones_size() {
    use objc2::msg_send;
    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject};
    use objc2_foundation::NSSize;
    let class = AnyClass::get(c"CAMetalLayer").expect("QuartzCore's CAMetalLayer");
    // SAFETY: +new on CAMetalLayer, and drawableSize, a plain property, on this test's own layer.
    let layer: Retained<AnyObject> = unsafe { msg_send![class, new] };
    assert!(!trim_layer(&layer), "a 0x0 layer has nothing to give back");
    // SAFETY: as above.
    unsafe {
        let _: () = msg_send![&*layer, setDrawableSize: NSSize::new(64.0, 32.0)];
    }
    assert!(trim_layer(&layer), "a sized layer's drawables go");
    // SAFETY: as above.
    let size: NSSize = unsafe { msg_send![&*layer, drawableSize] };
    assert_eq!(
        (size.width, size.height),
        (64.0, 32.0),
        "its size is put back"
    );
}
