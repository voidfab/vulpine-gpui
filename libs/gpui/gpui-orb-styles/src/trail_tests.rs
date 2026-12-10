use super::*;
use crate::bands::BANDS;

#[test]
fn packed_values_are_whole_numbers_a_float_holds_exactly() {
    let ring = pack_ring(1.0, 1.0, 1.0);
    assert_eq!(ring as u32 as f32, ring);
    assert!((ring as u32) < (1 << 24));
    let pair = pack_levels(&[7; 8]);
    assert!(pair < 16_777_216.0 && pair.fract() == 0.0);
    assert_eq!(pair as u32, (1 << 24) - 1);
}

#[test]
fn a_ring_unpacks_to_what_went_in() {
    let w = pack_ring(0.5, 0.5, 1.0) as u32;
    assert_eq!(((w >> 14) - 1) as f64 / 128.0, 0.5);
    assert_eq!((w >> 7) & 127, 64);
    assert_eq!(w & 127, 127);
}

#[test]
fn an_onset_starts_a_ring_that_ages_and_dies() {
    let mut r = Rings::default();
    assert!(r.at_rest());
    let first = r.step(1.0 / 60.0, 0.9, 0.8, 0.5, false);
    assert!(first[0] > 0.0 && first[1] == 0.0);
    // a falling envelope is not a new syllable
    let again = r.step(1.0 / 60.0, 0.6, 0.8, 0.5, false);
    assert_eq!(again[1], 0.0);
    // a second syllable is a second ring, the newest in slot 0
    let second = r.step(1.0 / 60.0, 1.0, 0.4, 0.5, false);
    assert!(second[1] > 0.0);
    assert!(
        ((second[0] as u32) >> 14) < ((second[1] as u32) >> 14),
        "slot 0 is the younger"
    );
    let mut last = second;
    for _ in 0..(RING_LIFE * 60.0) as usize + 2 {
        last = r.step(1.0 / 60.0, 0.0, 0.0, 0.5, false);
    }
    assert_eq!(last, [0.0; RINGS]);
    assert!(r.at_rest());
}

#[test]
fn only_four_rings_live_and_still_drops_them() {
    let mut r = Rings::default();
    for _ in 0..6 {
        r.step(0.01, 0.0, 0.0, 0.5, false);
        r.step(0.01, 1.0, 0.9, 0.5, false);
    }
    let out = r.step(0.01, 0.0, 0.0, 0.5, false);
    assert!(out.iter().all(|s| *s > 0.0));
    assert_eq!(r.step(0.01, 1.0, 1.0, 0.5, true), [0.0; RINGS]);
    assert!(r.at_rest());
}

#[test]
fn the_strip_scrolls_the_loudest_moment_of_each_band_and_comes_to_rest() {
    let mut s = Strip::default();
    assert!(s.at_rest());
    let mut hum = [0.0; BANDS];
    hum[3] = 0.4;
    let mut loud = hum;
    loud[3] = 1.0;
    loud[12] = 0.9;
    let mut out = ([0.0; COLUMNS * PARAMS_PER_COLUMN], 0.0);
    for k in 0..12 {
        out = s.step(1.0 / 60.0, if k == 3 { &loud } else { &hum }, false);
    }
    assert!(!s.at_rest());
    assert!(out.1 >= 0.0 && out.1 < 1.0);
    // the newest finished column is the last pair; its band 3 kept the loud moment (7), band 12 (upper half, slot 4)
    let low = out.0[2 * COLUMNS - 2] as u32;
    let high = out.0[2 * COLUMNS - 1] as u32;
    assert_eq!((low >> 9) & 7, 7, "band 3 peaked at 1.0");
    assert_eq!((high >> 12) & 7, 6, "band 12 peaked at 0.9");
    assert_eq!(low & 7, 0, "band 0 stayed silent");
    for _ in 0..(COLUMNS as f64 * COLUMN * 60.0) as usize + 120 {
        out = s.step(1.0 / 60.0, &[0.0; BANDS], false);
    }
    assert!(s.at_rest(), "{out:?}");
    assert_eq!(out.0, [0.0; COLUMNS * PARAMS_PER_COLUMN]);
    s.step(1.0 / 60.0, &loud, false);
    assert_eq!(
        s.step(1.0 / 60.0, &loud, true).0,
        [0.0; COLUMNS * PARAMS_PER_COLUMN]
    );
    assert!(s.at_rest());
}
