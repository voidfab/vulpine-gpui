use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::Arc;

use super::*;

const SIZE: PanelSize = PanelSize::new(320.0, 200.0);

fn hit_at(at: [f32; 2]) -> PanelHit {
    PanelHit {
        uv: [0.0, 0.0],
        at,
        world: [0.0; 3],
        distance: 1.0,
    }
}

#[test]
fn a_uv_is_a_point_in_the_window_top_down() {
    assert_eq!(panel_point([0.0, 1.0], SIZE), [0.0, 0.0]);
    assert_eq!(panel_point([1.0, 0.0], SIZE), [320.0, 200.0]);
    assert_eq!(panel_point([0.5, 0.5], SIZE), [160.0, 100.0]);
    assert_eq!(panel_point([0.25, 0.75], SIZE), [80.0, 50.0]);
    // a repeating mesh's UV past the window lands on its edge
    assert_eq!(panel_point([1.5, -0.25], SIZE), [320.0, 200.0]);
}

#[test]
fn moving_over_and_off_the_panel_enters_and_leaves_once() {
    let mut route = PanelRoute::new();
    let over = route.route(ScenePointer::Move { at: [10.0, 10.0] }, |_| {
        Some(hit_at([40.0, 30.0]))
    });
    assert_eq!(
        over.events,
        vec![PanelPointer::Move {
            at: [40.0, 30.0],
            pressed: None
        }]
    );
    assert!(over.consumed && route.over());
    let off = route.route(ScenePointer::Move { at: [500.0, 10.0] }, |_| None);
    assert_eq!(off.events, vec![PanelPointer::Leave { at: [40.0, 30.0] }]);
    assert!(!off.consumed && !route.over());
    let still_off = route.route(ScenePointer::Move { at: [600.0, 10.0] }, |_| None);
    assert!(still_off.events.is_empty() && !still_off.consumed);
}

#[test]
fn a_press_is_captured_until_its_release_even_off_the_mesh() {
    let mut route = PanelRoute::new();
    let down = route.route(
        ScenePointer::Down {
            at: [10.0, 10.0],
            button: PanelButton::Primary,
            clicks: 1,
        },
        |_| Some(hit_at([200.0, 50.0])),
    );
    assert_eq!(
        down.events,
        vec![
            PanelPointer::Move {
                at: [200.0, 50.0],
                pressed: None
            },
            PanelPointer::Down {
                at: [200.0, 50.0],
                button: PanelButton::Primary,
                clicks: 1
            },
        ]
    );
    assert_eq!(route.captured(), Some(PanelButton::Primary));
    // dragged off the mesh: the window still hears the drag, at the last point it was over
    let drag = route.route(ScenePointer::Move { at: [900.0, 10.0] }, |_| None);
    assert_eq!(
        drag.events,
        vec![PanelPointer::Move {
            at: [200.0, 50.0],
            pressed: Some(PanelButton::Primary)
        }]
    );
    assert!(drag.consumed);
    // released off the mesh: the release, then the leave
    let up = route.route(
        ScenePointer::Up {
            at: [900.0, 10.0],
            button: PanelButton::Primary,
        },
        |_| None,
    );
    assert_eq!(
        up.events,
        vec![
            PanelPointer::Up {
                at: [200.0, 50.0],
                button: PanelButton::Primary,
                clicks: 1
            },
            PanelPointer::Leave { at: [200.0, 50.0] },
        ]
    );
    assert_eq!(route.captured(), None);
}

#[test]
fn a_press_off_the_panel_is_the_scenes_and_its_release_too() {
    let mut route = PanelRoute::new();
    let down = route.route(
        ScenePointer::Down {
            at: [10.0, 10.0],
            button: PanelButton::Primary,
            clicks: 1,
        },
        |_| None,
    );
    assert!(down.events.is_empty() && !down.consumed);
    let up = route.route(
        ScenePointer::Up {
            at: [10.0, 10.0],
            button: PanelButton::Primary,
        },
        |_| Some(hit_at([5.0, 5.0])),
    );
    assert!(
        up.events.is_empty() && !up.consumed,
        "a release whose press the panel never had"
    );
}

#[test]
fn a_wheel_over_the_panel_scrolls_under_the_pointer() {
    let mut route = PanelRoute::new();
    let wheel = route.route(
        ScenePointer::Wheel {
            at: [1.0, 1.0],
            delta: [0.0, -40.0],
        },
        |_| Some(hit_at([100.0, 150.0])),
    );
    assert_eq!(
        wheel.events,
        vec![
            PanelPointer::Move {
                at: [100.0, 150.0],
                pressed: None
            },
            PanelPointer::Wheel {
                at: [100.0, 150.0],
                delta: [0.0, -40.0]
            },
        ]
    );
    let again = route.route(
        ScenePointer::Wheel {
            at: [1.0, 1.0],
            delta: [0.0, -40.0],
        },
        |_| Some(hit_at([100.0, 150.0])),
    );
    assert_eq!(
        again.events,
        vec![PanelPointer::Wheel {
            at: [100.0, 150.0],
            delta: [0.0, -40.0]
        }]
    );
    let off = route.route(
        ScenePointer::Wheel {
            at: [1.0, 1.0],
            delta: [0.0, -40.0],
        },
        |_| None,
    );
    assert_eq!(off.events, vec![PanelPointer::Leave { at: [100.0, 150.0] }]);
}

#[test]
fn the_link_keeps_presses_drops_old_moves_and_wakes_each_side() {
    let link = PanelLink::new();
    let (to_gpui, to_scene) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let (g, s) = (to_gpui.clone(), to_scene.clone());
    link.on_gpui_wake(move || {
        g.fetch_add(1, Relaxed);
    });
    link.on_scene_wake(move || {
        s.fetch_add(1, Relaxed);
    });
    link.send_pointers([PanelPointer::Down {
        at: [1.0, 1.0],
        button: PanelButton::Primary,
        clicks: 1,
    }]);
    link.send_pointers((0..PanelLink::QUEUE_MAX).map(|i| PanelPointer::Move {
        at: [i as f32, 0.0],
        pressed: None,
    }));
    let taken = link.take_pointers();
    assert_eq!(taken.len(), PanelLink::QUEUE_MAX);
    assert!(
        matches!(taken[0], PanelPointer::Down { .. }),
        "the press survives a full queue"
    );
    assert_eq!(
        taken[1],
        PanelPointer::Move {
            at: [1.0, 0.0],
            pressed: None
        },
        "the oldest move went"
    );
    assert!(link.take_pointers().is_empty());
    assert_eq!(to_gpui.load(Relaxed), 2);
    link.send_frame(PanelFrame {
        width: 1,
        height: 1,
        rgba: vec![1, 2, 3, 4],
    });
    link.send_frame(PanelFrame {
        width: 1,
        height: 1,
        rgba: vec![5, 6, 7, 8],
    });
    assert_eq!(
        link.take_frame().map(|f| f.rgba),
        Some(vec![5, 6, 7, 8]),
        "only the newest frame"
    );
    assert_eq!(link.take_frame(), None);
    assert_eq!(to_scene.load(Relaxed), 2);
}

#[test]
fn a_full_queue_of_presses_and_wheels_still_takes_a_press_and_its_release() {
    let (at, button) = ([1.0, 1.0], PanelButton::Primary);
    let down = PanelPointer::Down {
        at,
        button,
        clicks: 1,
    };
    let up = PanelPointer::Up {
        at,
        button,
        clicks: 1,
    };
    let wheel = PanelPointer::Wheel {
        at,
        delta: [0.0, 1.0],
    };
    let link = PanelLink::new();
    link.send_pointers(std::iter::repeat_n(wheel, PanelLink::QUEUE_MAX));
    link.send_pointers([down, up]);
    let taken = link.take_pointers();
    assert_eq!(taken[taken.len() - 2..], [down, up]);
    assert_eq!(taken.len(), PanelLink::QUEUE_MAX, "the oldest wheels went");
    // nothing but presses: the queue grows by them rather than lose a release; moves and wheels wait outside
    link.send_pointers(std::iter::repeat_n(down, PanelLink::QUEUE_MAX));
    link.send_pointers([
        PanelPointer::Move { at, pressed: None },
        wheel,
        up,
        PanelPointer::Leave { at },
    ]);
    let taken = link.take_pointers();
    assert_eq!(
        taken[PanelLink::QUEUE_MAX..],
        [up, PanelPointer::Leave { at }]
    );
}

#[test]
fn numbered_frames_follow_publication_even_if_the_consumer_skips_a_frame() {
    let link = PanelLink::new();
    let frame = |n| PanelFrame {
        width: 1,
        height: 1,
        rgba: vec![n, 0, 0, 255],
    };
    link.send_frame(frame(1));
    link.send_frame(frame(2));
    assert_eq!(link.take_numbered_frame(), Some((2, frame(2))));
    assert_eq!(link.take_frame(), None);
    link.send_frame(frame(3));
    assert_eq!(link.take_frame(), Some(frame(3)));
    assert_eq!(link.take_numbered_frame(), None);
    link.send_frame(frame(4));
    assert_eq!(link.take_numbered_frame(), Some((4, frame(4))));
}

#[test]
fn a_press_on_the_panel_takes_the_keyboard_and_a_press_off_it_gives_it_back() {
    let mut route = PanelRoute::new();
    assert!(!route.keys(), "the scene holds the keyboard at first");
    let down = |route: &mut PanelRoute, over: bool| {
        route.route(
            ScenePointer::Down {
                at: [10.0, 10.0],
                button: PanelButton::Primary,
                clicks: 1,
            },
            |_| over.then(|| hit_at([40.0, 30.0])),
        )
    };
    let up = |route: &mut PanelRoute| {
        route.route(
            ScenePointer::Up {
                at: [10.0, 10.0],
                button: PanelButton::Primary,
            },
            |_| None,
        )
    };
    assert_eq!(down(&mut route, true).keys, Some(true));
    assert!(route.keys());
    assert_eq!(up(&mut route).keys, None, "a release changes nothing");
    assert_eq!(
        down(&mut route, true).keys,
        None,
        "a second press on the panel: it already holds the keyboard"
    );
    up(&mut route);
    let moved = route.route(ScenePointer::Move { at: [500.0, 0.0] }, |_| None);
    assert_eq!(moved.keys, None, "leaving the mesh keeps the keyboard");
    assert!(route.keys());
    assert_eq!(down(&mut route, false).keys, Some(false));
    assert!(!route.keys());
}

#[test]
fn the_link_says_who_holds_the_keyboard_and_wakes_gpui_when_it_changes() {
    let link = PanelLink::new();
    let woke = Arc::new(AtomicUsize::new(0));
    let w = woke.clone();
    link.on_gpui_wake(move || {
        w.fetch_add(1, Relaxed);
    });
    assert!(!link.keys());
    link.set_keys(true);
    assert!(link.keys());
    link.set_keys(true);
    assert_eq!(woke.load(Relaxed), 1, "no change, no wake");
    link.set_keys(false);
    assert!(!link.keys());
    assert_eq!(woke.load(Relaxed), 2);
}

/// Esc in the panel gives the keyboard back from GPUI's side; the scene is woken to drop its focus ring, and the
/// route, told, lets the next press on the panel take the keyboard again.
#[test]
fn the_panel_gives_the_keyboard_back_and_the_next_press_takes_it_again() {
    let link = PanelLink::new();
    let woke = Arc::new(AtomicUsize::new(0));
    let w = woke.clone();
    link.on_scene_wake(move || {
        w.fetch_add(1, Relaxed);
    });
    let mut route = PanelRoute::new();
    let press = |route: &mut PanelRoute| {
        route.route(
            ScenePointer::Down {
                at: [10.0, 10.0],
                button: PanelButton::Primary,
                clicks: 1,
            },
            |_| Some(hit_at([40.0, 30.0])),
        )
    };
    let keys = press(&mut route).keys;
    assert_eq!(keys, Some(true));
    link.set_keys(true);
    link.release_keys();
    assert!(!link.keys());
    assert_eq!(woke.load(Relaxed), 1, "the scene woken to drop its ring");
    link.release_keys();
    assert_eq!(woke.load(Relaxed), 1, "already given back: no wake");
    route.set_keys(link.keys());
    assert_eq!(
        press(&mut route).keys,
        Some(true),
        "the next press takes the keyboard again"
    );
}

#[cfg(feature = "panel")]
mod three_side {
    use std::rc::Rc;

    use three_rs::geometries::plane_geometry;
    use three_rs::{Mesh, MeshBasicNodeMaterial, PerspectiveCamera, Vector3};

    use super::super::*;

    /// A routed view pointer is the scene's: the wheel's device pixels (negated, as the engine hands them) turn
    /// back into GPUI's points, a drag and a hover are moves, a pinch is not the panel's.
    #[test]
    fn a_views_pointer_is_the_scenes_with_the_wheel_back_in_points() {
        use crate::panel_stage::scene_pointer;
        use vulpine_gpui_surface::surface3d::input::{Button, Pointer};
        assert_eq!(
            scene_pointer(
                Pointer::Scroll {
                    at: [100.0, 50.0],
                    delta: [-4.0, 12.0]
                },
                2.0
            ),
            Some(ScenePointer::Wheel {
                at: [100.0, 50.0],
                delta: [2.0, -6.0]
            })
        );
        assert_eq!(
            scene_pointer(Pointer::Hover { at: [3.0, 4.0] }, 2.0),
            Some(ScenePointer::Move { at: [3.0, 4.0] })
        );
        assert_eq!(
            scene_pointer(Pointer::Drag { at: [3.0, 4.0] }, 2.0),
            Some(ScenePointer::Move { at: [3.0, 4.0] })
        );
        assert_eq!(
            scene_pointer(
                Pointer::Down {
                    at: [1.0, 2.0],
                    button: Button::Secondary,
                    clicks: 2
                },
                1.0
            ),
            Some(ScenePointer::Down {
                at: [1.0, 2.0],
                button: PanelButton::Secondary,
                clicks: 2
            })
        );
        assert_eq!(
            scene_pointer(Pointer::Leave, 1.0),
            Some(ScenePointer::Leave)
        );
        assert_eq!(
            scene_pointer(
                Pointer::Pinch {
                    at: [0.0, 0.0],
                    delta: 0.1
                },
                1.0
            ),
            None
        );
    }

    /// The shape's surface point is where the stage's mesh draws that window point: projected by the camera and
    /// picked back, it is the same window point, on a turned quad and on a curved screen.
    #[test]
    fn a_shapes_surface_point_is_where_its_mesh_draws_that_window_point() {
        use three_rs::geometries::cylinder_geometry_full;

        use crate::panel_stage::PanelShape;
        let size = PanelSize::new(480.0, 360.0);
        let viewport = [900.0, 560.0];
        let mut camera = PerspectiveCamera::new(45.0, viewport[0] / viewport[1], 0.05, 100.0);
        camera.node.borrow_mut().position.set(-0.9, 0.1, 2.2);
        camera.look_at(&Vector3::new(0.0, 0.0, 0.0));
        camera.update_matrix_world();
        let quad_shape = PanelShape::Quad {
            width: 1.6,
            height: 1.2,
            turn: [-0.2, 0.6, 0.05],
        };
        let quad = Mesh::new(
            Rc::new(plane_geometry(1.6, 1.2, 1, 1)),
            MeshBasicNodeMaterial::new(),
        );
        quad.borrow_mut().set_rotation(-0.2, 0.6, 0.05);
        quad.update_world_matrix(true, true);
        let arc_shape = PanelShape::arc_for(size, 1.6, 1.2);
        let PanelShape::Arc {
            radius,
            arc,
            height,
        } = arc_shape
        else {
            unreachable!()
        };
        let screen = Mesh::new(
            Rc::new(cylinder_geometry_full(
                radius,
                radius,
                height,
                64,
                1,
                true,
                -arc / 2.0,
                arc,
            )),
            MeshBasicNodeMaterial::new(),
        );
        screen.borrow_mut().position.set(0.0, 0.0, -radius);
        screen.update_world_matrix(true, true);
        for (shape, mesh) in [(quad_shape, &quad), (arc_shape, &screen)] {
            for window_point in [[240.0_f32, 180.0], [60.0, 40.0], [420.0, 300.0]] {
                let uv = [
                    f64::from(window_point[0] / size.width),
                    f64::from(window_point[1] / size.height),
                ];
                let (world, normal) = shape.surface(uv);
                let n = (normal[0].powi(2) + normal[1].powi(2) + normal[2].powi(2)).sqrt();
                assert!((n - 1.0).abs() < 1e-9, "a unit normal");
                let mut ndc = Vector3::new(world[0], world[1], world[2]);
                ndc.project(&camera);
                let at = [
                    (ndc.x + 1.0) / 2.0 * viewport[0],
                    (1.0 - ndc.y) / 2.0 * viewport[1],
                ];
                let hit = pick(&mut camera, viewport, at, mesh, size).expect("the ray meets it");
                assert!(
                    (hit.at[0] - window_point[0]).abs() < 1.5
                        && (hit.at[1] - window_point[1]).abs() < 1.5,
                    "{shape:?}: {window_point:?} at {world:?} picked back as {:?}",
                    hit.at
                );
            }
        }
    }

    #[test]
    fn an_upload_flips_the_rows_so_the_windows_top_is_v_one() {
        let texture = PanelTexture::new((2, 2), PanelSize::new(1.0, 1.0));
        let top = [255, 0, 0, 255, 255, 0, 0, 255];
        let bottom = [0, 0, 255, 255, 0, 0, 255, 255];
        let frame = PanelFrame {
            width: 2,
            height: 2,
            rgba: [top, bottom].concat(),
        };
        texture
            .upload(&frame)
            .expect("a frame of the texture's size");
        let data = texture
            .texture()
            .borrow()
            .data
            .clone()
            .expect("the uploaded bytes");
        assert_eq!(
            data,
            [bottom, top].concat(),
            "texture row 0 is v = 0, the window's bottom"
        );
        assert_eq!(texture.uploads(), 1);
        let wrong = PanelFrame {
            width: 4,
            height: 1,
            rgba: vec![0; 16],
        };
        assert!(
            texture.upload(&wrong).is_err(),
            "a frame of another size is refused"
        );
    }

    #[test]
    fn a_frame_of_no_pixels_is_refused_and_its_texture_still_has_one() {
        let texture = PanelTexture::new((0, 0), PanelSize::new(0.0, 0.0));
        assert_eq!(texture.texels(), (1, 1));
        let nothing = PanelFrame {
            width: 0,
            height: 0,
            rgba: vec![],
        };
        assert!(texture.upload(&nothing).is_err());
    }

    #[test]
    fn a_window_with_no_size_gives_a_curved_screen_no_arc() {
        use crate::panel_stage::PanelShape;
        for size in [
            PanelSize::new(320.0, 0.0),
            PanelSize::new(0.0, 0.0),
            PanelSize::new(320.0, -0.0),
            PanelSize::new(0.0, 200.0),
        ] {
            let PanelShape::Arc { arc, .. } = PanelShape::arc_for(size, 1.6, 1.2) else {
                panic!("an arc")
            };
            assert_eq!(arc, 0.0, "{size:?}");
        }
    }

    /// The pick is the inverse of drawing: a point of the window placed on a turned quad, projected to the canvas by
    /// three-rs's own camera math, raycasts back to the same point of the window.
    #[test]
    fn a_pick_on_a_turned_quad_finds_the_window_point_that_was_drawn_there() {
        let size = PanelSize::new(320.0, 200.0);
        let (w, h) = (1.6, 1.0);
        let quad = Mesh::new(
            Rc::new(plane_geometry(w, h, 1, 1)),
            MeshBasicNodeMaterial::new(),
        );
        quad.borrow_mut().set_rotation(-0.2, 0.6, 0.05);
        quad.update_world_matrix(true, true);
        let viewport = [800.0, 500.0];
        let mut camera = PerspectiveCamera::new(45.0, viewport[0] / viewport[1], 0.1, 100.0);
        camera.node.borrow_mut().position.set(0.3, 0.2, 2.6);
        camera.look_at(&Vector3::new(0.0, 0.0, 0.0));
        camera.update_matrix_world();
        let matrix = quad.borrow().matrix_world;
        for window_point in [
            [240.0_f32, 50.0],
            [80.0, 50.0],
            [160.0, 160.0],
            [300.0, 190.0],
        ] {
            let (u, v) = (
                f64::from(window_point[0] / size.width),
                1.0 - f64::from(window_point[1] / size.height),
            );
            let mut world = Vector3::new(-w / 2.0 + u * w, -h / 2.0 + v * h, 0.0);
            world.apply_matrix4(&matrix);
            let mut ndc = world;
            ndc.project(&camera);
            let screen = [
                (ndc.x + 1.0) / 2.0 * viewport[0],
                (1.0 - ndc.y) / 2.0 * viewport[1],
            ];
            let hit =
                pick(&mut camera, viewport, screen, &quad, size).expect("the ray meets the quad");
            assert!(
                (hit.at[0] - window_point[0]).abs() < 0.01
                    && (hit.at[1] - window_point[1]).abs() < 0.01,
                "{window_point:?} drawn at {screen:?} picked back as {:?}",
                hit.at
            );
        }
        assert_eq!(
            pick(&mut camera, viewport, [2.0, 2.0], &quad, size),
            None,
            "the corner misses the quad"
        );
    }

    #[test]
    fn each_panel_event_is_the_platforms_own() {
        use gpui::{MouseButton, PlatformInput, ScrollDelta};
        let down = platform_input(&PanelPointer::Down {
            at: [12.0, 34.0],
            button: PanelButton::Primary,
            clicks: 2,
        });
        match down {
            PlatformInput::MouseDown(e) => {
                assert_eq!(
                    (f32::from(e.position.x), f32::from(e.position.y)),
                    (12.0, 34.0)
                );
                assert_eq!(
                    (e.button, e.click_count, e.first_mouse),
                    (MouseButton::Left, 2, false)
                );
            }
            other => panic!("{other:?}"),
        }
        match platform_input(&PanelPointer::Wheel {
            at: [1.0, 2.0],
            delta: [0.0, -40.0],
        }) {
            PlatformInput::Scroll(e) => match e.delta {
                ScrollDelta::Pixels(d) => assert_eq!(f32::from(d.y), -40.0),
                other => panic!("{other:?}"),
            },
            other => panic!("{other:?}"),
        }
        match platform_input(&PanelPointer::Move {
            at: [3.0, 4.0],
            pressed: Some(PanelButton::Secondary),
        }) {
            PlatformInput::MouseMove(e) => assert_eq!(e.pressed_button, Some(MouseButton::Right)),
            other => panic!("{other:?}"),
        }
        assert!(matches!(
            platform_input(&PanelPointer::Leave { at: [0.0, 0.0] }),
            PlatformInput::MouseExited(_)
        ));
        assert!(matches!(
            platform_input(&PanelPointer::Up {
                at: [0.0, 0.0],
                button: PanelButton::Middle,
                clicks: 1
            }),
            PlatformInput::MouseUp(_)
        ));
    }
}

/// A panel window opens on the display its host names, so it draws and reads back at that
/// display's scale; with none it goes to the primary display, as before.
#[cfg(feature = "panel-live")]
#[test]
fn a_panel_window_opens_on_the_display_its_host_names() {
    let size = PanelSize::new(360.0, 330.0);
    let primary = PanelWindow::options(size);
    assert_eq!(primary.display_id, None);
    assert!(!primary.show && !primary.focus);
    let display = gpui::DisplayId::new(7);
    let named = PanelWindow::options_on(size, Some(display));
    assert_eq!(named.display_id, Some(display));
    assert!(
        !named.show && !named.focus,
        "never shown, never focused, on any display"
    );
    assert_eq!(
        format!("{:?}", named.window_bounds),
        format!("{:?}", primary.window_bounds),
        "the same size in points on every display"
    );
}
