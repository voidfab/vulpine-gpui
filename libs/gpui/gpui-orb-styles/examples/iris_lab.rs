//! The Iris follow-ups and lab, drawn headless on a fixed 60 Hz clock as a host composes them:
//!
//! - `layer`: a wake and a sleep three ways side by side: the first build's hex shutter printed over the ring (before)
//!   and the hex shutter under the ring (the default);
//! - `gaze`: thinking with the pupil held exactly centred beside the deliberate wander (the default now);
//! - `lab`: one clip per surface and per mood (idle, listening, thinking, speaking), the perspective moves with every
//!   effect on, and the effects one at a time;
//! - the first review notes: `scan` (the scan-light as the eye starts to speak, twice), `flare-wander` (the flare swinging
//!   with the thinking wander and the tilt), `reticle` (tightening on the speaker, searching, locked) and `mic-off`
//!   (asleep is the mic off: the shutter shuts, plain blades, and wakes with the reflex when the mic comes on);
//! - the second review note: `reticle-spinner` (the Reticulating splines alone, one red fibre at a time) and
//!   `reticle-arcs-vs-splines` (the three arcs beside them, the same thinking);
//! - `bench`: GPU ms per frame for each surface, every effect on, the reticle states and the shutter.
//!
//! ```text
//! cargo run --release --features wgpu --manifest-path libs/gpui/gpui-orb-styles/Cargo.toml --example iris_lab -- \
//!     --out DIR [--size 360] [--bench 240]
//! ```
//!
//! Frames go to `DIR/<clip>/NNNN.png` (side-by-side clips are one picture per frame), stills for the contact sheet to
//! `DIR/sheet/<row>-<col>-<label>.png`, and the bench to `DIR/bench.jsonl`. No audio: the levels are a scripted speech
//! envelope.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Instant;

use vulpine_gpui_orb_styles::face::{FaceInputs, Phase};
use vulpine_gpui_orb_styles::iris_lab::{Lab, Reticle, Surface, Temper};
use vulpine_gpui_orb_styles::render::{picture_with, ShutterPass, StyleRenderer, PICTURE_FORMAT};
use vulpine_gpui_orb_styles::shutter::{ShutterColors, ShutterLayout, ShutterUniforms};
use vulpine_gpui_orb_styles::{HexShutter, OrbFace, Uniforms, IRIS};

#[path = "common/mod.rs"]
mod common;
use common::{gpu, png, Gpu};

const HZ: f64 = 60.0;
const GROUND: [f32; 3] = [0.0196, 0.0275, 0.051];

fn level(t: f64) -> f64 {
    let syllable = 0.5 - 0.5 * (t * std::f64::consts::TAU * 4.3).cos();
    syllable * (0.6 + 0.4 * (t * 0.9).sin().abs())
}

/// A script: (seconds, phase, mic on, awake).
type Script = &'static [(f64, Phase, bool, bool)];

const WAKE_SLEEP: Script = &[
    (0.3, Phase::Idle, false, false),
    (1.3, Phase::Idle, true, true),
    (0.6, Phase::Idle, true, true),
    (1.1, Phase::Idle, false, false),
    (0.3, Phase::Idle, false, false),
];
const THINKING: Script = &[
    (0.4, Phase::Idle, true, true),
    (4.2, Phase::Thinking, true, true),
    (0.8, Phase::Idle, true, true),
];
const STATES: Script = &[
    (0.6, Phase::Idle, true, true),
    (1.2, Phase::Listening, true, true),
    (1.2, Phase::Thinking, true, true),
    (1.4, Phase::Speaking, true, true),
];
const SCAN: Script = &[
    (0.4, Phase::Idle, true, true),
    (1.2, Phase::Speaking, true, true),
    (0.6, Phase::Idle, true, true),
    (1.2, Phase::Speaking, true, true),
];
const RETICLE: Script = &[
    (0.4, Phase::Idle, true, true),
    (2.0, Phase::Listening, true, true),
    (2.0, Phase::Thinking, true, true),
    (1.6, Phase::Speaking, true, true),
    (0.8, Phase::Idle, true, true),
];
const MIC_OFF: Script = &[
    (0.6, Phase::Idle, true, true),
    (1.4, Phase::Idle, false, false),
    (1.6, Phase::Idle, true, true),
];
const MOVES: Script = &[
    (0.4, Phase::Idle, false, false),
    (1.2, Phase::Idle, true, true),
    (1.6, Phase::Listening, true, true),
    (1.6, Phase::Thinking, true, true),
    (1.8, Phase::Speaking, true, true),
    (1.2, Phase::Idle, true, true),
];

fn at(script: Script, t: f64) -> (Phase, bool, bool, f64) {
    let mut start = 0.0;
    for (seconds, phase, audio, awake) in script {
        if t < start + seconds {
            return (*phase, *audio, *awake, t - start);
        }
        start += seconds;
    }
    let (_, phase, audio, awake) = script[script.len() - 1];
    (phase, audio, awake, t - start)
}

fn length(script: Script) -> f64 {
    script.iter().map(|p| p.0).sum()
}

/// One way of drawing the Iris: its shutter, its lab, and whether the glance is held at the centre.
struct Host {
    face: OrbFace,
    shutter: HexShutter,
    lab: Option<Lab>,
    centred: bool,
}

impl Host {
    fn new(shutter: HexShutter, lab: Option<Lab>) -> Host {
        let inputs = FaceInputs {
            style: IRIS,
            audio_enabled: shutter.awake(),
            ..FaceInputs::default()
        };
        Host {
            face: OrbFace::new(&inputs, 0.0),
            shutter,
            lab,
            centred: false,
        }
    }

    fn step(
        &mut self,
        script: Script,
        now: f64,
        res: [f32; 2],
    ) -> (Uniforms, Option<ShutterUniforms>) {
        let (phase, audio, awake, into) = at(script, now);
        let v = level(into);
        let inputs = FaceInputs {
            phase,
            audio_enabled: audio,
            input: if phase == Phase::Listening {
                v * 0.8
            } else {
                0.0
            },
            output: if phase == Phase::Speaking { v } else { 0.0 },
            style: IRIS,
            ..FaceInputs::default()
        };
        if self.shutter.set_awake(awake, now, false) {
            self.face.wake(now, self.shutter.reflex_delay());
        }
        let face_now = self.lab.as_mut().map_or(now, |l| l.face_time(now));
        let mut u = self.face.step(&inputs, face_now, res).uniforms;
        let mut frame = None;
        if let Some(lab) = self.lab.as_mut() {
            let f = lab.step(phase, awake, now, false);
            lab.apply(&f, &mut u);
            frame = Some(f);
        }
        if self.centred {
            for key in ["look_x", "look_y"] {
                u.set_param(IRIS.param_index(key).expect(key), 0.0);
            }
        }
        let mut sh = self.shutter.frame(now, res);
        if let (Some(lab), Some(f)) = (self.lab.as_ref(), frame) {
            lab.apply_shutter(&f, &mut sh.uniforms);
        }
        (u, sh.draw.then_some(sh.uniforms))
    }
}

/// The first build's shutter: its bezel band printed over the ring (for the before frame only).
fn over_the_ring() -> HexShutter {
    HexShutter::new(
        ShutterLayout {
            radius: 51.0 / 74.0,
            outer: 57.0 / 74.0,
            rings: 4,
            corner: 51.0 / 74.0,
        },
        ShutterColors::for_style(IRIS),
        false,
    )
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

/// Square pictures side by side.
fn row(tiles: &[Vec<u8>], side: u32) -> Vec<u8> {
    let s = side as usize;
    let w = s * tiles.len();
    let mut out = vec![0u8; w * s * 4];
    for (i, t) in tiles.iter().enumerate() {
        for y in 0..s {
            out[(y * w + i * s) * 4..(y * w + i * s + s) * 4]
                .copy_from_slice(&t[y * s * 4..(y + 1) * s * 4]);
        }
    }
    out
}

struct Out<'a> {
    gpu: &'a Gpu,
    renderer: &'a StyleRenderer,
    pass: &'a ShutterPass,
    side: u32,
    dir: PathBuf,
}

impl Out<'_> {
    fn draw(&self, u: &Uniforms, sh: Option<&ShutterUniforms>) -> Vec<u8> {
        on_ground(&picture_with(
            &self.gpu.device,
            &self.gpu.queue,
            self.renderer,
            u,
            sh.map(|s| (self.pass, s)),
            (self.side, self.side),
        ))
    }

    fn write(&self, path: &Path, w: u32, rgba: &[u8]) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        png(path, w, self.side, rgba).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// A clip of `hosts` side by side through `script`; `stills` are (seconds, row, col, label) for the sheet, taken
    /// from the first host.
    fn clip(
        &self,
        name: &str,
        script: Script,
        hosts: &mut [Host],
        stills: &[(f64, &str, &str, &str)],
    ) -> Result<usize, String> {
        let res = [self.side as f32, self.side as f32];
        let n = (length(script) * HZ).round() as usize;
        for k in 0..n {
            let now = k as f64 / HZ;
            let tiles: Vec<Vec<u8>> = hosts
                .iter_mut()
                .map(|h| {
                    let (u, sh) = h.step(script, now, res);
                    self.draw(&u, sh.as_ref())
                })
                .collect();
            for (t, r, c, label) in stills {
                if (t * HZ).round() as usize == k {
                    for (i, tile) in tiles.iter().enumerate() {
                        let col = if tiles.len() > 1 {
                            format!("{c}{i}")
                        } else {
                            c.to_string()
                        };
                        self.write(
                            &self
                                .dir
                                .join("sheet")
                                .join(format!("{r}-{col}-{label}.png")),
                            self.side,
                            tile,
                        )?;
                    }
                }
            }
            let w = self.side * tiles.len() as u32;
            self.write(
                &self.dir.join(name).join(format!("{k:04}.png")),
                w,
                &row(&tiles, self.side),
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

/// GPU ms per frame of `host` through `script` (looped), each frame timed alone from submit to the device's idle.
fn bench(
    o: &Out<'_>,
    label: &str,
    script: Script,
    mut host: Host,
    frames: usize,
    side: u32,
) -> String {
    let texture = o.gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("iris-lab"),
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
    let span = length(script);
    let mut ms = Vec::with_capacity(frames);
    for k in 0..frames {
        let now = (k as f64 / HZ) % span;
        if k > 0 && now < 1.0 / HZ {
            let fresh = host.lab.take().map(|l| l.fresh());
            let shutter = HexShutter::for_style(IRIS, at(script, 0.0).2);
            host = Host::new(shutter, fresh);
        }
        let (u, sh) = host.step(script, now, res);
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
    ms.sort_by(f64::total_cmp);
    format!(
        "{{\"case\":\"{label}\",\"adapter\":\"{}\",\"side\":{side},\"frames\":{frames},\"gpu_ms_p50\":{:.4},\"gpu_ms_p95\":{:.4}}}",
        o.gpu.adapter,
        percentile(&ms, 0.5),
        percentile(&ms, 0.95)
    )
}

fn lab(surface: Surface, mood: Temper, moves: bool) -> Lab {
    let mut l = Lab::new(surface, mood);
    l.moves = moves;
    l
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
    let frames: usize = value("--bench")
        .map_or(Ok(240), |v| v.parse())
        .map_err(|_| "--bench N")?;
    let gpu = gpu()?;
    let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, IRIS);
    let pass = ShutterPass::new(&gpu.device, PICTURE_FORMAT);
    let o = Out {
        gpu: &gpu,
        renderer: &renderer,
        pass: &pass,
        side,
        dir: out.clone(),
    };
    let asleep = || HexShutter::for_style(IRIS, false);
    let awake = || HexShutter::for_style(IRIS, true);

    // 1. The layer: before (over the ring) and the hex shutter under the ring.
    let mut layer = [Host::new(over_the_ring(), None), Host::new(asleep(), None)];
    let n = o.clip(
        "layer",
        WAKE_SLEEP,
        &mut layer,
        &[
            (0.3 + 0.18, "1-layer", "w", "waking"),
            (0.3 + 1.3 + 0.6 + 0.35, "1-layer", "s", "sleeping"),
        ],
    )?;
    println!("layer: {n} frames");

    // 2. The gaze: centred beside the wander.
    let mut centred = Host::new(awake(), None);
    centred.centred = true;
    let mut gaze = [centred, Host::new(awake(), None)];
    let n = o.clip(
        "gaze",
        THINKING,
        &mut gaze,
        &[
            (0.4 + 0.6, "2-gaze", "a", "thinking"),
            (0.4 + 2.5, "2-gaze", "b", "thinking"),
        ],
    )?;
    println!("gaze: {n} frames");

    // The first review notes.
    let mut demo = lab(Surface::Machined, Temper::Steady, true);
    (demo.flare, demo.caustics, demo.scan) = (true, true, true);
    let mut h = [Host::new(awake(), Some(demo))];
    let n = o.clip(
        "scan",
        SCAN,
        &mut h,
        &[
            (0.4 + 0.12, "7-notes", "0", "scan-first"),
            (0.4 + 1.2 + 0.6 + 0.2, "7-notes", "1", "scan-replay"),
        ],
    )?;
    println!("scan: {n} frames");
    let mut wander = lab(Surface::Machined, Temper::Steady, true);
    wander.flare = true;
    let mut h = [Host::new(awake(), Some(wander))];
    let n = o.clip(
        "flare-wander",
        THINKING,
        &mut h,
        &[
            (0.4 + 0.6, "7-notes", "2", "flare-glance-a"),
            (0.4 + 1.55, "7-notes", "3", "flare-glance-b"),
        ],
    )?;
    println!("flare-wander: {n} frames");
    let mut h = [Host::new(awake(), None)];
    let n = o.clip(
        "reticle",
        RETICLE,
        &mut h,
        &[
            (0.4 + 0.15, "8-reticle", "0", "tighten"),
            (2.4 + 1.0, "8-reticle", "1", "search"),
            (4.4 + 0.5, "8-reticle", "2", "lock"),
        ],
    )?;
    println!("reticle: {n} frames");
    // The second review note: the Reticulating splines alone, and beside the three arcs.
    let splines = || {
        let mut l = lab(Surface::Machined, Temper::Steady, false);
        l.reticle = Reticle::Splines;
        l
    };
    let mut h = [Host::new(awake(), Some(splines()))];
    let n = o.clip(
        "reticle-spinner",
        THINKING,
        &mut h,
        &[(0.4 + 1.0, "10-reticle", "s", "splines")],
    )?;
    println!("reticle-spinner: {n} frames");
    let mut h = [
        Host::new(awake(), Some(lab(Surface::Machined, Temper::Steady, false))),
        Host::new(awake(), Some(splines())),
    ];
    let n = o.clip(
        "reticle-arcs-vs-splines",
        THINKING,
        &mut h,
        &[
            (0.4 + 0.8, "10-reticle", "a", "thinking"),
            (0.4 + 1.9, "10-reticle", "b", "thinking"),
        ],
    )?;
    println!("reticle-arcs-vs-splines: {n} frames");

    let mut h = [Host::new(awake(), None)];
    let n = o.clip(
        "mic-off",
        MIC_OFF,
        &mut h,
        &[
            (0.6 + 0.3, "9-mic-off", "0", "falling-asleep"),
            (0.6 + 1.2, "9-mic-off", "1", "asleep-dither"),
            (2.0 + 0.3, "9-mic-off", "2", "waking"),
            (2.0 + 1.0, "9-mic-off", "3", "awake"),
        ],
    )?;
    println!("mic-off: {n} frames");

    // 3. The lab: each surface, each mood, the moves with every effect on, each effect alone.
    for (i, s) in Surface::ALL.into_iter().enumerate() {
        let mut h = [Host::new(awake(), Some(lab(s, Temper::Steady, false)))];
        let col = format!("{i}");
        let n = o.clip(
            &format!("surface-{}", s.word().replace(' ', "-")),
            STATES,
            &mut h,
            &[(
                0.6 + 1.2 + 1.2 + 0.7,
                "3-surface",
                &col,
                &s.word().replace(' ', "-"),
            )],
        )?;
        println!("surface {}: {n} frames", s.word());
    }
    for (i, m) in Temper::ALL.into_iter().enumerate() {
        let mut h = [Host::new(awake(), Some(lab(Surface::Machined, m, false)))];
        let col = format!("{i}");
        let n = o.clip(
            &format!("mood-{}", m.word()),
            STATES,
            &mut h,
            &[(0.6 + 0.8, "4-mood", &col, m.word())],
        )?;
        println!("mood {}: {n} frames", m.word());
    }
    let mut all = lab(Surface::Machined, Temper::Steady, true);
    (all.flare, all.caustics, all.scan) = (true, true, true);
    let mut h = [Host::new(asleep(), Some(all.clone()))];
    let n = o.clip(
        "moves",
        MOVES,
        &mut h,
        &[
            (0.4 + 0.3, "5-moves", "0", "wake-lean-in"),
            (1.6 + 1.0, "5-moves", "1", "listening-turned"),
            (3.2 + 0.2, "5-moves", "2", "nod"),
            (3.2 + 1.2, "5-moves", "3", "thinking-looks-up"),
            (4.8 + 0.18, "5-moves", "4", "speaking-scan"),
        ],
    )?;
    println!("moves: {n} frames");
    for (i, (name, flare, caustics, scan)) in [
        ("flare", true, false, false),
        ("caustics", false, true, false),
        ("scan", false, false, true),
    ]
    .into_iter()
    .enumerate()
    {
        let mut l = lab(Surface::Machined, Temper::Steady, false);
        (l.flare, l.caustics, l.scan) = (flare, caustics, scan);
        let mut h = [Host::new(awake(), Some(l))];
        let t = if scan {
            0.6 + 1.2 + 1.2 + 0.18
        } else {
            0.6 + 1.2 + 1.2 + 0.9
        };
        let col = format!("{i}");
        let n = o.clip(
            &format!("effect-{name}"),
            STATES,
            &mut h,
            &[(t, "6-effect", &col, name)],
        )?;
        println!("effect {name}: {n} frames");
    }

    // The bench.
    let mut jsonl = fs::File::create(out.join("bench.jsonl")).map_err(|e| e.to_string())?;
    for s in [side, side * 2] {
        let mut cases: Vec<(String, Host)> = Surface::ALL
            .into_iter()
            .map(|sf| {
                (
                    format!("surface {}", sf.word()),
                    Host::new(awake(), Some(lab(sf, Temper::Steady, true))),
                )
            })
            .collect();
        cases.push(("default iris (no lab)".into(), Host::new(awake(), None)));
        cases.push((
            "every effect on".into(),
            Host::new(awake(), Some(all.clone())),
        ));
        cases.push((
            "reticle (tighten, search, lock)".into(),
            Host::new(awake(), None),
        ));
        cases.push((
            "reticle: Reticulating splines".into(),
            Host::new(awake(), Some(splines())),
        ));
        for (label, host) in cases {
            let script = if label.starts_with("reticle") {
                RETICLE
            } else {
                STATES
            };
            let line = bench(&o, &label, script, host, frames, s);
            println!("{line}");
            writeln!(jsonl, "{line}").map_err(|e| e.to_string())?;
        }
        let line = bench(
            &o,
            "hex shutter, waking and sleeping",
            MIC_OFF,
            Host::new(awake(), None),
            frames,
            s,
        );
        println!("{line}");
        writeln!(jsonl, "{line}").map_err(|e| e.to_string())?;
    }
    Ok(())
}
