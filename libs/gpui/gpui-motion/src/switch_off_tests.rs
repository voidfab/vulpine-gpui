//! The CRT switch-off's curves, after earwig's `crt.rs` tests.

use super::*;

/// A chip with a line of text.
const CHIP: (f32, f32) = (220., 44.);

fn frame(t: f32) -> Collapse {
    at(t, CHIP.0, CHIP.1).expect("still switching off")
}

#[allow(clippy::cast_precision_loss)]
fn times(step: f32) -> impl Iterator<Item = f32> {
    (0..).map(move |k| k as f32 * step).take_while(|&t| t < END)
}

fn ripple(t: f32) -> Ripple {
    frame(t).ripple.unwrap_or(Ripple {
        diameter: DOT,
        opacity: 0.,
    })
}

#[test]
fn starts_as_the_chip_and_ends_as_nothing_asking_no_frame() {
    let first = frame(0.);
    assert_eq!((first.width, first.height), CHIP);
    assert_eq!(
        (first.content, first.picture, first.alpha, first.tint),
        (1., 1., 1., 0.)
    );
    assert_eq!(first.ripple, None);
    assert!(at(END, CHIP.0, CHIP.1).is_none());
    let last = frame(END - 0.001);
    assert!(last.alpha < 0.01, "{last:?}");
    assert!(ripple(END - 0.001).opacity < 0.001, "{last:?}");
    assert!(DURATION > END && (0.3..=0.4).contains(&DURATION));
    assert!(needs_frame(0., false) && needs_frame(END - 0.001, false));
    assert!(
        !needs_frame(END, false) && !needs_frame(DURATION, false) && !needs_frame(f32::NAN, false)
    );
}

#[test]
fn nothing_jumps_from_one_millisecond_to_the_next() {
    let mut last = frame(0.);
    for (t, before) in times(0.001).skip(1).zip(times(0.001)) {
        let now = frame(t);
        let moved = (now.width - last.width)
            .abs()
            .max((now.height - last.height).abs())
            .max((ripple(t).diameter - ripple(before).diameter).abs());
        assert!(moved < 10., "{moved} px at {t}: {last:?} -> {now:?}");
        for (a, b) in [
            (last.content, now.content),
            (last.tint, now.tint),
            (last.alpha, now.alpha),
            (last.picture, now.picture),
            (ripple(before).opacity, ripple(t).opacity),
        ] {
            assert!((a - b).abs() < 0.1, "at {t}: {last:?} -> {now:?}");
        }
        last = now;
    }
}

#[test]
fn the_chip_squeezes_to_a_line_then_a_dot_that_closes() {
    for t in times(0.001) {
        let f = frame(t);
        if f.height < 0.6 * CHIP.1 {
            assert!(
                f.content < 0.2,
                "the label is gone before the squeeze passes it, {t}: {f:?}"
            );
        }
    }
    let line = frame(SHRINK.0);
    assert!(
        line.height <= LINE + 0.5 && line.width >= CHIP.0,
        "{line:?}"
    );
    assert!(line.tint > 0.99, "{line:?}");
    assert_eq!((line.picture, line.content), (0., 0.));
    let ends: Vec<Collapse> = times(0.001).filter(|&t| t >= SHRINK.0).map(frame).collect();
    assert!(ends.windows(2).all(|w| w[1].width <= w[0].width));
    for f in &ends {
        assert!(f.height <= f.width + 1e-3, "never taller than wide: {f:?}");
    }
    let dot = frame(SHRINK.1);
    assert!((dot.width - DOT).abs() < 0.01 && (dot.height - DOT).abs() < 0.3);
    assert!(frame(CLOSED - 0.001).alpha < 0.01);
}

#[test]
fn the_closing_dot_releases_one_faint_ripple_that_spreads_and_fades() {
    assert_eq!(frame(SHRINK.1 - 0.001).ripple, None);
    let rings: Vec<Ripple> = times(0.001)
        .filter(|&t| t >= SHRINK.1)
        .map(ripple)
        .collect();
    assert!(
        (rings[0].diameter - DOT).abs() < 0.01 && rings[0].opacity < 0.01,
        "{:?}",
        rings[0]
    );
    assert!(rings.windows(2).all(|w| w[1].diameter >= w[0].diameter));
    let strongest = rings.iter().map(|r| r.opacity).fold(0., f32::max);
    assert!((0.3..=RIPPLE_OPACITY).contains(&strongest), "{strongest}");
    let widest = rings.last().unwrap().diameter;
    assert!(widest > 3. * DOT && widest <= RIPPLE_SIZE, "{widest}");
    // One ripple: its opacity rises once and falls once.
    let peak_at = rings.iter().position(|r| r.opacity == strongest).unwrap();
    assert!(rings[..=peak_at]
        .windows(2)
        .all(|w| w[1].opacity >= w[0].opacity));
    assert!(rings[peak_at..]
        .windows(2)
        .all(|w| w[1].opacity <= w[0].opacity));
}

#[test]
fn reduce_motion_fades_the_chip_in_place() {
    let first = Collapse::reduced(0., CHIP.0, CHIP.1).unwrap();
    assert_eq!(
        (first.width, first.height, first.alpha, first.ripple),
        (CHIP.0, CHIP.1, 1., None)
    );
    let mut last = first.alpha;
    #[allow(clippy::cast_precision_loss)]
    for k in 1..120 {
        let t = k as f32 / 1000.;
        let f = Collapse::reduced(t, CHIP.0, CHIP.1).unwrap();
        assert_eq!(
            (f.width, f.height, f.ripple),
            (CHIP.0, CHIP.1, None),
            "no squeeze, no ripple"
        );
        assert!(f.alpha <= last);
        last = f.alpha;
    }
    assert!(Collapse::reduced(REDUCED, CHIP.0, CHIP.1).is_none());
    assert!(!needs_frame(REDUCED, true) && needs_frame(0.05, true));
}
