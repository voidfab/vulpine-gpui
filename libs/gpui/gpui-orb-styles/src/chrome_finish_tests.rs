//! Orbital's chrome finish at 0 is today's Orbital, byte for byte, on this host: the same face drawn by the shipped
//! fragment and by the fragment with the finish's block taken out (what Orbital was before it), every state, and the
//! finish is the schema's last param with its default at 0, so no other param moved.

use crate::render::{picture, StyleRenderer, PICTURE_FORMAT};
use crate::styles::orbital::STYLE;
use crate::{FaceInputs, OrbFace, OrbStyle, Phase};

const SIDE: u32 = 128;
const HZ: f64 = 60.0;
// The block's first and last comment lines, by their words: they match the shader's comments exactly, capitals
// included, so a rewrite of those comments moves these with them.
const BLOCK_START: &str = "The optional chrome finish (0 by default";
const BLOCK_END: &str = "The mic off. This style's";

/// The start of the line that holds `words`.
fn line_of(frag: &str, words: &str) -> Option<usize> {
    let at = frag.find(words)?;
    Some(frag[..at].rfind('\n').map_or(0, |nl| nl + 1))
}

/// The fragment as it was before the finish: its block cut out, the alpha read straight.
fn todays_fragment() -> String {
    let frag = STYLE.frag;
    let start = line_of(frag, BLOCK_START).expect("the finish's block starts");
    let end = line_of(frag, BLOCK_END).expect("the finish's block ends");
    let mut out = String::new();
    out.push_str(&frag[..start]);
    out.push_str(&frag[end..]);
    let mixed = "let a = mask * mix(visibility, 1.0, chrome_cover);";
    assert!(out.contains(mixed), "the alpha reads the finish");
    out.replace(mixed, "let a = mask * visibility;")
}

fn gpu() -> (wgpu::Device, wgpu::Queue) {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::METAL,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let adapter = pollster_block(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
        .expect("a Metal adapter");
    pollster_block(adapter.request_device(&wgpu::DeviceDescriptor::default()))
        .expect("a Metal device")
}

fn pollster_block<F: std::future::Future>(future: F) -> F::Output {
    let waker = std::task::Waker::noop();
    let mut cx = std::task::Context::from_waker(waker);
    let mut future = std::pin::pin!(future);
    loop {
        if let std::task::Poll::Ready(out) = future.as_mut().poll(&mut cx) {
            return out;
        }
        std::thread::yield_now();
    }
}

#[test]
fn the_chrome_finish_is_the_last_param_and_ships_at_0() {
    let last = STYLE.params.last().expect("params");
    assert_eq!((last.key, last.default), ("chrome", 0.0));
    for preset in STYLE.presets {
        assert!(
            preset.params.iter().all(|(k, _)| *k != "chrome"),
            "no state moves the finish"
        );
    }
}

#[test]
fn orbital_at_chrome_finish_0_is_todays_orbital_byte_for_byte() {
    let today: &'static OrbStyle = Box::leak(Box::new(OrbStyle {
        frag: Box::leak(todays_fragment().into_boxed_str()),
        ..OrbStyle {
            id: STYLE.id,
            label: STYLE.label,
            name: STYLE.name,
            note: STYLE.note,
            provenance: STYLE.provenance,
            labs: STYLE.labs,
            frag: STYLE.frag,
            params: STYLE.params,
            colors: STYLE.colors,
            presets: STYLE.presets,
        }
    }));
    let (device, queue) = gpu();
    let shipped = StyleRenderer::new(&device, &queue, PICTURE_FORMAT, &STYLE);
    let before = StyleRenderer::new(&device, &queue, PICTURE_FORMAT, today);
    let mut inputs = FaceInputs {
        style: &STYLE,
        ..FaceInputs::default()
    };
    let mut face = OrbFace::new(&inputs, 0.0);
    let mut now = 0.0;
    let mut compared = 0;
    for phase in [
        Phase::Idle,
        Phase::Listening,
        Phase::Thinking,
        Phase::Speaking,
    ] {
        inputs.phase = phase;
        let mut u = None;
        for k in 0..(2.0 * HZ) as usize {
            now += 1.0 / HZ;
            let level = 0.5 + 0.4 * ((k as f64) * 0.21).sin();
            inputs.input = if phase == Phase::Listening {
                level
            } else {
                0.0
            };
            inputs.output = if phase == Phase::Speaking { level } else { 0.0 };
            u = Some(face.step(&inputs, now, [SIDE as f32; 2]).uniforms);
        }
        let u = u.expect("a frame");
        let a = picture(&device, &queue, &shipped, &u, (SIDE, SIDE));
        let b = picture(&device, &queue, &before, &u, (SIDE, SIDE));
        assert!(a.iter().any(|v| *v > 0), "{phase:?}: Orbital draws");
        assert!(a == b, "{phase:?}: the finish at 0 changed a byte");
        compared += a.len();
    }
    eprintln!("orbital at chrome 0: {compared} bytes equal to today's");
}
