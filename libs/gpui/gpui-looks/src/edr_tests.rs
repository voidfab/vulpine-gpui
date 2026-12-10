use super::*;

#[test]
fn pq_round_trips_and_hits_its_published_points() {
    for nits in [0.1f32, 1.0, 100.0, 203.0, 1000.0, 4000.0, 10_000.0] {
        let back = pq_decode(pq_encode(nits));
        assert!(
            (back - nits).abs() <= nits * 1e-3 + 1e-3,
            "{nits} -> {back}"
        );
    }
    // ST 2084: 100 nits encodes to about 0.508, 1000 nits to about 0.752, 10000 nits to 1.
    assert!(
        (pq_encode(100.0) - 0.508).abs() < 2e-3,
        "{}",
        pq_encode(100.0)
    );
    assert!(
        (pq_encode(1000.0) - 0.752).abs() < 2e-3,
        "{}",
        pq_encode(1000.0)
    );
    assert!((pq_encode(10_000.0) - 1.0).abs() < 1e-5);
}

#[test]
fn a_target_that_holds_the_source_changes_nothing() {
    let eetf = Eetf::new(4.0, 4.0);
    assert!(eetf.is_identity());
    for v in [0.0, 0.3, 1.0, 2.5, 4.0] {
        assert_eq!(eetf.map(v), v);
    }
    assert!(Eetf::new(4.0, 16.0).is_identity());
}

#[test]
fn the_roll_off_is_monotonic_lands_on_the_target_and_leaves_the_low_end_alone() {
    for target in [1.0f32, 1.6, 2.0, 3.0] {
        let eetf = Eetf::new(4.0, target);
        let mut last = 0.0;
        for i in 0..=400 {
            let v = 4.0 * i as f32 / 400.0;
            let out = eetf.map(v);
            assert!(
                out + 1e-5 >= last,
                "target {target}: {v} -> {out} after {last}"
            );
            assert!(out <= target + 1e-4, "target {target}: {v} -> {out}");
            last = out;
        }
        assert!(
            (eetf.map(4.0) - target).abs() < 2e-2 * target,
            "target {target}: peak -> {}",
            eetf.map(4.0)
        );
        // Under the knee the curve is the identity: a quarter of white is untouched at every target.
        assert!(
            (eetf.map(0.25) - 0.25).abs() < 1e-3,
            "target {target}: {}",
            eetf.map(0.25)
        );
    }
    // The knee: SDR white survives a 2x target exactly, the 4x core rolls into it.
    let two = Eetf::new(4.0, 2.0);
    assert!((two.map(1.0) - 1.0).abs() < 1e-3, "{}", two.map(1.0));
    assert!(two.map(3.0) > 1.8 && two.map(3.0) < 2.0, "{}", two.map(3.0));
}

#[test]
fn the_roll_off_keeps_the_hue_and_the_clip_does_not() {
    // A hot orange core at 4x: the clip to 2 turns it toward yellow (its channel ratios change); the roll-off scales
    // every channel by one factor.
    let core = [4.0, 1.6, 0.4];
    let clipped = fit(core, RollOff::Clip, 4.0, 2.0);
    assert_eq!(clipped, [2.0, 1.6, 0.4]);
    let rolled = fit(core, RollOff::Bt2390, 4.0, 2.0);
    let ratio = |p: [f32; 3]| [p[1] / p[0], p[2] / p[0]];
    let (want, got) = (ratio(core), ratio(rolled));
    assert!(
        (want[0] - got[0]).abs() < 1e-5 && (want[1] - got[1]).abs() < 1e-5,
        "{rolled:?}"
    );
    assert!(rolled[0] <= 2.0 + 1e-4 && rolled[0] > 1.9, "{rolled:?}");
    assert!(
        (ratio(clipped)[0] - want[0]).abs() > 0.3,
        "the clip shifts the hue"
    );
    assert_eq!(fit([0.0, 0.0, 0.0], RollOff::Bt2390, 4.0, 2.0), [0.0; 3]);
}

#[test]
fn the_target_is_the_live_headroom_never_under_white() {
    assert_eq!(Headroom::SDR.target(), 1.0);
    assert!(!Headroom::SDR.can_edr());
    let xdr = Headroom {
        current: 2.7,
        potential: 16.0,
        reference: None,
    };
    assert!(xdr.can_edr());
    assert_eq!(xdr.target(), 2.7);
    let odd = Headroom {
        current: f32::NAN,
        potential: 16.0,
        reference: None,
    };
    assert_eq!(odd.target(), 1.0);
    let under = Headroom {
        current: 0.5,
        ..xdr
    };
    assert_eq!(under.target(), 1.0);
}

#[test]
fn srgb_encoding_extends_by_symmetry() {
    assert_eq!(encode_srgb(0.0), 0.0);
    assert!((encode_srgb(1.0) - 1.0).abs() < 1e-6);
    assert!((encode_srgb(0.5) - 0.7354).abs() < 1e-3);
    assert!(encode_srgb(4.0) > 1.0);
    assert!((encode_srgb(-0.5) + encode_srgb(0.5)).abs() < 1e-6);
}

#[test]
fn an_edr_view_costs_its_drawables_and_its_source() {
    let size = (1680, 1040);
    let px = 1680u64 * 1040;
    assert_eq!(view_bytes(size, 4, false), 3 * 4 * px);
    assert_eq!(view_bytes(size, 8, true), 3 * 8 * px + 8 * px);
}

// The white-keeping roll-off. BT.2390 at a 1.0 target takes UI white to about 0.81 (the SDR screen's UI greys beside
// the glow); this one leaves everything at or under white alone and bends only the light past it into the headroom
// left, so an SDR screen keeps UI white at exactly 1.0.
#[test]
fn keep_white_leaves_ui_white_and_everything_under_it_alone_on_any_target() {
    for target in [1.0f32, 1.3, 2.0, 4.0, 16.0] {
        for v in [0.0f32, 0.2, 0.5, 0.81, 1.0] {
            let got = fit([v, v * 0.5, v * 0.25], RollOff::KeepWhite, 4.0, target);
            assert_eq!(got, [v, v * 0.5, v * 0.25], "{v} at {target}");
        }
    }
    // BT.2390, for the record: white at a 1.0 target is not white.
    assert!(fit([1.0; 3], RollOff::Bt2390, 4.0, 1.0)[0] < 0.9);
}

#[test]
fn keep_white_bends_light_past_white_into_the_headroom_hue_kept_and_monotonic() {
    for target in [1.0f32, 1.2, 2.0, 3.0] {
        let mut last = 1.0f32;
        for i in 0..=300 {
            let v = 1.0 + 3.0 * i as f32 / 300.0;
            let top = keep_white(v, 4.0, target);
            assert!(
                top >= last - 1e-5,
                "monotonic at {v} to {target}: {top} < {last}"
            );
            assert!(top <= target.max(1.0) + 1e-4, "{v} to {target}: {top}");
            last = top;
        }
        // The source's peak lands on the target; past the peak stays there.
        assert!(
            (keep_white(4.0, 4.0, target) - target).abs() < 1e-3,
            "{target}"
        );
        assert!(
            (keep_white(9.0, 4.0, target) - target).abs() < 1e-3,
            "{target}"
        );
    }
    // Just past white the curve leaves at slope one (no kink where UI white meets the glow) when there is room.
    let d = keep_white(1.001, 4.0, 2.0) - keep_white(1.0, 4.0, 2.0);
    assert!((d / 0.001 - 1.0).abs() < 0.02, "{d}");
    // A target that holds the source changes nothing.
    assert_eq!(keep_white(3.0, 4.0, 4.0), 3.0);
    assert_eq!(keep_white(3.0, 4.0, 16.0), 3.0);
    // The hue holds: one factor on every channel.
    let core = [4.0, 1.6, 0.4];
    let got = fit(core, RollOff::KeepWhite, 4.0, 2.0);
    assert!(
        (got[1] / got[0] - 0.4).abs() < 1e-5 && (got[2] / got[0] - 0.1).abs() < 1e-5,
        "{got:?}"
    );
    assert!((got[0] - 2.0).abs() < 1e-3, "{got:?}");
}

#[test]
fn keep_white_is_a_roll_off_choice_with_its_own_code() {
    assert!(RollOff::ALL.contains(&RollOff::KeepWhite));
    let codes: std::collections::HashSet<u32> = RollOff::ALL.iter().map(|r| r.code()).collect();
    assert_eq!(codes.len(), RollOff::ALL.len());
    assert_ne!(
        RollOff::KeepWhite.code(),
        2,
        "2 is the split's code in the pass"
    );
}
