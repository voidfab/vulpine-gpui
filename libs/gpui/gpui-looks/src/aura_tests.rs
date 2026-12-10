//! The listening glow's look: silence paints nothing anywhere, a voice lights the foot and never the top, the glow
//! grows with the level, the output is valid premultiplied colour, the thinking sweep gathers and lets go to exact
//! rest, the dress (palettes, presets, the filter matrix) is voice-glow's, and the uniforms' layout is the shader's.

use super::*;

const HOST: [f32; 2] = [440.0, 600.0];

/// A voice at `rise` (the level the same), lobes at rest and full.
fn voice(rise: f32) -> Voice {
    Voice {
        level: rise,
        rise,
        ..Voice::silent()
    }
}

fn aura(rise: f32) -> Aura {
    Aura::new(&voice(rise), &BeamPose::REST, &Dress::default(), HOST)
}

/// The summed alpha over a grid of the box's lower half (every 4 px).
fn light(a: &Aura) -> f32 {
    let mut sum = 0.0;
    let mut y = HOST[1] / 2.0;
    while y < HOST[1] {
        let mut x = 0.0;
        while x < HOST[0] {
            sum += a.shade([x, y])[3];
            x += 4.0;
        }
        y += 4.0;
    }
    sum
}

#[test]
fn silence_paints_nothing_anywhere() {
    let a = Aura::new(&Voice::silent(), &BeamPose::REST, &Dress::default(), HOST);
    assert!(a.is_dark());
    for y in (0..600).step_by(7) {
        for x in (0..440).step_by(7) {
            assert_eq!(a.shade([x as f32, y as f32]), [0.0; 4], "lit at {x},{y}");
        }
    }
}

#[test]
fn a_voice_lights_the_foot_and_never_the_top() {
    let a = aura(0.8);
    assert!(!a.is_dark());
    let foot = a.shade([220.0, 595.0]);
    assert!(foot[3] > 0.2, "the foot's centre is lit: {foot:?}");
    let reach = a.reach();
    assert!(reach > 40.0 && reach < HOST[1], "reach {reach}");
    for x in (0..440).step_by(5) {
        for y in (0..(HOST[1] - reach - 1.0) as i32).step_by(9) {
            assert_eq!(
                a.shade([x as f32, y as f32])[3],
                0.0,
                "lit above the reach at {x},{y}"
            );
        }
    }
}

#[test]
fn the_glow_grows_with_the_level() {
    let levels = [0.15, 0.35, 0.55, 0.75, 1.0];
    let sums: Vec<f32> = levels.iter().map(|r| light(&aura(*r))).collect();
    for pair in sums.windows(2) {
        assert!(pair[1] > pair[0], "not growing: {sums:?}");
    }
    let reaches: Vec<f32> = levels.iter().map(|r| aura(*r).reach()).collect();
    assert!(reaches.windows(2).all(|p| p[1] >= p[0]), "{reaches:?}");
}

#[test]
fn the_colour_is_valid_premultiplied() {
    for rise in [0.3, 1.0] {
        let a = aura(rise);
        for y in (300..600).step_by(3) {
            for x in (0..440).step_by(3) {
                let c = a.shade([x as f32, y as f32]);
                assert!(c[3] <= 1.0 + 1e-4, "alpha {c:?}");
                for ch in &c[..3] {
                    assert!(*ch >= 0.0 && *ch <= c[3] + 1e-4, "{c:?} at {x},{y}");
                }
            }
        }
    }
}

#[test]
fn outside_the_rounded_box_nothing_is_painted() {
    let a = aura(1.0);
    // the bottom-left corner's outside, past the 14 px radius
    assert_eq!(a.shade([0.5, 599.5])[3], 0.0);
    assert_eq!(a.shade([439.5, 599.5])[3], 0.0);
}

#[test]
fn the_sweep_gathers_then_lets_go_to_exact_rest() {
    let mut sweep = Sweep::new(false);
    assert!(sweep.at_rest());
    assert_eq!(sweep.step(1.0 / 60.0), BeamPose::REST);
    sweep.set_on(true);
    let mut offsets = Vec::new();
    for _ in 0..240 {
        let m = sweep.step(1.0 / 60.0);
        offsets.push(m.offset);
    }
    let m = sweep.motion();
    assert!(m.gather > 0.95, "gathered: {m:?}");
    assert!(sweep.moving());
    let (lo, hi) = offsets
        .iter()
        .fold((0.0_f32, 0.0_f32), |(l, h), o| (l.min(*o), h.max(*o)));
    assert!(lo < -0.5 && hi > 0.5, "sweeps side to side: {lo} {hi}");
    sweep.set_on(false);
    let mut steps = 0;
    while !sweep.at_rest() {
        sweep.step(1.0 / 60.0);
        steps += 1;
        assert!(steps < 600, "never let go");
    }
    assert_eq!(sweep.motion(), BeamPose::REST);
    assert!(!sweep.moving());
}

#[test]
fn the_sweep_stands_still_under_reduce_motion() {
    let mut sweep = Sweep::new(true);
    sweep.set_on(true);
    let m = sweep.step(1.0 / 60.0);
    assert_eq!(m.gather, 1.0);
    assert_eq!(m.offset, 0.0);
    assert!(!sweep.moving(), "a still beam asks for no frame");
    sweep.set_on(false);
    assert!(sweep.at_rest());
}

#[test]
fn a_gathered_beam_shows_in_silence_and_pulls_the_lobes_in() {
    let mut sweep = Sweep::new(false);
    sweep.set_on(true);
    for _ in 0..120 {
        sweep.step(1.0 / 60.0);
    }
    let gathered = Aura::new(&Voice::silent(), &sweep.motion(), &Dress::default(), HOST);
    assert!(!gathered.is_dark(), "the held level lights the beam");
    let open = aura(0.45);
    let spread = |a: &Aura| {
        let xs: Vec<f32> = a.lobes[0..7].iter().map(|l| l.geo[0]).collect();
        xs.iter().copied().fold(f32::MIN, f32::max) - xs.iter().copied().fold(f32::MAX, f32::min)
    };
    assert!(spread(&gathered) < spread(&open) * 0.6);
}

#[test]
fn the_dress_is_voice_glows() {
    assert_eq!(Colorway::Colorful.colors(true)[0], [255.0, 70.0, 120.0]);
    assert_eq!(Colorway::Ocean.colors(false)[6], [20.0, 150.0, 150.0]);
    for p in Colorway::ALL {
        assert_eq!(Colorway::parse(p.name()), Some(p));
    }
    let pill = Geometry::of(Kind::Pill, true);
    assert!((pill.band_width - 1.85 * 0.45).abs() < 1e-5);
    assert_eq!(pill.brightness, Some(1.35));
    assert_eq!(Geometry::of(Kind::Standard, true).brightness, Some(1.15));
    assert_eq!(Tuning::of(true).bloom_opacity, 0.89);
    // the chain at rest is the identity
    let m = filter_matrix(0.0, 1.0, 1.0);
    let id = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
    for (a, b) in m.iter().zip(id) {
        assert!((a - b).abs() < 1e-3, "{m:?}");
    }
    assert_eq!(apply(&m, [255.0, 0.0, 0.0])[0], 1.0);
    // saturate(0) is grey
    let grey = apply(&filter_matrix(0.0, 1.0, 0.0), [255.0, 0.0, 0.0]);
    assert!((grey[0] - grey[1]).abs() < 1e-3 && (grey[1] - grey[2]).abs() < 1e-3);
    // OKLab mixes keep their ends
    assert_eq!(
        mix_oklab([10.0, 20.0, 30.0], [200.0, 100.0, 0.0], 0.0),
        [10.0, 20.0, 30.0]
    );
    let mid = mix_oklab([255.0, 0.0, 0.0], [0.0, 255.0, 0.0], 0.5);
    assert!(
        mid[0] > 100.0 && mid[1] > 100.0,
        "red to green passes amber: {mid:?}"
    );
}

#[test]
fn the_corner_arcs() {
    assert_eq!(painted_radius(30.0, 40.0, 100.0), 20.0);
    assert_eq!(corner_lift(220.0, 440.0, 14.0, 0.0), 0.0);
    assert_eq!(corner_lift(0.0, 440.0, 14.0, 0.0), 14.0);
    let mid = corner_lift(7.0, 440.0, 14.0, 0.0);
    assert!(mid > 0.0 && mid < 14.0);
}

/// The uniforms are laid out as the shader's `AuraParams` declares them, field for field.
#[test]
fn the_uniforms_are_the_shaders_layout() {
    assert_eq!(std::mem::size_of::<Params>(), 320);
    assert_eq!(std::mem::size_of::<GpuLobe>(), 32);
    let body = MSL
        .split("struct AuraParams {")
        .nth(1)
        .unwrap()
        .split("};")
        .next()
        .unwrap();
    let names: Vec<&str> = body
        .lines()
        .filter_map(|l| l.split("//").next())
        .filter_map(|l| l.trim().strip_suffix(';'))
        .map(|l| {
            l.split_whitespace()
                .last()
                .unwrap()
                .split('[')
                .next()
                .unwrap()
        })
        .collect();
    assert_eq!(
        names,
        [
            "origin",
            "size",
            "host",
            "top",
            "scale",
            "opacity",
            "clips",
            "band_n",
            "pad",
            "layers",
            "geom",
            "inner",
            "shadow",
            "mask",
            "mask_shape",
            "bloom_mask",
            "bloom_shape",
            "highlight",
            "highlight_color",
            "highlight_stops",
            "band",
            "band_shape",
            "band_colors",
        ]
    );
    assert!(MSL.contains("vertex AuraOut aura_vertex("));
    assert!(MSL.contains("fragment float4 aura_glow("));
}

#[test]
fn a_placed_strip_keeps_the_box_and_moves_the_origin() {
    let a = aura(0.7);
    let reach = a.reach();
    let p = a.placed([10.0, 20.0], HOST[1] - reach, 2.0, 0.5, 1);
    assert_eq!(p.host, HOST);
    assert_eq!(p.size, [HOST[0], reach]);
    assert_eq!(p.scale, 2.0);
    assert_eq!(p.clips, 1);
}

/// The palette hook: a host's own lobe and band colours replace voice-glow's, and `None` keeps them.
#[test]
fn a_hosts_own_colours_replace_the_palette() {
    let plain = aura(0.8);
    let own = Dress {
        lobe_colors: Some([[255.0, 120.0, 90.0]; 7]),
        band_colors: Some([[255.0, 210.0, 120.0]; 4]),
        ..Dress::default()
    };
    let tinted = Aura::new(&voice(0.8), &BeamPose::REST, &own, HOST);
    assert_ne!(tinted.lobes[0].color, plain.lobes[0].color);
    let first = tinted.lobes[0].color;
    assert!(
        tinted.lobes.iter().all(|l| l.color[..3] == first[..3]),
        "every lobe takes the host's colour"
    );
    assert_ne!(tinted.params.band_colors, plain.params.band_colors);
    assert_eq!(Dress::default().lobe_colors, None);
    assert_eq!(
        Aura::new(&voice(0.8), &BeamPose::REST, &Dress::default(), HOST),
        plain
    );
}

/// A long tool run does not sweep for ever: after two sweeps the beam settles at the centre, still,
/// and asks for nothing; let go, it releases and rests.
#[test]
fn a_long_sweep_settles_into_a_still_beam() {
    let mut sweep = Sweep::new(false);
    sweep.set_on(true);
    let mut moving = 0;
    for _ in 0..60 * 30 {
        sweep.step(1.0 / 60.0);
        if sweep.moving() {
            moving += 1;
        }
    }
    assert!(!sweep.moving(), "still sweeping after 30 s");
    let m = sweep.motion();
    assert_eq!(m.offset, 0.0, "the beam stands at the centre");
    assert!(m.gather > 0.99, "still gathered: {m:?}");
    assert!(
        moving as f32 <= 2.0 * Sweep::PERIOD * 60.0 + 5.0,
        "swept {moving} frames"
    );
    sweep.set_on(false);
    assert!(sweep.moving(), "letting go moves");
    let mut steps = 0;
    while !sweep.at_rest() {
        sweep.step(1.0 / 60.0);
        steps += 1;
        assert!(steps < 600);
    }
}
