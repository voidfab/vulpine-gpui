//! What the living lattice costs, off screen on a headless Metal device (nothing on screen). The scene is driven the
//! way a surface drives it: drawn only when it asks (a frame, or a step's time), from its soup to its rest. For each
//! case: the frames it asked for and how many of them were timers, when it rested, and the GPU's own time of each pass
//! (median and 95th percentile over the frames read back): a frame that steps (the step's compute pass, the board, the
//! points), and, under a face, a frame that only puts the held picture under it. Then one JSON line a case. The case is
//! the showcase's Living lattice tile as it ships (side 32, Cumulus, 3.5 pt LEDs) on its 960 x 600 pt stage at 2x (1920
//! x 1200 px), with six seeds dropped after the soup as its sentence would.
//!
//! `cargo run --release --features profile --example life3d_bench`.

use vulpine_gpui_scene3d_scenes::life3d::{Config, LedStyle, Life3d};
use vulpine_gpui_surface::offscreen::Offscreen;
use vulpine_gpui_surface::profile::{FrameProfile, Profiler};
use vulpine_gpui_surface::{wgpu, Frame, Gpu, Scene3d, Wake, FORMAT};

fn quantile(v: &mut [f64], q: f64) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(f64::total_cmp);
    v[((v.len() - 1) as f64 * q).round() as usize]
}

/// Each pass's own GPU ms over `profiles`: (name, median, p95, count).
fn rows(profiles: &[FrameProfile]) -> Vec<(String, f64, f64, usize)> {
    let mut names: Vec<String> = Vec::new();
    for p in profiles {
        for pass in p.passes.iter().filter(|p| p.leaf) {
            let name = pass
                .path
                .rsplit(" / ")
                .next()
                .unwrap_or(&pass.path)
                .to_string();
            if !names.contains(&name) {
                names.push(name);
            }
        }
    }
    names
        .into_iter()
        .map(|name| {
            let mut ms: Vec<f64> = profiles
                .iter()
                .filter_map(|p| p.pass(&name).map(|t| t.own_ms))
                .collect();
            let n = ms.len();
            (name, quantile(&mut ms, 0.5), quantile(&mut ms, 0.95), n)
        })
        .collect()
}

/// A frame cleared transparent, then the lattice under it (a face's host, with no face).
struct Under(Life3d);

impl Scene3d for Under {
    fn draw(&mut self, f: &mut Frame<'_>) -> Wake {
        f.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("clear"),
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
        self.0.draw_under(f)
    }
}

/// One case: `config` on a `size` px view at 2x, `seeds` dropped once the soup rests.
fn case(
    gpu: &Gpu,
    profiler: &Profiler,
    name: &str,
    config: &Config,
    size: (u32, u32),
    seeds: u32,
) -> String {
    let target = Offscreen::new(gpu, size);
    // the scene alone, drawn only when it asks, from its soup (and its seeds) to its rest
    let mut scene = Life3d::new(gpu, FORMAT, config.clone());
    let (mut now, mut drawn, mut timers, mut frames_asked) = (0.0f64, 0u32, 0u32, 0u32);
    let mut stepping = Vec::new();
    let mut left = seeds;
    let rest_s = loop {
        let generation = scene.generation();
        let (wake, profile) = target.draw_profiled(gpu, &mut scene, now, 2.0, profiler);
        drawn += 1;
        if scene.generation() > generation {
            stepping.extend(profile);
        }
        match wake {
            Wake::At(t) => {
                timers += 1;
                now = t;
            }
            Wake::Frame => {
                frames_asked += 1;
                now += 1.0 / 60.0;
            }
            Wake::Idle if left > 0 => {
                left -= 1;
                scene.seed_next();
                now += 0.5;
            }
            Wake::Idle => break now,
        }
        assert!(now < 120.0, "the lattice never rested");
    };
    let generations = scene.generation();
    let population = scene.population().unwrap_or(0);
    // idle: drawn again after rest, it asks for nothing and steps nothing
    let (idle_wake, _) = target.draw_profiled(gpu, &mut scene, rest_s + 5.0, 2.0, profiler);
    assert_eq!(idle_wake, Wake::Idle);
    assert_eq!(scene.generation(), generations);
    // under a face: 60 frames a second while a face moves, for two seconds of a running episode
    let mut under = Under(Life3d::new(gpu, FORMAT, config.clone()));
    let (mut composite, mut redraw) = (Vec::new(), Vec::new());
    for k in 0..120 {
        let generation = under.0.generation();
        let (_, profile) =
            target.draw_profiled(gpu, &mut under, f64::from(k) / 60.0, 2.0, profiler);
        if under.0.generation() > generation || k == 0 {
            redraw.extend(profile);
        } else {
            composite.extend(profile);
        }
    }
    let side = config.side;
    println!(
        "\n== {name}: side {side} ({} cells), {}x{} px; {seeds} seeds after the soup; to rest in {rest_s:.2} s, \
         {generations} generations, {population} live at rest; {drawn} frames drawn, {timers} of them asked by timer, \
         {frames_asked} by frame",
        side.pow(3),
        size.0,
        size.1
    );
    let mut json = Vec::new();
    for (row, profiles) in [
        ("a frame that steps", &stepping),
        ("under a face: a frame that steps", &redraw),
        ("under a face: a frame between steps", &composite),
    ] {
        println!("{row} ({} frames read back)", profiles.len());
        let mut total: Vec<f64> = profiles.iter().map(FrameProfile::total_ms).collect();
        for (pass, median, p95, n) in rows(profiles) {
            println!("  {pass:<20} {median:>7.3} ms median  {p95:>7.3} ms p95  ({n})");
        }
        let (m, p) = (
            quantile(&mut total.clone(), 0.5),
            quantile(&mut total, 0.95),
        );
        println!(
            "  {:<20} {m:>7.3} ms median  {p:>7.3} ms p95",
            "frame total"
        );
        json.push(format!(
            r#""{row}":{{"median_ms":{m:.4},"p95_ms":{p:.4},"frames":{}}}"#,
            profiles.len()
        ));
    }
    format!(
        r#"{{"case":"{name}","side":{side},"px":[{},{}],"rest_s":{rest_s:.3},"generations":{generations},"drawn":{drawn},"timers":{timers},"frames_asked":{frames_asked},{}}}"#,
        size.0,
        size.1,
        json.join(",")
    )
}

fn main() {
    let gpu = Gpu::headless().expect("a Metal device");
    let profiler = Profiler::new(&gpu).expect("the device has timestamps");
    // the showcase tile's look
    let tile = Config {
        look: LedStyle {
            pitch_pt: 3.5,
            ..LedStyle::default()
        },
        ..Config::default()
    };
    let line = case(&gpu, &profiler, "tile", &tile, (1920, 1200), 6);
    println!();
    println!("{line}");
}
