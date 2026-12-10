//! The native kit's on-screen tests as a show. Shared by the test binaries that open windows
//! (`#[path = "show/mod.rs"] mod show;`):
//!
//! - [`rows`]: each row's claim in plain words, its scene and what its live numbers mean;
//! - [`hud`]: the HUD, a window of its own process beside the row's, and the checked text run every HUD word is
//!   painted through;
//! - [`checks`]: the properties (bombadil's shape): each evaluated on every state of the run, each with a planted
//!   canary that must be reported or the run is INVALID;
//! - [`fox`] (with `surface3d`): the 3D scene, a low-poly fox framed to its silhouette, lit or not.
//!
//! [`Mode`]: `VULPINE_SHOW=plain` (or `--plain`) is the rollback for one release: the rows' old scenes and pacing,
//! no HUD, no show properties. `VULPINE_SHOW=reel` (or `--reel`) is the demo: the show without verdicts (exit 0).
//! The default is the show, whose verdicts are the old ones plus the properties.

#![allow(dead_code)]

pub mod checks;
#[cfg(feature = "view3d")]
pub mod fox;
pub mod hud;
pub mod rows;

use checks::Props;
pub use hud::Hud;

pub const MODE_ENV: &str = "VULPINE_SHOW";
/// A deliberate break for proving a property's check on the real states (never set by the gate):
/// `model-off-centre`, `model-tiny`, `model-cropped`, `look-on-only`, `text-bleed`, `text-overlap`,
/// `text-off-centre`, `number-format`, `text-case`. A run with one must FAIL.
pub const PLANT_ENV: &str = "VULPINE_SHOW_PLANT";

/// Whether the run was asked to plant `what`.
pub fn planted(what: &str) -> bool {
    std::env::var(PLANT_ENV).is_ok_and(|v| v.split(',').any(|w| w.trim() == what))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// The rows' real features, paced, with the HUD and the properties.
    Show,
    /// The old solid scenes and pacing, no HUD (the rollback).
    Plain,
    /// The show without verdicts.
    Reel,
}

impl Mode {
    pub fn get() -> Mode {
        let args: Vec<String> = std::env::args().collect();
        let env = std::env::var(MODE_ENV).unwrap_or_default();
        if args.iter().any(|a| a == "--plain") || env == "plain" {
            Mode::Plain
        } else if args.iter().any(|a| a == "--reel") || env == "reel" {
            Mode::Reel
        } else {
            Mode::Show
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Mode::Show => "show",
            Mode::Plain => "plain",
            Mode::Reel => "reel",
        }
    }

    /// Passed on to a row's child processes.
    pub fn export(self, cmd: &mut std::process::Command) {
        cmd.env(MODE_ENV, self.word());
    }

    pub fn shows(self) -> bool {
        self != Mode::Plain
    }
}

/// The row's start: a HUD process when this binary is one (it never returns then), and the row's HUD handle.
pub fn begin(test: &str) -> (Mode, Hud) {
    hud::run_if_asked();
    let mode = Mode::get();
    let hud = if mode.shows() {
        Hud::start(test, mode.word())
    } else {
        Hud::off()
    };
    (mode, hud)
}

/// The text properties' verdict from the HUD's record (`None`: no HUD answered, which is INVALID in the show).
pub fn text_verdict(record: Option<&(Props, Props)>) -> (&'static str, Vec<String>) {
    match record {
        Some((run, canary)) => checks::verdict(&checks::TEXT_PROPERTIES, run, canary),
        None => (
            "INVALID",
            vec!["the HUD reported nothing: its text properties were never evaluated".into()],
        ),
    }
}

/// A row's own result folded with its properties' verdict: FAIL wins, then a row's own INVALID (measured on a host that
/// was not quiet), then BLOCKED (an INVALID property run is BLOCKED: the check could not see), then PASS.
pub fn fold(result: &'static str, property_verdict: &str) -> &'static str {
    match (result, property_verdict) {
        ("FAIL", _) | (_, "FAIL") => "FAIL",
        ("INVALID", _) => "INVALID",
        ("BLOCKED", _) | (_, "INVALID") => "BLOCKED",
        _ => result,
    }
}

/// The exit code for a result (0 PASS, 1 FAIL, 3 BLOCKED, 5 INVALID), and 0 in the reel.
pub fn exit_code(mode: Mode, result: &str) -> i32 {
    if mode == Mode::Reel {
        return 0;
    }
    match result {
        "PASS" => 0,
        "FAIL" => 1,
        "INVALID" => 5,
        _ => 3,
    }
}

/// How a row ends: its result, its failing and blocked lines, and the text properties' verdict.
pub struct Ending {
    pub result: &'static str,
    pub fails: Vec<String>,
    pub blocked: Vec<String>,
    pub text_verdict: &'static str,
    /// The text properties' last record (the run's, the canary's).
    pub text_record: Option<(Props, Props)>,
}

/// Ends a row in the show: the HUD's text record (merged with `extra`, text a row's own windows painted) and the
/// model verdict folded into the row's own result, the stamp shown for `hold`, and the stamp's own frames judged
/// too. In the rollback (`Mode::Plain`) the row's own result stands.
#[allow(clippy::too_many_arguments)]
pub fn end_row(
    mode: Mode,
    mut hud: Hud,
    result: &'static str,
    mut fails: Vec<String>,
    mut blocked: Vec<String>,
    model: Option<(&'static str, Vec<String>)>,
    extra: Option<&Props>,
    hold: std::time::Duration,
) -> Ending {
    if !mode.shows() {
        return Ending {
            result,
            fails,
            blocked,
            text_verdict: "PASS",
            text_record: None,
        };
    }
    let merged = |record: Option<(Props, Props)>| {
        record.map(|(mut run, canary)| {
            if let Some(extra) = extra {
                run.merge(extra);
            }
            (run, canary)
        })
    };
    let text = merged(hud.report());
    let mut result = result;
    let first = text_verdict(text.as_ref());
    for (verdict, lines) in model.iter().chain(std::iter::once(&first)) {
        result = fold(result, verdict);
        let into = if *verdict == "INVALID" {
            &mut blocked
        } else {
            &mut fails
        };
        into.extend(lines.iter().map(|l| format!("show: {l}")));
    }
    let why: Vec<String> = fails.iter().chain(blocked.iter()).cloned().collect();
    hud.stamp(result, &why);
    let last = merged(hud.finish(hold));
    let late = text_verdict(last.as_ref().or(text.as_ref()));
    if late.0 != first.0 {
        result = fold(result, late.0);
        let into = if late.0 == "INVALID" {
            &mut blocked
        } else {
            &mut fails
        };
        into.extend(
            late.1
                .iter()
                .map(|l| format!("show (the stamp's frames): {l}")),
        );
    }
    Ending {
        result,
        fails,
        blocked,
        text_verdict: late.0,
        text_record: last.or(text),
    }
}

/// The model properties over the fox at every size, in both looks and through its sway (`checks::MODEL_PROPERTIES`),
/// drawn off screen: (the run's record, the canaries', what was measured).
#[cfg(feature = "view3d")]
pub fn model_framing(sizes_px: &[(u32, u32)]) -> Result<(Props, Props), String> {
    use checks::{Silhouette, MODEL_CENTRED, MODEL_FILLS_VIEW, SHADER_ON_OFF_SHOWN};
    use fox::{Look, Plant};

    let (device, queue) = offscreen_gpu()?;
    let format = vulpine_gpui_surface::wgpu::TextureFormat::Rgba8Unorm;
    let mut renderer = fox::Renderer::new(&device, format);
    let mut run = Props::default();
    let mut canary = Props::default();
    // the sway's extremes and its middle
    let poses = [0.0, 1.745, 5.236];
    let plant = if planted("model-off-centre") {
        Plant {
            shift: [0.15, 0.0],
            zoom: 1.0,
        }
    } else if planted("model-tiny") {
        Plant {
            shift: [0.0, 0.0],
            zoom: 4.0,
        }
    } else if planted("model-cropped") {
        Plant {
            shift: [0.0, 0.0],
            zoom: 0.35,
        }
    } else {
        Plant::NONE
    };
    let looks: &[Look] = if planted("look-on-only") {
        &[Look::On]
    } else {
        &[Look::Off, Look::On]
    };
    for &(w, h) in sizes_px {
        let mut measured = Vec::new();
        for &look in looks {
            for t in poses {
                let px =
                    fox::render_offscreen(&device, &queue, &mut renderer, (w, h), look, t, plant)?;
                let s = Silhouette::measure(&px, w, h, fox::GROUND);
                let state = format!(
                    "{} at {}, t {}",
                    look.word(),
                    checks::size_pt(f64::from(w), f64::from(h)).replace(" pt", " px"),
                    checks::secs(t)
                );
                run.eval(MODEL_CENTRED, &state, checks::model_centred(&s));
                run.eval(MODEL_FILLS_VIEW, &state, checks::model_fills_view(&s));
            }
            measured.push(("lighting".to_string(), look == Look::On));
        }
        run.eval(
            SHADER_ON_OFF_SHOWN,
            &format!("{w} × {h} px"),
            checks::shader_on_off_shown(&["lighting"], &measured),
        );
    }
    // the canaries: a planted off-centre model, a tiny one and a cropped one, and a look shown only on
    let (w, h) = sizes_px.first().copied().unwrap_or((480, 360));
    let plants = [
        (
            MODEL_CENTRED,
            Plant {
                shift: [0.15, 0.0],
                zoom: 1.0,
            },
        ),
        (
            MODEL_FILLS_VIEW,
            Plant {
                shift: [0.0, 0.0],
                zoom: 4.0,
            },
        ),
        (
            MODEL_FILLS_VIEW,
            Plant {
                shift: [0.0, 0.0],
                zoom: 0.35,
            },
        ),
    ];
    for (property, plant) in plants {
        let px =
            fox::render_offscreen(&device, &queue, &mut renderer, (w, h), Look::On, 0.0, plant)?;
        let s = Silhouette::measure(&px, w, h, fox::GROUND);
        let check = if property == MODEL_CENTRED {
            checks::model_centred(&s)
        } else {
            checks::model_fills_view(&s)
        };
        canary.eval(property, &format!("planted {plant:?}"), check);
    }
    canary.eval(
        SHADER_ON_OFF_SHOWN,
        "planted: lighting shown only on",
        checks::shader_on_off_shown(&["lighting"], &[("lighting".into(), true)]),
    );
    model_motion(
        &device,
        &queue,
        &mut renderer,
        (w, h),
        &mut run,
        &mut canary,
    )?;
    Ok((run, canary))
}

/// The motion properties (`movesWhenPlaying`, `noTeleport`, `staysInView`) over 3 s of the fox's sway sampled at 12
/// frames a second, lighting on; the canaries are the same window frozen on its first pose, with one pose skipped by a
/// quarter of the view, and drifting out of the view.
#[cfg(feature = "view3d")]
pub fn model_motion(
    device: &vulpine_gpui_surface::wgpu::Device,
    queue: &vulpine_gpui_surface::wgpu::Queue,
    renderer: &mut fox::Renderer,
    (w, h): (u32, u32),
    run: &mut Props,
    canary: &mut Props,
) -> Result<(), String> {
    use checks::MotionSample;
    use fox::{Look, Plant};

    const FPS: f64 = 12.0;
    const FRAMES: usize = 36;
    let mut window = |time: &dyn Fn(usize) -> f64, plant: &dyn Fn(usize) -> Plant| {
        (0..FRAMES)
            .map(|i| {
                let t = time(i);
                let px =
                    fox::render_offscreen(device, queue, renderer, (w, h), Look::On, t, plant(i))?;
                let pic = vulpine_gpui_components::show_bar::Picture::new(&px, w, h);
                Ok(MotionSample::measure(t, pic, fox::GROUND, &[]))
            })
            .collect::<Result<Vec<_>, String>>()
    };
    let sway = |i: usize| i as f64 / FPS;
    let still = |_: usize| Plant::NONE;
    let state = format!("the sway at {w} × {h} px, 12 fps for 3.0 s");
    let real = window(&sway, &still)?;
    checks::eval_motion(run, &state, &real);
    // the canaries, each reported by its own property
    let frozen = window(&|_| 0.0, &still)?;
    let skipped = window(&sway, &|i| Plant {
        shift: [if i == FRAMES / 2 { 0.25 } else { 0.0 }, 0.0],
        zoom: 1.0,
    })?;
    let drift = window(&sway, &|i| Plant {
        shift: [0.02 * i as f32, 0.0],
        zoom: 1.0,
    })?;
    let mut planted = Props::default();
    checks::eval_motion(&mut planted, "planted: a frozen clip", &frozen);
    checks::eval_motion(&mut planted, "planted: a pose skipped", &skipped);
    checks::eval_motion(&mut planted, "planted: a drift out of view", &drift);
    canary.merge(&planted);
    Ok(())
}

/// A wgpu device of its own on the Metal adapter, with no window (the lattice's `offscreen_gpu`, which left with the
/// scenes for vulpine-gpui-scene3d-scenes: the kit's tests do not link that crate, which links the kit).
#[cfg(feature = "view3d")]
fn offscreen_gpu() -> Result<
    (
        vulpine_gpui_surface::wgpu::Device,
        vulpine_gpui_surface::wgpu::Queue,
    ),
    String,
> {
    use vulpine_gpui_surface::wgpu;
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::METAL,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        ..Default::default()
    }))
    .map_err(|e| format!("no Metal adapter: {e}"))?;
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("lattice offscreen"),
        ..Default::default()
    }))
    .map_err(|e| format!("no device: {e}"))?;
    Ok((device, queue))
}
