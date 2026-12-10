//! The Iris alive in every state, drawn headless on a fixed 60 Hz clock as a host composes it (the face, the hex
//! shutter while the mic is off, the lab's reticle choice):
//!
//! - `flow`: one walk through every state (asleep, waking, idle, listening, thinking, speaking, a barge-in, asleep
//!   again), the three arcs beside the Reticulating splines;
//! - `matrix`: every transition between idle, listening, thinking, speaking and asleep at once, a 5 x 5 grid (row: the
//!   state it leaves, column: the state it enters; the diagonal holds its state);
//! - `interrupts`: six fast changes that cut a transition short (and a thinking/speaking flicker for the flash bound);
//! - `splines`: thinking with the Reticulating splines, then the lock as it starts to speak;
//! - `pupil`: the thinking pupil at the web page's opening (0.09), a middle one (0.2) and the wider one the
//!   Iris uses (0.32), with each reticle;
//! - `moods` (`--moods`): the Glyph's ten moods as the tint pair a host sends, the Iris following them;
//! - `bench`: GPU ms per frame for each state (p50, p95), each frame timed alone from submit to the device's idle, and
//!   the frames drawn at rest; `transitions.jsonl`: how long each transition moves.
//!
//! ```text
//! cargo run --release --features wgpu --manifest-path libs/gpui/gpui-orb-styles/Cargo.toml --example iris_alive -- \
//!     --out DIR [--size 360] [--tile 200] [--bench 300] [--only flow,matrix,...] [--moods]
//! ```
//!
//! Frames go to `DIR/<clip>/NNNN.png` (grids are one picture per frame), stills for the contact sheet to
//! `DIR/sheet/<row>-<col>-<label>.png`, the numbers to `DIR/bench.jsonl` and `DIR/transitions.jsonl`. No audio: the
//! levels are a scripted speech envelope.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Instant;

use vulpine_gpui_orb_styles::face::{FaceInputs, Phase};
use vulpine_gpui_orb_styles::iris_lab::{Lab, Reticle};
use vulpine_gpui_orb_styles::render::{picture_with, ShutterPass, StyleRenderer, PICTURE_FORMAT};
use vulpine_gpui_orb_styles::shutter::ShutterUniforms;
use vulpine_gpui_orb_styles::{HexShutter, OrbFace, Uniforms, IRIS};

#[path = "common/mod.rs"]
mod common;
use common::{gpu, png, Gpu};

const HZ: f64 = 60.0;
const GROUND: [f32; 3] = [0.0196, 0.0275, 0.051];

/// The states a person sees: the four phases with the mic on, and asleep (the mic off, behind the shutter).
#[derive(Clone, Copy, Debug, PartialEq)]
enum S {
    Idle,
    Listening,
    Thinking,
    Speaking,
    Asleep,
}

const ALL: [S; 5] = [S::Idle, S::Listening, S::Thinking, S::Speaking, S::Asleep];

impl S {
    fn word(self) -> &'static str {
        match self {
            S::Idle => "idle",
            S::Listening => "listening",
            S::Thinking => "thinking",
            S::Speaking => "speaking",
            S::Asleep => "asleep",
        }
    }

    fn phase(self) -> Phase {
        match self {
            S::Idle | S::Asleep => Phase::Idle,
            S::Listening => Phase::Listening,
            S::Thinking => Phase::Thinking,
            S::Speaking => Phase::Speaking,
        }
    }

    fn audio(self) -> bool {
        self != S::Asleep
    }
}

/// A speech-shaped level (a syllable rate of 4.3 a second under a slow swell): numbers, never audio.
fn level(t: f64) -> f64 {
    let syllable = 0.5 - 0.5 * (t * std::f64::consts::TAU * 4.3).cos();
    syllable * (0.6 + 0.4 * (t * 0.9).sin().abs())
}

type Script = Vec<(f64, S)>;

fn at(script: &[(f64, S)], t: f64) -> (S, f64) {
    let mut start = 0.0;
    for (seconds, s) in script {
        if t < start + seconds {
            return (*s, t - start);
        }
        start += seconds;
    }
    (script[script.len() - 1].1, t - start)
}

fn length(script: &[(f64, S)]) -> f64 {
    script.iter().map(|p| p.0).sum()
}

/// One way of drawing the Iris: its face, its shutter, its reticle, and (for the pupil A/B) an opening offset while
/// it thinks.
struct Host {
    face: OrbFace,
    shutter: HexShutter,
    lab: Lab,
    open_offset: f32,
    colors: Option<[[u8; 3]; 2]>,
}

impl Host {
    fn new(first: S, reticle: Reticle) -> Host {
        let inputs = FaceInputs {
            style: IRIS,
            phase: first.phase(),
            audio_enabled: first.audio(),
            ..FaceInputs::default()
        };
        let mut lab = Lab::default();
        (lab.moves, lab.reticle) = (false, reticle);
        Host {
            face: OrbFace::new(&inputs, 0.0),
            shutter: HexShutter::for_style(IRIS, first.audio()),
            lab,
            open_offset: 0.0,
            colors: None,
        }
    }

    fn inputs(&self, s: S, into: f64) -> FaceInputs {
        let v = level(into);
        let mut inputs = FaceInputs {
            phase: s.phase(),
            audio_enabled: s.audio(),
            input: if s == S::Listening { v * 0.8 } else { 0.0 },
            output: if s == S::Speaking { v } else { 0.0 },
            style: IRIS,
            ..FaceInputs::default()
        };
        if let Some(c) = self.colors {
            inputs.colors = c;
        }
        inputs
    }

    /// One frame at `now` in state `s`, `into` seconds after it began: the uniforms, the shutter's block when it
    /// draws, and whether the face and the shutter are both at rest.
    fn step(
        &mut self,
        s: S,
        into: f64,
        now: f64,
        res: [f32; 2],
    ) -> (Uniforms, Option<ShutterUniforms>, bool) {
        let inputs = self.inputs(s, into);
        if self.shutter.set_awake(s.audio(), now, false) {
            self.face.wake(now, self.shutter.reflex_delay());
        }
        let out = self.face.step(&inputs, now, res);
        let mut u = out.uniforms;
        let f = self.lab.step(s.phase(), s.audio(), now, false);
        self.lab.apply(&f, &mut u);
        // The lab is here only for the reticle's choice: a host's mood tint keeps the face's own colours.
        if self.colors.is_some() {
            for c in 0..2 {
                u.set_color(c, out.uniforms.color(c));
            }
        }
        if self.open_offset != 0.0 {
            let open = IRIS.param_index("open").expect("open");
            let search = IRIS.param_index("ret_search").expect("ret_search");
            u.set_param(open, u.param(open) + self.open_offset * u.param(search));
        }
        let sh = self.shutter.frame(now, res);
        (
            u,
            sh.draw.then_some(sh.uniforms),
            out.settled && sh.settled && f.settled,
        )
    }
}

fn on_ground(rgba: &[u8]) -> Vec<u8> {
    rgba.chunks(4)
        .flat_map(|p| {
            let a = f32::from(p[3]) / 255.0;
            let c = |i: usize| {
                ((f32::from(p[i]) / 255.0 + GROUND[i] * (1.0 - a)).clamp(0.0, 1.0) * 255.0).round()
                    as u8
            };
            [c(0), c(1), c(2), 255]
        })
        .collect()
}

/// Square tiles in a grid `cols` wide.
fn grid(tiles: &[Vec<u8>], side: u32, cols: usize) -> (u32, u32, Vec<u8>) {
    let s = side as usize;
    let rows = tiles.len().div_ceil(cols);
    let (w, h) = (s * cols, s * rows);
    let mut out = vec![0u8; w * h * 4];
    for (i, t) in tiles.iter().enumerate() {
        let (cx, cy) = (i % cols, i / cols);
        for y in 0..s {
            let at = ((cy * s + y) * w + cx * s) * 4;
            out[at..at + s * 4].copy_from_slice(&t[y * s * 4..(y + 1) * s * 4]);
        }
    }
    (w as u32, h as u32, out)
}

struct Out<'a> {
    gpu: &'a Gpu,
    renderer: &'a StyleRenderer,
    pass: &'a ShutterPass,
    dir: PathBuf,
}

/// One tile of a clip: its host and its script (a pre-roll, not drawn, settles it in its first state).
struct Tile {
    host: Host,
    script: Script,
    pre: f64,
}

impl Tile {
    fn new(script: Script, reticle: Reticle, pre: f64) -> Tile {
        Tile {
            host: Host::new(script[0].1, reticle),
            script,
            pre,
        }
    }
}

impl Out<'_> {
    fn draw(&self, u: &Uniforms, sh: Option<&ShutterUniforms>, side: u32) -> Vec<u8> {
        on_ground(&picture_with(
            &self.gpu.device,
            &self.gpu.queue,
            self.renderer,
            u,
            sh.map(|s| (self.pass, s)),
            (side, side),
        ))
    }

    fn write(&self, path: &Path, w: u32, h: u32, rgba: &[u8]) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        png(path, w, h, rgba).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// A clip of `tiles` in a grid `cols` wide, every tile `side` px; `stills` are (seconds, row, label) for the sheet,
    /// one still per tile (`<row>-<tile>-<label>`).
    fn clip(
        &self,
        name: &str,
        tiles: &mut [Tile],
        cols: usize,
        side: u32,
        stills: &[(f64, &str, &str)],
    ) -> Result<usize, String> {
        let res = [side as f32, side as f32];
        let span = tiles.iter().map(|t| length(&t.script)).fold(0.0, f64::max);
        for t in tiles.iter_mut() {
            let first = t.script[0].1;
            let n = (t.pre * HZ).round() as usize;
            for k in 0..n {
                let now = k as f64 / HZ;
                t.host.step(first, now, now, res);
            }
        }
        let n = (span * HZ).round() as usize;
        for k in 0..n {
            let pictures: Vec<Vec<u8>> = tiles
                .iter_mut()
                .map(|t| {
                    let clock = k as f64 / HZ;
                    let now = t.pre + clock;
                    let (s, into) = at(&t.script, clock);
                    let (u, sh, _) = t.host.step(s, into, now, res);
                    self.draw(&u, sh.as_ref(), side)
                })
                .collect();
            for (t, row, label) in stills {
                if (t * HZ).round() as usize == k {
                    for (i, p) in pictures.iter().enumerate() {
                        let path = self
                            .dir
                            .join("sheet")
                            .join(format!("{row}-{i:02}-{label}.png"));
                        self.write(&path, side, side, p)?;
                    }
                }
            }
            let (w, h, rgba) = grid(&pictures, side, cols);
            self.write(
                &self.dir.join(name).join(format!("{k:04}.png")),
                w,
                h,
                &rgba,
            )?;
        }
        Ok(n)
    }
}

fn percentile(sorted: &[f64], q: f64) -> f64 {
    sorted
        .get(((sorted.len().max(1) - 1) as f64 * q).round() as usize)
        .copied()
        .unwrap_or(0.0)
}

/// GPU ms per frame of one state (after `pre` seconds of `from`), each frame timed alone from submit to the device's
/// idle, then the frames the host would draw over five seconds once the state has had `settle` seconds.
fn bench(
    o: &Out<'_>,
    label: &str,
    from: S,
    state: S,
    reticle: Reticle,
    frames: usize,
    side: u32,
) -> String {
    let texture = o.gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("iris-alive"),
        size: wgpu::Extent3d {
            width: side,
            height: side,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: PICTURE_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let res = [side as f32, side as f32];
    let mut host = Host::new(from, reticle);
    let pre = 2.0;
    for k in 0..(pre * HZ) as usize {
        let now = k as f64 / HZ;
        host.step(from, now, now, res);
    }
    let mut ms = Vec::with_capacity(frames);
    let mut drawn = 0usize;
    for k in 0..frames {
        let into = k as f64 / HZ;
        let (u, sh, settled) = host.step(state, into, pre + into, res);
        if settled && k > 0 {
            continue;
        }
        drawn += 1;
        let started = Instant::now();
        let mut encoder = o.gpu.device.create_command_encoder(&Default::default());
        o.renderer.draw(&mut encoder, &o.gpu.queue, &view, &u);
        if let Some(sh) = sh {
            o.pass.draw(&mut encoder, &o.gpu.queue, &view, &sh);
        }
        o.gpu.queue.submit([encoder.finish()]);
        let _ = o.gpu.device.poll(wgpu::PollType::wait_indefinitely());
        ms.push(started.elapsed().as_secs_f64() * 1e3);
    }
    // Five seconds more in the same state: the frames a host would still be asked for.
    let start = pre + frames as f64 / HZ;
    let rest = (0..(5.0 * HZ) as usize)
        .filter(|k| {
            let into = frames as f64 / HZ + *k as f64 / HZ;
            !host.step(state, into, start + *k as f64 / HZ, res).2
        })
        .count();
    ms.sort_by(f64::total_cmp);
    format!(
        "{{\"case\":\"{label}\",\"adapter\":\"{}\",\"side\":{side},\"frames\":{frames},\"drawn\":{drawn},\"gpu_ms_p50\":{:.4},\"gpu_ms_p95\":{:.4},\"frames_in_5s_after\":{rest}}}",
        o.gpu.adapter,
        percentile(&ms, 0.5),
        percentile(&ms, 0.95)
    )
}

/// How long a transition moves: until the lights only the state it left drove are dark (the thinking search, the
/// listening ring, the speaking lock and pulse; `null` when it left none), until the change's own marks have gone (the
/// bezel's glint, the lock flash), and until the face and the shutter rest (`null` for a state that keeps moving).
fn transition(from: S, to: S, reticle: Reticle) -> String {
    let res = [260.0, 260.0];
    let mut host = Host::new(from, reticle);
    let pre = 2.5;
    for k in 0..(pre * HZ) as usize {
        let now = k as f64 / HZ;
        host.step(from, now, now, res);
    }
    let own = |s: S| match s {
        S::Thinking => vec!["ret_search"],
        S::Speaking => vec!["ret_lock", "pulse"],
        S::Listening => vec!["ret_ring_amt"],
        _ => vec![],
    };
    let left: Vec<&str> = own(from)
        .into_iter()
        .filter(|key| !own(to).contains(key))
        .collect();
    let max_of = |u: &Uniforms, keys: &[&str]| {
        keys.iter()
            .filter_map(|key| IRIS.param_index(key))
            .map(|i| u.param(i))
            .fold(0.0f32, f32::max)
    };
    let (mut out, mut marks, mut rested) = (None, None, None);
    for k in 0..(4.0 * HZ) as usize {
        let into = k as f64 / HZ;
        let (u, _, settled) = host.step(to, into, pre + into, res);
        if settled && rested.is_none() {
            rested = Some(into);
        }
        for (keys, when) in [
            (&left[..], &mut out),
            (&["sweep_amt", "ret_flash"][..], &mut marks),
        ] {
            if max_of(&u, keys) >= 0.01 {
                *when = None;
            } else if when.is_none() {
                *when = Some(into);
            }
        }
    }
    let ms = |v: Option<f64>| v.map_or("null".to_string(), |s| format!("{:.0}", s * 1e3));
    format!(
        "{{\"from\":\"{}\",\"to\":\"{}\",\"reticle\":\"{}\",\"lights_out_ms\":{},\"marks_out_ms\":{},\"rest_ms\":{}}}",
        from.word(),
        to.word(),
        reticle.key(),
        if left.is_empty() { "null".to_string() } else { ms(out) },
        ms(marks),
        ms(rested)
    )
}

/// The Glyph's moods as the tint pair a host sends for a mood (OrbUI's `orbFamilyColors`: the listening pair mixed 88 %
/// toward the mood's ink, and 90 % toward its ink and ember mixed 0.55).
const MOODS: [(&str, [u8; 3], [u8; 3]); 10] = [
    ("steady", [232, 196, 140], [180, 120, 48]),
    ("wry", [186, 214, 110], [92, 120, 36]),
    ("sassy", [255, 132, 78], [176, 48, 28]),
    ("earnest", [255, 228, 176], [210, 150, 64]),
    ("reflective", [168, 188, 214], [72, 96, 140]),
    ("hushed", [156, 102, 78], [88, 40, 28]),
    ("menace", [210, 46, 36], [120, 8, 8]),
    ("playful", [255, 204, 72], [220, 120, 24]),
    ("lively", [206, 255, 96], [120, 176, 32]),
    ("dreamy", [198, 164, 255], [96, 64, 160]),
];

fn mood_pair(ink: [u8; 3], ember: [u8; 3]) -> [[u8; 3]; 2] {
    let mix = |a: [u8; 3], b: [f64; 3], k: f64| -> [u8; 3] {
        std::array::from_fn(|i| (f64::from(a[i]) + (b[i] - f64::from(a[i])) * k).round() as u8)
    };
    let f = |c: [u8; 3]| c.map(f64::from);
    let deep: [f64; 3] = std::array::from_fn(|i| f(ink)[i] + (f(ember)[i] - f(ink)[i]) * 0.55);
    [
        mix([0xca, 0xdc, 0xfc], f(ink), 0.88),
        mix([0xa0, 0xb9, 0xd1], deep, 0.9),
    ]
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let value = |name: &str| {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1).cloned())
    };
    let out = PathBuf::from(value("--out").ok_or("--out DIR")?);
    let side: u32 = value("--size")
        .map_or(Ok(360), |v| v.parse())
        .map_err(|_| "--size N")?;
    let tile: u32 = value("--tile")
        .map_or(Ok(200), |v| v.parse())
        .map_err(|_| "--tile N")?;
    let frames: usize = value("--bench")
        .map_or(Ok(300), |v| v.parse())
        .map_err(|_| "--bench N")?;
    let only = value("--only");
    let wants = |part: &str| {
        only.as_deref()
            .is_none_or(|o| o.split(',').any(|p| p == part))
    };
    let moods = args.iter().any(|a| a == "--moods");
    let gpu = gpu()?;
    let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, IRIS);
    let pass = ShutterPass::new(&gpu.device, PICTURE_FORMAT);
    let o = Out {
        gpu: &gpu,
        renderer: &renderer,
        pass: &pass,
        dir: out.clone(),
    };

    if wants("flow") {
        let flow: Script = vec![
            (0.8, S::Asleep),
            (1.4, S::Idle),
            (1.6, S::Listening),
            (2.6, S::Thinking),
            (2.0, S::Speaking),
            (1.0, S::Idle),
            (1.4, S::Listening),
            (1.2, S::Thinking),
            (0.8, S::Idle),
            (1.6, S::Speaking),
            (1.2, S::Listening),
            (1.4, S::Asleep),
        ];
        let mut tiles = [
            Tile::new(flow.clone(), Reticle::Arcs, 1.0),
            Tile::new(flow, Reticle::Splines, 1.0),
        ];
        let stills = [
            (0.4, "1-flow", "asleep"),
            (0.8 + 0.35, "1-flow", "waking"),
            (2.2 + 0.6, "1-flow", "listening"),
            (3.8 + 0.5, "1-flow", "thinking-early"),
            (3.8 + 2.2, "1-flow", "thinking-late"),
            (6.4 + 0.12, "1-flow", "lock"),
            (6.4 + 1.0, "1-flow", "speaking"),
            (8.4 + 0.5, "1-flow", "idle"),
            (15.4 + 0.3, "1-flow", "falling-asleep"),
        ];
        let n = o.clip("flow", &mut tiles, 2, side, &stills)?;
        println!("flow: {n} frames");
    }

    if wants("matrix") {
        let mut tiles: Vec<Tile> = ALL
            .iter()
            .flat_map(|a| ALL.iter().map(move |b| (*a, *b)))
            .map(|(a, b)| Tile::new(vec![(0.6, a), (1.8, b)], Reticle::Splines, 2.0))
            .collect();
        let n = o.clip(
            "matrix",
            &mut tiles,
            5,
            tile,
            &[(0.6 + 0.2, "2-matrix", "mid")],
        )?;
        println!("matrix: {n} frames");
    }

    if wants("interrupts") {
        let scenarios: [(&str, Script); 6] = [
            (
                "listen-think-listen",
                vec![
                    (0.6, S::Listening),
                    (0.12, S::Thinking),
                    (1.6, S::Listening),
                ],
            ),
            (
                "think-speak-think",
                vec![(1.2, S::Thinking), (0.15, S::Speaking), (1.0, S::Thinking)],
            ),
            (
                "speak-idle-barge",
                vec![(0.8, S::Speaking), (0.15, S::Idle), (1.4, S::Listening)],
            ),
            (
                "sleep-wake-mid-close",
                vec![(0.6, S::Idle), (0.3, S::Asleep), (1.6, S::Idle)],
            ),
            (
                "wake-sleep-mid-open",
                vec![(0.6, S::Asleep), (0.4, S::Idle), (1.4, S::Asleep)],
            ),
            (
                "think-speak-flicker",
                (0..14)
                    .map(|k| (0.1, if k % 2 == 0 { S::Thinking } else { S::Speaking }))
                    .chain([(1.0, S::Speaking)])
                    .collect(),
            ),
        ];
        let mut tiles: Vec<Tile> = scenarios
            .iter()
            .map(|(_, s)| Tile::new(s.clone(), Reticle::Splines, 1.5))
            .collect();
        for (i, (name, _)) in scenarios.iter().enumerate() {
            println!("interrupts tile {i}: {name}");
        }
        let n = o.clip(
            "interrupts",
            &mut tiles,
            3,
            side,
            &[(0.6 + 0.08, "3-interrupts", "cut")],
        )?;
        println!("interrupts: {n} frames");
    }

    if wants("splines") {
        let script: Script = vec![
            (0.4, S::Idle),
            (4.6, S::Thinking),
            (1.6, S::Speaking),
            (0.6, S::Idle),
        ];
        let mut tiles = [Tile::new(script, Reticle::Splines, 1.0)];
        let stills = [
            (0.4 + 0.4, "4-splines", "acquiring"),
            (0.4 + 1.4, "4-splines", "lap-2"),
            (0.4 + 4.2, "4-splines", "tight"),
            (5.0 + 0.1, "4-splines", "lock-flash"),
            (5.0 + 0.6, "4-splines", "locked"),
        ];
        let n = o.clip("splines", &mut tiles, 1, side, &stills)?;
        println!("splines: {n} frames");
    }

    if wants("pupil") {
        let script: Script = vec![(0.4, S::Idle), (3.4, S::Thinking), (0.6, S::Idle)];
        let mut tiles: Vec<Tile> = [Reticle::Arcs, Reticle::Splines]
            .into_iter()
            .flat_map(|r| {
                // The web page's 0.09, the 0.2 and the wider 0.32, against the thinking pose now.
                let pose =
                    vulpine_gpui_orb_styles::face::iris::pose(Phase::Thinking, true, false).open;
                [0.09 - pose, 0.2 - pose, 0.32 - pose].map(move |d| (r, d))
            })
            .map(|(r, d)| {
                let mut t = Tile::new(script.clone(), r, 1.0);
                t.host.open_offset = d as f32;
                t
            })
            .collect();
        let n = o.clip(
            "pupil",
            &mut tiles,
            3,
            side,
            &[(0.4 + 1.6, "5-pupil", "thinking")],
        )?;
        println!("pupil: {n} frames");
    }

    if moods && wants("moods") {
        let script: Script = vec![
            (0.8, S::Idle),
            (1.2, S::Listening),
            (1.2, S::Thinking),
            (1.6, S::Speaking),
        ];
        let mut tiles: Vec<Tile> = MOODS
            .iter()
            .map(|(_, ink, ember)| {
                let mut t = Tile::new(script.clone(), Reticle::Splines, 0.5);
                t.host.colors = Some(mood_pair(*ink, *ember));
                t.host.face.tint_follows(true);
                t
            })
            .collect();
        let n = o.clip(
            "moods",
            &mut tiles,
            5,
            tile,
            &[(0.6, "6-moods", "idle"), (3.2 + 0.8, "6-moods", "speaking")],
        )?;
        println!("moods: {n} frames ({})", MOODS.map(|m| m.0).join(", "));
    }

    if wants("bench") {
        fs::create_dir_all(&out).map_err(|e| e.to_string())?;
        let mut jsonl = fs::File::create(out.join("bench.jsonl")).map_err(|e| e.to_string())?;
        let cases = [
            (
                "idle (arriving from speaking)",
                S::Speaking,
                S::Idle,
                Reticle::Arcs,
            ),
            ("listening", S::Idle, S::Listening, Reticle::Arcs),
            (
                "thinking, three arcs",
                S::Listening,
                S::Thinking,
                Reticle::Arcs,
            ),
            (
                "thinking, Reticulating splines",
                S::Listening,
                S::Thinking,
                Reticle::Splines,
            ),
            (
                "speaking (the lock)",
                S::Thinking,
                S::Speaking,
                Reticle::Splines,
            ),
            (
                "asleep (the shutter closing, then shut)",
                S::Idle,
                S::Asleep,
                Reticle::Arcs,
            ),
            (
                "waking (the shutter opening)",
                S::Asleep,
                S::Idle,
                Reticle::Arcs,
            ),
        ];
        for s in [260, side * 2] {
            for (label, from, to, reticle) in cases {
                let line = bench(&o, label, from, to, reticle, frames, s);
                println!("{line}");
                writeln!(jsonl, "{line}").map_err(|e| e.to_string())?;
            }
        }
        let mut jsonl =
            fs::File::create(out.join("transitions.jsonl")).map_err(|e| e.to_string())?;
        for a in ALL {
            for b in ALL {
                if a != b {
                    let line = transition(a, b, Reticle::Splines);
                    println!("{line}");
                    writeln!(jsonl, "{line}").map_err(|e| e.to_string())?;
                }
            }
        }
    }
    Ok(())
}
