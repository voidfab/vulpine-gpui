use super::*;

fn track() -> Bounds<Pixels> {
    Bounds::new(point(px(10.0), px(20.0)), size(px(TRACK.0), px(TRACK.1)))
}

#[test]
fn the_glyphs_are_whole_and_square() {
    let (sun, moon) = (sun(), moon());
    assert_eq!((sun.side(), moon.side()), (11, 11));
    assert_eq!(sun.dots().len(), 33);
    assert_eq!(moon.dots().len(), 37);
    // The sun is symmetric left to right; the moon is not.
    let mirrored = |g: &DotGlyph| {
        let mut m: Vec<_> = g
            .dots()
            .iter()
            .map(|&(c, r)| (g.side() - 1 - c, r))
            .collect();
        m.sort_by_key(|&(c, r)| (r, c));
        m
    };
    assert_eq!(mirrored(&sun), sun.dots());
    assert_ne!(mirrored(&moon), moon.dots());
}

#[test]
fn the_knob_is_a_square_inside_the_track_at_either_end() {
    let off = knob_bounds(track(), 0.0, SwitchSize::REGULAR);
    let on = knob_bounds(track(), 1.0, SwitchSize::REGULAR);
    let side = TRACK.1 - 2.0 * KNOB_INSET;
    assert_eq!(off.size, size(px(side), px(side)));
    assert_eq!(
        off.origin,
        point(px(10.0 + KNOB_INSET), px(20.0 + KNOB_INSET))
    );
    assert_eq!(on.origin.x + on.size.width, px(10.0 + TRACK.0 - KNOB_INSET));
    // Past the ends it stays at the ends.
    assert_eq!(knob_bounds(track(), 3.0, SwitchSize::REGULAR), on);
    assert_eq!(knob_bounds(track(), -1.0, SwitchSize::REGULAR), off);
}

#[test]
fn the_rim_rides_the_knobs_edge() {
    let c = (50.0, 50.0);
    for i in 0..16 {
        let a = std::f32::consts::TAU * i as f32 / 16.0;
        let (x, y) = edge_point(c, 20.0, a);
        let (dx, dy) = ((x - c.0).abs(), (y - c.1).abs());
        // Never outside the square, and out at its edge along the axes.
        assert!(dx <= 20.0 + 1e-3 && dy <= 20.0 + 1e-3, "{a}: ({x}, {y})");
        assert!(dx.max(dy) > 17.0, "{a}: ({x}, {y}) is inside the edge");
    }
    let (x, _) = edge_point(c, 20.0, 0.0);
    assert!((x - 70.0).abs() < 1e-3);
}

#[test]
fn the_default_ink_is_dusk_and_a_switch_starts_with_it() {
    assert_eq!(SwitchInk::default(), SwitchInk::dusk());
    let s = dot_switch("s", "Quiet hours", true, sun(), moon());
    assert_eq!(s.ink, SwitchInk::dusk());
    assert!(s.on && s.on_toggle.is_none());
    let s = s.on_toggle(|_, _, _| {});
    assert!(s.on_toggle.is_some());
}

#[test]
fn a_dot_wears_its_own_glyphs_ink_and_turns_at_half_way() {
    let ink = SwitchInk::dusk();
    assert_eq!(dot_ink(0.0, &ink), ink.dots_off);
    assert_eq!(
        dot_ink(0.3, &ink),
        ink.dots_off,
        "not yet half way: the off glyph's ink"
    );
    assert_eq!(dot_ink(0.5, &ink), ink.dots_on);
    assert_eq!(
        dot_ink(0.8, &ink),
        ink.dots_on,
        "past half way: the on glyph's ink"
    );
    assert_eq!(dot_ink(1.0, &ink), ink.dots_on);
}

#[test]
fn the_regular_size_is_the_switch_as_it_was_and_a_switch_starts_with_it() {
    let r = SwitchSize::REGULAR;
    assert_eq!(r.track, TRACK);
    assert_eq!(
        (
            r.knob_inset,
            r.knob_corner,
            r.glyph_share,
            r.dot_fill,
            r.rim_w,
            r.glow
        ),
        (KNOB_INSET, KNOB_CORNER, GLYPH_SHARE, DOT_FILL, RIM_W, 1.0)
    );
    assert_eq!(SwitchSize::default(), r);
    let s = dot_switch("s", "Quiet hours", false, sun(), moon());
    assert_eq!(s.measures(), r);
    assert_eq!(s.compact().measures(), SwitchSize::COMPACT);
}

#[test]
fn a_compact_switch_stands_in_a_settings_row_at_the_plain_switchs_height() {
    // The kit's plain settings switch is 38 by 22 points (settings_group_controls).
    let c = SwitchSize::COMPACT;
    assert!(
        c.track.1 <= 22.0,
        "no taller than the plain switch: {:?}",
        c.track
    );
    assert!(
        c.track.0 <= 44.0,
        "about as wide as the plain switch: {:?}",
        c.track
    );
    assert!(
        c.track.0 >= 1.8 * c.track.1,
        "still long enough to read as a switch: {:?}",
        c.track
    );
    let t = Bounds::new(point(px(3.0), px(4.0)), size(px(c.track.0), px(c.track.1)));
    let (off, on) = (knob_bounds(t, 0.0, c), knob_bounds(t, 1.0, c));
    assert_eq!(
        off.size,
        size(px(c.knob_side()), px(c.knob_side())),
        "a square knob"
    );
    assert_eq!(
        off.origin,
        point(px(3.0 + c.knob_inset), px(4.0 + c.knob_inset))
    );
    assert_eq!(
        on.origin.x + on.size.width,
        px(3.0 + c.track.0 - c.knob_inset)
    );
    assert!(
        c.knob_corner * 2.0 < c.knob_side(),
        "a rounded square, not a circle"
    );
    // Its glyph still reads: an 11-cell glyph's cell at least 1.25 pt (2.5 device pixels at 2x).
    assert!(c.cell(11) >= 1.25, "cell {}", c.cell(11));
    // Its glow and shadow shrink with it: never wider than the room round the knob plus a point.
    assert!(3.0 * c.glow <= c.knob_inset + 1.0, "glow {}", c.glow);
}
