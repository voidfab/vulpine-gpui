//! The listening glow's stills from its CPU twin (`aura::Aura::render`): a conversation window's foot at five loudness
//! levels, the thinking beam, and a recording pill beside voice-glow's own demo card. Raw straight-alpha RGBA over a
//! dark ground, one `<name>.rgba` and its size per line in `stills.txt`, written to the folder named first.
//! The CPU time per still
//! is printed (the twin's cost, not the GPU's).

use std::io::Write;
use std::time::Instant;

use vulpine_gpui_looks::aura::{Aura, BeamPose, Dress, Kind, Sweep, Voice};

/// The demo's ground, #111111 (voice-glow's dark page), and the conversation window's dark page.
const GROUND: [f32; 3] = [17.0 / 255.0, 17.0 / 255.0, 17.0 / 255.0];

fn voice(rise: f32, t: f32) -> Voice {
    let mut v = Voice::silent();
    v.level = rise;
    v.rise = rise;
    // lobes slid a little, as a voice moves them, and the bands lifting their lobes
    for (i, x) in v.lobe_x.iter_mut().enumerate() {
        *x += 18.0 * t;
        v.lobe_amplitude[i] =
            (0.6 + 0.7 * (0.4 + 0.5 * ((i as f32) * 1.3 + t * 5.0).sin().abs())) * 0.95;
    }
    v.hue = -12.0;
    v
}

fn save(dir: &std::path::Path, list: &mut std::fs::File, name: &str, aura: &Aura, scale: f32) {
    let started = Instant::now();
    let (w, h, px) = aura.render(scale);
    let ms = started.elapsed().as_secs_f64() * 1000.0;
    let mut out = Vec::with_capacity(px.len());
    for c in px.as_chunks::<4>().0 {
        let a = f32::from(c[3]) / 255.0;
        for (k, g) in GROUND.iter().enumerate() {
            let v = f32::from(c[k]) / 255.0 + g * (1.0 - a);
            out.push((v.clamp(0.0, 1.0) * 255.0).round() as u8);
        }
        out.push(255);
    }
    std::fs::write(dir.join(format!("{name}.rgba")), out).expect("write");
    writeln!(list, "{name} {w} {h}").expect("list");
    println!("{name}: {w}x{h}, CPU twin {ms:.1} ms");
}

fn main() {
    let dir = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "aura-stills".into());
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("dir");
    let mut list = std::fs::File::create(dir.join("stills.txt")).expect("list");
    let host = [440.0, 300.0];
    let style = Dress::default();
    for (i, rise) in [0.2_f32, 0.4, 0.6, 0.8, 1.0].into_iter().enumerate() {
        let aura = Aura::new(&voice(rise, i as f32 * 0.3), &BeamPose::REST, &style, host);
        save(
            &dir,
            &mut list,
            &format!("level-{}", (rise * 100.0) as u32),
            &aura,
            2.0,
        );
    }
    let mut sweep = Sweep::new(false);
    sweep.set_on(true);
    for _ in 0..80 {
        sweep.step(1.0 / 60.0);
    }
    let thinking = Aura::new(&voice(0.0, 0.0), &sweep.motion(), &style, host);
    save(&dir, &mut list, "thinking", &thinking, 2.0);
    // the recording pill beside voice-glow's demo card (a 240 x 70 pill, fully rounded)
    let pill = Dress {
        kind: Kind::Pill,
        corner_radius: 35.0,
        ..Dress::default()
    };
    let aura = Aura::new(&voice(0.85, 0.5), &BeamPose::REST, &pill, [240.0, 70.0]);
    save(&dir, &mut list, "pill", &aura, 2.0);
}
