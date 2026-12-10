//! The reusable parts' contract, with no feature and no GPU: the beat clock counts bars, beats and steps, and a
//! transport asks for frames only while it plays, holds its card under Reduce Motion, opens on its card as a poster,
//! and does not run while nothing draws it (a hidden window).
#![cfg(target_os = "macos")]

use std::time::{Duration, Instant};

use vulpine_gpui_scene3d_three::demo::beat::{Tempo, BPM};
use vulpine_gpui_scene3d_three::demo::transport::{Shot, Transport, Wake};

const LENGTH: f64 = 161.28;
const CARD: f64 = 156.48;
const BARS: u32 = 84;

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

/// Draws a frame every 100 ms from `from` to `to`, as a visible window does, and answers the last one.
fn drawn(transport: &Transport, from: Instant, to: Instant) -> Shot {
    let mut now = from;
    while now + ms(100) < to {
        now += ms(100);
        let _ = transport.shot(now);
    }
    transport.shot(to)
}

#[test]
fn the_beat_clock_counts_bars_beats_and_steps() {
    let clock = Tempo::new(BPM);
    assert!((clock.beat_s() - 0.48).abs() < 1e-12 && (clock.bar_s() - 1.92).abs() < 1e-12);
    let zero = clock.at(0.0);
    assert_eq!(
        (zero.bar, zero.beat, zero.step, zero.total_beats),
        (0, 0, 0, 0)
    );
    let one = clock.at(0.48);
    assert_eq!((one.bar, one.beat, one.step, one.total_beats), (0, 1, 4, 1));
    let bar = clock.at(1.92);
    assert_eq!((bar.bar, bar.beat, bar.step), (1, 0, 0));
    let late = clock.at(clock.bar_start(37) + 3.0 * 0.48 + 0.13);
    assert_eq!(
        (late.bar, late.beat, late.step, late.total_beats),
        (37, 3, 13, 37 * 4 + 3)
    );
    assert!((late.phase - 0.13 / 0.48).abs() < 1e-9);
    // an exact boundary computed by the clock itself lands in the bar it starts
    for b in 0..BARS {
        assert_eq!(clock.at(clock.bar_start(b)).bar, b);
    }
    assert_eq!(
        clock.at(-1.0).total_beats,
        0,
        "before the start is the start"
    );
}

#[test]
fn a_transport_that_is_not_playing_asks_for_no_frame() {
    let t0 = Instant::now();
    let transport = Transport::new(LENGTH, CARD);
    let rest = transport.shot(t0);
    assert!(!rest.playing && rest.t == 0.0);
    assert_eq!(
        rest.wake(),
        Wake::Idle,
        "a tile that is not playing draws 0 frames"
    );
    transport.play(t0);
    let playing = drawn(&transport, t0, t0 + ms(1500));
    assert!(playing.playing && (playing.t - 1.5).abs() < 1e-9);
    assert_eq!(playing.wake(), Wake::Frame);
    let _ = drawn(&transport, t0 + ms(1500), t0 + ms(2000));
    transport.pause(t0 + ms(2000));
    let paused = transport.shot(t0 + ms(9000));
    assert!(
        !paused.playing && (paused.t - 2.0).abs() < 1e-9,
        "{paused:?}"
    );
    assert_eq!(paused.wake(), Wake::Idle);
    transport.play(t0 + ms(10_000));
    assert!(
        (drawn(&transport, t0 + ms(10_000), t0 + ms(10_500)).t - 2.5).abs() < 1e-9,
        "play resumes where it paused"
    );
    transport.restart(t0 + ms(11_000));
    assert!((drawn(&transport, t0 + ms(11_000), t0 + ms(11_250)).t - 0.25).abs() < 1e-9);
    // the end stops it: the last frame holds and nothing asks for another
    let after = drawn(
        &transport,
        t0 + ms(11_250),
        t0 + ms(11_000) + Duration::from_secs(200),
    );
    assert!(!after.playing && (after.t - LENGTH).abs() < 1e-9);
    assert_eq!(after.wake(), Wake::Idle);
    assert!(
        !transport.shot(t0 + Duration::from_secs(700)).playing,
        "and it stays stopped"
    );
    // a seek while stopped moves the still frame and stays at rest
    transport.seek(42.0, t0);
    let sought = transport.shot(t0 + Duration::from_secs(3));
    assert!(!sought.playing && sought.t == 42.0);
}

#[test]
fn reduce_motion_holds_the_card_whatever_is_asked() {
    let t0 = Instant::now();
    let transport = Transport::new(LENGTH, CARD);
    transport.set_reduced(true);
    transport.play(t0);
    transport.restart(t0);
    transport.seek(10.0, t0);
    assert!(!transport.toggle(t0));
    let shot = transport.shot(t0 + Duration::from_secs(5));
    assert!(!shot.playing && shot.t == CARD, "{shot:?}");
    assert_eq!(shot.wake(), Wake::Idle);
}

#[test]
fn a_poster_rests_on_the_card_and_play_starts_at_the_top() {
    let t0 = Instant::now();
    let transport = Transport::new(LENGTH, CARD);
    transport.poster();
    let poster = transport.shot(t0 + Duration::from_secs(9));
    assert!(!poster.playing && poster.t == CARD);
    assert_eq!(poster.wake(), Wake::Idle);
    assert!(transport.toggle(t0 + Duration::from_secs(10)));
    let playing = drawn(&transport, t0 + ms(10_000), t0 + ms(10_250));
    assert!(
        playing.playing && (playing.t - 0.25).abs() < 1e-9,
        "{playing:?}"
    );
    let _ = drawn(&transport, t0 + ms(10_250), t0 + ms(12_000));
    assert!(!transport.toggle(t0 + ms(12_000)));
    assert!((transport.shot(t0 + Duration::from_secs(20)).t - 2.0).abs() < 1e-9);
}

#[test]
fn a_hidden_window_does_not_run_the_clock() {
    let t0 = Instant::now();
    let transport = Transport::new(LENGTH, CARD);
    transport.play(t0);
    let seen = drawn(&transport, t0, t0 + ms(2000));
    assert!((seen.t - 2.0).abs() < 1e-9);
    // a late frame is still a frame: the clock runs through a short hitch
    let hitch = transport.shot(t0 + ms(2200));
    assert!((hitch.t - 2.2).abs() < 1e-9, "{hitch:?}");
    // the window is hidden for 30 s: the producer is parked and draws nothing
    let back = transport.shot(t0 + ms(32_200));
    assert!(back.playing, "it is still playing when the window returns");
    assert!(
        (back.t - 2.2).abs() < 1e-9,
        "it picks up where it was last seen, not 30 s on: {back:?}"
    );
    let on = drawn(&transport, t0 + ms(32_200), t0 + ms(33_200));
    assert!((on.t - 3.2).abs() < 1e-9, "{on:?}");
    // paused while hidden, it holds the frame it was last seen at
    transport.pause(t0 + ms(60_000));
    assert!((transport.shot(t0 + ms(61_000)).t - 3.2).abs() < 1e-9);
}
