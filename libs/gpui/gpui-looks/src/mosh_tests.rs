//! The datamosh's rules. The first test: at progress 1 the mosh is the clean incoming frame.

use super::*;

fn checker(w: u32, h: u32, cell: u32, a: [f32; 4], b: [f32; 4]) -> FloatImage {
    FloatImage::from_fn(w, h, |x, y| {
        if ((x / cell) + (y / cell)).is_multiple_of(2) {
            a
        } else {
            b
        }
    })
}

fn stripes(w: u32, h: u32, shift: u32) -> FloatImage {
    FloatImage::from_fn(w, h, |x, _| {
        let t = (((x + shift) / 6) % 2) as f32;
        [t, 0.3, 1.0 - t, 1.0]
    })
}

#[test]
fn at_progress_one_the_mosh_is_the_clean_frame() {
    let mut twin = Twin::new(Mosh::HANDOVER);
    let old = checker(64, 48, 8, [0.9, 0.2, 0.1, 1.0], [0.1, 0.1, 0.4, 1.0]);
    let new = stripes(64, 48, 3);
    let mut acc = old.clone();
    for k in 0..=10 {
        acc = twin.decode(&acc, &new, &old, k as f32 / 10.0);
    }
    assert_eq!(acc, new, "every block healed at the end");
}

#[test]
fn at_progress_zero_the_old_texture_is_dragged_not_replaced() {
    let mut twin = Twin::new(Mosh::HANDOVER);
    let old = checker(64, 48, 8, [0.9, 0.2, 0.1, 1.0], [0.1, 0.1, 0.4, 1.0]);
    let new = stripes(64, 48, 3);
    let first = twin.decode(&old, &new, &old, 0.0);
    assert_ne!(first, new, "the first frame is not the new look");
    let from_old = first.px.iter().filter(|p| old.px.contains(p)).count();
    assert_eq!(
        from_old,
        first.px.len(),
        "every pixel is the old look's texture"
    );
}

#[test]
fn healing_is_monotone_and_complete() {
    let m = Mosh::HANDOVER;
    let (cols, rows) = m.blocks((1280, 800));
    let healed = |p: f32| {
        (0..rows)
            .flat_map(|by| (0..cols).map(move |bx| (bx, by)))
            .filter(|&(bx, by)| m.healed(bx, by, 0.0, p))
            .count()
    };
    let mut last = 0;
    for k in 0..=20 {
        let n = healed(k as f32 / 20.0);
        assert!(
            n >= last,
            "a healed block stays healed ({k}/20: {n} < {last})"
        );
        last = n;
    }
    assert_eq!(healed(0.0), 0, "nothing heals on the first frame");
    assert_eq!(healed(HEAL_ALL), (cols * rows) as usize);
    let early = healed(HEAL_FROM) as f32 / (cols * rows) as f32;
    assert!(
        (early - m.heal_rate).abs() < 0.03,
        "the trickle is about the heal rate: {early}"
    );
}

#[test]
fn a_poor_match_heals_only_from_the_middle() {
    let m = Mosh::HANDOVER;
    let (bx, by) = (0..64)
        .map(|i| (i, 0))
        .find(|&(x, y)| block_hash(x, y) > 0.5)
        .expect("a late block");
    assert!(
        !m.healed(bx, by, 1.0, 0.3),
        "the first half drags whatever the error"
    );
    assert!(
        m.healed(bx, by, 1.0, 0.5),
        "from the middle a poor match falls back to the clean frame"
    );
    assert!(!m.healed(bx, by, 0.0, 0.5), "a good match keeps dragging");
}

#[test]
fn a_shifted_picture_is_found_and_a_flat_one_keeps_still() {
    let twin = Twin::new(Mosh::HANDOVER);
    let reference = stripes(96, 64, 0);
    let cur = stripes(96, 64, 4);
    let mv = twin.estimate(&cur, &reference, 2, 1);
    assert_eq!(
        (mv.dx, mv.dy),
        (4, 0),
        "stripes moved four pixels are found four pixels on"
    );
    assert!(mv.err < 1e-6);
    let flat = FloatImage::from_fn(96, 64, |_, _| [0.5, 0.5, 0.5, 1.0]);
    let still = twin.estimate(&flat, &flat, 2, 1);
    assert_eq!(
        (still.dx, still.dy),
        (0, 0),
        "the length bias keeps a flat block still"
    );
}

#[test]
fn the_drift_flows_in_sheets_and_fades_by_the_end() {
    let m = Mosh::HANDOVER;
    assert_eq!(m.drift_step(0.0), 2);
    assert_eq!(m.drift_step(HEAL_ALL), 0);
    assert_eq!(
        drift_direction(0, 0),
        drift_direction(3, 3),
        "one direction a 4 x 4 patch"
    );
    let dirs: std::collections::HashSet<(i32, i32)> = (0..16)
        .flat_map(|y| (0..16).map(move |x| drift_direction(x * 4, y * 4)))
        .collect();
    assert!(
        dirs.len() >= 6,
        "the patches take most directions: {dirs:?}"
    );
    let still = Mosh {
        drift: 0.0,
        ..Mosh::HANDOVER
    };
    assert_eq!(still.drift_step(0.0), 0);
}

#[test]
fn the_block_hash_spreads_over_the_unit() {
    let n = 4096;
    let below: usize = (0..64)
        .flat_map(|y| (0..64).map(move |x| (x, y)))
        .filter(|&(x, y)| block_hash(x, y) < 0.5)
        .count();
    let share = below as f32 / n as f32;
    assert!(
        (share - 0.5).abs() < 0.05,
        "half the blocks under 0.5: {share}"
    );
}

/// A block healed by a poor match stays healed when its match turns good on a later frame (the incoming scene
/// moved), so a moving subject never flicks a healed block back to dragged texture.
#[test]
fn a_heal_stays_latched_when_the_match_turns_good() {
    let mut twin = Twin::new(Mosh::HANDOVER);
    let old = checker(64, 48, 8, [0.9, 0.2, 0.1, 1.0], [0.1, 0.1, 0.4, 1.0]);
    let new = stripes(64, 48, 3);
    // From the middle on, the stripes match the checker poorly: blocks heal by error.
    let first = twin.decode(&old, &new, &old, 0.5);
    let healed: Vec<bool> = twin.latched().to_vec();
    assert!(
        healed.iter().any(|h| *h),
        "some block healed by a poor match"
    );
    // The next frame's incoming picture is the reference itself: every match is perfect, the error is 0.
    let next = twin.decode(&first, &old, &old, 0.52);
    let (cols, _) = Mosh::HANDOVER.blocks((64, 48));
    for (i, h) in healed.iter().enumerate() {
        assert!(!h || twin.latched()[i], "block {i} unlatched");
        if *h {
            let (bx, by) = (i as u32 % cols, i as u32 / cols);
            let p = next.at((bx * 16 + 5) as i32, (by * 16 + 5) as i32);
            assert_eq!(
                p,
                old.at((bx * 16 + 5) as i32, (by * 16 + 5) as i32),
                "block {i} shows the clean frame"
            );
        }
    }
    // The rule alone, without the latch, would have let those blocks go back to dragging.
    let unlatched = healed
        .iter()
        .enumerate()
        .filter(|(i, h)| {
            **h && !Mosh::HANDOVER.healed(*i as u32 % cols, *i as u32 / cols, 0.0, 0.52)
        })
        .count();
    assert!(unlatched > 0, "the case the latch exists for");
}
