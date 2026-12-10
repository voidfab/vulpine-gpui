//! The styles for a browser (feature `web`): a C-ABI over the crate's public API, built as a wasm module with no
//! binding generator. A page asks it for each style's name, note and whole shader ([`OrbStyle::wgsl`]), the noise
//! field, and one frame's uniform block from [`OrbFace`]; the browser's WebGPU draws that shader with that block, so a
//! face in a browser tab is the same WGSL and the same driver as a face in a native window.
//!
//!     cargo rustc --lib --crate-type cdylib --features web --profile web --target wasm32-unknown-unknown \
//!         --manifest-path libs/gpui/gpui-orb-styles/Cargo.toml
//!
//! The module is single-threaded: one face, kept between calls. Every pointer it returns is into the module's own
//! memory and is read by the caller before the next call. The feature adds no dependency; a native build with it on
//! only compiles these functions, nobody calls them there.

use std::cell::RefCell;

use crate::{noise_field, FaceInputs, OrbFace, OrbStyle, Phase, FIELD, STYLES, UNIFORM_FLOATS};

/// `orb_step`'s `flags`: the mic is on, Reduce Motion is asked for, the face is drawn small.
const MIC_ON: u32 = 1;
const REDUCED: u32 = 2;
const SMALL: u32 = 4;

/// `orb_step`'s answers.
const MOVING: u32 = 0;
const AT_REST: u32 = 1;
const REFUSED: u32 = 2;

struct Web {
    face: Option<OrbFace>,
    uniforms: [f32; UNIFORM_FLOATS],
    text: Vec<u8>,
    field: Vec<u8>,
}

thread_local! {
    static WEB: RefCell<Web> = const {
        RefCell::new(Web {
            face: None,
            uniforms: [0.0; UNIFORM_FLOATS],
            text: Vec::new(),
            field: Vec::new(),
        })
    };
}

fn style(index: u32) -> Option<&'static OrbStyle> {
    STYLES.get(index as usize).copied()
}

fn phase(word: u32) -> Option<Phase> {
    Phase::ALL.get(word as usize).copied()
}

/// How many styles the registry holds; `index` below runs under it, in the registry's order.
#[unsafe(no_mangle)]
pub extern "C" fn orb_style_count() -> u32 {
    STYLES.len() as u32
}

/// 1 when the style is offered only with Labs on, else 0 (and 0 for an index the registry does not hold).
#[unsafe(no_mangle)]
pub extern "C" fn orb_style_labs(index: u32) -> u32 {
    u32::from(style(index).is_some_and(|s| s.labs))
}

/// Writes one of the style's texts as UTF-8 and returns its length in bytes (0 for an unknown index or text):
/// 0 the id, 1 the plain name, 2 the note, 3 the whole shader. `orb_text_ptr` is where it is.
#[unsafe(no_mangle)]
pub extern "C" fn orb_style_text(index: u32, what: u32) -> u32 {
    let Some(s) = style(index) else { return 0 };
    let text = match what {
        0 => s.id.to_string(),
        1 => s.name.to_string(),
        2 => s.note.to_string(),
        3 => s.wgsl(),
        _ => return 0,
    };
    WEB.with_borrow_mut(|web| {
        web.text = text.into_bytes();
        web.text.len() as u32
    })
}

/// Where the last `orb_style_text` wrote.
#[unsafe(no_mangle)]
pub extern "C" fn orb_text_ptr() -> *const u8 {
    WEB.with_borrow(|web| web.text.as_ptr())
}

/// The noise field's side in texels (`orb_field_ptr` holds side x side bytes, one a texel).
#[unsafe(no_mangle)]
pub extern "C" fn orb_field_side() -> u32 {
    FIELD
}

/// The noise field every style may sample, made on the first call.
#[unsafe(no_mangle)]
pub extern "C" fn orb_field_ptr() -> *const u8 {
    WEB.with_borrow_mut(|web| {
        if web.field.is_empty() {
            web.field = noise_field(FIELD);
        }
        web.field.as_ptr()
    })
}

/// The uniform block's length in floats (`OrbUniforms` in the prelude).
#[unsafe(no_mangle)]
pub extern "C" fn orb_uniform_floats() -> u32 {
    UNIFORM_FLOATS as u32
}

/// Where `orb_step` leaves the frame's uniform block.
#[unsafe(no_mangle)]
pub extern "C" fn orb_uniforms_ptr() -> *const f32 {
    WEB.with_borrow(|web| web.uniforms.as_ptr())
}

/// One frame of the face: the style by its index, the phase by its place in [`Phase::ALL`] (idle, listening, armed,
/// thinking, speaking), the flags above, the two levels 0..1, the host's clock in seconds and the target's size in
/// pixels. Leaves the uniform block at `orb_uniforms_ptr` and answers 0 while the face moves, 1 once it is at rest
/// (ask for no frame until something changes), 2 when the style or the phase is unknown or the clock or the size is
/// not usable.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)] // a flat C signature: no struct crosses the boundary
pub extern "C" fn orb_step(
    index: u32,
    phase_word: u32,
    flags: u32,
    input: f32,
    output: f32,
    now: f64,
    width: f32,
    height: f32,
) -> u32 {
    let (Some(style), Some(phase)) = (style(index), phase(phase_word)) else {
        return REFUSED;
    };
    if !now.is_finite() || width.is_nan() || height.is_nan() || width < 1.0 || height < 1.0 {
        return REFUSED;
    }
    let inputs = FaceInputs {
        phase,
        audio_enabled: flags & MIC_ON != 0,
        reduced_motion: flags & REDUCED != 0,
        input: f64::from(input),
        output: f64::from(output),
        small: flags & SMALL != 0,
        style,
        ..FaceInputs::default()
    };
    WEB.with_borrow_mut(|web| {
        let face = web.face.get_or_insert_with(|| OrbFace::new(&inputs, now));
        let out = face.step(&inputs, now, [width, height]);
        web.uniforms = *out.uniforms.as_floats();
        if out.settled {
            AT_REST
        } else {
            MOVING
        }
    })
}
