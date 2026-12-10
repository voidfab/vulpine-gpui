//! The dotted looks (Orbits, Ribbon, Web, Cube; `src/styles/dotted.wgsl`) are thinking-orbs' figures in the registry.
//! They resolve by id and by name and rest like every look (0 frames at idle); the numbers their shaders carry are the
//! CPU engine's tunings and the orbit table upstream's hash seeds; and (with `wgpu`) the GPU's bare dots, the glass off
//! and the ink on black and white, are the frame `crate::thinking` draws on the CPU, pixel for pixel within the two
//! painters' anti-aliasing.

use crate::thinking::geom::{hash_d, TAU};
use crate::thinking::opts::K;
use crate::thinking::{resolve, Resolved, ThinkingState};
use crate::{find, find_named, FaceInputs, OrbFace, OrbStyle, Phase, Provenance};

/// Each look: its id, its plain name, the thinking state whose figure it draws and the size whose tuning it carries.
const LOOKS: [(&str, &str, ThinkingState, f32); 4] = [
    ("orbits", "Orbits", ThinkingState::Working, 128.0),
    ("ribbon", "Ribbon", ThinkingState::Composing, 128.0),
    ("web", "Web", ThinkingState::Connecting, 128.0),
    ("cube", "Cube", ThinkingState::Building, 64.0),
];

fn look(id: &str) -> &'static OrbStyle {
    find(id).unwrap_or_else(|| panic!("{id} is not in the registry"))
}

/// The first test: each look resolves by its id and its name, Labs-only, a port of thinking-orbs' mode; at idle its
/// face comes to rest (the host asks for no frame), thinking it never does, and under Reduce Motion every state is one
/// still.
#[test]
fn each_dotted_look_resolves_and_rests() {
    const HZ: f64 = 60.0;
    for (id, name, _, _) in LOOKS {
        let style = look(id);
        assert!(std::ptr::eq(find_named(name).unwrap(), style), "{name}");
        assert!(style.labs, "{id} starts in Labs");
        assert_eq!(style.provenance, Provenance::ThinkingOrbs(id));
        let run = |phase: Phase, reduced: bool| {
            let inputs = FaceInputs {
                style,
                phase,
                reduced_motion: reduced,
                ..FaceInputs::default()
            };
            let mut face = OrbFace::new(&inputs, 0.0);
            // the frame from which no later one asks for another
            let mut settled_at = None;
            for k in 0..=(6.0 * HZ) as usize {
                let settled = face.step(&inputs, k as f64 / HZ, [128.0, 128.0]).settled;
                match (settled, settled_at) {
                    (true, None) => settled_at = Some(k),
                    (false, _) => settled_at = None,
                    _ => {}
                }
            }
            settled_at
        };
        assert!(run(Phase::Idle, false).is_some(), "{id}: rests at idle");
        assert!(
            run(Phase::Thinking, false).is_none(),
            "{id}: moves while thinking"
        );
        for phase in [
            Phase::Idle,
            Phase::Listening,
            Phase::Thinking,
            Phase::Speaking,
        ] {
            assert!(
                run(phase, true).is_some(),
                "{id}: {phase:?} under Reduce Motion rests"
            );
        }
    }
}

/// The value of `const NAME: T = value;` in a look's shader.
fn shader_const(style: &OrbStyle, name: &str) -> f64 {
    let at = style
        .frag
        .find(&format!("const {name}: "))
        .unwrap_or_else(|| panic!("{}: no const {name}", style.id));
    let line = style.frag[at..].lines().next().unwrap();
    let value = line.split('=').nth(1).unwrap().trim().trim_end_matches(';');
    value
        .trim_end_matches('u')
        .parse()
        .unwrap_or_else(|_| panic!("{}: {line}", style.id))
}

/// Every float in a `var<private> NAME: array<vec3f, N> = array<vec3f, N>(...);` table, in order.
fn shader_table(style: &OrbStyle, name: &str) -> Vec<f64> {
    let at = style
        .frag
        .find(&format!("var<private> {name}: "))
        .unwrap_or_else(|| panic!("{}: no table {name}", style.id));
    let body = &style.frag[at..];
    let open = body.find(">(").unwrap() + 2;
    let close = body.find(");").unwrap();
    body[open..close]
        .replace("vec3f(", "")
        .replace(')', "")
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.parse().unwrap())
        .collect()
}

fn close_to(a: f64, b: f64, what: &str) {
    assert!(
        (a - b).abs() < 1e-6,
        "{what}: the shader has {a}, the CPU {b}"
    );
}

/// The numbers each look's shader carries are the CPU engine's tuning for its state and size, and its thinking preset
/// runs the figure at the state's own speed.
#[test]
fn the_shaders_carry_the_cpus_tunings() {
    for (id, _, state, size) in LOOKS {
        let style = look(id);
        let Resolved { opts, speed, .. } = resolve(state, size);
        let o = |k: K| opts.opt(k).unwrap_or_else(|| panic!("{id}: no {k:?}"));
        let mut pins: Vec<(&str, f64)> = vec![];
        match id {
            "orbits" => pins.extend([
                ("OB_N", o(K::OrbitN)),
                ("OB_GHOSTS", o(K::GhostN)),
                ("OB_PARTICLES", o(K::Particles)),
                ("OB_GHOST_R", o(K::GhostR)),
                ("OB_GHOST_A", o(K::GhostA)),
                ("OB_PART_R", o(K::PartR)),
                ("OB_PART_R_DEPTH", o(K::PartRDepth)),
                ("OB_R_MIN", o(K::RMin)),
            ]),
            "ribbon" => {
                assert_eq!(
                    (o(K::Spin), o(K::WobMul)),
                    (0.0, 1.0),
                    "{id}: composing holds its sash"
                );
                pins.extend([
                    ("RB_LANES", (o(K::Lanes) * o(K::BandMul)).round().max(1.0)),
                    ("RB_SEGS", o(K::Segs)),
                    ("RB_GHOSTS", o(K::GhostN)),
                    ("RB_R_BASE", o(K::RBase)),
                    ("RB_R_DEPTH", o(K::RDepth)),
                    ("RB_R_MIN", o(K::RMin)),
                ]);
            }
            "web" => {
                assert_eq!(opts.get(K::Spread, 1.0), 1.0, "{id}: spread");
                pins.extend([
                    ("WB_NODES", o(K::NodeN)),
                    ("WB_SIGNALS", o(K::Signals)),
                    ("WB_THR", o(K::Thr)),
                    ("WB_NODE_R", o(K::NodeR)),
                    ("WB_NODE_R_DEPTH", o(K::NodeRDepth)),
                    ("WB_LINE_W", o(K::LineW)),
                    ("WB_R_MIN", o(K::RMin)),
                ]);
            }
            _ => {
                // the shader's view rates are upstream's 0.2 and 0.15 times this spin
                assert_eq!(o(K::Spin), 2.0, "{id}: spin");
                pins.extend([
                    ("CB_DOTS", o(K::GhostN).floor().max(2.0)),
                    ("CB_R_BASE", o(K::RBase)),
                    ("CB_R_DEPTH", o(K::RDepth)),
                    ("CB_R_MIN", o(K::RMin)),
                ]);
            }
        }
        assert_eq!(o(K::RsPow), 0.6, "{id}: the radius scale's power");
        for (name, want) in pins {
            close_to(shader_const(style, name), want, &format!("{id} {name}"));
        }
        // the figure's clock while thinking is the state's own speed
        let clock = ["spin", "flow"]
            .into_iter()
            .find_map(|k| style.param_target(crate::OrbState::Thinking, k))
            .unwrap();
        close_to(f64::from(clock), speed, &format!("{id}: thinking's clock"));
    }
}

/// Orbits' table is upstream's: each orbit's plane, radius share, particle speed and phase from thinking-orbs' sin
/// hash on doubles, as src/thinking/sphere.rs builds them every frame.
#[test]
fn orbits_table_is_upstreams() {
    let style = look("orbits");
    let n = shader_const(style, "OB_N") as usize;
    let (u, v, k) = (
        shader_table(style, "OB_U"),
        shader_table(style, "OB_V"),
        shader_table(style, "OB_K"),
    );
    assert_eq!((u.len(), v.len(), k.len()), (3 * n, 3 * n, 3 * n));
    for orb in 0..n {
        let f = orb as f64;
        let (h1, h2, h3) = (hash_d(f, 1.7), hash_d(f, 5.2), hash_d(f, 8.9));
        let (th, phi) = (h1 * TAU, (2.0 * h2 - 1.0).acos());
        let (nx, ny, nz) = (phi.sin() * th.cos(), phi.cos(), phi.sin() * th.sin());
        let ul = (ny * ny + nx * nx).sqrt().max(1e-6);
        let (ux, uy, uz) = (-ny / ul, nx / ul, 0.0);
        let want_u = [ux, uy, uz];
        let want_v = [ny * uz - nz * uy, nz * ux - nx * uz, nx * uy - ny * ux];
        let speed = (0.25 + 0.55 * h3) * if h3 > 0.5 { 1.0 } else { -1.0 };
        let want_k = [0.45 + 0.52 * h1, speed, h2 * 6.0];
        for j in 0..3 {
            close_to(u[3 * orb + j], want_u[j], &format!("orbit {orb} u[{j}]"));
            close_to(v[3 * orb + j], want_v[j], &format!("orbit {orb} v[{j}]"));
            close_to(k[3 * orb + j], want_k[j], &format!("orbit {orb} k[{j}]"));
        }
    }
}

#[cfg(feature = "wgpu")]
mod on_the_gpu {
    use super::*;
    use crate::alive_tests::gpu;
    use crate::render::{picture, StyleRenderer, PICTURE_FORMAT};
    use crate::thinking::raster::Canvas;
    use crate::thinking::{draw_mode, draw_web_look, Linework, Substrate};
    use crate::Uniforms;

    /// The look's uniforms for its bare figure at mode time `t`: the glass off, the figure at upstream's scale, no
    /// voice and no onset, every clock at `t`, the ink on black (far) and white (near).
    pub(super) fn bare(style: &OrbStyle, side: u32, t: f32) -> Uniforms {
        let mut u = Uniforms::default();
        u.set_resolution([side as f32; 2]);
        for (i, p) in style.params.iter().enumerate() {
            let value = match p.key {
                "ground" | "listen" | "talk" | "kick" | "yaw" | "turn" => 0.0,
                "zoom" => 1.0,
                _ if p.integrate => t,
                _ => p.default,
            };
            u.set_param(i, value);
        }
        for (i, c) in style.colors.iter().enumerate() {
            u.set_color(i, if c.key == "tint" { [1.0; 3] } else { [0.0; 3] });
        }
        u
    }

    /// The CPU's frame of the look's figure at mode time `t` on a `side`-pixel orb, drawn on the dark substrate.
    pub(super) fn cpu(id: &str, state: ThinkingState, tuning: f32, side: u32, t: f64) -> Canvas {
        let mut frame = Linework::new();
        if id == "web" {
            draw_web_look(side as f32, t as f32, 1.0, &mut frame);
        } else {
            draw_mode(&resolve(state, tuning), f64::from(side), t, &mut frame);
            frame.sub_pixel_safe(1.0);
        }
        let mut canvas = Canvas::new(side as usize, side as usize);
        canvas.draw(&frame, Substrate::Dark, 0.0, 0.0, 1.0);
        canvas
    }

    /// How two pictures of the same figure differ: (the ink's relative difference, the mean alpha difference over the
    /// pixels either marks, the mean premultiplied grey difference there).
    fn compare(gpu: &[u8], cpu: &Canvas) -> (f64, f64, f64) {
        let want = cpu.rgba8();
        let (mut ink_g, mut ink_c, mut da, mut dg, mut n) = (0.0, 0.0, 0.0, 0.0, 0usize);
        for (g, c) in gpu.as_chunks::<4>().0.iter().zip(want.as_chunks::<4>().0) {
            let ga = f64::from(g[3]) / 255.0;
            let ca = f64::from(c[3]) / 255.0;
            // the GPU's bytes are premultiplied, the canvas's straight
            let gg = f64::from(g[0]) / 255.0;
            let cg = f64::from(c[0]) / 255.0 * ca;
            ink_g += ga;
            ink_c += ca;
            if ga > 0.02 || ca > 0.02 {
                da += (ga - ca).abs();
                dg += (gg - cg).abs();
                n += 1;
            }
        }
        let n = n.max(1) as f64;
        ((ink_g - ink_c).abs() / ink_c.max(1.0), da / n, dg / n)
    }

    /// The bare dots on the GPU are the CPU's frame: at two sizes and three clocks each look puts down the CPU's ink
    /// within 3 %, and where either marks a pixel the two differ by under 0.06 in alpha and in grey on average (the gap
    /// left is the two painters' anti-aliasing: a 4 x 4 supersample on the CPU, a box filter on the GPU; on an M2 Max
    /// the worst was 1.6 % and 0.035). The control: the same picture against the CPU's frame a quarter second later is
    /// far outside those bounds, so a figure drawn a little wrong cannot pass.
    #[test]
    fn the_bare_dots_are_the_cpus_frame() {
        let gpu = gpu();
        let mut off = Vec::new();
        for (id, _, state, tuning) in LOOKS {
            let style = look(id);
            let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, style);
            for side in [96u32, 200] {
                for t in [0.6f32, 2.9, 7.75] {
                    let u = bare(style, side, t);
                    let got = picture(&gpu.device, &gpu.queue, &renderer, &u, (side, side));
                    let want = cpu(id, state, tuning, side, f64::from(t));
                    let (ink, alpha, grey) = compare(&got, &want);
                    let late = cpu(id, state, tuning, side, f64::from(t) + 0.25);
                    let (_, control, _) = compare(&got, &late);
                    assert!(
                        control > 0.06 && control > 3.0 * alpha,
                        "{id} {side} px t={t}: a quarter second later reads alike ({control:.3})"
                    );
                    eprintln!(
                        "{id} {side} px t={t}: ink {ink:.4}, alpha {alpha:.4}, grey {grey:.4}"
                    );
                    if ink > 0.03 || alpha > 0.06 || grey > 0.06 {
                        off.push(format!(
                            "{id} {side} px t={t}: ink {ink:.3} alpha {alpha:.3} grey {grey:.3}"
                        ));
                    }
                }
            }
        }
        assert!(off.is_empty(), "the GPU's dots are not the CPU's: {off:?}");
    }
}
