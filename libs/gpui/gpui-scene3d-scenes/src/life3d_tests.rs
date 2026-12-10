//! The living lattice. The CPU mirror's rules; one GPU generation against the mirror bit for bit (seeds and steps,
//! three rules); the cadence's rest (a still life, an empty lattice, a cycle, a spent episode) and a scene at rest
//! asking for no frames; Reduce Motion's still; the voice's onsets; the picture under a face. The review's fixes:
//! parity at odd sides with seeds that wrap the edges, the fade that keeps forty seeds under the ceiling, the pause a
//! hidden window takes, and the onsets' default.

use super::cadence::{Cadence, OnsetTrack, Rest, MAX_PERIOD};
use super::lattice::{mask, span, Lattice, Rule, Spore};
use super::{Config, LedStyle, Life3d, CEILING, FADE_STEPS, MAX_PENDING, STEP_S, STILL_STEPS};
use vulpine_gpui_surface::offscreen::{render, Offscreen};
use vulpine_gpui_surface::{wgpu, Frame, Gpu, Scene3d, Wake, FORMAT};

fn gpu() -> Gpu {
    Gpu::headless().expect("a Metal device")
}

/// A lattice made with no soup, `side` on an edge, under `rule`, that never fades by itself (so its steps are the
/// rule's alone, for the mirror).
fn bare(gpu: &Gpu, side: u32, rule: Rule) -> Life3d {
    Life3d::new(
        gpu,
        FORMAT,
        Config {
            side,
            rule,
            soup: None,
            ceiling: 1.0,
            ..Config::default()
        },
    )
}

#[test]
fn a_rule_is_two_masks_of_neighbour_counts() {
    assert_eq!(mask(&[5]), 1 << 5);
    assert_eq!(span(4, 5), 0b11_0000);
    assert_eq!(mask(&[27, 40]), 0, "a count past 26 is left out");
    let cumulus = Rule::CUMULUS;
    assert!((10..=26).all(|k| cumulus.next(true, k)) && !cumulus.next(true, 9));
    assert!((10..=12).all(|k| cumulus.next(false, k)));
    assert!(![9, 13, 20].iter().any(|k| cumulus.next(false, *k)));
    assert_eq!(Rule::default(), Rule::CUMULUS);
    assert!(!Rule::BAYS_4555.next(true, 27), "no count past 26");
}

#[test]
fn the_mirror_wraps_and_keeps_a_known_still_life() {
    // a 2 x 2 x 2 block under Bays' 5766: every cell has 7 live neighbours (lives on 5 to 7) and no dead cell has 6
    // (a face neighbour has 4): a still life, across the wrap
    let mut block = Lattice::new(8);
    for (x, y, z) in [
        (7, 7, 7),
        (0, 7, 7),
        (7, 0, 7),
        (0, 0, 7),
        (7, 7, 0),
        (0, 7, 0),
        (7, 0, 0),
        (0, 0, 0),
    ] {
        block.set(x, y, z, true);
    }
    assert_eq!(block.population(), 8);
    assert_eq!(block.step(Rule::BAYS_5766), block);
    // a lone cell dies under 4555
    let mut lone = Lattice::new(8);
    lone.set(3, 3, 3, true);
    assert_eq!(lone.step(Rule::BAYS_4555).population(), 0);
    assert_eq!(
        Lattice::new(10).side(),
        8,
        "a side rounds to a multiple of 4"
    );
}

#[test]
fn a_seed_lights_its_ball_by_its_density() {
    let ball = |density: f32| {
        let mut l = Lattice::new(16);
        l.drop_seed(Spore {
            at: [8, 8, 8],
            radius: 3,
            density,
            key: 9,
        });
        l.population()
    };
    // lattice points within radius 3 of the centre
    let inside = (-3i32..=3)
        .flat_map(|x| (-3i32..=3).flat_map(move |y| (-3i32..=3).map(move |z| (x, y, z))))
        .filter(|(x, y, z)| x * x + y * y + z * z <= 9)
        .count() as u32;
    assert_eq!(ball(1.0), inside);
    assert_eq!(ball(0.0), 0);
    let half = ball(0.5);
    assert!(
        half > inside / 3 && half < inside * 2 / 3,
        "{half} of {inside}"
    );
    // a seed by the edge wraps round
    let mut edge = Lattice::new(8);
    edge.drop_seed(Spore {
        at: [0, 0, 0],
        radius: 1,
        density: 1.0,
        key: 1,
    });
    assert!(edge.get(7, 0, 0) && edge.get(0, 7, 0) && edge.get(0, 0, 7));
}

/// The first test: the GPU's seeds and steps against the CPU mirror, word for word, for three rules.
#[test]
fn a_gpu_generation_matches_the_cpu_mirror_bit_for_bit() {
    let gpu = gpu();
    let target = Offscreen::new(&gpu, (64, 64));
    for (k, rule) in [Rule::CUMULUS, Rule::BAYS_4555, Rule::BAYS_5766]
        .into_iter()
        .enumerate()
    {
        let side = 16;
        let mut scene = bare(&gpu, side, rule);
        let soup = Spore::soup(side, [0.5, 0.3, 0.35][k], 41 + k as u32);
        scene.seed(soup);
        let mut mirror = Lattice::new(side);
        mirror.drop_seed(soup);
        target.draw(&gpu, &mut scene, 0.0, 1.0);
        assert_eq!(scene.read_cells(&gpu), mirror, "{rule:?}: the soup");
        assert!(mirror.population() > 100, "{rule:?}: a soup worth stepping");
        for g in 1..=4u32 {
            mirror = mirror.step(rule);
            target.draw(&gpu, &mut scene, STEP_S * f64::from(g), 1.0);
            assert_eq!(scene.generation(), u64::from(g));
            assert_eq!(scene.read_cells(&gpu), mirror, "{rule:?}: generation {g}");
        }
        // a seed dropped on a running lattice, then a step
        scene.seed_next();
        mirror.drop_seed(Spore::nth(0, side, 0.45, 0.2));
        mirror = mirror.step(rule);
        target.draw(&gpu, &mut scene, STEP_S * 5.0, 1.0);
        target.draw(&gpu, &mut scene, STEP_S * 6.0, 1.0);
        assert_eq!(
            scene.read_cells(&gpu),
            mirror,
            "{rule:?}: seeded, then stepped"
        );
    }
}

#[test]
fn the_cadence_rests_on_a_still_life_a_cycle_or_a_spent_episode() {
    let mut c = Cadence::new(0.25, 64);
    assert_eq!((c.rest(), c.wake()), (Some(Rest::Unseeded), Wake::Idle));
    c.seeded(1.0);
    assert_eq!(c.wake(), Wake::At(1.25));
    assert!(!c.due(1.2) && c.due(1.25));
    assert_eq!(c.stepped(1.25), 1);
    assert_eq!(c.wake(), Wake::At(1.5), "the next step on the beat");
    c.stepped(2.0);
    assert_eq!(
        c.wake(),
        Wake::At(2.25),
        "late frames: one interval from now"
    );
    // digests a, b, c, b: a cycle of two
    for (g, d) in [(1, 10), (2, 20), (3, 30)] {
        c.observe(g, d);
        assert_eq!(c.rest(), None);
    }
    c.observe(4, 20);
    assert_eq!((c.rest(), c.wake()), (Some(Rest::Cycle(2)), Wake::Idle));
    // the same generation twice: still
    let mut still = Cadence::new(0.25, 64);
    still.seeded(0.0);
    still.observe(1, 7);
    still.observe(2, 7);
    assert_eq!(still.rest(), Some(Rest::Still));
    // a repeat further back than MAX_PERIOD is not a cycle
    let mut long = Cadence::new(0.25, 64);
    long.seeded(0.0);
    long.observe(1, 5);
    long.observe(2 + MAX_PERIOD, 5);
    assert_eq!(long.rest(), None);
    // three steps and the episode is spent
    let mut spent = Cadence::new(0.25, 3);
    spent.seeded(0.0);
    for k in 1..=3 {
        spent.stepped(0.25 * f64::from(k));
    }
    assert_eq!(
        (spent.rest(), spent.wake()),
        (Some(Rest::Spent), Wake::Idle)
    );
    // a seed starts it again and forgets what it saw
    spent.seeded(5.0);
    assert_eq!((spent.rest(), spent.wake()), (None, Wake::At(5.25)));
}

/// The rest test: a lattice that has stopped changing asks for no frames, and asks only for its steps' times before.
#[test]
fn a_lattice_that_stops_changing_asks_for_no_frames() {
    let gpu = gpu();
    let target = Offscreen::new(&gpu, (48, 48));
    // a plus of seven cells under "lives on 6, nothing born": the centre lives, the arms die; then the centre dies
    let rule = Rule {
        survive: mask(&[6]),
        birth: 0,
    };
    let mut scene = bare(&gpu, 8, rule);
    scene.seed(Spore {
        at: [4, 4, 4],
        radius: 1,
        density: 1.0,
        key: 3,
    });
    let mut asked = Vec::new();
    let mut rested_at = None;
    for k in 0..120 {
        let now = f64::from(k) / 30.0;
        let wake = target.draw(&gpu, &mut scene, now, 1.0);
        if k > 0 {
            assert_ne!(wake, Wake::Frame, "frame {k}: a timer, never a frame loop");
        }
        if let Wake::At(t) = wake {
            assert!(t > now, "the next step is ahead");
            asked.push(t);
        }
        if wake == Wake::Idle {
            rested_at.get_or_insert((k, scene.generation()));
        }
    }
    let (k, generation) = rested_at.expect("it rests");
    assert_eq!(
        scene.rest(),
        Some(Rest::Still),
        "the empty lattice seen twice"
    );
    assert!(
        generation <= 4,
        "rested at generation {generation} (frame {k})"
    );
    assert_eq!(scene.generation(), generation, "no step after rest");
    assert_eq!(scene.population(), Some(0));
    assert!(asked.windows(2).all(|w| w[1] >= w[0]));
    // a seed wakes it again
    scene.seed_next();
    assert_eq!(scene.wake(), Wake::Frame);
    let wake = target.draw(&gpu, &mut scene, 10.0, 1.0);
    assert_eq!(wake, Wake::At(10.0 + STEP_S));
}

#[test]
fn the_default_lattice_opens_on_its_soup_and_rests_by_itself() {
    let gpu = gpu();
    let target = Offscreen::new(&gpu, (96, 64));
    let mut scene = Life3d::new(&gpu, FORMAT, Config::default());
    assert_eq!(target.draw(&gpu, &mut scene, 0.0, 1.0), Wake::At(STEP_S));
    let rest = (1..=600)
        .map(|k| f64::from(k) / 30.0)
        .find(|now| target.draw(&gpu, &mut scene, *now, 1.0) == Wake::Idle);
    assert!(
        rest.is_some(),
        "rests within twenty seconds ({:?})",
        scene.rest()
    );
}

#[test]
fn reduce_motion_draws_a_grown_still_and_drops_no_voice_seeds() {
    let gpu = gpu();
    let target = Offscreen::new(&gpu, (48, 48));
    let mut scene = bare(&gpu, 16, Rule::CUMULUS);
    scene.set_reduced(true);
    let soup = Spore::soup(16, 0.6, 5);
    scene.seed(soup);
    assert_eq!(target.draw(&gpu, &mut scene, 0.0, 1.0), Wake::Idle);
    let mut mirror = Lattice::new(16);
    mirror.drop_seed(soup);
    for _ in 0..STILL_STEPS {
        mirror = mirror.step(Rule::CUMULUS);
    }
    assert!(mirror.population() > 50, "the soup grows, not dies");
    assert_eq!(
        scene.read_cells(&gpu),
        mirror,
        "the still is the soup grown"
    );
    assert_eq!(target.draw(&gpu, &mut scene, 1.0, 1.0), Wake::Idle);
    assert!(!scene.voice(2.0, Some(0.0)) && !scene.voice(2.5, Some(0.9)));
    assert_eq!(scene.wake(), Wake::Idle);
}

#[test]
fn a_voice_drops_a_seed_on_each_onset() {
    let mut onsets = OnsetTrack::new();
    // two phrases with a syllable dip inside the first (shorter than the gap) and a pause between them
    let level = |t: f64| -> f32 {
        if (0.30..0.32).contains(&t) || (0.9..1.4).contains(&t) || t >= 2.0 {
            0.0
        } else {
            0.5
        }
    };
    let hits: Vec<f64> = (0..150)
        .map(|k| f64::from(k) / 60.0)
        .filter(|t| onsets.feed(*t, Some(level(*t))))
        .collect();
    assert_eq!(hits.len(), 2, "{hits:?}");
    assert!(hits[0] < 0.05 && (1.4..1.45).contains(&hits[1]), "{hits:?}");
    assert_eq!(onsets.count(), 2);
    let gpu = gpu();
    let mut scene = bare(&gpu, 16, Rule::CUMULUS);
    assert!(scene.voice(0.0, Some(0.6)));
    assert!(!scene.voice(0.1, Some(0.6)), "the same syllable");
    assert_eq!(scene.wake(), Wake::Frame, "a seed is waiting");
}

/// A target cleared transparent with an opaque square in its middle: the face the lattice goes under.
struct Face(Life3d, wgpu::RenderPipeline);

impl Scene3d for Face {
    fn draw(&mut self, f: &mut Frame<'_>) -> Wake {
        {
            let mut pass = f.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("face"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: f.target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            let (w, h) = (f.size.0 / 4, f.size.1 / 4);
            pass.set_scissor_rect(w, h, w * 2, h * 2);
            pass.set_pipeline(&self.1);
            pass.draw(0..3, 0..1);
        }
        self.0.draw_under(f)
    }
}

fn white(gpu: &Gpu) -> wgpu::RenderPipeline {
    let module = gpu
        .device
        .create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("white"),
            source: wgpu::ShaderSource::Wgsl(
                "@vertex fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
                let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
                return vec4f(p * 2.0 - 1.0, 0.0, 1.0);
            }
            @fragment fn fs() -> @location(0) vec4f { return vec4f(1.0); }"
                    .into(),
            ),
        });
    gpu.device
        .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("white"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs"),
                targets: &[Some(FORMAT.into())],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        })
}

#[test]
fn under_a_face_the_lattice_fills_only_what_the_face_left_clear() {
    let gpu = gpu();
    let mut face = Face(Life3d::new(&gpu, FORMAT, Config::default()), white(&gpu));
    let picture = render(&gpu, &mut face, (120, 120), 1.0, 0.0).expect("drawn");
    assert_eq!(picture.pixel(60, 60), [255; 4], "the face stays on top");
    let corner = picture.pixel(2, 2);
    assert_eq!(corner[3], 255, "the board fills the clear corner");
    assert!(
        corner[..3] != [255; 3],
        "with the board's ground, not the face"
    );
    assert!(matches!(picture.wake, Wake::At(_)));
}

#[test]
fn live_cells_light_the_boards_leds() {
    let gpu = gpu();
    let lit_pixels = |look: LedStyle, seeded: bool| {
        let mut scene = Life3d::new(
            &gpu,
            FORMAT,
            Config {
                look,
                soup: seeded.then_some(0.5),
                ..Config::default()
            },
        );
        let picture = render(&gpu, &mut scene, (160, 120), 2.0, 0.0).expect("drawn");
        picture
            .rgba
            .chunks(4)
            .filter(|p| u32::from(p[0]) + u32::from(p[1]) > 300)
            .count()
    };
    assert_eq!(
        lit_pixels(LedStyle::default(), false),
        0,
        "an empty board is dark"
    );
    let lit = lit_pixels(LedStyle::default(), true);
    assert!(lit > 400, "a soup lights the board ({lit} px)");
}

/// Draws `scene` the way a surface does, only when it asks, from `now` until it rests (at most `limit` seconds on).
fn until_rest(gpu: &Gpu, target: &Offscreen, scene: &mut Life3d, mut now: f64, limit: f64) -> f64 {
    let end = now + limit;
    loop {
        match target.draw(gpu, scene, now, 1.0) {
            Wake::At(t) => now = t,
            Wake::Frame => now += 1.0 / 30.0,
            Wake::Idle => return now,
        }
        assert!(now < end, "the lattice never rested");
    }
}

/// The GPU against the mirror at sides that are not powers of two (and the smallest), with the soup, a seed
/// whose ball crosses the torus's edges, a seed placed anywhere (spread 1, wrapping) and one placed as the showcase's
/// tile places them (side 32, spread 0.45).
#[test]
fn parity_holds_at_odd_sides_with_seeds_that_wrap() {
    let gpu = gpu();
    let target = Offscreen::new(&gpu, (32, 32));
    for side in [4, 12, 24, 32] {
        let mut scene = bare(&gpu, side, Rule::CUMULUS);
        let seeds = [
            Spore::soup(side, 0.5, 7),
            Spore {
                at: [0, side - 1, side / 2],
                radius: (side / 4).max(1),
                density: 0.6,
                key: 11,
            },
            Spore::nth(3, side, 1.0, 0.25),
            Spore::nth(4, side, 0.45, 0.2),
        ];
        let mut mirror = Lattice::new(side);
        for seed in seeds {
            scene.seed(seed);
            mirror.drop_seed(seed);
        }
        target.draw(&gpu, &mut scene, 0.0, 1.0);
        assert_eq!(scene.read_cells(&gpu), mirror, "side {side}: the seeds");
        for g in 1..=3u32 {
            mirror = mirror.step(Rule::CUMULUS);
            target.draw(&gpu, &mut scene, STEP_S * f64::from(g), 1.0);
            assert_eq!(
                scene.read_cells(&gpu),
                mirror,
                "side {side}: generation {g}"
            );
        }
    }
}

/// A fade clears the lattice over its steps, each a share more (a dissolve, not a pop), the GPU held to the
/// mirror at every step, and the lattice empty at the last.
#[test]
fn a_fade_dissolves_the_lattice_step_by_step() {
    let gpu = gpu();
    let target = Offscreen::new(&gpu, (32, 32));
    let side = 16;
    let mut scene = bare(&gpu, side, Rule::CUMULUS);
    let soup = Spore::soup(side, 0.7, 5);
    scene.seed(soup);
    let mut mirror = Lattice::new(side);
    mirror.drop_seed(soup);
    target.draw(&gpu, &mut scene, 0.0, 1.0);
    let key = scene.fades();
    scene.begin_fade();
    assert!(scene.fading());
    let mut last = mirror.population();
    for k in 1..=FADE_STEPS {
        target.draw(&gpu, &mut scene, STEP_S * f64::from(k), 1.0);
        mirror.fade(key, k, FADE_STEPS);
        assert_eq!(scene.read_cells(&gpu), mirror, "fade step {k}");
        let now = mirror.population();
        assert!(now < last, "step {k} clears more ({last} -> {now})");
        if k < FADE_STEPS {
            assert!(now > 0, "step {k} leaves some: a dissolve, not a pop");
        }
        last = now;
    }
    assert_eq!(last, 0, "the last step clears the rest");
    assert!(!scene.fading());
    assert_eq!(scene.fades(), key + 1);
}

/// Forty seeds over a session, landing anywhere and wrapping (spread 1, a quarter-side radius): whenever the
/// lattice rests it is under its ceiling, and it got there by fading at least once.
#[test]
fn forty_seeds_over_a_session_stay_under_the_ceiling() {
    let gpu = gpu();
    let target = Offscreen::new(&gpu, (32, 32));
    let side = 12;
    let mut scene = Life3d::new(
        &gpu,
        FORMAT,
        Config {
            side,
            rule: Rule::CUMULUS,
            soup: Some(0.5),
            spread: 1.0,
            seed_radius: 0.25,
            ..Config::default()
        },
    );
    let ceiling = (CEILING * side.pow(3) as f32) as u32;
    let mut now = until_rest(&gpu, &target, &mut scene, 0.0, 60.0);
    for n in 0..40 {
        scene.seed_next();
        now = until_rest(&gpu, &target, &mut scene, now + 1.0, 60.0);
        let population = scene.read_cells(&gpu).population();
        assert!(
            population <= ceiling,
            "seed {n}: {population} live at rest, over the ceiling {ceiling}"
        );
    }
    assert!(scene.fades() >= 1, "the lattice faded at least once");
    // seeds piled up without a frame are capped, the oldest dropped
    for _ in 0..100 {
        scene.seed_next();
    }
    assert_eq!(scene.pending(), MAX_PENDING);
}

/// A paused lattice (a hidden window) asks for nothing, takes no step and drops no voice seed; shown again it
/// carries on with its steps.
#[test]
fn a_paused_lattice_asks_for_nothing() {
    let gpu = gpu();
    let target = Offscreen::new(&gpu, (32, 32));
    let mut scene = Life3d::new(&gpu, FORMAT, Config::default());
    assert_eq!(target.draw(&gpu, &mut scene, 0.0, 1.0), Wake::At(STEP_S));
    scene.set_paused(true);
    assert_eq!(scene.wake(), Wake::Idle);
    for k in 1..60 {
        let wake = target.draw(&gpu, &mut scene, f64::from(k) / 10.0, 1.0);
        assert_eq!(wake, Wake::Idle, "hidden: no timer, no frame");
    }
    assert_eq!(scene.generation(), 0, "no step while hidden");
    assert!(!scene.voice(7.0, Some(0.0)) && !scene.voice(7.5, Some(0.9)));
    assert_eq!(scene.pending(), 0, "no voice seed while hidden");
    scene.set_paused(false);
    assert!(
        matches!(scene.wake(), Wake::At(_)),
        "shown again: its next step"
    );
    target.draw(&gpu, &mut scene, 8.0, 1.0);
    assert_eq!(scene.generation(), 1, "and it steps");
}

/// The onsets' default is `new`'s (armed), so a host that takes the default hears its first onset.
#[test]
fn the_onsets_default_is_armed() {
    assert_eq!(OnsetTrack::default(), OnsetTrack::new());
    assert!(OnsetTrack::default().feed(0.0, Some(0.6)));
}
