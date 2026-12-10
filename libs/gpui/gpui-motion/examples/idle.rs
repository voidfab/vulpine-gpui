//! The idle proof: one value springs from 0 to 100 in a plain loop on the real clock, is retargeted to 60 mid-flight
//! (the velocity hand-off), settles, and then the loop keeps ticking at 60 Hz for 5 more seconds and counts how many
//! frames the stepper asks for. A host that draws only when asked draws nothing at rest; the count after the settle
//! must be 0.
//!
//!     cargo run --release --example idle [-- --idle-seconds 5 --json]

use std::time::{Duration, Instant};

use vulpine_gpui_motion::{SpringConfig, Stepper, Wake};

fn main() {
    let mut idle_seconds = 5.0;
    let mut json = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--json" => json = true,
            "--idle-seconds" => {
                idle_seconds = args
                    .next()
                    .and_then(|value| value.parse().ok())
                    .expect("--idle-seconds takes a number of seconds");
            }
            other => panic!("unknown argument {other}; use --idle-seconds N and --json"),
        }
    }

    let tick = Duration::from_secs_f64(1.0 / 60.0);
    let clock = Instant::now();
    let now = || clock.elapsed().as_secs_f64();

    let mut stepper = Stepper::new(false);
    stepper.set("card.y", 0.0);
    stepper.spring_to("card.y", 100.0, SpringConfig::DEFAULT, now());

    // Moving: one frame per tick while the stepper asks for one.
    let mut frames_moving = 0u32;
    let mut retargeted = false;
    let mut jump = 0.0f64;
    while stepper.next_wake() == Wake::Frame {
        std::thread::sleep(tick);
        let t = now();
        stepper.step(t);
        frames_moving += 1;
        if !retargeted && t >= 0.15 {
            let before = stepper.value("card.y").unwrap();
            stepper.spring_to("card.y", 60.0, SpringConfig::DEFAULT, t);
            jump = (stepper.value("card.y").unwrap() - before).abs();
            retargeted = true;
        }
    }
    let settled_at = now();
    let rest = stepper.value("card.y").unwrap();

    // At rest: the host keeps its 60 Hz tick for `idle_seconds` and asks the stepper each time.
    let mut ticks_idle = 0u32;
    let mut frames_idle = 0u32;
    let mut timers_idle = 0u32;
    while now() - settled_at < idle_seconds {
        std::thread::sleep(tick);
        ticks_idle += 1;
        match stepper.next_wake() {
            Wake::Frame => {
                frames_idle += 1;
                stepper.step(now());
            }
            Wake::At(_) => timers_idle += 1,
            Wake::Idle => {}
        }
    }

    let verdict = if frames_idle == 0 && timers_idle == 0 {
        "pass"
    } else {
        "FAIL"
    };
    if json {
        println!(
            "{{\"spring\":{{\"stiffness\":{},\"damping\":{}}},\"retarget_jump\":{jump:.3e},\"frames_moving\":{frames_moving},\
\"settled_after_s\":{settled_at:.3},\"rest_value\":{rest},\"idle_seconds\":{idle_seconds},\"ticks_idle\":{ticks_idle},\
\"frames_idle\":{frames_idle},\"timers_idle\":{timers_idle},\"verdict\":\"{verdict}\"}}",
            SpringConfig::DEFAULT.stiffness,
            SpringConfig::DEFAULT.damping,
        );
    } else {
        println!("spring 0 -> 100, retargeted to 60 at 0.15 s (jump {jump:.3e})");
        println!("moving: {frames_moving} frames, settled at {settled_at:.3} s on {rest}");
        println!(
            "idle: {ticks_idle} ticks over {idle_seconds} s, {frames_idle} frames asked, {timers_idle} timers: {verdict}"
        );
    }
    if verdict != "pass" {
        std::process::exit(1);
    }
}
