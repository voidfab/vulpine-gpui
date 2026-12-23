use super::*;

/// The cut is the identity at progress 0 and at 1, whatever its seed, slice count or size.
#[test]
fn the_cut_is_the_identity_at_both_ends() {
    let mut out = Vec::new();
    for seed in 0..200u32 {
        for n in MIN_SLICES..=MAX_SLICES {
            let cut = SliceCut {
                slices: n,
                ..SliceCut::new(seed, 10.0 + seed as f32)
            };
            for p in [0.0, -0.5, f32::NAN, 1.0, 1.5] {
                cut.at(p, &mut out);
                assert_eq!(out.len(), usize::from(n));
                assert!(is_identity(&out), "seed {seed}, {n} slices at {p}: {out:?}");
            }
        }
    }
}

#[test]
fn it_cuts_five_to_nine_bands_that_tile_the_height() {
    let mut counts = std::collections::BTreeSet::new();
    for seed in 0..500u32 {
        let cut = SliceCut::new(seed, 20.0);
        let n = cut.count();
        assert!((5..=9).contains(&n));
        counts.insert(n);
        let mut top = 0.0;
        for i in 0..n {
            let (a, b) = cut.band(i);
            assert!(
                (a - top).abs() < 1e-6 && b > a,
                "seed {seed} band {i}: {a}..{b}"
            );
            top = b;
        }
        assert_eq!(top, 1.0);
    }
    assert_eq!(counts.len(), 5, "every count from 5 to 9 comes up");
}

/// The cut opens: early on most slices have jumped and carry a fringe (every cut moves some), within the widest jump.
#[test]
fn early_on_the_slices_jump_with_a_fringe() {
    let mut out = Vec::new();
    let (mut moved, mut all) = (0, 0);
    for seed in 0..100u32 {
        let cut = SliceCut::new(seed, 24.0);
        cut.at(0.15, &mut out);
        let here = out
            .iter()
            .filter(|s| s.dx.abs() > 1.0 && s.fringe > 0.5)
            .count();
        assert!(here > 0, "seed {seed}: {out:?}");
        moved += here;
        all += out.len();
        assert!(out
            .iter()
            .all(|s| s.dx.abs() <= 24.0 && s.fringe <= 4.0 + 1e-4));
    }
    assert!(moved * 4 >= all * 3, "{moved} of {all} slices moved");
}

/// The heal follows the mosh's rules: a healed slice stays healed, more heal as the cut goes on, all by HEAL_ALL.
#[test]
fn a_healed_slice_stays_healed_and_all_heal_by_the_mosh_heal_all() {
    let mut out = Vec::new();
    for seed in 0..100u32 {
        let cut = SliceCut::new(seed, 24.0);
        let mut healed = vec![false; cut.count()];
        for step in 0..=200 {
            let p = step as f32 / 200.0;
            cut.at(p, &mut out);
            for (was, s) in healed.iter_mut().zip(&out) {
                assert!(!*was || s.healed, "seed {seed}: a slice unhealed at {p}");
                if s.healed {
                    assert_eq!((s.dx, s.fringe), (0.0, 0.0));
                }
                *was = s.healed;
            }
            if p >= mosh::HEAL_ALL {
                assert!(out.iter().all(|s| s.healed));
            }
        }
    }
}

#[test]
fn a_cut_lasts_under_two_hundred_ms_and_then_asks_no_frame() {
    const { assert!(DURATION < 0.2) };
    assert!(SliceCut::needs_frame(5.0, 5.0) && SliceCut::needs_frame(5.0, 5.1));
    assert!(!SliceCut::needs_frame(5.0, 5.0 + DURATION));
    assert!(!SliceCut::needs_frame(5.0, 4.9) && !SliceCut::needs_frame(5.0, 60.0));
    assert_eq!(SliceCut::progress(5.0, 5.0 + DURATION), 1.0);
    let mut out = Vec::new();
    SliceCut::new(3, 30.0).at(SliceCut::progress(5.0, 5.0 + DURATION), &mut out);
    assert!(is_identity(&out));
}
