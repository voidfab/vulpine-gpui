use super::*;
use crate::slice_cut::SliceCut;

/// Texts a page shows: a title, a counter, a reading with a degree mark, a fraction, a blank.
const TEXTS: [&str; 6] = ["VULPINE IS AWAKE", "12,345", "41d 06h", "12°", "3 / 5", ""];

/// The text's dots read back as the font's rows.
#[test]
fn a_glyph_sets_its_font_rows_and_glyphs_sit_one_dark_column_apart() {
    let t = DotText::new("AB");
    assert_eq!((t.cols(), t.rows()), (11, 7));
    for (gi, c) in ['A', 'B'].into_iter().enumerate() {
        let rows = glyph(c);
        for (y, bits) in rows.iter().enumerate() {
            for col in 0..COLS {
                let want = bits >> (COLS - 1 - col) & 1 == 1;
                let x = gi as u16 * ADVANCE + col as u16;
                assert_eq!(t.is_on(x, y as u16), want, "{c} at ({col}, {y})");
            }
        }
    }
    assert!((0..7).all(|y| !t.is_on(5, y)), "the gap column is dark");
    assert!(
        !t.is_on(11, 0) && !t.is_on(0, 7),
        "outside the grid is dark"
    );
    assert_eq!(DotText::new("").lit(), 0);
}

#[test]
fn the_comma_and_the_degree_mark_are_drawn_and_distinct() {
    for c in [',', '°'] {
        assert!(!dotfont::has(c), "{c} is this module's own");
        assert_ne!(glyph(c), [0; ROWS], "{c} has dots");
        assert_ne!(glyph(c), glyph('.'));
    }
    assert_ne!(glyph(','), glyph('°'));
    assert_eq!(glyph('a'), dotfont::glyph('A'));
    assert!(DotText::new("12,345").lit() > DotText::new("12 345").lit());
}

#[test]
fn wrapping_breaks_at_spaces_and_splits_only_a_word_too_long() {
    assert_eq!(
        wrap("FIVE MACHINES, ONE VOICE", 16),
        vec!["FIVE MACHINES,", "ONE VOICE"]
    );
    assert_eq!(wrap("ABCDEFGHIJ", 4), vec!["ABCD", "EFGH", "IJ"]);
    assert_eq!(wrap("", 8), vec![""]);
    let t = DotText::wrapped("EVERY MILLISECOND, SPENT", 18);
    assert_eq!(t.lines().len(), 2);
    assert_eq!(t.rows(), 2 * ROWS as u16 + LEADING);
    assert!(t.lines().iter().all(|l| l.chars().count() <= 18));
}

/// At the end of an ignite or a roll, every dot of the target text is lit and no other cell is, in the grid
/// or past it; and nothing is hot.
#[test]
fn every_dot_of_the_target_is_lit_at_the_end_and_none_outside_it() {
    let check = |d: &DotType, now: f64, what: &str| {
        let t = d.text();
        for y in 0..d.rows() + 2 {
            for x in 0..d.cols() + 2 {
                let dot = d.dot(x, y, now);
                let want = if t.is_on(x, y) { 1.0 } else { 0.0 };
                assert_eq!(dot.level, want, "{what}: ({x}, {y}) at {now}");
                assert_eq!(dot.heat, 0.0, "{what}: ({x}, {y}) still hot at {now}");
            }
        }
    };
    for (i, text) in TEXTS.iter().enumerate() {
        let t = DotText::new(text);
        let d = DotType::ignite(&t, 2.0, IGNITE_SECS, i as u32);
        check(&d, d.settles_at(), text);
        check(&d, d.settles_at() + 5.0, text);
        check(&DotType::lit(&t), 0.0, text);
        // a roll from every other text, the longer and the shorter
        for next in TEXTS {
            let mut r = d.clone();
            r.roll(&DotText::new(next), 4.0, ROLL_SECS);
            check(&r, r.settles_at(), &format!("{text} -> {next}"));
        }
    }
}

#[test]
fn an_ignite_starts_dark_and_no_dot_dims_while_it_runs() {
    let t = DotText::new("TURNS TODAY");
    let d = DotType::ignite(&t, 1.0, IGNITE_SECS, 3);
    let mut last = Vec::new();
    d.dots(1.0, &mut last);
    assert!(last.iter().all(|dot| dot.level == 0.0), "dark at its start");
    let mut dots = Vec::new();
    for step in 1..=90 {
        let now = 1.0 + IGNITE_SECS * f64::from(step) / 90.0;
        d.dots(now, &mut dots);
        for (a, b) in last.iter().zip(&dots) {
            assert!(b.level >= a.level, "a dot dimmed at {now}");
        }
        std::mem::swap(&mut last, &mut dots);
    }
}

/// The ignite reads as a wave from the left: the left half's dots catch on average before the right half's, and
/// some dot is hot while it runs.
#[test]
fn the_ignite_runs_as_a_wave_from_the_left_with_a_flash() {
    let t = DotText::new("COLD FRONT THURSDAY");
    let d = DotType::ignite(&t, 0.0, 1.0, 9);
    let half = t.cols() / 2;
    let mut left = (0.0, 0);
    let mut right = (0.0, 0);
    let mut hot = 0.0f32;
    for y in 0..t.rows() {
        for x in 0..t.cols() {
            if !t.is_on(x, y) {
                continue;
            }
            let lvl = d.dot(x, y, 0.4);
            hot = hot.max(lvl.heat);
            let side = if x < half { &mut left } else { &mut right };
            side.0 += lvl.level;
            side.1 += 1;
        }
    }
    assert!(
        left.0 / left.1 as f32 > right.0 / right.1 as f32 + 0.2,
        "{left:?} {right:?}"
    );
    assert!(hot > 0.5, "a dot flashes as it catches");
}

#[test]
fn a_roll_keeps_the_dots_both_texts_share_lit_throughout() {
    let mut d = DotType::lit(&DotText::new("128"));
    let next = DotText::new("129");
    d.roll(&next, 10.0, ROLL_SECS);
    let before = DotText::new("128");
    let mut dropped = 0;
    for step in 0..=20 {
        let now = 10.0 + ROLL_SECS * f64::from(step) / 20.0;
        for y in 0..d.rows() {
            for x in 0..d.cols() {
                let lvl = d.dot(x, y, now).level;
                if before.is_on(x, y) && next.is_on(x, y) {
                    assert_eq!(lvl, 1.0, "a shared dot left at ({x}, {y})");
                } else if before.is_on(x, y) && step == 20 {
                    assert_eq!(lvl, 0.0);
                    dropped += 1;
                }
            }
        }
    }
    assert!(dropped > 0, "8 and 9 differ in some dots");
}

/// A settled text asks no frame, and neither does a flicker once its moment is over.
#[test]
fn zero_frames_at_rest() {
    let t = DotText::new("UPTIME");
    let d = DotType::ignite(&t, 3.0, IGNITE_SECS, 1);
    assert!(d.needs_frame(3.0) && d.needs_frame(3.5));
    assert!(!d.needs_frame(d.settles_at()) && !d.needs_frame(d.settles_at() + 60.0));
    assert!(!DotType::lit(&t).needs_frame(0.0));
    let f = Flicker { row: 2, start: 7.0 };
    assert!(f.needs_frame(7.1));
    assert!(!f.needs_frame(7.0 + FLICKER_SECS));
    assert!((0..7).all(|y| f.gain(y, 7.0 + FLICKER_SECS) == 1.0));
    assert!(
        f.gain(2, 7.02) < 0.2 && f.gain(3, 7.02) == 1.0,
        "only its row goes out"
    );
}

#[test]
fn a_flicker_is_rare_and_never_on_a_fixed_beat() {
    let hits: Vec<u64> = (0..20_000u64)
        .filter(|tick| Flicker::on_beat(11, *tick, 40, 7, 0.0).is_some())
        .collect();
    assert!((300..=700).contains(&hits.len()), "{} of 20000", hits.len());
    let gaps: std::collections::BTreeSet<u64> = hits.windows(2).map(|w| w[1] - w[0]).collect();
    assert!(gaps.len() > 20, "irregular gaps");
    assert!((0..1000).all(|tick| Flicker::on_beat(11, tick, 0, 7, 0.0).is_none()));
    assert!((0..1000)
        .filter_map(|t| Flicker::on_beat(5, t, 3, 7, 0.0))
        .all(|f| f.row < 7));
}

/// A 12-character headline, laid out, cut and lit for a frame mid-ignite, every cell, stays under 1 ms.
#[test]
fn a_twelve_character_headline_frame_stays_under_a_millisecond() {
    let text = "SIGNAL 41 MS";
    assert_eq!(text.chars().count(), 12);
    let runs = 200;
    let mut dots = Vec::new();
    let mut slices = Vec::new();
    let started = std::time::Instant::now();
    for i in 0..runs {
        let t = DotText::new(text);
        let d = DotType::ignite(&t, 0.0, IGNITE_SECS, i);
        d.dots(0.45, &mut dots);
        SliceCut::new(i, 24.0).at(0.3, &mut slices);
        std::hint::black_box((&dots, &slices));
    }
    let ms = started.elapsed().as_secs_f64() * 1e3 / f64::from(runs);
    assert_eq!(dots.len(), 71 * 7);
    assert!(
        ms < 1.0,
        "a frame of a 12-character headline took {ms:.3} ms"
    );
}
