//! The viewport's pan and zoom and the ring layout, without a window.

use super::*;

const BOX: ViewBox = ViewBox {
    x: 100.0,
    y: 50.0,
    w: 800.0,
    h: 600.0,
};

fn close(a: (f32, f32), b: (f32, f32)) -> bool {
    (a.0 - b.0).abs() < 1e-3 && (a.1 - b.1).abs() < 1e-3
}

#[test]
fn the_world_origin_sits_at_the_box_centre_until_panned() {
    let v = Viewport::default();
    assert_eq!(v.zoom, 1.0);
    assert!(close(v.to_screen((0.0, 0.0), BOX), (500.0, 350.0)));
    assert!(close(v.to_world((500.0, 350.0), BOX), (0.0, 0.0)));
    let mut panned = v;
    panned.pan_by(30.0, -20.0);
    assert!(close(panned.to_screen((0.0, 0.0), BOX), (530.0, 330.0)));
}

#[test]
fn the_point_under_the_cursor_stays_put_across_a_zoom() {
    let mut v = Viewport::default();
    v.pan_by(-40.0, 25.0);
    for (factor, cursor) in [
        (1.5, (700.0, 200.0)),
        (0.6, (120.0, 600.0)),
        (1.9, (500.0, 350.0)),
        (0.8, (899.0, 51.0)),
    ] {
        let before = v.to_world(cursor, BOX);
        v.zoom_by(factor, Some(cursor), BOX);
        let after = v.to_screen(before, BOX);
        assert!(
            close(after, cursor),
            "zoom {factor} at {cursor:?}: {before:?} moved to {after:?}"
        );
    }
}

#[test]
fn a_zoom_with_no_cursor_keeps_the_box_centre() {
    let mut v = Viewport::default();
    v.pan_by(50.0, 50.0);
    let centre = (500.0, 350.0);
    let before = v.to_world(centre, BOX);
    v.zoom_by(1.7, None, BOX);
    assert!(close(v.to_screen(before, BOX), centre));
}

#[test]
fn zoom_is_clamped_to_a_quarter_and_twice() {
    let mut v = Viewport::default();
    for _ in 0..20 {
        v.zoom_by(1.8, Some((300.0, 300.0)), BOX);
    }
    assert_eq!(v.zoom, ZOOM_MAX);
    for _ in 0..40 {
        v.zoom_by(0.5, Some((300.0, 300.0)), BOX);
    }
    assert_eq!(v.zoom, ZOOM_MIN);
    // A clamped zoom still keeps the cursor's point.
    let cursor = (640.0, 410.0);
    let before = v.to_world(cursor, BOX);
    v.zoom_by(0.5, Some(cursor), BOX);
    assert!(close(v.to_screen(before, BOX), cursor));
    // A factor that is not a number changes nothing.
    let kept = v;
    v.zoom_by(f32::NAN, Some(cursor), BOX);
    v.zoom_by(0.0, Some(cursor), BOX);
    v.zoom_by(-2.0, Some(cursor), BOX);
    assert_eq!(v, kept);
}

#[test]
fn the_wheel_pans_and_with_command_it_zooms_at_the_pointer() {
    let mut v = Viewport::default();
    v.wheel((12.0, -30.0), false, (400.0, 300.0), BOX);
    assert_eq!(v.pan, (12.0, -30.0));
    assert_eq!(v.zoom, 1.0);
    let cursor = (400.0, 300.0);
    let before = v.to_world(cursor, BOX);
    v.wheel((0.0, 60.0), true, cursor, BOX);
    assert!((v.zoom - 1.2).abs() < 1e-5, "{}", v.zoom);
    assert!(close(v.to_screen(before, BOX), cursor));
    // A pinch zooms by 1 + its delta, at its center.
    let before = v.to_world((200.0, 500.0), BOX);
    v.pinch(0.25, (200.0, 500.0), BOX);
    assert!((v.zoom - 1.5).abs() < 1e-5, "{}", v.zoom);
    assert!(close(v.to_screen(before, BOX), (200.0, 500.0)));
}

#[test]
fn rings_fill_outward_as_many_cards_as_fit_each() {
    let card = (160.0, 64.0);
    assert!(ring_layout(0, card, 220.0).is_empty());
    let one = ring_layout(1, card, 220.0);
    // The first card is straight up from the hub.
    assert!(close(one[0], (0.0, -220.0)), "{:?}", one[0]);
    let fit = ring_fit(220.0, card);
    assert!(fit >= 1);
    let many = ring_layout(fit + 3, card, 220.0);
    assert_eq!(many.len(), fit + 3);
    // The first ring holds `fit` cards at its radius (x stretched by 1.25), the rest go out to the next ring.
    let radius = |p: (f32, f32)| ((p.0 / 1.25).powi(2) + p.1.powi(2)).sqrt();
    assert!(many[..fit]
        .iter()
        .all(|&p| (radius(p) - 220.0).abs() < 1e-2));
    let second = 220.0 + card.1 + RING_GAP;
    assert!(many[fit..]
        .iter()
        .all(|&p| (radius(p) - second).abs() < 1e-2));
    // The second ring starts 0.3 rad on, so its cards do not line up behind the first ring's.
    let angle = |p: (f32, f32)| (p.1).atan2(p.0 / 1.25);
    let turned = angle(many[fit]) - angle(many[0]);
    assert!((turned - 0.3).abs() < 1e-3, "{turned}");
}

#[test]
fn neighbours_on_a_ring_do_not_overlap() {
    let card = (160.0, 64.0);
    let fit = ring_fit(220.0, card);
    let ring = ring_layout(fit, card, 220.0);
    for i in 0..ring.len() {
        let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
        let apart = (a.0 - b.0).abs() >= card.0 || (a.1 - b.1).abs() >= card.1;
        assert!(
            apart,
            "cards {i} and {} overlap: {a:?} {b:?}",
            (i + 1) % ring.len()
        );
    }
}
