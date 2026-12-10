//! The wave's front. The first test: [`Front::at`] is a pure function of progress (the same input gives the same frame,
//! bit for bit, whatever was asked before it), and progress 0 and 1 are the identity frames: at 0 the page left is
//! drawn untouched (no pull, no swell, no colour, no sparks, nothing launched), at 1 the page come to is (the front has
//! crossed, everything has died away).

use super::*;

fn source() -> Rect {
    // A tall pill along a pane's left edge: the horizontal wave's source.
    Rect::new(0.0, 0.0, 12.0, 640.0)
}

const SIZE: (f64, f64) = (760.0, 640.0);

fn styles() -> Vec<Style> {
    vec![
        Style::new(Way::Vertical),
        Style::new(Way::Horizontal),
        Style::new(Way::Center),
        Style::pane(Way::Horizontal),
    ]
}

fn source_for(style: &Style) -> Rect {
    match style.way {
        Way::Horizontal => source(),
        Way::Vertical => Rect::new(280.0, 580.0, 200.0, 48.0),
        Way::Center => Rect::new(340.0, 40.0, 80.0, 80.0),
    }
}

#[test]
fn the_front_is_a_pure_function_of_progress() {
    for style in styles() {
        let src = source_for(&style);
        let frames: Vec<Front> = (0..=240)
            .map(|i| Front::at(f64::from(i) / 240.0, src, SIZE, &style, None))
            .collect();
        // Asked again in another order (backwards, then scattered): the same frames, bit for bit.
        for i in (0..=240).rev() {
            let again = Front::at(f64::from(i) / 240.0, src, SIZE, &style, None);
            assert_eq!(again, frames[i as usize], "{:?} at {i}/240", style.way);
            assert_eq!(
                again.packed().map(f32::to_bits),
                frames[i as usize].packed().map(f32::to_bits)
            );
        }
        for i in [7usize, 200, 3, 120, 64] {
            assert_eq!(
                Front::at(i as f64 / 240.0, src, SIZE, &style, None),
                frames[i]
            );
        }
        // Outside 0..1 it holds at the ends (a scrub past the end freezes there).
        assert_eq!(Front::at(-0.5, src, SIZE, &style, None), frames[0]);
        assert_eq!(Front::at(1.5, src, SIZE, &style, None), frames[240]);
    }
}

#[test]
fn progress_zero_is_the_page_left_untouched() {
    for style in styles() {
        let src = source_for(&style);
        let front = Front::at(0.0, src, SIZE, &style, None);
        assert!(
            !front.launched,
            "{:?}: nothing has left the source",
            style.way
        );
        assert_eq!(front.energy, 0.0, "{:?}: no swell", style.way);
        assert_eq!(front.gravity, 0.0, "{:?}: no pull", style.way);
        assert_eq!(front.glow, 0.0, "{:?}: no colour on the front", style.way);
        assert_eq!(front.rim, 0.0, "{:?}: no colour on the edges", style.way);
        assert_eq!(front.shows(), Shows::Left, "{:?}", style.way);
        assert!(front.is_identity(), "{:?}", style.way);
        assert!(
            sparks(&front, src, &style).all(|s| s.opacity == 0.0),
            "{:?}: no spark",
            style.way
        );
    }
}

#[test]
fn progress_one_is_the_page_come_to_untouched() {
    for style in styles() {
        let src = source_for(&style);
        let front = Front::at(1.0, src, SIZE, &style, None);
        assert!(
            front.launched && front.has_cleared,
            "{:?}: the front has crossed",
            style.way
        );
        assert_eq!(front.energy, 0.0, "{:?}: no swell", style.way);
        assert_eq!(front.gravity, 0.0, "{:?}: no pull", style.way);
        assert_eq!(front.glow, 0.0, "{:?}: no colour on the front", style.way);
        assert_eq!(front.rim, 0.0, "{:?}: no colour on the edges", style.way);
        assert_eq!(front.shows(), Shows::Come, "{:?}", style.way);
        assert!(front.is_identity(), "{:?}", style.way);
        assert!(
            sparks(&front, src, &style).all(|s| s.opacity == 0.0),
            "{:?}: every spark faded",
            style.way
        );
    }
}

#[test]
fn between_the_ends_the_wave_is_seen() {
    for style in styles() {
        let src = source_for(&style);
        let mid = Front::at(
            style.anticipation / style.duration() + 0.08,
            src,
            SIZE,
            &style,
            None,
        );
        assert!(mid.launched && !mid.is_identity(), "{:?}", style.way);
        assert_eq!(mid.shows(), Shows::Both, "{:?}", style.way);
        assert!(
            mid.energy > 0.0 && mid.glow > 0.0,
            "{:?}: the swell and the colour ride the front",
            style.way
        );
    }
}

#[test]
fn the_front_leaves_the_source_outline_and_crosses_the_pane() {
    let style = Style::new(Way::Horizontal);
    let src = source();
    let launch = style.anticipation / style.duration();
    let at_launch = Front::at(launch, src, SIZE, &style, None);
    // A pill: its spine along the source's long side, its radius the source's half width.
    assert!(
        (at_launch.spine - (320.0 - 6.0)).abs() < 1e-6,
        "spine {}",
        at_launch.spine
    );
    assert!(
        (at_launch.radius - 6.0).abs() < 1e-6,
        "radius {}",
        at_launch.radius
    );
    // The field is 0 on the source's outline (the swell's bend aside), ahead of it positive.
    let packed = at_launch.packed();
    let on = field(12.0, 320.0, &packed);
    assert!(
        f64::from(on.d.abs()) <= style.swell + 1e-3,
        "d on the outline {}",
        on.d
    );
    assert!(
        field(400.0, 320.0, &packed).d > 300.0,
        "far ahead is positive"
    );
    // The radius grows and never comes back while the front travels.
    let mut last = 0.0;
    for i in 0..=100 {
        let p = launch + (1.0 - launch) * f64::from(i) / 100.0;
        let front = Front::at(p, src, SIZE, &style, None);
        assert!(
            front.radius >= last - 1e-9,
            "the front never pulls back ({} < {last})",
            front.radius
        );
        last = front.radius;
    }
    let end = Front::at(1.0, src, SIZE, &style, None);
    assert!(
        field(SIZE.0 as f32, 0.0, &end.packed()).d < 0.0,
        "by the end the far corner is behind the front"
    );
}

#[test]
fn a_ring_has_no_spine_no_squash_and_holds_its_source() {
    let style = Style::new(Way::Center);
    let src = Rect::new(340.0, 40.0, 80.0, 80.0);
    for i in 0..=20 {
        let front = Front::at(f64::from(i) / 20.0, src, SIZE, &style, None);
        assert!(front.ring && front.spine == 0.0 && front.squash == 1.0);
        assert_eq!(front.hold, 40.0);
    }
}

#[test]
fn the_wave_leans_toward_a_touch_off_centre() {
    let style = Style::new(Way::Vertical);
    let src = Rect::new(280.0, 580.0, 200.0, 48.0);
    let p = style.anticipation / style.duration() + 0.1;
    let even = Front::at(p, src, SIZE, &style, None);
    let right = Front::at(p, src, SIZE, &style, Some((470.0, 600.0)));
    assert_eq!(even.tilt, 0.0);
    assert!(
        right.tilt > 0.0 && right.origin.0 > even.origin.0,
        "a touch on the right leans it right"
    );
}

#[test]
fn the_rim_lumps_are_seven_and_fixed() {
    let a = lumps(1.25, SIZE, 12.0, 0.6);
    assert_eq!(a.len(), 21);
    assert_eq!(a, lumps(1.25, SIZE, 12.0, 0.6));
    assert_ne!(a, lumps(1.5, SIZE, 12.0, 0.6), "they drift with time");
}

#[test]
fn white_is_the_top_of_oklab() {
    let [l, a, b] = oklab([255.0, 255.0, 255.0]);
    assert!((l - 1.0).abs() < 1e-3 && a.abs() < 1e-3 && b.abs() < 1e-3);
    let pal = WaveColors::colorful().packed();
    assert_eq!(pal.len(), (7 + 2) * 3, "seven colours and the two fringes");
}
