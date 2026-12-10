//! The paint's mapping (the unit box onto a square, a view box fitted and centred) and a path built from each command
//! kind.

use super::*;
use gpui::{size, Bounds};

#[test]
fn the_unit_box_lands_on_the_centred_square() {
    let b = Bounds::new(point(px(10.0), px(20.0)), size(px(100.0), px(40.0)));
    let to = unit_to(b);
    assert_eq!(to(morph::Point::new(0.0, 0.0)), point(px(40.0), px(20.0)));
    assert_eq!(to(morph::Point::new(1.0, 1.0)), point(px(80.0), px(60.0)));
}

#[test]
fn a_view_box_is_fitted_and_centred() {
    let b = Bounds::new(point(px(0.0), px(0.0)), size(px(200.0), px(100.0)));
    let to = view_to((0.0, 0.0, 256.0, 256.0), b);
    let (a, c) = (
        to(write::Point::new(0.0, 0.0)),
        to(write::Point::new(256.0, 256.0)),
    );
    assert_eq!((a.x, a.y), (px(50.0), px(0.0)));
    assert_eq!((c.x, c.y), (px(150.0), px(100.0)));
}

#[test]
fn every_command_kind_builds_a_path_and_a_lone_move_none() {
    let to = |p: write::Point| point(px(p.x), px(p.y));
    let cmds = write::parse_svg("M0 0 L10 0 Q12 4 10 8 C8 12 2 12 0 8 Z").unwrap();
    assert!(cmds_path(&cmds, to, PathBuilder::fill()).is_some());
    assert!(cmds_path(
        &[Cmd::Move(write::Point::new(1.0, 1.0))],
        to,
        PathBuilder::fill()
    )
    .is_none());
    let shape = morph::shapes::pentagon();
    assert!(cubics_path(
        shape.cubics(),
        unit_to(Bounds::new(
            point(px(0.0), px(0.0)),
            size(px(10.0), px(10.0))
        )),
        PathBuilder::fill()
    )
    .is_some());
    assert!(cubics_path(&[], |_| point(px(0.0), px(0.0)), PathBuilder::fill()).is_none());
}
