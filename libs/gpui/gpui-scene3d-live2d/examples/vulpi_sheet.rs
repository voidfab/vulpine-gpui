//! The built-in fox face's stills, motion strip and cost, off screen on a headless Metal device (nothing on screen,
//! nothing heard).
//! `cargo run --release --features profile --example vulpi_sheet -- --out DIR --palette coat=RRGGBB,coat_shade=RRGGBB,... [--finish faceted]`
//! (every role of `vulpi::FaceColors`, the host's colours, the fox app's being its avatar_host::FACE, the 3D fox's; the
//! finish painted unless named) writes into DIR: one PNG per state at 2x (and the neutral face at 1x), the old built-in
//! fox for before/after, an idle-then-talk strip's frames (`strip-NNN.png`), and `cost.json`: each case's GPU ms (the
//! sum of the scene's passes, median and 95th percentile) and CPU draw ms at the Avatar look's size at 1x and 2x, and
//! how many frames the face draws after its last input before it rests.

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::Arc;

use vulpine_gpui_scene3d_gltf_vrm::avatar::gaze::GazePick;
use vulpine_gpui_scene3d_gltf_vrm::avatar::instinct::face_named;
use vulpine_gpui_scene3d_gltf_vrm::avatar::{Command, Expression, LipTrack, Pick};
use vulpine_gpui_scene3d_live2d::fixture::FoxModel;
use vulpine_gpui_scene3d_live2d::life::OwnMotions;
use vulpine_gpui_scene3d_live2d::model::Model;
use vulpine_gpui_scene3d_live2d::vulpi::{FaceColors, Shading, VulpiFace, LISTEN, THINK};
use vulpine_gpui_scene3d_live2d::{Framing, Link, Live2d, Staging};
use vulpine_gpui_surface::offscreen::{render, Offscreen};
use vulpine_gpui_surface::profile::Profiler;
use vulpine_gpui_surface::{Gpu, Wake, FORMAT};

/// A still's size at 1x, points (the Avatar look's portrait is about 418 x 250 in its window; a still is taller).
const STILL: (u32, u32) = (300, 340);
/// The Avatar look's portrait, points.
const PORTRAIT: (u32, u32) = (418, 250);

fn scene(gpu: &Gpu, model: Box<dyn Model>, life: OwnMotions) -> (Live2d, Arc<Link>) {
    let look = Staging {
        ground: [0.0; 4],
        framing: Framing::Whole,
        life,
    };
    let s = Live2d::new(gpu, FORMAT, model, look).expect("the scene");
    let link = s.link();
    (s, link)
}

fn save(dir: &Path, name: &str, gpu: &Gpu, s: &mut Live2d, size: (u32, u32), scale: f32, now: f64) {
    let px = (
        (size.0 as f32 * scale) as u32,
        (size.1 as f32 * scale) as u32,
    );
    let p = render(gpu, s, px, scale, now).expect("a still");
    let file = dir.join(format!("{name}.png"));
    image::save_buffer(&file, &p.rgba, px.0, px.1, image::ColorType::Rgba8).expect("a png");
    println!("still {}", file.display());
}

/// Draws at 60 fps from `from` to `to` seconds, small, without reading back.
fn advance(gpu: &Gpu, s: &mut Live2d, from: f64, to: f64) {
    let target = Offscreen::new(gpu, (160, 180));
    let mut now = from;
    while now < to {
        target.draw(gpu, s, now, 1.0);
        now += 1.0 / 60.0;
    }
}

fn pick(e: Expression) -> Command {
    Command::Pick(Pick {
        expression: e,
        weight: 1.0,
        hold: None,
    })
}

fn face(name: &str) -> Command {
    Command::Face(face_named(name).expect("a face").pick(1.0))
}

/// A state: its name, the commands and the parameter sets.
type State = (&'static str, Vec<Command>, Vec<(&'static str, f32)>);

/// The states.
fn states() -> Vec<State> {
    use Expression as E;
    vec![
        ("01-neutral", vec![], vec![]),
        (
            "02-blink",
            vec![],
            vec![("ParamEyeLOpen", 0.0), ("ParamEyeROpen", 0.0)],
        ),
        ("03-happy", vec![pick(E::Happy)], vec![]),
        ("04-sad", vec![pick(E::Sad)], vec![]),
        ("05-angry", vec![pick(E::Angry)], vec![]),
        ("06-surprised", vec![pick(E::Surprised)], vec![]),
        ("07-relaxed", vec![pick(E::Relaxed)], vec![]),
        (
            "08-thinking",
            vec![face("thinking"), Command::Gaze(GazePick::Up)],
            vec![(THINK, 1.0)],
        ),
        (
            "09-sleepy",
            vec![face("sleepy"), Command::Gaze(GazePick::Down)],
            vec![],
        ),
        ("10-listening", vec![], vec![(LISTEN, 1.0)]),
        ("11-curious", vec![face("curious")], vec![]),
        ("12-mouth-aa", vec![pick(E::Aa)], vec![]),
        ("13-mouth-ih", vec![pick(E::Ih)], vec![]),
        ("14-mouth-ou", vec![pick(E::Ou)], vec![]),
        ("15-mouth-ee", vec![pick(E::Ee)], vec![]),
        ("16-mouth-oh", vec![pick(E::Oh)], vec![]),
        ("17-turn-left", vec![], vec![("ParamAngleX", -30.0)]),
        ("18-turn-right", vec![], vec![("ParamAngleX", 30.0)]),
        ("19-look-up", vec![], vec![("ParamAngleY", 30.0)]),
        ("20-look-down", vec![], vec![("ParamAngleY", -30.0)]),
        ("21-tilt", vec![], vec![("ParamAngleZ", 30.0)]),
        (
            "22-eyes-aside",
            vec![],
            vec![("ParamEyeBallX", 1.0), ("ParamAngleX", 10.0)],
        ),
    ]
}

/// A reply's mouth: a vowel every 110 ms with a gap now and then, for `ms`.
fn talk(ms: u64) -> LipTrack {
    let vowels = [0usize, 3, 2, 0, 4, 1, 0, 3, 0, 2, 4, 0];
    let mut cues = Vec::new();
    let mut t = 0;
    let mut k = 0;
    while t < ms {
        let mut lips = [0.0f32; 5];
        if k % 5 != 4 {
            lips[vowels[k % vowels.len()]] = 0.6 + 0.4 * ((k * 7 % 5) as f32 / 4.0);
        }
        cues.push((t, lips));
        t += 110;
        k += 1;
    }
    cues.push((ms, [0.0; 5]));
    LipTrack::new(cues)
}

fn quantile(v: &mut [f64], q: f64) -> f64 {
    v.sort_by(f64::total_cmp);
    v.get(((v.len().max(1) - 1) as f64 * q).round() as usize)
        .copied()
        .unwrap_or(f64::NAN)
}

/// The talking face's cost at `scale` over `frames` frames, and the frames it draws after the reply before it rests.
fn cost(
    gpu: &Gpu,
    profiler: &Profiler,
    palette: FaceColors,
    finish: Shading,
    scale: f32,
    frames: usize,
) -> serde_json::Value {
    let (mut s, link) = scene(
        gpu,
        Box::new(VulpiFace::with_finish(palette, finish)),
        OwnMotions::REACTIVE,
    );
    let size = (
        (PORTRAIT.0 as f32 * scale) as u32,
        (PORTRAIT.1 as f32 * scale) as u32,
    );
    let target = Offscreen::new(gpu, size);
    link.command(Command::Speak(talk((frames as u64) * 1000 / 60)));
    link.command(Command::Gaze(GazePick::Away));
    let (mut gpu_ms, mut cpu_ms) = (Vec::new(), Vec::new());
    let mut now = 0.0;
    for n in 0..frames {
        now = n as f64 / 60.0;
        if n == frames / 2 {
            link.command(Command::Gaze(GazePick::User));
        }
        let (_, profile) = target.draw_profiled(gpu, &mut s, now, scale, profiler);
        if let Some(p) = profile {
            gpu_ms.push(p.passes.iter().filter(|x| x.leaf).map(|x| x.own_ms).sum());
        }
        cpu_ms.push(link.counts.frame_us.load(Relaxed) as f64 / 1e3);
    }
    // after the reply: frames until the face rests (it then draws nothing until told something)
    let mut after = 0;
    loop {
        now += 1.0 / 60.0;
        let (wake, _) = target.draw_profiled(gpu, &mut s, now, scale, profiler);
        after += 1;
        if wake == Wake::Idle || after > 1200 {
            break;
        }
    }
    serde_json::json!({
        "scale": scale,
        "size": [size.0, size.1],
        "frames": frames,
        "gpu_median_ms": quantile(&mut gpu_ms.clone(), 0.5),
        "gpu_p95_ms": quantile(&mut gpu_ms, 0.95),
        "cpu_draw_median_ms": quantile(&mut cpu_ms.clone(), 0.5),
        "cpu_draw_p95_ms": quantile(&mut cpu_ms, 0.95),
        "pose_us_last": link.counts.pose_us.load(Relaxed),
        "meshes": link.counts.meshes.load(Relaxed),
        "mask_layers": link.counts.mask_layers.load(Relaxed),
        "frames_after_last_input_until_rest": after,
        "rests": link.counts.rests.load(Relaxed),
    })
}

/// The palette from `role=RRGGBB,...`, every role named once.
fn palette(arg: &str) -> FaceColors {
    let mut roles = std::collections::HashMap::new();
    for pair in arg.split(',') {
        let (role, hex) = pair.split_once('=').expect("role=RRGGBB");
        let v = u32::from_str_radix(hex.trim_start_matches('#'), 16).expect("a hex colour");
        let rgb = [(v >> 16) as u8, (v >> 8) as u8, v as u8];
        assert!(roles.insert(role.trim(), rgb).is_none(), "{role} twice");
    }
    let mut take = |role: &str| {
        roles
            .remove(role)
            .unwrap_or_else(|| panic!("--palette lacks {role}"))
    };
    let p = FaceColors {
        coat: take("coat"),
        coat_shade: take("coat_shade"),
        accent: take("accent"),
        accent_shade: take("accent_shade"),
        pale: take("pale"),
        pale_shade: take("pale_shade"),
        dark: take("dark"),
        dark_shade: take("dark_shade"),
        mouth: take("mouth"),
        outline: take("outline"),
    };
    assert!(
        roles.is_empty(),
        "--palette names no role {:?}",
        roles.keys()
    );
    p
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let palette = args
        .iter()
        .position(|a| a == "--palette")
        .and_then(|i| args.get(i + 1))
        .map(|a| palette(a))
        .expect("--palette role=RRGGBB,...");
    // `--finish faceted` draws the faceted face (painted unless named)
    let finish = args
        .iter()
        .position(|a| a == "--finish")
        .and_then(|i| args.get(i + 1))
        .map(|w| Shading::parse(w).expect("--finish painted|faceted"))
        .unwrap_or_default();
    let out = args
        .iter()
        .position(|a| a == "--out")
        .and_then(|i| args.get(i + 1))
        .map(PathBuf::from)
        .expect("--out DIR");
    std::fs::create_dir_all(&out).expect("the folder");
    let gpu = Gpu::headless().expect("a Metal device");
    let start = std::time::Instant::now();
    let _ = VulpiFace::with_finish(palette, finish);
    let build_ms = start.elapsed().as_secs_f64() * 1e3;
    // before: the old built-in fox
    let (mut old, _) = scene(&gpu, Box::new(FoxModel::new()), OwnMotions::STILL);
    save(&out, "00-before", &gpu, &mut old, STILL, 2.0, 0.0);
    for (name, commands, sets) in states() {
        let (mut s, link) = scene(
            &gpu,
            Box::new(VulpiFace::with_finish(palette, finish)),
            OwnMotions::REACTIVE,
        );
        for (id, v) in &sets {
            assert!(link.set(id, *v), "{id}");
        }
        for c in commands {
            link.command(c);
        }
        advance(&gpu, &mut s, 0.0, 2.0);
        save(&out, name, &gpu, &mut s, STILL, 2.0, 2.0);
        if name == "01-neutral" {
            save(&out, "01-neutral-1x", &gpu, &mut s, STILL, 1.0, 2.0);
        }
    }
    // the strip: idle, a glance, then a reply spoken with a smile, 12 frames a second for 5 s
    let (mut s, link) = scene(
        &gpu,
        Box::new(VulpiFace::with_finish(palette, finish)),
        OwnMotions::REACTIVE,
    );
    let mut now = 0.0;
    for n in 0..60 {
        let t = n as f64 / 12.0;
        match n {
            4 => link.command(Command::Gaze(GazePick::Point { x: 0.6, y: 0.3 })),
            14 => {
                link.command(Command::Gaze(GazePick::User));
                link.set(LISTEN, 1.0);
            }
            24 => {
                link.set(LISTEN, 0.0);
                link.command(Command::Speak(talk(2400)));
            }
            36 => link.command(face("happy")),
            _ => {}
        }
        advance(&gpu, &mut s, now, t);
        now = t;
        save(&out, &format!("strip-{n:03}"), &gpu, &mut s, STILL, 1.0, t);
    }
    let profiler = Profiler::new(&gpu).expect("timestamps");
    let costs: Vec<serde_json::Value> = [1.0, 2.0]
        .into_iter()
        .map(|scale| cost(&gpu, &profiler, palette, finish, scale, 240))
        .collect();
    let json = serde_json::json!({ "vulpi_face": { "build_ms": build_ms, "cost": costs } });
    std::fs::write(
        out.join("cost.json"),
        serde_json::to_string_pretty(&json).expect("json"),
    )
    .expect("cost.json");
    println!("{json}");
}
