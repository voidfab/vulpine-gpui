use super::*;
use gpui::{Hsla, Rgba};

#[test]
fn a_line_wider_than_its_box_fades_the_last_px_and_draws_no_ellipsis() {
    let fade = FadeEnd::new(24.0);
    let plan = fade.plan(300.0, 200.0).expect("a clipped line fades");
    assert_eq!(
        plan.start, 176.0,
        "the gradient starts fade_px before the box's end"
    );
    assert_eq!(plan.width, 24.0);
}

#[test]
fn a_line_that_fits_paints_nothing() {
    let fade = FadeEnd::new(24.0);
    assert_eq!(fade.plan(200.0, 200.0), None);
    assert_eq!(fade.plan(80.0, 200.0), None);
    assert_eq!(
        fade.plan(f32::NAN, 200.0),
        None,
        "an unmeasured line is not faded"
    );
    assert_eq!(fade.plan(300.0, 0.0), None, "an empty box paints nothing");
}

#[test]
fn a_box_narrower_than_the_fade_fades_the_whole_box() {
    let plan = FadeEnd::new(24.0).plan(300.0, 10.0).unwrap();
    assert_eq!((plan.start, plan.width), (0.0, 10.0));
}

#[test]
fn the_mask_runs_from_clear_to_the_ground_in_the_grounds_own_color() {
    let ground = Hsla::from(Rgba {
        r: 0.1,
        g: 0.2,
        b: 0.3,
        a: 1.0,
    });
    let (clear, solid) = FadeEnd::stops(ground);
    assert_eq!(
        clear.a, 0.0,
        "transparent at the line's last visible letters"
    );
    assert_eq!(solid, ground, "the ground itself at the box's edge");
    assert_eq!(
        (clear.h, clear.s, clear.l),
        (ground.h, ground.s, ground.l),
        "no dark fringe"
    );
}

#[test]
fn the_mask_is_the_plans_span_so_a_narrow_box_gets_a_narrow_mask() {
    let wide = FadeEnd::new(24.0).plan(300.0, 200.0).unwrap();
    assert_eq!((wide.start, wide.width), (176.0, 24.0));
    let narrow = FadeEnd::new(24.0).plan(300.0, 10.0).unwrap();
    assert_eq!(
        narrow.start + narrow.width,
        10.0,
        "it ends at the box's edge"
    );
    assert_eq!(narrow.width, 10.0, "never wider than the box");
}

#[test]
fn a_resize_wide_narrow_wide_follows_the_box() {
    let fade = FadeEnd::new(24.0);
    let line = 260.0;
    assert_eq!(fade.plan(line, 400.0), None, "wide: it fits");
    assert!(fade.plan(line, 200.0).is_some(), "narrow: it fades");
    assert_eq!(fade.plan(line, 400.0), None, "wide again: it clears");
}
