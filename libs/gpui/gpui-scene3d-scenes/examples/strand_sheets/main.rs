//! The strand looks' sheets. Today's signal filaments and the two strand looks (Carrier, Pelt:
//! vulpine_gpui_scene3d_scenes::strand_looks) drawn off screen in a surface3d frame on a scripted clock and a scripted
//! voice: five moments (rest, onset, speech, the loud peak, the settle) at a showcase size and at the fox window's own
//! stage with an onset strip, every rung of the ladder, the Reduce Motion still, and each rung's GPU ms from the
//! scene's own timestamp queries. Nothing on screen, nothing heard.
//!
//! cargo run --release --features profile --example strand_sheets -- --out DIR [--only NAME] [--frames DIR]
//!
//! --frames also writes every frame of six seconds of each look (for a film).

mod canvas;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use canvas::Canvas;
use vulpine_gpui_components::view3d::quality::{Choice, Power};
use vulpine_gpui_scene3d_scenes::filaments::{self, Filaments, LevelTrack, Link, Speech};
use vulpine_gpui_scene3d_scenes::strand_looks::{self, Fiber, Weave, RUNGS};
use vulpine_gpui_surface::offscreen::Offscreen;
use vulpine_gpui_surface::{Gpu, Scene3d, Wake, FORMAT};

const BIG: (u32, u32) = (800, 640);
/// The fox window's Signal stage (338 x 124 pt) at 2x.
const WINDOW: (u32, u32) = (676, 248);
/// The showcase tile's picture (the size the filaments' budgets are also held at).
const LARGE: (u32, u32) = (1680, 1300);
const STRIP: (u32, u32) = (240, 192);
const FILM: (u32, u32) = (640, 512);
const FPS: f64 = 60.0;
/// The brand's ink and the fox window's card (the kit's SLATE_900), as the drawable's bytes.
const INK: [f64; 4] = [0.031, 0.039, 0.133, 1.0];
const CARD: [f64; 4] = [0.059, 0.090, 0.165, 1.0];
/// The scripted speech's length, seconds.
const SPEECH_S: f64 = 2.6;

/// A moment: its file name, its label and its time after the voice starts.
const MOMENTS: [(&str, &str, f64); 5] = [
    ("rest", "REST", -0.05),
    ("onset", "ONSET +80 MS", 0.083),
    ("speech", "SPEECH", 0.62),
    ("peak", "LOUD PEAK", 1.85),
    ("settle", "SETTLE +400 MS", SPEECH_S + 0.40),
];

/// The level tau seconds into the scripted speech: two phrases of syllables at 4.6 Hz with a pause between and one
/// stressed word (the loud peak) at 1.85 s.
fn speech_level(tau: f64) -> f32 {
    if !(0.0..SPEECH_S).contains(&tau) || (1.15..1.32).contains(&tau) {
        return 0.0;
    }
    let amp = if tau < 1.15 {
        0.40 + 0.12 * (std::f64::consts::PI * tau / 1.15).sin()
    } else {
        let loud = 0.56 * (-((tau - 1.84) / 0.17).powi(2)).exp();
        let tail = 1.0 - 0.35 * ((tau - 2.2) / 0.4).clamp(0.0, 1.0);
        (0.42 + loud) * tail
    };
    let syl = 0.5 - 0.5 * (std::f64::consts::TAU * 4.6 * tau).cos();
    (amp * (0.2 + 0.8 * syl.powf(0.8))).clamp(0.0, 1.0) as f32
}

fn script() -> Speech {
    let n = (SPEECH_S * FPS) as usize;
    Speech::Levels {
        levels: Arc::new(LevelTrack {
            rate_hz: FPS as f32,
            source: "scripted".into(),
            out: (0..n).map(|k| speech_level(k as f64 / FPS)).collect(),
        }),
        looping: false,
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Today,
    Strands(Fiber),
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Today => "today",
            Kind::Strands(s) => s.word(),
        }
    }

    fn title(self) -> &'static str {
        match self {
            Kind::Today => "TODAY: SIGNAL FILAMENTS",
            Kind::Strands(Fiber::Carrier) => "SIGNAL CARRIER: THE MARK AS SIGNAL TRACES",
            Kind::Strands(Fiber::Pelt) => "SIGNAL PELT: THE MARK REGROWN AS A COAT",
        }
    }

    /// When the voice starts on the scene's clock (after its entry).
    fn voice_at(self) -> f64 {
        match self {
            Kind::Today => 2.6,
            Kind::Strands(_) => 1.2,
        }
    }
}

/// A scene on the scripted clock.
struct Run {
    scene: Box<dyn Scene3d>,
    link: Arc<Link>,
    target: Offscreen,
    kind: Kind,
    frame: u64,
    spoke: bool,
}

impl Run {
    fn new(
        gpu: &Gpu,
        kind: Kind,
        size: (u32, u32),
        ground: [f64; 4],
        rung: usize,
        still: bool,
    ) -> Run {
        let link = Arc::new(Link::new(Choice::Fixed(rung)));
        link.set_power_override(Some(Power::default()));
        let scene: Box<dyn Scene3d> = match kind {
            Kind::Today => Box::new(Filaments::new(
                gpu,
                FORMAT,
                link.clone(),
                filaments::FilamentScene {
                    ground,
                    reduce_motion: still,
                    ..filaments::FilamentScene::default()
                },
            )),
            Kind::Strands(style) => Box::new(Weave::new(
                gpu,
                FORMAT,
                link.clone(),
                strand_looks::StrandScene {
                    ground,
                    reduce_motion: still,
                    ..strand_looks::StrandScene::new(style)
                },
            )),
        };
        Run {
            scene,
            link,
            target: Offscreen::new(gpu, size),
            kind,
            frame: 0,
            spoke: false,
        }
    }

    fn now(&self) -> f64 {
        self.frame as f64 / FPS
    }

    fn step(&mut self, gpu: &Gpu) -> Wake {
        let now = self.now();
        let wake = self.target.draw(gpu, self.scene.as_mut(), now, 2.0);
        self.frame += 1;
        if !self.spoke {
            let epoch = self.link.epoch().expect("after the first draw");
            let at = epoch + Duration::from_secs_f64(self.kind.voice_at());
            self.link.voice.speak_at(script(), at);
            self.spoke = true;
        }
        wake
    }

    fn until(&mut self, gpu: &Gpu, t: f64) {
        while self.now() < t {
            self.step(gpu);
        }
    }

    fn picture(&self, gpu: &Gpu) -> Vec<u8> {
        let mut px = self.target.read_rgba(gpu);
        for p in px.as_chunks_mut::<4>().0 {
            p[3] = 255;
        }
        px
    }
}

fn save(path: &Path, px: &[u8], size: (u32, u32)) {
    image::save_buffer(path, px, size.0, size.1, image::ColorType::Rgba8).expect("a png");
}

fn quantile(v: &[f32], q: f32) -> f32 {
    let mut v = v.to_vec();
    v.sort_by(|a, b| a.total_cmp(b));
    let at = ((v.len().max(1) - 1) as f32 * q).round() as usize;
    v.get(at).copied().unwrap_or(f32::NAN)
}

/// A rung's GPU ms a frame while the scripted voice speaks, from the scene's own timestamp queries.
fn cost(gpu: &Gpu, kind: Kind, size: (u32, u32), rung: usize) -> serde_json::Value {
    let mut run = Run::new(gpu, kind, size, CARD, rung, false);
    let mut times = Vec::new();
    let mut seen = 0;
    run.until(gpu, kind.voice_at());
    while run.now() < kind.voice_at() + SPEECH_S {
        run.step(gpu);
        let r = run.link.readout.read();
        if r.measured > seen {
            seen = r.measured;
            times.push(r.gpu_ms);
        }
    }
    serde_json::json!({
        "look": kind.name(), "rung": RUNGS[rung].word, "size_px": [size.0, size.1], "frames": times.len(),
        "gpu_ms_p25": quantile(&times, 0.25), "gpu_ms_p50": quantile(&times, 0.5),
        "gpu_ms_p90": quantile(&times, 0.9), "budget_ms": RUNGS[rung].budget_ms,
    })
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let arg = |name: &str| {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    let out = PathBuf::from(arg("--out").expect("--out DIR"));
    let only = arg("--only");
    let frames = arg("--frames").map(PathBuf::from);
    std::fs::create_dir_all(&out).expect("the folder");
    let gpu = Gpu::headless_with(&filaments::wish()).expect("a Metal device");
    let white = [215, 242, 252];
    let dim = [95, 130, 190];
    let bg = [6, 8, 20];
    let mut rows = Vec::new();
    // a warm-up burst, so the first rung measured is not the coldest
    let _ = cost(&gpu, Kind::Today, LARGE, 0);
    for kind in [
        Kind::Today,
        Kind::Strands(Fiber::Carrier),
        Kind::Strands(Fiber::Pelt),
    ] {
        if only.as_ref().is_some_and(|o| o != kind.name()) {
            continue;
        }
        let dir = out.join(kind.name());
        std::fs::create_dir_all(&dir).expect("the folder");
        let at = kind.voice_at();
        let shoot = |size: (u32, u32), ground: [f64; 4], rung: usize| -> (Vec<Vec<u8>>, Run) {
            let mut run = Run::new(&gpu, kind, size, ground, rung, false);
            let mut shots = Vec::new();
            for (_, _, t) in MOMENTS {
                run.until(&gpu, at + t);
                shots.push(run.picture(&gpu));
            }
            (shots, run)
        };
        let (big, _) = shoot(BIG, INK, 0);
        let (win, win_run) = shoot(WINDOW, CARD, 0);
        // the rest: frames the scene still asks for after the voice stops, and the frames it then takes at rest
        let mut moving_after = 0;
        drop(win_run);
        let mut rest_run = Run::new(&gpu, kind, WINDOW, CARD, 0, false);
        rest_run.until(&gpu, at + SPEECH_S);
        while rest_run.now() < at + SPEECH_S + 6.0 {
            if rest_run.step(&gpu) == Wake::Frame {
                moving_after += 1;
            }
        }
        let rest_picture = rest_run.picture(&gpu);
        let (pad, gap) = (24, 16);
        let w = pad * 2 + 5 * BIG.0 + 4 * gap;
        let mut c = Canvas::new(w, 80 + BIG.1 + 50 + WINDOW.1 + 60 + STRIP.1 + 50, bg);
        c.text(pad, 22, 5, kind.title(), white);
        for (k, (name, label, _)) in MOMENTS.iter().enumerate() {
            let x = pad + k as u32 * (BIG.0 + gap);
            c.blit(&big[k], BIG, x, 80);
            c.text(x, 80 + BIG.1 + 12, 3, label, dim);
            c.blit(&win[k], WINDOW, x + (BIG.0 - WINDOW.0) / 2, 80 + BIG.1 + 50);
            save(&dir.join(format!("{name}.png")), &big[k], BIG);
            save(&dir.join(format!("window-{name}.png")), &win[k], WINDOW);
        }
        let y = 80 + BIG.1 + 50 + WINDOW.1;
        c.text(
            pad,
            y + 12,
            3,
            "THE FOX WINDOW STAGE: 338 X 124 PT AT 2X",
            dim,
        );
        let mut run = Run::new(&gpu, kind, STRIP, INK, 0, false);
        for k in 0..16u32 {
            run.until(&gpu, at - 0.05 + f64::from(k) * 0.05);
            c.blit(&run.picture(&gpu), STRIP, pad + k * (STRIP.0 + 10), y + 60);
        }
        c.text(
            pad,
            y + 60 + STRIP.1 + 12,
            3,
            "ONSET STRIP: 16 FRAMES 50 MS APART",
            dim,
        );
        c.save(&dir.join("sheet.png"));
        // the ladder: each rung at the speech moment, the showcase tile and the window's stage; then the still
        let mut c = Canvas::new(
            pad * 2 + 4 * BIG.0 + 3 * gap,
            80 + BIG.1 + 50 + WINDOW.1 + 50,
            bg,
        );
        c.text(pad, 22, 5, kind.title(), white);
        for (rung, r) in RUNGS.iter().enumerate() {
            let x = pad + rung as u32 * (BIG.0 + gap);
            let (b, _) = shoot(BIG, INK, rung);
            let (s, _) = shoot(WINDOW, CARD, rung);
            c.blit(&b[2], BIG, x, 80);
            c.blit(&s[2], WINDOW, x + (BIG.0 - WINDOW.0) / 2, 80 + BIG.1 + 50);
            c.text(x, 80 + BIG.1 + 12, 3, r.word, dim);
            save(&dir.join(format!("rung-{}.png", r.word)), &b[2], BIG);
            save(
                &dir.join(format!("window-rung-{}.png", r.word)),
                &s[2],
                WINDOW,
            );
        }
        let x = pad + 3 * (BIG.0 + gap);
        let mut still_big = Run::new(&gpu, kind, BIG, INK, 0, true);
        let first = still_big.step(&gpu);
        let mut still_win = Run::new(&gpu, kind, WINDOW, CARD, 0, true);
        still_win.step(&gpu);
        still_win.until(&gpu, 2.0);
        let still_picture = still_win.picture(&gpu);
        c.blit(&still_big.picture(&gpu), BIG, x, 80);
        c.blit(
            &still_picture,
            WINDOW,
            x + (BIG.0 - WINDOW.0) / 2,
            80 + BIG.1 + 50,
        );
        c.text(x, 80 + BIG.1 + 12, 3, "REDUCE MOTION: ONE STILL", dim);
        save(&dir.join("still.png"), &still_big.picture(&gpu), BIG);
        c.save(&dir.join("rungs.png"));
        if let Some(root) = &frames {
            let folder = root.join(kind.name());
            std::fs::create_dir_all(&folder).expect("the folder");
            let mut run = Run::new(&gpu, kind, FILM, INK, 0, false);
            let from = (at - 1.2).max(0.0);
            for k in 0..(6.2 * FPS) as u32 {
                run.until(&gpu, from + f64::from(k) / FPS);
                save(
                    &folder.join(format!("f{k:04}.png")),
                    &run.picture(&gpu),
                    FILM,
                );
            }
        }
        let differ = still_picture
            .iter()
            .zip(&rest_picture)
            .filter(|(a, b)| a != b)
            .count();
        let mut costs = Vec::new();
        for size in [WINDOW, LARGE] {
            for rung in (0..RUNGS.len()).rev() {
                costs.push(cost(&gpu, kind, size, rung));
            }
        }
        let row = serde_json::json!({
            "look": kind.name(),
            "moving_frames_after_the_voice_stops": moving_after,
            "seconds_to_rest": f64::from(moving_after) / FPS,
            "the_still_answers": format!("{first:?}"),
            "bytes_differing_between_the_still_and_the_rest": differ,
            "gpu_ms": costs,
        });
        println!("{row}");
        rows.push(row);
    }
    std::fs::write(
        out.join("cost.json"),
        serde_json::to_string_pretty(&rows).expect("json"),
    )
    .expect("cost.json");
}
