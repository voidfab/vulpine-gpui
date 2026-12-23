//! Echo's rules on the CPU. The rail never reaches its headroom and meets the line smoothly; an overdriven loop (the
//! twin, 600 frames) stays under the headroom off the seed and settles into bands of several inks rather than white,
//! where the same loop through a hard clip pegs the field and goes white; the settle bound is honest against the twin
//! and [`Echo::settled`] turns true once the drive's gain falls, never while the gain is past unity.

use super::*;

const SIDE: (u32, u32) = (96, 96);

/// vulpi blue (the brand's coat), linear-ish floats, premultiplied opaque.
const BLUE: [f32; 4] = [0.063, 0.180, 0.682, 1.0];

/// The seed: a vulpi-blue disc with a cyan notch (so a turn shows), at the frame's centre, radius `r` of the side.
fn disc(size: (u32, u32), r: f32, notch_at: f32) -> Vec<[f32; 4]> {
    let (w, h) = size;
    (0..h)
        .flat_map(|y| (0..w).map(move |x| (x, y)))
        .map(|(x, y)| {
            let p = [
                (x as f32 + 0.5) / w as f32 - 0.5,
                (y as f32 + 0.5) / h as f32 - 0.5,
            ];
            let d = (p[0] * p[0] + p[1] * p[1]).sqrt();
            if d > r {
                return [0.0; 4];
            }
            let a = p[1].atan2(p[0]);
            if (a - notch_at).abs() < 0.5 && d > 0.5 * r {
                [0.165, 0.94, 0.98, 1.0]
            } else {
                BLUE
            }
        })
        .collect()
}

fn clip(x: f32, h: f32) -> f32 {
    x.min(h)
}

#[test]
fn the_rail_is_the_line_below_half_headroom_and_never_reaches_it() {
    for h in [0.5f32, 1.0, 2.0, 4.0] {
        for k in 0..=50 {
            let x = h * 0.5 * k as f32 / 50.0;
            assert_eq!(rail(x, h), x, "untouched under h/2 at {x} (h {h})");
        }
        // The same value and slope at h/2.
        let e = 1e-3 * h;
        assert!((rail(0.5 * h + e, h) - (0.5 * h + e)).abs() < 1e-5 * h.max(1.0));
        let slope = (rail(0.5 * h + 2.0 * e, h) - rail(0.5 * h + e, h)) / e;
        assert!((slope - 1.0).abs() < 1e-2, "slope {slope} at h/2 (h {h})");
        let mut last = 0.0;
        for k in 0..2000 {
            let x = 0.5 * h + k as f32 * 0.01 * h;
            let y = rail(x, h);
            assert!(y < h, "rail({x}, {h}) = {y} reached the headroom");
            assert!(y >= last, "monotonic at {x}");
            last = y;
        }
    }
}

#[test]
fn the_map_composes_and_turns_about_the_centre() {
    let p = [0.3, 0.7];
    assert_eq!(Echo::OFF.to_previous(SIDE).apply(p), p);
    let a = Affine2::translate([1.0, 2.0]).then(Affine2::scale([2.0, 3.0]));
    assert_eq!(a.apply([1.0, 1.0]), [4.0, 9.0], "translate, then scale");
    // Drawn twice as big: this frame's corner was halfway to the corner in the previous frame.
    let zoom = Echo {
        zoom: 2.0,
        ..Echo::OFF
    };
    let q = zoom.to_previous(SIDE).apply([1.0, 1.0]);
    assert!(
        (q[0] - 0.75).abs() < 1e-6 && (q[1] - 0.75).abs() < 1e-6,
        "{q:?}"
    );
    // A quarter turn on a square frame: the centre stays, a point to the right came from below or above.
    let turn = Echo {
        turn: std::f32::consts::FRAC_PI_2,
        ..Echo::OFF
    };
    let m = turn.to_previous(SIDE);
    let c = m.apply([0.5, 0.5]);
    assert!((c[0] - 0.5).abs() < 1e-6 && (c[1] - 0.5).abs() < 1e-6);
    let r = m.apply([1.0, 0.5]);
    assert!(
        (r[0] - 0.5).abs() < 1e-5 && (r[1] - 0.5).abs() > 0.49,
        "{r:?}"
    );
    // Shifted right by a tenth: this frame's x came from a tenth to its left.
    let shift = Echo {
        shift: [0.1, 0.0],
        ..Echo::OFF
    };
    let s = shift.to_previous(SIDE).apply([0.5, 0.5]);
    assert!((s[0] - 0.4).abs() < 1e-6, "{s:?}");
}

#[test]
fn the_hue_turn_keeps_grey_and_a_full_turn_is_none() {
    let e = Echo {
        hue: 0.7,
        ..Echo::OFF
    };
    let m = e.hue_matrix();
    for row in m {
        assert!(
            (row.iter().sum::<f32>() - 1.0).abs() < 1e-5,
            "grey is kept: {row:?}"
        );
    }
    let full = Echo {
        hue: std::f32::consts::TAU,
        ..Echo::OFF
    }
    .hue_matrix();
    for (r, row) in full.iter().enumerate() {
        for (c, v) in row.iter().enumerate() {
            let want = if r == c { 1.0 } else { 0.0 };
            assert!((v - want).abs() < 1e-5);
        }
    }
}

#[test]
fn an_overdriven_loop_stays_under_its_headroom_for_600_frames_and_settles_into_bands() {
    let seed = disc(SIDE, 0.16, 0.0);
    let mut drive = EchoDrive::new(EchoLook::OVERDRIVE);
    let mut twin = Twin::new(SIDE);
    let mut clipped = Twin::new(SIDE);
    let input = EchoIn {
        active: true,
        level: 0.6,
        reduced_motion: false,
    };
    for k in 0..600 {
        let echo = drive.step(&input, f64::from(k) / 60.0);
        if k > 30 {
            assert!(echo.gain > 1.0, "overdriven at frame {k}: {}", echo.gain);
        }
        twin.step(&seed, &echo);
        clipped.step_with(&seed, &echo, clip);
        for (i, p) in twin.frame.iter().enumerate() {
            if seed[i][3] == 0.0 {
                for (c, v) in p.iter().enumerate() {
                    assert!(
                        *v < echo.headroom,
                        "frame {k}, pixel {i}, channel {c}: {v} reached the headroom {}",
                        echo.headroom
                    );
                }
            }
        }
    }
    let off_seed = |t: &Twin| -> Vec<[f32; 4]> {
        t.frame
            .iter()
            .zip(&seed)
            .filter(|(_, s)| s[3] == 0.0)
            .map(|(p, _)| *p)
            .collect()
    };
    let share = |px: &[[f32; 4]], f: fn(&[f32; 4]) -> bool| {
        px.iter().filter(|p| f(p)).count() as f32 / px.len() as f32
    };
    let white = |p: &[f32; 4]| p[0].min(p[1]).min(p[2]) >= 0.97;
    let pegged = |p: &[f32; 4]| p[0].max(p[1]).max(p[2]) >= 0.97;
    let rail_px = off_seed(&twin);
    let clip_px = off_seed(&clipped);
    let (bands, clip_bands) = (inks(&rail_px), inks(&clip_px));
    eprintln!(
        "rail: white {:.3}, pegged {:.3}, {bands:.2} bits of ink; clip: white {:.3}, pegged {:.3}, {clip_bands:.2} bits",
        share(&rail_px, white),
        share(&rail_px, pegged),
        share(&clip_px, white),
        share(&clip_px, pegged),
    );
    assert_eq!(share(&rail_px, white), 0.0, "the rail never goes white");
    assert_eq!(
        share(&rail_px, pegged),
        0.0,
        "nor pegs a channel at the top"
    );
    assert!(
        bands > 1.5,
        "bands of several inks, not a flat field: {bands} bits"
    );
    assert!(
        share(&clip_px, white) > 0.1 && share(&clip_px, pegged) > 0.9,
        "the control: the same loop through a hard clip pegs the field and goes white"
    );
}

/// How many inks a field holds, in bits: each pixel's channels over 0.3 as a three-bit code, the codes' entropy.
fn inks(px: &[[f32; 4]]) -> f32 {
    let mut counts = [0usize; 8];
    for p in px {
        let code =
            usize::from(p[0] > 0.3) | usize::from(p[1] > 0.3) << 1 | usize::from(p[2] > 0.3) << 2;
        counts[code] += 1;
    }
    counts
        .iter()
        .filter(|&&n| n > 0)
        .map(|&n| {
            let q = n as f32 / px.len() as f32;
            -q * q.log2()
        })
        .sum()
}

#[test]
fn the_settle_bound_holds_against_the_twin() {
    let seed = disc(SIDE, 0.16, 0.0);
    let mut twin = Twin::new(SIDE);
    let live = Echo {
        zoom: 1.03,
        turn: 0.02,
        hue: 0.1,
        gain: 0.8,
        ..Echo::OFF
    };
    let mut state = Echo::OFF;
    for k in 0..240 {
        let before = twin.frame.clone();
        // The seed moves for the first 20 frames (a notch walking round), then holds.
        let moved = k < 20;
        let seed_now = if moved {
            disc(SIDE, 0.16, k as f32 * 0.2)
        } else {
            seed.clone()
        };
        twin.step(&seed_now, &live);
        state = state.advance(live, moved || k == 20);
        let change = twin
            .frame
            .iter()
            .zip(&before)
            .flat_map(|(a, b)| (0..4).map(move |c| (a[c] - b[c]).abs()))
            .fold(0.0f32, f32::max);
        assert!(
            change <= state.residue + 1e-5,
            "frame {k}: changed {change}, bound {}",
            state.residue
        );
    }
    assert!(
        state.settled(),
        "a held seed at gain 0.8 settles: {}",
        state.residue
    );
}

#[test]
fn settled_turns_true_after_the_gain_falls_and_never_past_unity() {
    // The gentle look: live for two seconds, then the voice stops.
    let mut drive = EchoDrive::new(EchoLook::GENTLE);
    let mut state = Echo::OFF;
    let speaking = |k: u32| k < 120;
    let mut settled_at = None;
    for k in 0..400u32 {
        let echo = drive.step(
            &EchoIn {
                active: speaking(k),
                level: if speaking(k) { 0.5 } else { 0.0 },
                reduced_motion: false,
            },
            f64::from(k) / 60.0,
        );
        // The seed (the face) moves while it speaks and for a beat after.
        state = state.advance(echo, k < 130);
        if k < 120 {
            assert!(!state.settled(), "frame {k}: live, not at rest");
        }
        if settled_at.is_none() && state.settled() {
            settled_at = Some(k);
        }
        if let Some(at) = settled_at {
            assert!(
                state.settled(),
                "frame {k}: at rest since {at}, stays at rest"
            );
        }
    }
    let at = settled_at.expect("the loop came to rest");
    let fall = (EchoLook::GENTLE.fall * 60.0) as u32;
    assert!(
        at <= 120 + fall + 12,
        "at rest {} frames after the voice stopped",
        at - 120
    );
    assert!(drive.at_rest());
    assert_eq!(drive.step(&EchoIn::default(), 400.0 / 60.0).gain, 0.0);

    // Past unity it never rests, the seed held still.
    let mut state = Echo::OFF;
    let hot = Echo {
        gain: 1.2,
        ..Echo::OFF
    };
    for k in 0..600 {
        state = state.advance(hot, k == 0);
        assert!(
            !state.settled(),
            "frame {k}: gain past unity is never at rest"
        );
    }
    // At zero gain an unmoved seed is at rest at once.
    assert!(Echo::OFF.advance(Echo::OFF, false).settled());
}

#[test]
fn reduce_motion_is_no_echo_and_the_drive_is_frame_rate_free() {
    let mut drive = EchoDrive::new(EchoLook::GENTLE);
    let reduced = EchoIn {
        active: true,
        level: 1.0,
        reduced_motion: true,
    };
    for k in 0..60 {
        let e = drive.step(&reduced, f64::from(k) / 60.0);
        assert_eq!(e.gain, 0.0, "Reduce Motion: no echo");
        assert!(Echo::OFF.advance(e, false).settled());
    }
    // Live at 60 Hz and at 120 Hz: two half frames make one frame's gain and turn.
    let live = EchoIn {
        active: true,
        level: 0.0,
        reduced_motion: false,
    };
    let mut at60 = EchoDrive::new(EchoLook::GENTLE);
    let mut at120 = EchoDrive::new(EchoLook::GENTLE);
    let mut e60 = Echo::OFF;
    let mut e120 = Echo::OFF;
    for k in 0..120 {
        e60 = at60.step(&live, f64::from(k) / 60.0);
    }
    for k in 0..240 {
        e120 = at120.step(&live, f64::from(k) / 120.0);
    }
    assert!(
        (e120.gain * e120.gain - e60.gain).abs() < 1e-3,
        "{} {}",
        e120.gain,
        e60.gain
    );
    assert!(
        (2.0 * e120.turn - e60.turn).abs() < 1e-4,
        "{} {}",
        e120.turn,
        e60.turn
    );
}

#[test]
fn the_block_is_the_map_the_gain_and_the_hue() {
    let e = Echo {
        zoom: 1.1,
        turn: 0.2,
        shift: [0.01, -0.02],
        hue: 0.3,
        gain: 1.4,
        ..Echo::OFF
    };
    let u = e.uniforms((200, 100));
    let m = e.to_previous((200, 100));
    assert_eq!(
        &u[0..6],
        &[m.m[0][0], m.m[0][1], m.m[1][0], m.m[1][1], m.t[0], m.t[1]]
    );
    assert_eq!(u[6], 1.4);
    assert!(
        (u[7] - 0.25 * 0.4).abs() < 1e-6,
        "the pivot's offset past unity"
    );
    assert_eq!(&u[20..23], &[200.0, 100.0, 1.0]);
    assert_eq!(Echo { gain: 0.8, ..e }.offset(), 0.0, "a fade has no pivot");
}

#[test]
fn the_shader_parses_and_its_block_is_six_vec4s() {
    let module = naga::front::wgsl::parse_str(crate::wgsl::ECHO).expect("echo.wgsl parses");
    naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::all(),
    )
    .validate(&module)
    .expect("echo.wgsl validates");
    let u = module
        .types
        .iter()
        .find(|(_, t)| t.name.as_deref() == Some("U"))
        .expect("struct U");
    match &u.1.inner {
        naga::TypeInner::Struct { members, span } => {
            assert_eq!(members.len(), UNIFORM_FLOATS / 4);
            assert_eq!(*span as usize, UNIFORM_FLOATS * 4);
        }
        other => panic!("U is a struct: {other:?}"),
    }
}

#[test]
fn after_a_long_rest_the_first_frame_steps_one_frame() {
    let live = EchoIn {
        active: true,
        level: 0.0,
        reduced_motion: false,
    };
    let mut fresh = EchoDrive::new(EchoLook::GENTLE);
    let first = fresh.step(&live, 0.0);
    let mut rested = EchoDrive::new(EchoLook::GENTLE);
    let _ = rested.step(&EchoIn::default(), 0.0);
    let _ = rested.step(&EchoIn::default(), 1.0);
    // Ten seconds of rest, then the voice: the same first frame as a drive that never ran.
    assert_eq!(rested.step(&live, 11.0), first);
}

#[test]
fn prism_shows_a_wires_trail_through_its_opaque_ground_where_gentle_shows_none() {
    // The third look. The subject is the hypercube orb's shape: a thin bright ring (the wire) on an OPAQUE dark disc
    // (the orb's ground), 90 live frames at a steady voice.
    let ground = [0.05, 0.03, 0.02, 1.0];
    let subject: Vec<[f32; 4]> = disc(SIDE, 0.42, 0.0)
        .into_iter()
        .zip(disc(SIDE, 0.2, 0.0).into_iter().zip(disc(SIDE, 0.17, 0.0)))
        .map(|(orb, (outer, inner))| {
            if outer[3] > 0.0 && inner[3] == 0.0 {
                [1.0, 0.85, 0.7, 1.0]
            } else if orb[3] > 0.0 {
                ground
            } else {
                [0.0; 4]
            }
        })
        .collect();
    let live = EchoIn {
        active: true,
        level: 0.6,
        reduced_motion: false,
    };
    let run = |look: EchoLook| {
        let mut drive = EchoDrive::new(look);
        let mut twin = Twin::new(SIDE);
        for k in 0..90 {
            let echo = drive.step(&live, f64::from(k) / 60.0);
            assert!(echo.gain < 1.0, "frame {k}: under unity, {}", echo.gain);
            twin.step(&subject, &echo);
            for p in twin.frame.iter().chain(&twin.shown) {
                assert!(
                    p.iter().all(|v| *v <= 1.0 + 1e-4),
                    "frame {k}: past white {p:?}"
                );
                assert!(
                    p[0].max(p[1]).max(p[2]) <= p[3] + 1e-4,
                    "frame {k}: not premultiplied {p:?}"
                );
            }
        }
        twin
    };
    // the light added over the orb's own dark ground (the wire's trail, seen through it)
    let over_ground = |twin: &Twin| -> f32 {
        twin.shown
            .iter()
            .zip(&subject)
            .filter(|(_, s)| **s == ground)
            .map(|(p, s)| (p[0] - s[0]) + (p[1] - s[1]) + (p[2] - s[2]))
            .sum()
    };
    let (prism, gentle) = (run(EchoLook::PRISM), run(EchoLook::GENTLE));
    let (seen, hidden) = (over_ground(&prism), over_ground(&gentle));
    eprintln!("light over the opaque ground: prism {seen:.1}, gentle {hidden:.4}");
    assert!(
        hidden.abs() < 1e-3,
        "behind an opaque seed the gentle echo is hidden: {hidden}"
    );
    assert!(
        seen > 500.0,
        "the wire's trail shows through the ground: {seen}"
    );
    assert_eq!(gentle.shown, gentle.frame, "without it the two are one");
    // the hue has turned: somewhere over the ground the trail is no longer the wire's warm ink (red over blue)
    let cooled = prism
        .shown
        .iter()
        .zip(&subject)
        .filter(|(p, s)| **s == ground && p[2] > p[0] + 0.02)
        .count();
    assert!(cooled > 20, "{cooled} pixels where blue leads red");
    // and the dark ground is never fed back, so it cannot pile up: inside the wire, where no trail goes (the echo
    // grows outward), the ground is exactly the seed's
    let haze = prism
        .shown
        .iter()
        .zip(&subject)
        .enumerate()
        .filter(|(i, (_, s))| {
            let (x, y) = ((i % SIDE.0 as usize) as f32, (i / SIDE.0 as usize) as f32);
            let d = ((x + 0.5) / SIDE.0 as f32 - 0.5).hypot((y + 0.5) / SIDE.1 as f32 - 0.5);
            **s == ground && d < 0.08
        })
        .map(|(_, (p, _))| p[0].max(p[1]).max(p[2]))
        .fold(0.0f32, f32::max);
    assert!(
        (haze - 0.05).abs() < 1e-3,
        "inside the wire the ground is the seed's: {haze}"
    );
}

#[test]
fn through_at_zero_is_the_pixel_the_first_two_looks_always_drew() {
    let echo = Echo {
        gain: 0.9,
        ..Echo::OFF
    };
    for (seed, e) in [
        ([0.2, 0.1, 0.05, 0.5], [0.4, 0.3, 0.2, 0.6]),
        ([0.05, 0.03, 0.02, 1.0], [0.9, 0.8, 0.7, 1.0]),
        ([0.0; 4], [0.3, 0.2, 0.1, 0.4]),
    ] {
        let was: [f32; 4] = std::array::from_fn(|c| seed[c] + (1.0 - seed[3]) * e[c]);
        assert_eq!(echo.compose(seed, e), was);
    }
    // at one, a dark opaque seed lets the echo through and a white one hides it whole
    let lit = Echo {
        through: 1.0,
        ..echo
    };
    let shown = lit.compose([0.05, 0.03, 0.02, 1.0], [0.8, 0.6, 0.4, 1.0]);
    assert!(shown[0] > 0.7 && shown[3] == 1.0, "{shown:?}");
    assert_eq!(
        lit.compose([1.0, 1.0, 1.0, 1.0], [0.8, 0.6, 0.4, 1.0]),
        [1.0; 4]
    );
    // and only the seed's bright part enters the loop: a dark ground not at all, a wire whole
    assert_eq!(lit.feed([0.05, 0.03, 0.02, 1.0]), [0.0; 4]);
    assert_eq!(lit.feed([1.0, 0.85, 0.7, 1.0]), [1.0, 0.85, 0.7, 1.0]);
    assert_eq!(echo.feed([0.05, 0.03, 0.02, 1.0]), [0.05, 0.03, 0.02, 1.0]);
}

#[test]
fn prism_comes_to_rest_after_the_voice_stops() {
    let mut drive = EchoDrive::new(EchoLook::PRISM);
    let mut state = Echo::OFF;
    let mut settled_at = None;
    for k in 0..400u32 {
        let speaking = k < 120;
        let echo = drive.step(
            &EchoIn {
                active: speaking,
                level: if speaking { 0.5 } else { 0.0 },
                reduced_motion: false,
            },
            f64::from(k) / 60.0,
        );
        state = state.advance(echo, k < 130);
        if settled_at.is_none() && state.settled() {
            settled_at = Some(k);
        }
    }
    let at = settled_at.expect("the loop came to rest");
    let fall = (EchoLook::PRISM.fall * 60.0) as u32;
    assert!(
        at <= 120 + fall + 12,
        "at rest {} frames after the voice stopped",
        at - 120
    );
    assert!(drive.at_rest());
}

/// Two points are the same to within rounding.
fn near(a: [f32; 2], b: [f32; 2]) -> bool {
    (a[0] - b[0]).abs() < 1e-5 && (a[1] - b[1]).abs() < 1e-5
}

#[test]
fn the_identity_moves_nothing_and_adds_nothing_to_a_chain() {
    let a = Affine2::rotate(0.4).then(Affine2::translate([2.0, -1.0]));
    assert_eq!(Affine2::IDENTITY.apply([3.0, -5.0]), [3.0, -5.0]);
    assert_eq!(a.then(Affine2::IDENTITY), a);
    assert_eq!(Affine2::IDENTITY.then(a), a);
}

#[test]
fn the_order_of_translate_and_scale_matters() {
    let (move_, grow) = (Affine2::translate([1.0, 2.0]), Affine2::scale([2.0, 3.0]));
    assert_eq!(move_.then(grow).apply([1.0, 1.0]), [4.0, 9.0]);
    assert_eq!(grow.then(move_).apply([1.0, 1.0]), [3.0, 5.0]);
}

#[test]
fn a_quarter_turn_takes_x_to_y_and_y_to_minus_x() {
    let q = Affine2::rotate(std::f32::consts::FRAC_PI_2);
    assert!(near(q.apply([1.0, 0.0]), [0.0, 1.0]));
    assert!(near(q.apply([0.0, 1.0]), [-1.0, 0.0]));
}

#[test]
fn a_chain_is_one_map_after_the_other() {
    let a = Affine2::rotate(0.7)
        .then(Affine2::scale([2.0, 0.5]))
        .then(Affine2::translate([-1.0, 4.0]));
    let b = Affine2::scale([0.3, -1.5])
        .then(Affine2::rotate(-1.9))
        .then(Affine2::translate([5.0, 0.25]));
    for p in [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [-2.5, 3.5]] {
        assert!(near(a.then(b).apply(p), b.apply(a.apply(p))), "{p:?}");
    }
}
