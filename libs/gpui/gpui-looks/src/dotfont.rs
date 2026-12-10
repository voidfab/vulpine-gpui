//! A 5 x 7 dot font, drawn here from ASCII art (`#` a dot), never a font file: A to Z, 0 to 9, a space and a few
//! marks (`- . : / %`). Each row is a byte, its five low bits the dots left to right.

/// A glyph's width and height in dots.
pub const COLS: usize = 5;
pub const ROWS: usize = 7;

/// Each glyph's seven rows, top first, separated by spaces.
const ART: [(char, &str); 42] = [
    ('A', ".###. #...# #...# ##### #...# #...# #...#"),
    ('B', "####. #...# #...# ####. #...# #...# ####."),
    ('C', ".###. #...# #.... #.... #.... #...# .###."),
    ('D', "####. #...# #...# #...# #...# #...# ####."),
    ('E', "##### #.... #.... ####. #.... #.... #####"),
    ('F', "##### #.... #.... ####. #.... #.... #...."),
    ('G', ".###. #...# #.... #.### #...# #...# .####"),
    ('H', "#...# #...# #...# ##### #...# #...# #...#"),
    ('I', ".###. ..#.. ..#.. ..#.. ..#.. ..#.. .###."),
    ('J', "..### ...#. ...#. ...#. ...#. #..#. .##.."),
    ('K', "#...# #..#. #.#.. ##... #.#.. #..#. #...#"),
    ('L', "#.... #.... #.... #.... #.... #.... #####"),
    ('M', "#...# ##.## #.#.# #.#.# #...# #...# #...#"),
    ('N', "#...# #...# ##..# #.#.# #..## #...# #...#"),
    ('O', ".###. #...# #...# #...# #...# #...# .###."),
    ('P', "####. #...# #...# ####. #.... #.... #...."),
    ('Q', ".###. #...# #...# #...# #.#.# #..#. .##.#"),
    ('R', "####. #...# #...# ####. #.#.. #..#. #...#"),
    ('S', ".#### #.... #.... .###. ....# ....# ####."),
    ('T', "##### ..#.. ..#.. ..#.. ..#.. ..#.. ..#.."),
    ('U', "#...# #...# #...# #...# #...# #...# .###."),
    ('V', "#...# #...# #...# #...# #...# .#.#. ..#.."),
    ('W', "#...# #...# #...# #.#.# #.#.# #.#.# .#.#."),
    ('X', "#...# #...# .#.#. ..#.. .#.#. #...# #...#"),
    ('Y', "#...# #...# .#.#. ..#.. ..#.. ..#.. ..#.."),
    ('Z', "##### ....# ...#. ..#.. .#... #.... #####"),
    ('0', ".###. #...# #..## #.#.# ##..# #...# .###."),
    ('1', "..#.. .##.. ..#.. ..#.. ..#.. ..#.. .###."),
    ('2', ".###. #...# ....# ...#. ..#.. .#... #####"),
    ('3', "##### ...#. ..#.. ...#. ....# #...# .###."),
    ('4', "...#. ..##. .#.#. #..#. ##### ...#. ...#."),
    ('5', "##### #.... ####. ....# ....# #...# .###."),
    ('6', "..##. .#... #.... ####. #...# #...# .###."),
    ('7', "##### ....# ...#. ..#.. .#... .#... .#..."),
    ('8', ".###. #...# #...# .###. #...# #...# .###."),
    ('9', ".###. #...# #...# .#### ....# ...#. .##.."),
    (' ', "..... ..... ..... ..... ..... ..... ....."),
    ('-', "..... ..... ..... .###. ..... ..... ....."),
    ('.', "..... ..... ..... ..... ..... .##.. .##.."),
    (':', "..... .##.. .##.. ..... .##.. .##.. ....."),
    ('/', "....# ....# ...#. ..#.. .#... #.... #...."),
    ('%', "##... ##..# ...#. ..#.. .#... #..## ...##"),
];

/// The rows of `c`'s glyph (upper-cased), each row's five low bits its dots left to right; blank when the font
/// lacks it.
pub fn glyph(c: char) -> [u8; ROWS] {
    let c = c.to_ascii_uppercase();
    let mut rows = [0u8; ROWS];
    if let Some((_, art)) = ART.iter().find(|(k, _)| *k == c) {
        for (r, line) in art.split_whitespace().take(ROWS).enumerate() {
            rows[r] = line
                .bytes()
                .fold(0u8, |bits, b| bits << 1 | u8::from(b == b'#'));
        }
    }
    rows
}

/// Whether the font draws `c` (upper-cased).
pub fn has(c: char) -> bool {
    let c = c.to_ascii_uppercase();
    ART.iter().any(|(k, _)| *k == c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_glyph_is_five_by_seven_and_distinct() {
        for (c, art) in &ART {
            let rows: Vec<&str> = art.split_whitespace().collect();
            assert_eq!(rows.len(), ROWS, "{c}: seven rows");
            assert!(
                rows.iter().all(|row| row.len() == COLS),
                "{c}: five dots a row"
            );
        }
        for (i, (a, _)) in ART.iter().enumerate() {
            for (b, _) in &ART[i + 1..] {
                assert_ne!(a, b, "{a} twice");
                if *a != ' ' && *b != ' ' {
                    assert_ne!(glyph(*a), glyph(*b), "{a} and {b} draw the same");
                }
            }
        }
    }

    #[test]
    fn lower_case_reads_as_upper_and_an_unknown_mark_is_blank() {
        assert_eq!(glyph('a'), glyph('A'));
        assert!(has('k') && !has('~'));
        assert_eq!(glyph('~'), [0; ROWS]);
        assert_eq!(glyph('T')[0], 0b11111);
    }
}
