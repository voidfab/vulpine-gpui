use super::*;

#[test]
fn a_surface_inside_its_mask_is_its_own_frame() {
    assert_eq!(
        clipped([10.0, 100.0, 200.0, 120.0], [0.0, 50.0, 400.0, 600.0]),
        Some(([10.0, 100.0, 200.0, 120.0], [0.0, 0.0]))
    );
}

#[test]
fn a_surface_scrolled_under_the_top_of_its_mask_keeps_its_size_and_shifts_its_layer_up() {
    // 30 points of the card went above the scroll area's top edge
    assert_eq!(
        clipped([10.0, 20.0, 200.0, 120.0], [0.0, 50.0, 400.0, 600.0]),
        Some(([10.0, 50.0, 200.0, 90.0], [0.0, -30.0]))
    );
}

#[test]
fn a_surface_cut_at_the_bottom_keeps_its_layer_at_the_origin() {
    assert_eq!(
        clipped([10.0, 600.0, 200.0, 120.0], [0.0, 50.0, 400.0, 600.0]),
        Some(([10.0, 600.0, 200.0, 50.0], [0.0, 0.0]))
    );
}

#[test]
fn a_surface_outside_its_mask_or_empty_is_not_placed() {
    assert_eq!(
        clipped([10.0, 700.0, 200.0, 120.0], [0.0, 50.0, 400.0, 600.0]),
        None
    );
    assert_eq!(
        clipped([10.0, 100.0, 0.0, 120.0], [0.0, 50.0, 400.0, 600.0]),
        None
    );
    // less than a point left inside
    assert_eq!(
        clipped([10.0, 649.5, 200.0, 120.0], [0.0, 50.0, 400.0, 600.0]),
        None
    );
}
