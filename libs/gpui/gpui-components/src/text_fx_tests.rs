use super::*;

fn settled(d: &Decode) -> f64 {
    d.settles_at().expect("something decodes") + 1.0
}

#[test]
fn a_partial_scrambles_then_lands_on_its_words_and_rests() {
    let mut d = Decode::new(Charset::Braille);
    d.set("how is the", 0.0);
    let first = d.frame(0.0);
    assert!(first.moving);
    assert_ne!(first.text, "how is the", "the letters scramble first");
    assert_eq!(first.text.chars().count(), 10, "one glyph a character");
    assert_eq!(
        first.text.chars().nth(3),
        Some(' '),
        "whitespace lands at once, so the words keep their shape"
    );
    let last = d.frame(settled(&d));
    assert_eq!(last.text, "how is the");
    assert!(!last.moving, "0 frames once everything has landed");
    assert_eq!(last.runs, vec![(0..10, DecodeState::Settled)]);
}

#[test]
fn a_growing_partial_decodes_only_its_new_end() {
    let mut d = Decode::new(Charset::Alnum);
    d.set("how is the", 0.0);
    let t = settled(&d);
    d.set("how is the fleet", t);
    let f = d.frame(t + 1.0);
    assert!(f.text.starts_with("how is the "), "{}", f.text);
    assert_eq!(f.runs[0], (0..11, DecodeState::Settled));
    assert!(f.moving);
    assert_eq!(d.frame(settled(&d)).text, "how is the fleet");
}

#[test]
fn a_revision_re_decodes_only_what_it_changed() {
    let mut d = Decode::new(Charset::Blocks);
    d.set("set a timer for fifteen", 0.0);
    let t = settled(&d);
    d.set("Set a timer for fifty minutes.", t);
    let f = d.frame(t + 1.0);
    let kept: Vec<bool> = f
        .text
        .chars()
        .zip("Set a timer for fifty minutes.".chars())
        .map(|(a, b)| a == b)
        .collect();
    assert!(!kept[0], "the capital S is new");
    assert!(
        kept[1..20].iter().all(|k| *k),
        "et a timer for fift stays put"
    );
    assert!(!kept[20], "the y replaced an e");
}

#[test]
fn the_new_characters_start_left_to_right() {
    let mut d = Decode::new(Charset::Shade);
    d.set("abcdef", 0.0);
    let f = d.frame(20.0);
    // 14 ms apart: a and b have started by 20 ms, c and later have not
    assert_eq!(f.runs[0].1, DecodeState::Scramble);
    assert_eq!(f.runs.last().map(|r| r.1), Some(DecodeState::Pending));
}

#[test]
fn reduce_motion_lands_every_change_at_once() {
    let mut d = Decode::new(Charset::Braille);
    d.still = true;
    d.set("say that again", 0.0);
    let f = d.frame(0.0);
    assert_eq!(f.text, "say that again");
    assert!(!f.moving);
    assert_eq!(d.settles_at(), None);
}

#[test]
fn the_scramble_is_the_same_on_every_run() {
    let mut a = Decode::new(Charset::Braille);
    let mut b = Decode::new(Charset::Braille);
    a.set("list the hosts", 0.0);
    b.set("list the hosts", 0.0);
    for t in [0.0, 30.0, 60.0, 90.0] {
        assert_eq!(a.frame(t), b.frame(t));
    }
    // and it changes from one 50 ms step to the next
    assert_ne!(a.frame(10.0).text, a.frame(60.0).text);
}

#[test]
fn every_charset_round_trips_its_word() {
    for c in Charset::ALL {
        assert_eq!(Charset::parse(c.word()), Some(c));
        assert!(!c.glyphs().is_empty());
    }
    assert_eq!(Charset::parse("emoji"), None);
}

const REPLY: &str = "Two hosts are up; the third is not answering.";

fn spoken_marks() -> Vec<Mark> {
    // a voice's own word list: lower case, no punctuation, 300 ms a word with a 100 ms gap
    let words = [
        "two",
        "hosts",
        "are",
        "up",
        "the",
        "third",
        "is",
        "not",
        "answering",
    ];
    marks(
        REPLY,
        words
            .iter()
            .enumerate()
            .map(|(i, w)| (*w, i as f64 * 400.0, i as f64 * 400.0 + 300.0)),
    )
}

#[test]
fn spoken_words_find_their_place_in_the_reply() {
    let m = spoken_marks();
    assert_eq!(m.len(), 9);
    assert_eq!(&REPLY[m[0].bytes.clone()], "Two");
    assert_eq!(&REPLY[m[3].bytes.clone()], "up;");
    assert_eq!(&REPLY[m[8].bytes.clone()], "answering.");
    // a word the reply does not hold is skipped, and the rest still match in order
    let skipped = marks(
        REPLY,
        [("two", 0.0, 1.0), ("zebra", 1.0, 2.0), ("hosts", 2.0, 3.0)],
    );
    assert_eq!(skipped.len(), 2);
    assert_eq!(&REPLY[skipped[1].bytes.clone()], "hosts");
}

#[test]
fn the_estimate_paces_letters_and_pauses_at_a_stop() {
    let m = estimate("One, two three.", 50.0, 40.0, 200.0);
    assert_eq!(m.len(), 3);
    assert_eq!(m[0].end_ms, 150.0);
    assert_eq!(m[1].start_ms, 150.0 + 40.0 + 200.0, "the comma pauses");
    assert!(m[2].end_ms > m[1].end_ms);
}

#[test]
fn the_typewriter_waits_for_the_first_audio() {
    let typed = Typewriter::new(REPLY, spoken_marks(), Reveal::Type);
    let f = typed.frame(None);
    assert_eq!(f.text, "", "nothing typed before the voice starts");
    assert!(!f.moving);
    let swept = Typewriter::new(REPLY, spoken_marks(), Reveal::Sweep);
    assert_eq!(
        swept.frame(None).runs,
        vec![(0..REPLY.len(), DecodeState::Ghost)]
    );
    let plain = Typewriter::new(REPLY, spoken_marks(), Reveal::Plain);
    assert_eq!(plain.frame(None).text, REPLY);
}

#[test]
fn the_typewriter_types_the_current_word_with_its_cursor() {
    let typed = Typewriter::new(REPLY, spoken_marks(), Reveal::Type);
    // 550 ms: "Two" spoken, "hosts" half spoken (400..700 ms)
    let f = typed.frame(Some(550.0));
    assert!(f.moving);
    assert!(f.text.starts_with("Two hos"), "{}", f.text);
    assert!(f.text.ends_with(CURSOR));
    assert_eq!(f.runs.last().map(|r| r.1), Some(DecodeState::Cursor));
    // between words the cursor waits after the spoken text
    let gap = typed.frame(Some(350.0));
    assert_eq!(gap.text, format!("Two{CURSOR}"));
    // after the last word: all of it, no cursor, at rest
    let end = typed.frame(Some(typed.ends_ms() + 1.0));
    assert_eq!(end.text, REPLY);
    assert!(!end.moving);
}

#[test]
fn the_sweep_lights_the_current_word_across_its_edge() {
    let swept = Typewriter::new(REPLY, spoken_marks(), Reveal::Sweep);
    let f = swept.frame(Some(550.0));
    assert_eq!(f.text, REPLY, "the sweep draws every word");
    let levels: Vec<f32> = f
        .runs
        .iter()
        .filter_map(|(_, ink)| match ink {
            DecodeState::Sweep(l) => Some(*l),
            _ => None,
        })
        .collect();
    assert!(
        levels.first() > levels.last(),
        "lit ahead of the edge: {levels:?}"
    );
    assert!(levels.iter().all(|l| (0.0..=1.0).contains(l)));
    assert_eq!(f.runs.last().map(|r| r.1), Some(DecodeState::Ghost));
}

#[test]
fn every_reveal_round_trips_its_word() {
    for r in Reveal::ALL {
        assert_eq!(Reveal::parse(r.word()), Some(r));
    }
}

#[test]
fn the_contrast_boost_keeps_its_ends_and_raises_mid_tones() {
    use contrast::*;
    assert_eq!(enhance(0.0, 1.0), 0.0);
    assert_eq!(enhance(1.0, 1.0), 1.0);
    assert!(enhance(0.5, 1.0) > 0.6);
    assert_eq!(
        light_on_dark(1.0, [1.0, 1.0, 1.0]),
        0.0,
        "no boost for white"
    );
    assert_eq!(
        light_on_dark(1.0, [0.0, 0.0, 0.0]),
        1.0,
        "a full boost for black"
    );
}

#[test]
fn gamma_one_leaves_coverage_and_more_gamma_weighs_light_ink() {
    use contrast::*;
    assert_eq!(ratios(1.0), [0.0; 4]);
    for a in [0.0, 0.25, 0.5, 0.75, 1.0] {
        assert_eq!(alpha(a, 1.0, ratios(1.0)), a);
    }
    let white = [1.0, 1.0, 1.0];
    let black = [0.0, 0.0, 0.0];
    assert!(
        correct(0.5, white, ENHANCE, GAMMA) > 0.5,
        "light text on dark gains weight"
    );
    assert!(
        correct(0.5, white, ENHANCE, 2.2) > correct(0.5, white, ENHANCE, 1.4),
        "more with more gamma"
    );
    assert_eq!(correct(0.0, white, ENHANCE, GAMMA), 0.0);
    assert_eq!(correct(1.0, white, ENHANCE, GAMMA), 1.0);
    // a black ink's gamma step thins it again after its boost; it stays a coverage
    let b = correct(0.5, black, ENHANCE, GAMMA);
    assert!((0.0..=1.0).contains(&b));
    // the table's tenths: 1.84 reads as 1.8
    assert_eq!(ratios(1.84), ratios(1.8));
}

#[test]
fn highlights_color_each_run_and_curl_a_tentative_line() {
    let palette = DecodeColors {
        ink: gpui::white(),
        scramble: gpui::green(),
        landed: gpui::yellow(),
        ghost: gpui::white().opacity(0.3),
    };
    let mut d = Decode::new(Charset::Braille);
    d.set("ab cd", 0.0);
    let settled_frame = d.frame(settled(&d));
    let firm = highlights(&settled_frame, &palette, false);
    assert_eq!(firm.len(), 1);
    assert_eq!(firm[0].1.color, Some(palette.ink));
    assert!(firm[0].1.underline.is_none());
    let tentative = highlights(&settled_frame, &palette, true);
    assert!(tentative[0].1.underline.is_some_and(|u| u.wavy));
    let scrambling = highlights(&d.frame(0.0), &palette, true);
    assert!(
        scrambling
            .iter()
            .all(|(_, s)| s.underline.is_none() || s.color == Some(palette.ink)),
        "a scramble glyph is never underlined"
    );
}

#[test]
fn a_correction_packs_into_one_word_the_shader_reads() {
    let code = contrast::code(contrast::ENHANCE, contrast::GAMMA);
    assert_ne!(code, 0, "a correction is never the no-correction code");
    assert_eq!(code & 0xFFFF, 100);
    assert_eq!(code >> 16, 180);
    assert_eq!(contrast::code(0.0, 1.0) >> 16, 100);
    assert!(contrast::WGSL.contains("fn text_coverage"));
}

#[test]
fn a_mark_that_does_not_fit_the_reply_is_dropped_not_sliced() {
    let bad = vec![
        Mark {
            bytes: 0..3,
            start_ms: 0.0,
            end_ms: 100.0,
        },
        Mark {
            bytes: 2..400,
            start_ms: 100.0,
            end_ms: 200.0,
        },
        Mark {
            bytes: 4..9,
            start_ms: f64::NAN,
            end_ms: 300.0,
        },
        Mark {
            bytes: 4..9,
            start_ms: 50.0,
            end_ms: 300.0,
        },
    ];
    let typed = Typewriter::new("Two hosts are up", bad, Reveal::Type);
    assert_eq!(typed.ends_ms(), 100.0, "only the first mark fits");
    assert_eq!(typed.frame(Some(1000.0)).text, "Two hosts are up");
    let multibyte = Typewriter::new(
        "é ok",
        vec![Mark {
            bytes: 1..2,
            start_ms: 0.0,
            end_ms: 1.0,
        }],
        Reveal::Sweep,
    );
    assert_eq!(
        multibyte.ends_ms(),
        0.0,
        "a mark inside a character is dropped"
    );
    assert_eq!(multibyte.frame(Some(5.0)).text, "é ok");
}
