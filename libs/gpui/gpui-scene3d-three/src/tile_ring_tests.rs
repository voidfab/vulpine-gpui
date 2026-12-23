//! The ring of live panels: its clock, its card rectangle, a click on a tile through the raycast (on any machine: no
//! GPU), and the ring drawn on a headless Metal device.

use super::*;

const TILE: PanelSize = PanelSize::new(240.0, 150.0);
const CANVAS: (u32, u32) = (1600, 900);

fn spec() -> RingSpec {
    RingSpec::new(TILE)
}

fn ring(count: usize) -> RingScene {
    let mut ring = RingScene::new(spec(), RingLight::default(), count, (480, 300));
    ring.resize(CANVAS);
    ring.pose();
    ring
}

/// Steps the clock in 16 ms frames until it rests (or `limit` frames), gathering the events.
fn settle(ring: &mut RingScene, limit: usize) -> Vec<RingEvent> {
    let mut events = Vec::new();
    for _ in 0..limit {
        let moving = ring.step(16.0);
        events.extend(ring.take_events());
        if !moving {
            break;
        }
    }
    events
}

fn click(ring: &mut RingScene, at: [f64; 2]) {
    ring.route(ScenePointer::Move { at });
    ring.route(ScenePointer::Down {
        at,
        button: PanelButton::Primary,
        clicks: 1,
    });
    ring.route(ScenePointer::Up {
        at,
        button: PanelButton::Primary,
    });
}

#[test]
fn the_ring_turns_until_a_tile_is_under_the_pointer_and_then_rests() {
    let spec = spec();
    let mut motion = RingMotion::new(4);
    let (events, moving) = motion.step(&spec, 1000.0);
    assert!(moving && events.is_empty());
    assert!(
        (motion.spin - TAU / spec.turn_secs).abs() < 1e-9,
        "a second's turn"
    );
    assert!(motion.hover(Some(2)));
    assert!(!motion.hover(Some(2)), "the same tile again is no change");
    assert!(
        !motion.hover(Some(9)) || motion.hovered.is_none(),
        "no tile 9"
    );
    motion.hover(Some(2));
    let spin = motion.spin;
    let mut frames = 0;
    while motion.step(&spec, 16.0).1 {
        frames += 1;
        assert!(frames < 100, "the rise settles");
    }
    assert_eq!(motion.spin, spin, "held: the ring does not turn");
    assert_eq!(motion.lifts[2], 1.0);
    assert_eq!(motion.phase(), RingState::Held(2));
    assert!(frames <= (spec.lift_ms / 16.0).ceil() as usize + 1);
}

#[test]
fn an_open_tile_flies_flat_says_so_once_and_folds_back_into_a_turning_ring() {
    let spec = spec();
    let mut motion = RingMotion::new(3);
    assert!(motion.open(1));
    assert!(!motion.open(0), "one tile at a time");
    assert!(!motion.hover(Some(0)), "no hover while a tile is open");
    let mut opened = Vec::new();
    for _ in 0..60 {
        opened.extend(motion.step(&spec, 16.0).0);
    }
    assert_eq!(opened, vec![RingEvent::Opened(1)]);
    assert_eq!(motion.phase(), RingState::Card(1));
    assert!(!motion.step(&spec, 16.0).1, "the card rests");
    assert!(motion.fold());
    assert!(!motion.fold(), "already folding");
    let mut folded = Vec::new();
    for _ in 0..60 {
        folded.extend(motion.step(&spec, 16.0).0);
    }
    assert_eq!(folded, vec![RingEvent::Folded]);
    assert_eq!(motion.phase(), RingState::Turning);
}

#[test]
fn the_card_rectangle_is_centred_at_the_tiles_aspect() {
    let spec = spec();
    let [x, y, w, h] = spec.card_rect([1600.0, 900.0]);
    assert!((h - 900.0 * spec.card_share).abs() < 1e-9);
    assert!((w / h - 240.0 / 150.0).abs() < 1e-9);
    assert!((x + w / 2.0 - 800.0).abs() < 1e-9 && (y + h / 2.0 - 450.0).abs() < 1e-9);
    let [_, _, w, _] = spec.card_rect([400.0, 900.0]);
    assert!(
        w <= 400.0 * spec.card_share + 1e-9,
        "a narrow canvas keeps the card inside"
    );
}

/// The headless click: a tile clicked through the raycast rises, flies to the front, lies flat where the host's
/// card goes (the detail card's state), and folds back on the host's word.
#[test]
fn a_click_on_a_tile_through_the_raycast_opens_its_card_and_the_host_folds_it() {
    let mut ring = ring(4);
    let at = ring.tile_point(0).expect("the front tile faces the camera");
    ring.route(ScenePointer::Move { at });
    assert_eq!(ring.take_events(), vec![RingEvent::Hover(Some(0))]);
    assert_eq!(ring.motion.phase(), RingState::Held(0));
    click(&mut ring, at);
    assert_eq!(ring.take_events(), vec![RingEvent::Opening(0)]);
    let events = settle(&mut ring, 200);
    assert_eq!(events, vec![RingEvent::Opened(0)]);
    assert_eq!(
        ring.motion.phase(),
        RingState::Card(0),
        "the detail card's state"
    );
    // a click on the card itself is the host's (its buttons): the ring leaves it alone
    let [x, y, w, h] = ring
        .spec
        .card_rect([f64::from(CANVAS.0), f64::from(CANVAS.1)]);
    click(&mut ring, [x + w / 2.0, y + h / 2.0]);
    assert!(ring.take_events().is_empty());
    // Escape, or the card's Back: the host's fold
    ring.command(RingCommand::Fold);
    assert_eq!(ring.take_events(), vec![RingEvent::Folding(0)]);
    let events = settle(&mut ring, 200);
    assert_eq!(events.last(), Some(&RingEvent::Folded));
    assert_eq!(ring.motion.phase(), RingState::Turning);
}

#[test]
fn a_click_beside_the_open_card_folds_it_and_a_tile_seen_from_behind_is_not_picked() {
    let mut ring = ring(6);
    // tile 3 stands at the back of a six-tile ring at rest: its face looks away
    let behind = {
        let (pos, _) = ring.ring_pose(3);
        let mut ndc = pos;
        ring.camera.update_matrix_world();
        ndc.project(&ring.camera);
        [
            (ndc.x + 1.0) / 2.0 * f64::from(CANVAS.0),
            (1.0 - ndc.y) / 2.0 * f64::from(CANVAS.1),
        ]
    };
    assert_ne!(ring.pick_tile(behind), Some(3));
    assert_eq!(ring.tile_point(3), None);
    let side = ring.tile_point(1).expect("a side tile faces the camera");
    click(&mut ring, side);
    assert_eq!(
        ring.take_events(),
        vec![RingEvent::Hover(Some(1)), RingEvent::Opening(1)]
    );
    settle(&mut ring, 200);
    assert_eq!(ring.motion.phase(), RingState::Card(1));
    click(&mut ring, [4.0, 4.0]);
    assert_eq!(ring.take_events(), vec![RingEvent::Folding(1)]);
}

/// A fleet of two to six machines stands in six slots, sixty degrees apart, the front slot first and the rest
/// balanced left and right of it, so at rest no tile stands edge-on (four tiles in four slots put two at 90 degrees).
#[test]
fn small_fleets_stand_in_six_slots_so_no_tile_stands_edge_on() {
    let step = TAU / MIN_SLOTS as f64;
    for count in 2..=6 {
        assert_eq!(RingSpec::slots(count), MIN_SLOTS, "{count} machines");
        let mut taken = Vec::new();
        let mut across = 0.0;
        for i in 0..count {
            let theta = RingSpec::angle(count, i, 0.0).rem_euclid(TAU);
            let k = theta / step;
            assert!(
                (k - k.round()).abs() < 1e-9,
                "{count}: tile {i} sits in a slot"
            );
            let from_side = (theta - PI / 2.0).abs().min((theta - 3.0 * PI / 2.0).abs());
            assert!(
                from_side >= PI / 6.0 - 1e-9,
                "{count} machines: tile {i} at {:.0} degrees stands edge-on",
                theta.to_degrees()
            );
            taken.push(k.round() as usize);
            across += theta.sin();
        }
        assert_eq!(
            RingSpec::angle(count, 0, 0.0),
            0.0,
            "{count}: the first tile faces the camera"
        );
        assert!(
            taken.windows(2).all(|w| w[0] < w[1]),
            "{count}: one tile a slot, in order round the ring: {taken:?}"
        );
        assert!(
            across.abs() < 1e-9,
            "{count}: balanced left and right of the front"
        );
    }
    assert_eq!(RingSpec::slots(8), 8, "a bigger fleet has a slot a tile");
    assert_eq!(
        spec().radius(4),
        spec().radius(6),
        "a small fleet's ring is six slots wide"
    );
}

/// Seen from the eye, a tile in a side slot looks turned by its slot's angle (sixty degrees), not by that plus the
/// close camera's perspective (about eighty): the tiles turn a little toward the eye, so no tile of a two- to six-machine
/// fleet looks edge-on, on a wide or a narrow canvas, at rest or a little way round.
#[test]
fn from_the_eye_no_side_tile_of_a_small_fleet_looks_edge_on() {
    for canvas in [CANVAS, (900, 700)] {
        for count in 2..=6 {
            let mut ring = ring(count);
            ring.resize(canvas);
            for spin in [0.0, 0.2] {
                ring.motion.spin = spin;
                for i in 0..count {
                    let slot = RingSpec::angle(count, i, spin)
                        .sin()
                        .atan2(RingSpec::angle(count, i, spin).cos())
                        .abs();
                    let seen = ring.apparent_turn(i);
                    assert!(
                        (seen - slot).abs() < 1e-6,
                        "{count} machines on {canvas:?}, spin {spin}: tile {i} looks {:.1} degrees turned, its slot is {:.1}",
                        seen.to_degrees(),
                        slot.to_degrees()
                    );
                    if spin == 0.0 && slot < PI / 2.0 {
                        assert!(
                            seen <= PI / 3.0 + 1e-6,
                            "{count}: a front-half tile at rest looks at most 60 degrees turned"
                        );
                    }
                }
            }
        }
    }
}

/// Replays a ring on a display at `hz` for `secs`, drawing when the ring's own wake asks (the producer's rule: the next
/// frame for [`Wake::Frame`], a timer for [`Wake::At`], nothing for [`Wake::Idle`]); `touch` acts at the start (an
/// event wakes the ring). The frames drawn and the states they were drawn in.
fn replay(ring: &mut RingScene, hz: f64, secs: f64) -> Vec<RingState> {
    let (mut now, mut last, mut drawn) = (0.0_f64, None::<f64>, Vec::new());
    while now < secs {
        let dt = last.map_or(0.0, |l| (now - l) * 1000.0);
        last = Some(now);
        let moving = ring.step(dt);
        drawn.push(ring.motion.phase());
        match ring.wake(now, moving) {
            Wake::Frame => now += 1.0 / hz,
            Wake::At(at) => {
                assert!(at > now, "a timer in the future");
                now = at;
            }
            Wake::Idle => break,
        }
    }
    drawn
}

/// The turn alone is drawn 30 times a second on a 60 or a 120 Hz display (half the display's frames); a
/// rise, a flight and a fold draw every display frame; a settled card asks none.
#[test]
fn turning_alone_draws_thirty_frames_a_second_and_a_flight_draws_every_frame() {
    for hz in [60.0, 120.0] {
        let mut ring = ring(4);
        let turning = replay(&mut ring, hz, 4.0);
        assert!(turning.iter().all(|s| *s == RingState::Turning));
        let fps = turning.len() as f64 / 4.0;
        assert!(
            (29.0..=31.0).contains(&fps),
            "{hz} Hz: the turn drew {fps} frames a second"
        );

        let at = ring.tile_point(0).expect("the front tile");
        click(&mut ring, at);
        let flight = replay(&mut ring, hz, 2.0);
        assert_eq!(
            flight.last(),
            Some(&RingState::Card(0)),
            "{hz} Hz: it lies flat and rests"
        );
        let opening = flight
            .iter()
            .filter(|s| matches!(s, RingState::Opening(_)))
            .count() as f64;
        let full = ring.spec.open_ms / 1000.0 * hz;
        assert!(
            opening >= full - 1.0 && opening <= full + 2.0,
            "{hz} Hz: the flight drew {opening} frames, the display's rate is {full}"
        );
        ring.command(RingCommand::Fold);
        let fold = replay(&mut ring, hz, 0.4);
        let folding = fold
            .iter()
            .filter(|s| matches!(s, RingState::Folding(_)))
            .count() as f64;
        assert!(
            folding >= ring.spec.fold_ms / 1000.0 * hz - 1.0,
            "{hz} Hz: the fold draws every frame"
        );
    }
    let rest = ring(4);
    assert_eq!(
        rest.wake(1.0, false),
        Wake::Idle,
        "nothing moves: no frame, no timer"
    );
}

#[test]
fn the_link_carries_events_one_way_and_commands_the_other_and_wakes_each_side() {
    use std::sync::atomic::AtomicUsize;
    let link = RingLink::new();
    let (gpui, scene) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let (g, s) = (gpui.clone(), scene.clone());
    link.on_gpui_wake(move || {
        g.fetch_add(1, Relaxed);
    });
    link.on_scene_wake(move || {
        s.fetch_add(1, Relaxed);
    });
    link.send_events([]);
    assert_eq!(gpui.load(Relaxed), 0, "nothing sent, nothing woken");
    link.send_events([RingEvent::Opening(2), RingEvent::Opened(2)]);
    link.command(RingCommand::Fold);
    assert_eq!((gpui.load(Relaxed), scene.load(Relaxed)), (1, 1));
    assert_eq!(
        link.take_events(),
        vec![RingEvent::Opening(2), RingEvent::Opened(2)]
    );
    assert_eq!(link.take_commands(), vec![RingCommand::Fold]);
    assert!(link.take_events().is_empty());
}

/// The ring on a headless Metal device: each tile wears its panel's frame, the canvas is clear round the ring, and
/// a resting ring (a tile held under the pointer) asks no frame.
#[test]
fn the_ring_draws_each_tiles_frame_on_a_clear_canvas() {
    let Ok(gpu) = Gpu::headless() else {
        eprintln!("no Metal device: the ring's pixels are not checked here");
        return;
    };
    let links: Vec<_> = (0..3).map(|_| PanelLink::new()).collect();
    for (i, link) in links.iter().enumerate() {
        let shade = [0xff, 0x40 * i as u8, 0x20, 0xff];
        link.send_frame(PanelFrame {
            width: 480,
            height: 300,
            rgba: shade.repeat(480 * 300),
        });
    }
    let mut ring = TileRing::open(
        &gpu,
        spec(),
        RingLight::default(),
        (480, 300),
        links,
        RingLink::new(),
    );
    ring.take_frames();
    assert_eq!(ring.counts.uploads.load(Relaxed), 3);
    let size = (800, 450);
    ring.render(size, 0.0);
    let (w, h, px) = ring.pixels().expect("the canvas");
    assert_eq!((w, h), size);
    let at = |x: u32, y: u32| px[((y * w + x) * 4) as usize..][..4].to_vec();
    assert_eq!(at(2, 2)[3], 0, "the corner is clear");
    let (cx, cy) = {
        let p = ring.ring.tile_point(0).expect("the front tile");
        (p[0] as u32, p[1] as u32)
    };
    let middle = at(cx, cy);
    assert!(
        middle[0] > 200 && middle[3] > 200,
        "the front tile wears its frame: {middle:?}"
    );
    ring.ring.motion.hover(Some(0));
    while ring.render(size, 16.0) {}
    assert!(!ring.render(size, 16.0), "held and settled: no frame asked");
}
