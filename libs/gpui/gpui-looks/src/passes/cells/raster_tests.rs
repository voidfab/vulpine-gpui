//! IBM Plex Mono drawn into its cells: one advance for every letter, ink where a letter is and none for a space, each
//! letter its own shape.

use super::*;

fn plex() -> Face {
    Face::new(crate::passes::cells::PLEX_MONO.to_vec()).expect("Plex Mono loads")
}

fn ink(bitmap: &[u8]) -> u32 {
    bitmap.iter().map(|v| u32::from(*v)).sum()
}

#[test]
fn a_cell_is_taller_than_wide_and_whole_pixels() {
    let m = plex().metrics(26.0);
    let (w, h) = m.cell;
    assert!((14..=17).contains(&w), "Plex Mono's advance is 0.6 em: {w}");
    assert!(
        h as f32 / w as f32 > 1.8 && (h as f32 / w as f32) < 2.4,
        "{m:?}"
    );
    assert!(m.baseline > h / 2 && m.baseline < h, "{m:?}");
    assert!(
        m.underline.0 > m.baseline && m.underline.0 < h,
        "under the baseline: {m:?}"
    );
    assert!(
        m.strike.0 < m.baseline && m.strike.0 > h / 4,
        "through the x-height: {m:?}"
    );
}

#[test]
fn a_letter_inks_its_cell_and_a_space_does_not() {
    let mut r = Raster::new(plex(), 26.0);
    let (w, h) = r.metrics().cell;
    let m = r.glyph('M');
    assert_eq!(m.len(), (w * h) as usize);
    assert!(ink(&m) > 255 * 20, "M has ink: {}", ink(&m));
    assert_eq!(ink(&r.glyph(' ')), 0);
    assert_eq!(ink(&r.glyph('\n')), 0);
}

#[test]
fn letters_are_their_own_shapes() {
    let mut r = Raster::new(plex(), 26.0);
    let (i, w, o) = (r.glyph('i'), r.glyph('W'), r.glyph('o'));
    assert!(ink(&w) > ink(&i) * 3 / 2, "W carries more ink than i");
    assert_ne!(o, r.glyph('c'), "o and c differ");
    // an underscore sits low, a caret high
    let cw = r.metrics().cell.0 as usize;
    let rows = |b: &[u8]| -> f32 {
        let (mut sum, mut at) = (0.0, 0.0);
        for (k, v) in b.iter().enumerate() {
            sum += f32::from(*v);
            at += f32::from(*v) * (k / cw) as f32;
        }
        at / sum.max(1.0)
    };
    let (low, high) = (r.glyph('_'), r.glyph('^'));
    assert!(rows(&low) > rows(&high) + 8.0);
}

#[test]
fn the_face_draws_the_transcripts_characters() {
    let f = plex();
    for ch in "ABCxyz0129 .,:;!?'\"()[]{}<>/\\-_=+*&%$#@~^|é→".chars() {
        assert!(f.has(ch) || ch == ' ', "Plex Mono draws {ch:?}");
    }
}

#[test]
fn the_grid_in_points_is_its_whole_pixel_cells() {
    let f = plex();
    let [w, h] = f.grid_pt(13.0, 2.0, 80, 24);
    let (cw, ch) = f.metrics(26.0).cell;
    assert_eq!(w, (cw * 80) as f32 / 2.0);
    assert_eq!(h, (ch * 24) as f32 / 2.0);
}
