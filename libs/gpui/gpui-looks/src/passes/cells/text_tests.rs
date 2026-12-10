//! The grid's text: written and clipped by cells, words wrapped to a width.

use super::*;

#[test]
fn writing_clips_at_the_rows_end_and_never_spills() {
    let mut c = Cells::new(5, 2);
    assert_eq!(c.write(2, 0, "hello", [1, 2, 3]), 3);
    assert_eq!(c.get(2, 0).map(|c| c.ch), Some('h'));
    assert_eq!(c.get(4, 0).map(|c| c.ch), Some('l'));
    assert_eq!(
        c.get(0, 1).map(|c| c.ch),
        Some(' '),
        "the next row is untouched"
    );
    assert_eq!(c.write(0, 2, "x", [0; 3]), 0, "a row past the grid");
    assert_eq!(c.write(0, 1, "a\tb", [0; 3]), 3);
    assert_eq!(
        c.get(1, 1).map(|c| c.ch),
        Some(' '),
        "a control character is a space"
    );
}

#[test]
fn a_row_fill_keeps_its_characters() {
    let mut c = Cells::new(4, 1);
    c.write(0, 0, "ab", [9, 9, 9]);
    c.fill_row(0, Some([10, 20, 30]));
    assert_eq!(
        c.get(0, 0).map(|c| (c.ch, c.fill)),
        Some(('a', Some([10, 20, 30])))
    );
    c.clear();
    assert!(c.as_slice().iter().all(|cell| *cell == Cell::BLANK));
}

#[test]
fn words_wrap_to_the_width() {
    assert_eq!(
        wrap("the quick brown fox jumps", 10),
        vec!["the quick", "brown fox", "jumps"]
    );
    assert_eq!(wrap("  spaced   out  ", 20), vec!["spaced out"]);
    assert_eq!(wrap("", 8), Vec::<String>::new());
    assert_eq!(wrap("abcdefghij kl", 4), vec!["abcd", "efgh", "ij", "kl"]);
}

#[test]
fn no_wrapped_line_is_wider_than_its_width_property() {
    let text =
        "Vulpine hears the room, decides in under a second, and answers aloud: a transcript \
                that is long enough to wrap many times over at every width tried here, with some \
                verylongwordsthatmustbecutatthewidth along the way.";
    for width in 1..90 {
        let lines = wrap(text, width);
        assert!(
            lines.iter().all(|l| l.chars().count() <= width),
            "width {width}"
        );
        let words: String = text.split_whitespace().collect();
        let back: String = lines.iter().flat_map(|l| l.split(' ')).collect();
        assert_eq!(back, words, "every character kept at width {width}");
    }
}
