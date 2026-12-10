use super::*;

fn pending() -> Pending {
    Pending::default()
}

#[test]
fn the_shimmer_is_periodic() {
    let p = pending();
    let text = "the fleet is checking";
    for t in [0.0, 130.0, 777.0, 1234.5] {
        assert_eq!(
            p.frame(text, t, true),
            p.frame(text, t + p.period_ms, true),
            "t = {t}"
        );
        assert_eq!(
            p.frame(text, t, true),
            p.frame(text, t + 3.0 * p.period_ms, true),
            "t = {t}"
        );
    }
    assert_ne!(
        p.frame(text, 0.0, true),
        p.frame(text, p.period_ms / 2.0, true),
        "and it moves"
    );
}

#[test]
fn a_band_of_light_crosses_the_line_left_to_right() {
    let p = pending();
    let text = "abcdefghijklmnopqrstuvwxyz0123456789";
    let lit = |t: f64| -> usize {
        let f = p.frame(text, t, true);
        let mut best = (0usize, 0.0f32);
        let mut at = 0;
        for (range, ink) in &f.runs {
            if let DecodeState::Shimmer(level) = ink
                && *level > best.1
            {
                best = (at, *level);
            }
            at = range.end;
        }
        best.0
    };
    let early = lit(p.period_ms * 0.25);
    let late = lit(p.period_ms * 0.75);
    assert!(early < late, "{early} < {late}");
}

#[test]
fn it_stops_when_the_text_is_no_longer_pending() {
    let p = pending();
    let done = p.frame("the fleet is checking", 400.0, false);
    assert!(!done.moving, "0 frames once the words have arrived");
    assert_eq!(done.runs, vec![(0..21, DecodeState::Settled)]);
    assert!(p.frame("the fleet is checking", 400.0, true).moving);
}

#[test]
fn reduce_motion_holds_one_dim_still_frame() {
    let mut p = pending();
    p.still = true;
    let a = p.frame("waiting", 0.0, true);
    let b = p.frame("waiting", 333.0, true);
    assert_eq!(a, b);
    assert!(!a.moving, "a still line asks for no frames");
    assert_eq!(a.runs, vec![(0..7, DecodeState::Ghost)]);
}

#[test]
fn an_empty_line_has_nothing_to_shimmer() {
    let f = pending().frame("", 10.0, true);
    assert!(f.runs.is_empty() && !f.moving);
}

#[test]
fn the_runs_cover_the_text_and_keep_multibyte_letters_whole() {
    let f = pending().frame("héllo wörld ✓", 210.0, true);
    assert_eq!(f.text, "héllo wörld ✓");
    let mut at = 0;
    for (range, _) in &f.runs {
        assert_eq!(range.start, at);
        assert!(f.text.is_char_boundary(range.start) && f.text.is_char_boundary(range.end));
        at = range.end;
    }
    assert_eq!(at, f.text.len());
}

#[test]
fn a_stream_with_no_new_word_for_the_stall_time_stops_shimmering() {
    let p = pending();
    assert!(p.live(1_000.0, 900.0), "a word just arrived");
    assert!(p.live(p.stall_ms - 1.0, 0.0));
    assert!(
        !p.live(p.stall_ms + 1.0, 0.0),
        "no word for the stall time: it rests"
    );
    assert!(
        !p.live(0.0, 5_000.0),
        "a clock behind the last word is not live either"
    );
}

#[test]
fn the_shimmer_steps_at_most_thirty_times_a_second() {
    let p = pending();
    let tick = p.tick_ms();
    assert!(tick >= 1000.0 / 30.0 - 1e-9, "{tick}");
    // two instants inside one tick draw the same frame
    let text = "replying";
    assert_eq!(
        p.frame(text, 5.0, true),
        p.frame(text, 5.0 + tick * 0.5, true)
    );
    assert_ne!(p.frame(text, 0.0, true), p.frame(text, tick * 12.0, true));
    // the next step is asked for within one tick
    let wait = p.next_tick_ms(40.0);
    assert!(wait > 0.0 && wait <= tick + 1e-9, "{wait}");
}
