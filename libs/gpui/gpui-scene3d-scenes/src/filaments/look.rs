//! The signal filaments' look (split out of filaments.rs, byte for byte but for the visibility the split needs): how
//! the scene is built, its tone (the SDR curve, a linear gain or the hue-kept glow) and the scene's WGSL under it.

use vulpine_gpui_looks::glow::GlowResolve;

/// The tone pass's SDR curve, replaced by a linear gain under [`FilamentScene::light`].
const SDR_TONE: &str = "vec3f(1.0) - exp(-t * 2.4)";
/// The glow resolve's gain on the trail: the SDR curve's own, so a lone strand is as bright as it was.
pub const GLOW_EXPOSURE: f32 = 2.4;
/// The look's glow: the curve's own gain, gpui-maps' pale share 0.35.
pub const DEFAULT_GLOW: GlowResolve = GlowResolve::new(GLOW_EXPOSURE, 0.35);

/// How the scene is built.
#[derive(Clone, Copy, Debug)]
pub struct FilamentScene {
    pub reduce_motion: bool,
    /// The colour the picture is laid over (premultiplied RGBA; transparent for a view over its card).
    pub ground: [f64; 4],
    /// Linear light out, the trail times this gain (for a bloom or an EDR pass); `None`: the SDR tone.
    pub light: Option<f32>,
    /// The SDR tone as the hue-kept glow resolve (`vulpine_gpui_looks::glow`; [`DEFAULT_GLOW`] by default;
    /// [`Link::set_glow`](super::Link::set_glow) switches it off and on), so the dense strands and the red eyes keep
    /// their ink instead of washing white; `None`: the per-channel curve only, no switch. Ignored under `light`.
    pub glow: Option<GlowResolve>,
}

impl Default for FilamentScene {
    fn default() -> Self {
        FilamentScene {
            reduce_motion: false,
            ground: [0.0; 4],
            light: None,
            glow: Some(DEFAULT_GLOW),
        }
    }
}

/// The scene's WGSL under `look`: the SDR curve, a linear gain (`light`) or the glow resolve (`glow`) in the tone pass.
pub fn shader_for(look: &FilamentScene) -> String {
    match (look.light, look.glow) {
        (Some(gain), _) => shader().replace(SDR_TONE, &format!("t * {gain:.4}")),
        (None, Some(glow)) => format!(
            "{}\n{}",
            vulpine_gpui_looks::wgsl::GLOW_FN,
            shader().replace(SDR_TONE, &glow.wgsl_call("t"))
        ),
        (None, None) => shader(),
    }
}

// The scene's WGSL, byte for byte the raw string it was (moved it out so the file keeps under its ceiling).
const SHADER: &str = include_str!("../filaments.wgsl");

/// The scene's WGSL after vulpine-gpui-motion's integer hash, which it calls.
pub(super) fn shader() -> String {
    use vulpine_gpui_motion::wgsl::{NOISE, SMIN};
    format!("{NOISE}\n{SMIN}\n{SHADER}")
}
