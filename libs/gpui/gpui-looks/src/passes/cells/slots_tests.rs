//! The atlas's slots: printable ASCII at fixed slots, every other character in a least-recently used region, never two
//! characters in one slot, the oldest given up first when the region is full.

use super::*;

#[test]
fn printable_ascii_has_fixed_slots_and_costs_nothing() {
    let mut s = Slots::new(256);
    assert_eq!(s.place(' '), Placed::Ascii(0));
    assert_eq!(s.place('A'), Placed::Ascii(33));
    assert_eq!(s.place('~'), Placed::Ascii(94));
    assert_eq!(s.get('A'), Some(33));
    assert_eq!(s.held(), 0, "ASCII never enters the region");
}

#[test]
fn another_character_takes_the_next_free_slot_once() {
    let mut s = Slots::new(256);
    assert_eq!(
        s.place('é'),
        Placed::Fresh {
            slot: ASCII_SLOTS,
            evicted: None
        }
    );
    assert_eq!(
        s.place('→'),
        Placed::Fresh {
            slot: ASCII_SLOTS + 1,
            evicted: None
        }
    );
    assert_eq!(s.place('é'), Placed::Held(ASCII_SLOTS), "placed once");
    assert_eq!(s.get('→'), Some(ASCII_SLOTS + 1));
    assert_eq!(s.get('←'), None);
    assert_eq!(s.held(), 2);
}

#[test]
fn a_full_region_gives_up_its_least_recently_used_slot() {
    // room for three past ASCII
    let mut s = Slots::new(ASCII_SLOTS + 3);
    for ch in ['α', 'β', 'γ'] {
        assert!(matches!(s.place(ch), Placed::Fresh { evicted: None, .. }));
    }
    // α used again: β is now the oldest
    assert_eq!(s.place('α'), Placed::Held(ASCII_SLOTS));
    // entries() reads without using; get() counts as a use, so only γ is touched
    let beta = s
        .entries()
        .find(|(c, _)| *c == 'β')
        .map(|(_, slot)| slot)
        .expect("held");
    s.get('γ');
    assert_eq!(
        s.place('δ'),
        Placed::Fresh {
            slot: beta,
            evicted: Some('β')
        }
    );
    assert_eq!(s.get('β'), None, "β gave its slot up");
    assert_eq!(s.get('δ'), Some(beta));
    assert_eq!(s.held(), 3);
}

#[test]
fn no_two_characters_ever_share_a_slot_property() {
    let mut s = Slots::new(ASCII_SLOTS + 40);
    let mut state = 0x1234_5678u32;
    for _ in 0..5_000 {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        let ch = char::from_u32(0x3b1 + state % 90).expect("greek and beyond");
        s.place(ch);
        let mut seen = std::collections::HashMap::new();
        for (c, slot) in s.entries() {
            assert!(slot >= ASCII_SLOTS && slot < s.capacity(), "{c} at {slot}");
            if let Some(other) = seen.insert(slot, c) {
                panic!("{c} and {other} share slot {slot}");
            }
        }
        assert!(s.held() <= usize::from(s.capacity() - ASCII_SLOTS));
    }
}

#[test]
fn the_capacity_is_kept_between_ascii_and_the_instance_bits() {
    assert_eq!(Slots::new(0).capacity(), ASCII_SLOTS + 1);
    assert_eq!(
        Slots::new(u16::MAX).capacity(),
        crate::passes::cells::instance::MAX_SLOTS
    );
    assert_eq!(Slots::new(2048).capacity(), 2048);
}

#[test]
fn clear_starts_the_region_again() {
    let mut s = Slots::new(256);
    s.place('é');
    s.clear();
    assert_eq!(s.held(), 0);
    assert_eq!(
        s.place('ß'),
        Placed::Fresh {
            slot: ASCII_SLOTS,
            evicted: None
        }
    );
}

#[test]
fn a_full_region_never_gives_up_a_slot_this_frame_uses() {
    let mut s = Slots::new(ASCII_SLOTS + 1);
    let fallback = Slots::ascii(FALLBACK).expect("ASCII");
    s.begin_frame();
    assert_eq!(
        s.place('é'),
        Placed::Fresh {
            slot: ASCII_SLOTS,
            evicted: None
        }
    );
    assert_eq!(
        s.place('ñ'),
        Placed::Overflow(fallback),
        "é is in this frame"
    );
    assert_eq!(s.get('é'), Some(ASCII_SLOTS), "é kept its slot");
    // the next frame shows only ñ: é, last used in the frame before, may go
    s.begin_frame();
    assert_eq!(
        s.place('ñ'),
        Placed::Fresh {
            slot: ASCII_SLOTS,
            evicted: Some('é')
        }
    );
}

#[test]
fn within_a_frame_every_placed_character_keeps_its_slot_property() {
    let mut s = Slots::new(ASCII_SLOTS + 8);
    let mut state = 0x9e37_79b9u32;
    for _ in 0..300 {
        s.begin_frame();
        let mut placed: Vec<(char, u16)> = Vec::new();
        for _ in 0..12 {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            let ch = char::from_u32(0xe0 + state % 24).expect("latin-1");
            let slot = s.place(ch).slot();
            placed.push((ch, slot));
        }
        // every character placed in the frame still holds the slot it was given (or drew the fallback)
        let fallback = Slots::ascii(FALLBACK).expect("ASCII");
        for (ch, slot) in &placed {
            if *slot != fallback {
                let held = s.entries().find(|(c, _)| c == ch).map(|(_, slot)| slot);
                assert_eq!(held, Some(*slot), "{ch} lost slot {slot} within its frame");
            }
        }
    }
}
