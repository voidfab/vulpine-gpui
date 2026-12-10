//! The styled thinking orbs on the CPU, for a person's eyes. No GPU, no window.
//!
//!     cargo run --release --manifest-path libs/gpui/gpui-orb-styles/Cargo.toml --example thinking_turn -- sheet <out dir>
//!     ... --example thinking_turn -- reel <look> <out dir> [<thinking state>]
//!     ... --example thinking_turn -- all <out dir>      (the sheet and a reel a look)
//!
//! `sheet`: every look (`Stipple::ALL`) as stills, `sheet-<look>-<dark|light>-<1x|2x>.png`: a row a state (the picker's
//! nine, then the three legs with their own states: sonar, waves, ripples), a column a size (20, 32, 64 and 128 px),
//! each 1.5 s into its motion with a voice at half level on the voiced legs. The classic look is drawn in upstream's
//! grey, the others in the brand palette.
//!
//! `reel`: a scripted turn in one look, 30 frames a second, as `frame-00000.png` on and `reel.json` (the capture kit's
//! shape): rest, the wake, listening to a voice, thinking, a tool call starting and landing, speaking, rest. Five orbs
//! a frame: 130 px at 2x (the orb window's), 64 px at 2x, then 32 px at 2x, 20 px at 2x and 20 px at 1x shown enlarged
//! with their pixels kept.

use std::path::Path;
use vulpine_gpui_orb_styles::thinking::raster::Canvas;
use vulpine_gpui_orb_styles::thinking::{
    frame_interval, DepthColors, Stipple, Substrate, ThinkingOrb, ThinkingState, TurnState,
    FRAMES_PER_SECOND,
};

const fn hex(v: u32) -> [f32; 3] {
    [
        ((v >> 16) & 255) as f32 / 255.0,
        ((v >> 8) & 255) as f32 / 255.0,
        (v & 255) as f32 / 255.0,
    ]
}

/// The brand's blues far to near and the fox orange, on the dark ground and on paper.
const DARK: DepthColors = DepthColors {
    far: hex(0x0b3f94),
    body: hex(0x28cefc),
    near: hex(0xd7f2fc),
    accent: hex(0xff7a3d),
};
const LIGHT: DepthColors = DepthColors {
    far: hex(0x9dbdf0),
    body: hex(0x2a5fd0),
    near: hex(0x032566),
    accent: hex(0xe85f1c),
};
const DARK_GROUND: [f32; 3] = hex(0x080a22);
const LIGHT_GROUND: [f32; 3] = hex(0xf3f7fc);
const SIZES: [f32; 4] = [20.0, 32.0, 64.0, 128.0];
const GAP: f32 = 12.0;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    match words.as_slice() {
        ["sheet", out] => sheet(Path::new(out)),
        // the direction pass in one run: the sheet and a reel a look
        ["all", out] => {
            let out = Path::new(out);
            sheet(&out.join("sheet"));
            for look in Stipple::ALL {
                reel(
                    look.id(),
                    &out.join(format!("reel-{}", look.id())),
                    ThinkingState::Chasing,
                );
            }
        }
        ["reel", look, out] => reel(look, Path::new(out), ThinkingState::Chasing),
        ["reel", look, out, think] => reel(
            look,
            Path::new(out),
            ThinkingState::from_name(think).expect("a thinking state's name"),
        ),
        _ => {
            eprintln!("thinking_turn sheet <out dir> | reel <look> <out dir> [<thinking state>] | all <out dir>");
            std::process::exit(2);
        }
    }
}

fn palette(look: Stipple, substrate: Substrate) -> DepthColors {
    match (look, substrate) {
        (Stipple::Classic, _) => DepthColors::grey(substrate),
        (_, Substrate::Dark) => DARK,
        (_, Substrate::Light) => LIGHT,
    }
}

/// The states a sheet shows: the picker's, then the legs' own.
fn rows() -> Vec<ThinkingState> {
    let mut rows = ThinkingState::PICKS.to_vec();
    rows.extend([
        ThinkingState::Waiting,
        ThinkingState::Listening,
        ThinkingState::Speaking,
    ]);
    rows
}

fn voiced(state: ThinkingState) -> f32 {
    if matches!(state, ThinkingState::Listening | ThinkingState::Speaking) {
        0.5
    } else {
        0.0
    }
}

fn sheet(out: &Path) {
    std::fs::create_dir_all(out).expect("the out dir");
    let rows = rows();
    for look in Stipple::ALL {
        for (substrate, ground, name) in [
            (Substrate::Dark, DARK_GROUND, "dark"),
            (Substrate::Light, LIGHT_GROUND, "light"),
        ] {
            let palette = palette(look, substrate);
            for scale in [1.0_f32, 2.0] {
                let row = 128.0 + GAP;
                let (w, h) = (
                    ((SIZES.iter().map(|s| s + GAP).sum::<f32>() + GAP) * scale) as usize,
                    ((GAP + row * rows.len() as f32) * scale) as usize,
                );
                let mut canvas = Canvas::new(w, h);
                canvas.fill_rgb(0, 0, w, h, ground);
                for (i, state) in rows.iter().enumerate() {
                    let mut x = GAP;
                    for size in SIZES {
                        let mut orb = ThinkingOrb::styled(size, look);
                        orb.set_state(Some(*state));
                        orb.set_signals(TurnState {
                            level: voiced(*state),
                            tool: false,
                        });
                        for _ in 0..45 {
                            orb.tick(frame_interval(), scale);
                        }
                        let y = GAP + i as f32 * row + (128.0 - size) / 2.0;
                        canvas.draw_marks(orb.marks(), &palette, x * scale, y * scale, scale);
                        x += size + GAP;
                    }
                }
                let file = format!("sheet-{}-{name}-{}x.png", look.id(), scale as u32);
                std::fs::write(out.join(file), canvas.png()).expect("the sheet");
            }
        }
    }
    let list: Vec<String> = rows
        .iter()
        .enumerate()
        .map(|(i, s)| format!("{:2} {:14} ({})", i + 1, s.plain(), s.name()))
        .collect();
    std::fs::write(out.join("sheet-rows.txt"), list.join("\n") + "\n").expect("the row list");
    println!("{}", out.display());
}

/// A voice's level, seconds into it: syllables under a slower phrase.
fn voice(t: f32) -> f32 {
    let syllable = (0.5 + 0.5 * (t * 9.0).sin()).powf(1.5);
    let phrase = 0.55 + 0.45 * (t * 1.7).sin().abs();
    (syllable * phrase).clamp(0.0, 1.0)
}

/// One orb of a reel's frame: its size, its scale, how much its pixels are enlarged.
const CAST: [(f32, f32, usize); 5] = [
    (130.0, 2.0, 1),
    (64.0, 2.0, 1),
    (32.0, 2.0, 2),
    (20.0, 2.0, 3),
    (20.0, 1.0, 6),
];
const PAD: usize = 24;

fn reel(look: &str, out: &Path, think: ThinkingState) {
    let look = Stipple::from_id(look).expect("a look's id: matrix, loose or classic");
    std::fs::create_dir_all(out).expect("the out dir");
    let palette = palette(look, Substrate::Dark);
    // (the leg's name, its state, voiced, inside a tool call, seconds)
    let legs: [(&str, Option<ThinkingState>, bool, bool, f32); 8] = [
        ("rest", None, false, false, 0.3),
        ("the wake", Some(ThinkingState::Waiting), false, false, 1.1),
        (
            "listening",
            Some(ThinkingState::Listening),
            true,
            false,
            2.0,
        ),
        ("thinking", Some(think), false, false, 1.6),
        ("a tool call", Some(think), false, true, 1.8),
        ("it lands", Some(think), false, false, 1.2),
        ("speaking", Some(ThinkingState::Speaking), true, false, 2.4),
        ("rest", None, false, false, 1.1),
    ];
    let side = |(size, scale, zoom): (f32, f32, usize)| (size * scale) as usize * zoom;
    let (w, h) = (
        CAST.iter().map(|c| side(*c) + PAD).sum::<usize>() + PAD,
        side(CAST[0]) + 2 * PAD,
    );
    let mut orbs: Vec<ThinkingOrb> = CAST
        .iter()
        .map(|(size, ..)| ThinkingOrb::styled(*size, look))
        .collect();
    let (mut n, mut segments) = (0usize, Vec::new());
    for (name, state, voiced, tool, seconds) in legs {
        let frames = (seconds * FRAMES_PER_SECOND) as usize;
        segments.push(format!(
            r#"{{"label": "{name}", "first": {n}, "frames": {frames}}}"#
        ));
        for k in 0..frames {
            let level = if voiced {
                voice(k as f32 / FRAMES_PER_SECOND)
            } else {
                0.0
            };
            let mut canvas = Canvas::new(w, h);
            canvas.fill_rgb(0, 0, w, h, DARK_GROUND);
            let mut x = PAD;
            for (orb, cast) in orbs.iter_mut().zip(CAST) {
                let (size, scale, zoom) = cast;
                orb.set_state(state);
                orb.set_signals(TurnState { level, tool });
                orb.tick(if n == 0 { 0.0 } else { frame_interval() }, scale);
                let px = (size * scale) as usize;
                let mut own = Canvas::new(px, px);
                own.draw_marks(orb.marks(), &palette, 0.0, 0.0, scale);
                canvas.blit(&own, x, (h - side(cast)) / 2, zoom);
                x += side(cast) + PAD;
            }
            std::fs::write(out.join(format!("frame-{n:05}.png")), canvas.png()).expect("a frame");
            n += 1;
        }
    }
    let json = format!(
        r#"{{"fps": {}, "width": {w}, "height": {h}, "frames": {n}, "look": "{}", "thinking": "{}", "segments": [{}]}}"#,
        FRAMES_PER_SECOND as u32,
        look.id(),
        think.name(),
        segments.join(", ")
    );
    std::fs::write(out.join("reel.json"), json + "\n").expect("the reel's json");
    println!("{} ({n} frames)", out.display());
}
