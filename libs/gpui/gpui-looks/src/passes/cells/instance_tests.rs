//! The 8-byte instance holds every field it names, exactly, at every edge.

use super::*;

fn every() -> Vec<Fields> {
    let mut out = Vec::new();
    for slot in [0u16, 1, 94, 95, 2047, MAX_SLOTS - 1] {
        for (underline, strike) in [(false, false), (true, false), (false, true), (true, true)] {
            for ink in [[0, 0, 0], [255, 255, 255], [1, 2, 3], [0xff, 0x80, 0x01]] {
                for light in [0u8, 1, 64, FULL, 200, 255] {
                    for fill in [0u16, 1, 0xf800, 0x07e0, 0x001f, 0xffff] {
                        out.push(Fields {
                            slot,
                            underline,
                            strike,
                            ink,
                            light,
                            fill,
                        });
                    }
                }
            }
        }
    }
    out
}

#[test]
fn an_instance_is_eight_bytes() {
    assert_eq!(std::mem::size_of::<Instance>(), Instance::BYTES);
    assert_eq!(Instance::BYTES, 8);
}

#[test]
fn every_field_round_trips_through_the_eight_bytes() {
    let all = every();
    assert!(all.len() > 3000);
    for f in all {
        assert_eq!(Instance::pack(f).fields(), f, "{f:?}");
    }
}

#[test]
fn the_bytes_are_two_little_endian_words_in_the_shaders_layout() {
    let f = Fields {
        slot: 0x1abc,
        underline: true,
        strike: false,
        ink: [0x11, 0x22, 0x33],
        light: FULL,
        fill: 0xbeef,
    };
    let i = Instance::pack(f);
    // word 0: slot | underline << 13 | red << 16 | green << 24
    assert_eq!(i.words[0], 0x1abc | 1 << 13 | 0x11 << 16 | 0x22 << 24);
    // word 1: blue | light << 8 | fill << 16
    assert_eq!(i.words[1], 0x33 | 128 << 8 | 0xbeef << 16);
    let b = i.bytes();
    assert_eq!(u32::from_le_bytes([b[0], b[1], b[2], b[3]]), i.words[0]);
    assert_eq!(u32::from_le_bytes([b[4], b[5], b[6], b[7]]), i.words[1]);
}

#[test]
fn a_slot_past_the_thirteen_bits_is_clamped_and_never_sets_a_line() {
    let i = Instance::pack(Fields {
        slot: u16::MAX,
        ..Fields::default()
    });
    let f = i.fields();
    assert_eq!(f.slot, MAX_SLOTS - 1);
    assert!(
        !f.underline && !f.strike,
        "the slot never leaks into the line bits: {f:?}"
    );
}

#[test]
fn the_light_byte_holds_one_exactly_and_clamps_the_rest() {
    assert_eq!(light_byte(0.0), 0);
    assert_eq!(light_byte(1.0), FULL);
    assert_eq!(light_of(FULL), 1.0);
    assert_eq!(light_byte(0.5), 64);
    assert_eq!(light_byte(-3.0), 0);
    assert_eq!(light_byte(9.0), 255);
    assert_eq!(light_byte(f32::NAN), 0);
    assert_eq!(light_byte(f32::INFINITY), 255);
    for b in 0..=255u8 {
        assert_eq!(light_byte(light_of(b)), b, "byte {b} round-trips");
    }
}

#[test]
fn a_fill_is_565_and_black_is_never_none() {
    assert_eq!(fill565([255, 255, 255]), 0xffff);
    assert_eq!(fill565([255, 0, 0]), 0xf800);
    assert_eq!(fill565([0, 255, 0]), 0x07e0);
    assert_eq!(fill565([0, 0, 255]), 0x001f);
    assert_eq!(fill565([0, 0, 0]), 0x0001, "black is a fill, not none");
    assert_eq!(rgb_of565(0xffff), [255, 255, 255]);
    assert_eq!(rgb_of565(0xf800), [255, 0, 0]);
    for rgb in [[0x12, 0x34, 0x56], [0xff, 0x80, 0x01], [200, 100, 50]] {
        let back = rgb_of565(fill565(rgb));
        for c in 0..3 {
            assert!(back[c].abs_diff(rgb[c]) <= 8, "{rgb:?} -> {back:?}");
        }
    }
}
