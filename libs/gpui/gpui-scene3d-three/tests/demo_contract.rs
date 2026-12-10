//! FOXFIRE's contract (feature `demo`), held without a GPU: the parts tile the timeline, a frame's cue is a pure
//! function of its number, the cue's kick follows the music's own pattern, the synth renders the same samples every
//! time, and the piece's transport rests on its title card. The beat clock and the transport's own rules are in
//! `transport_contract.rs`, which needs no feature.
#![cfg(all(target_os = "macos", feature = "demo"))]

use std::time::{Duration, Instant};

use vulpine_gpui_scene3d_three::demo::beat::{Tempo, BPM};
use vulpine_gpui_scene3d_three::demo::music;
use vulpine_gpui_scene3d_three::demo::timeline::{self, Part, BARS, CLOCK, FPS, SPANS};
use vulpine_gpui_scene3d_three::demo::transport::Wake;

#[test]
fn the_parts_tile_the_timeline_in_order_with_no_gap() {
    let mut next = 0;
    for span in SPANS {
        assert_eq!(
            span.first_bar, next,
            "{:?} starts where the last part ended",
            span.part
        );
        assert!(
            span.bars >= 4 && span.bars % 4 == 0,
            "{:?} is whole phrases",
            span.part
        );
        next += span.bars;
    }
    assert_eq!(next, BARS);
    assert_eq!(SPANS.first().map(|s| s.part), Some(Part::Boot));
    assert_eq!(SPANS.last().map(|s| s.part), Some(Part::End));
    let mut seen: Vec<Part> = SPANS.iter().map(|s| s.part).collect();
    seen.dedup();
    assert_eq!(seen.len(), SPANS.len(), "each part plays once");
    // a few minutes
    let seconds = timeline::duration_s();
    assert!((150.0..=200.0).contains(&seconds), "{seconds}");
    assert_eq!(timeline::frames(), (seconds * f64::from(FPS)).ceil() as u32);
}

#[test]
fn a_frames_cue_is_a_pure_function_of_its_number() {
    for frame in (0..timeline::frames()).step_by(7) {
        let a = timeline::cue_at_frame(frame);
        let b = timeline::cue_at_frame(frame);
        assert_eq!(a, b, "frame {frame}");
        assert_eq!(
            a,
            timeline::cue(f64::from(frame) / f64::from(FPS)),
            "frame {frame}"
        );
        assert!(
            (0.0..=1.0).contains(&a.progress) && (0.0..=1.0).contains(&a.fade),
            "frame {frame}: {a:?}"
        );
        assert!(
            (0.0..=1.0).contains(&a.kick)
                && (0.0..=1.0).contains(&a.snare)
                && (0.0..=1.0).contains(&a.flash)
        );
        assert!((0.0..1.0).contains(&a.beat.phase), "frame {frame}: {a:?}");
    }
    // every part is reached, in order, and a cut flashes then decays
    let clock = Tempo::new(BPM);
    for (index, span) in SPANS.iter().enumerate() {
        let start = clock.bar_start(span.first_bar);
        let at = timeline::cue(start + 0.001);
        assert_eq!((at.part, at.index), (span.part, index));
        assert!(at.local < 0.01 && at.progress < 0.01);
        if index > 0 {
            let later = timeline::cue(start + 0.5);
            assert!(
                at.flash > 0.9 && later.flash < 0.2,
                "{:?}: {} then {}",
                span.part,
                at.flash,
                later.flash
            );
        }
    }
    // past the end the cue holds the last frame, faded out
    let end = timeline::cue(timeline::duration_s() + 5.0);
    assert_eq!(end.part, Part::End);
    assert!(end.fade < 0.01);
    // the still title card is inside the last part and fully lit
    let card = timeline::cue(timeline::card_s());
    assert_eq!(card.part, Part::End);
    assert!(card.fade > 0.99 && card.flash < 0.05, "{card:?}");
}

#[test]
fn the_cues_kick_is_the_musics_kick() {
    let clock = Tempo::new(BPM);
    // the intro has no drums
    assert!(music::pattern(0).kick == 0 && timeline::cue(0.5).kick == 0.0);
    // a bar with a four-on-the-floor kick: the cue peaks on each beat and has fallen by the next step
    let bar = (0..BARS)
        .find(|b| music::pattern(*b).kick & 0x1111 == 0x1111)
        .expect("a kick bar");
    for beat in 0..4 {
        let t = clock.bar_start(bar) + f64::from(beat) * clock.beat_s();
        assert!(timeline::cue(t + 0.002).kick > 0.9, "bar {bar} beat {beat}");
        assert!(timeline::cue(t + 0.4).kick < 0.2, "bar {bar} beat {beat}");
    }
    // a snare on the backbeat somewhere
    let bar = (0..BARS)
        .find(|b| music::pattern(*b).snare & 0x1010 == 0x1010)
        .expect("a snare bar");
    let t = clock.bar_start(bar) + clock.beat_s();
    assert!(timeline::cue(t + 0.002).snare > 0.9 && timeline::cue(t - 0.01).snare < 0.3);
}

#[test]
fn the_synth_renders_the_same_track_every_time() {
    let a = music::render();
    let b = music::render();
    assert_eq!(a.rate, 44_100);
    assert_eq!(a.samples.len(), b.samples.len());
    assert!(a.samples == b.samples, "the track is deterministic");
    // stereo, exactly the timeline's length (a 16th is 5292 samples at 125 BPM)
    assert_eq!(a.samples.len(), (BARS as usize) * 16 * 5292 * 2);
    assert!((a.seconds() - timeline::duration_s()).abs() < 1e-6);
    let peak = a.samples.iter().fold(0.0f32, |m, s| m.max(s.abs()));
    assert!(peak <= 1.0 && peak > 0.5, "peak {peak}");
    let rms = (a
        .samples
        .iter()
        .map(|s| f64::from(*s) * f64::from(*s))
        .sum::<f64>()
        / a.samples.len() as f64)
        .sqrt();
    assert!(rms > 0.05, "rms {rms}");
    assert!(a.samples.iter().all(|s| s.is_finite()));
    // it ends in silence (the last part fades out)
    let tail = &a.samples[a.samples.len() - 2000..];
    assert!(tail.iter().all(|s| s.abs() < 0.01));
    // a WAV: 44 header bytes and 16-bit samples
    let wav = a.wav();
    assert_eq!(wav.len(), 44 + a.samples.len() * 2);
    assert_eq!(&wav[..4], b"RIFF");
    assert_eq!(&wav[8..16], b"WAVEfmt ");
}

#[test]
fn the_card_is_the_middle_of_the_last_parts_second_bar_by_the_clock() {
    let end = SPANS[SPANS.len() - 1];
    let card = timeline::card_s();
    assert!((card - (CLOCK.bar_start(end.first_bar + 1) + CLOCK.bar_s() / 2.0)).abs() < 1e-12);
    let beat = CLOCK.at(card);
    assert_eq!((beat.bar, beat.step), (end.first_bar + 1, 8));
}

#[test]
fn the_pieces_transport_opens_on_its_card_and_stops_at_its_end() {
    let t0 = Instant::now();
    let transport = timeline::transport();
    transport.poster();
    let poster = transport.shot(t0 + Duration::from_secs(9));
    assert!(!poster.playing && poster.t == timeline::card_s());
    assert_eq!(poster.wake(), Wake::Idle);
    assert_eq!(timeline::cue(poster.t).part, Part::End);
    // played to the end frame by frame, it stops on the last frame
    assert!(transport.toggle(t0));
    let mut now = t0;
    let mut last = transport.shot(now);
    while last.playing {
        now += Duration::from_millis(100);
        last = transport.shot(now);
    }
    assert!((last.t - timeline::duration_s()).abs() < 1e-9);
    assert!((now - t0).as_secs_f64() >= timeline::duration_s());
}
