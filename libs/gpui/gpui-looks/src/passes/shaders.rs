//! What a shader costs to build, per module and per pipeline. The shadertoy passes, the glyph pass and the 3D
//! fox make their modules and render pipelines through [`module`] and [`render_pipeline`]. With `VULPINE_SHADER_TIMING`
//! unset (every shipped window) each is the plain wgpu call: one read of a once-initialized flag, nothing else on the
//! hot path.
//!
//! With `VULPINE_SHADER_TIMING=1` each call prints one `shader_timing {json}` line on stderr:
//!
//! - a module: `parse_ms` (naga's WGSL front end, which wgpu runs inside `create_shader_module` in a shipped
//!   window), `create_ms` (wgpu's `create_shader_module` given the parsed module: its validation) and `validate_ms`
//!   (the same validation run here, for the module's info);
//! - a pipeline: `msl_ms` (what wgpu-hal's Metal back end does per stage before Metal sees anything: naga's override
//!   pass, which compacts the module to the stage's entry point, and its MSL writer, re-run here with the options
//!   wgpu-hal 30.0.1 uses, src/metal/device.rs:191-255, except vertex pulling) and `ms` (wgpu's
//!   `create_render_pipeline`: that same naga work, Metal's MSL to AIR library compile and its pipeline state).
//!
//! `VULPINE_SHADER_NONCE=<n>` (read only with timing on) makes every module's Metal source new to Metal's system shader
//! cache: it suffixes `_n<n>` to the module's global, argument, local and named-expression names, so naga's MSL differs
//! while the program does not (a WGSL comment would not do: naga drops it). A pipeline's line says whether its MSL
//! carried the nonce (`nonce_in_msl`). The OS's Metal cache folders are never touched.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

use super::wgpu;
use wgpu::naga;

/// The debug switches, read once.
#[derive(Debug)]
struct Timing {
    nonce: Option<u64>,
    /// The parsed module behind each module made while timing is on, for a pipeline's per-stage MSL timing.
    modules: Mutex<HashMap<wgpu::ShaderModule, Arc<(naga::Module, naga::valid::ModuleInfo)>>>,
}

fn timing() -> Option<&'static Timing> {
    static TIMING: OnceLock<Option<Timing>> = OnceLock::new();
    TIMING
        .get_or_init(|| {
            // a flag: set and non-empty
            let on = std::env::var("VULPINE_SHADER_TIMING").is_ok_and(|v| !v.is_empty());
            on.then(|| Timing {
                nonce: std::env::var("VULPINE_SHADER_NONCE")
                    .ok()
                    .and_then(|v| v.trim().parse().ok()),
                modules: Mutex::new(HashMap::new()),
            })
        })
        .as_ref()
}

/// Whether `VULPINE_SHADER_TIMING` is on in this process.
pub fn timing_on() -> bool {
    timing().is_some()
}

fn ms(since: Instant) -> f64 {
    since.elapsed().as_secs_f64() * 1e3
}

fn report(line: serde_json::Value) {
    eprintln!("shader_timing {line}");
}

/// [`module`] and [`render_pipeline`] as a device's methods, the form the call sites use.
pub trait TimedShaders {
    /// [`module`] on this device.
    fn timed_shader_module(&self, desc: wgpu::ShaderModuleDescriptor<'_>) -> wgpu::ShaderModule;
    /// [`render_pipeline`] on this device.
    fn timed_render_pipeline(
        &self,
        desc: &wgpu::RenderPipelineDescriptor<'_>,
    ) -> wgpu::RenderPipeline;
}

impl TimedShaders for wgpu::Device {
    fn timed_shader_module(&self, desc: wgpu::ShaderModuleDescriptor<'_>) -> wgpu::ShaderModule {
        module(self, desc)
    }

    fn timed_render_pipeline(
        &self,
        desc: &wgpu::RenderPipelineDescriptor<'_>,
    ) -> wgpu::RenderPipeline {
        render_pipeline(self, desc)
    }
}

/// `device.create_shader_module(desc)`, timed per module when `VULPINE_SHADER_TIMING` is on.
pub fn module(device: &wgpu::Device, desc: wgpu::ShaderModuleDescriptor<'_>) -> wgpu::ShaderModule {
    let Some(timing) = timing() else {
        return device.create_shader_module(desc);
    };
    let label = desc.label.unwrap_or("unlabeled").to_string();
    let (mut parsed, parse_ms) = match desc.source {
        wgpu::ShaderSource::Wgsl(code) => {
            let started = Instant::now();
            match naga::front::wgsl::parse_str(&code) {
                Ok(parsed) => (parsed, ms(started)),
                // wgpu reports the error the way a shipped window sees it
                Err(_) => {
                    return device.create_shader_module(wgpu::ShaderModuleDescriptor {
                        label: desc.label,
                        source: wgpu::ShaderSource::Wgsl(code),
                    })
                }
            }
        }
        wgpu::ShaderSource::Naga(parsed) => (parsed.into_owned(), 0.0),
        source => {
            return device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: desc.label,
                source,
            })
        }
    };
    if let Some(nonce) = timing.nonce {
        with_nonce(&mut parsed, nonce);
    }
    let started = Instant::now();
    let info = validator().validate(&parsed);
    let validate_ms = ms(started);
    let started = Instant::now();
    let made = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: desc.label,
        source: wgpu::ShaderSource::Naga(Cow::Owned(parsed.clone())),
    });
    let create_ms = ms(started);
    if let Ok(info) = info {
        timing
            .modules
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(made.clone(), Arc::new((parsed, info)));
    }
    report(serde_json::json!({
        "kind": "module",
        "label": label,
        "parse_ms": parse_ms,
        "validate_ms": validate_ms,
        "create_ms": create_ms,
        "nonce": timing.nonce,
    }));
    made
}

/// `device.create_render_pipeline(desc)`, timed per pipeline when `VULPINE_SHADER_TIMING` is on.
pub fn render_pipeline(
    device: &wgpu::Device,
    desc: &wgpu::RenderPipelineDescriptor<'_>,
) -> wgpu::RenderPipeline {
    let Some(timing) = timing() else {
        return device.create_render_pipeline(desc);
    };
    let mut stages = vec![(
        naga::ShaderStage::Vertex,
        desc.vertex.module,
        desc.vertex.entry_point,
    )];
    if let Some(fragment) = &desc.fragment {
        stages.push((
            naga::ShaderStage::Fragment,
            fragment.module,
            fragment.entry_point,
        ));
    }
    let mut msl_ms = 0.0;
    let mut nonce_in_msl = timing.nonce.map(|_| true);
    for (stage, module, entry) in stages {
        let parsed = timing
            .modules
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(module)
            .cloned();
        let Some(parsed) = parsed else { continue };
        if let Some((took, source)) = stage_msl(&parsed.0, &parsed.1, stage, entry) {
            msl_ms += took;
            if let (Some(nonce), Some(held)) = (timing.nonce, nonce_in_msl.as_mut()) {
                *held &= source.contains(&format!("_n{nonce}"));
            }
        }
    }
    let started = Instant::now();
    let pipeline = device.create_render_pipeline(desc);
    report(serde_json::json!({
        "kind": "pipeline",
        "label": desc.label.unwrap_or("unlabeled"),
        "msl_ms": msl_ms,
        "ms": ms(started),
        "nonce_in_msl": nonce_in_msl,
    }));
    pipeline
}

/// `make()`, timed under `label` when `VULPINE_SHADER_TIMING` is on (a front end wgpu does not run, such as the
/// shadertoy guard's GLSL to naga).
pub fn timed<T>(label: &str, make: impl FnOnce() -> T) -> T {
    if timing().is_none() {
        return make();
    }
    let started = Instant::now();
    let made = make();
    report(serde_json::json!({ "kind": "front", "label": label, "ms": ms(started) }));
    made
}

/// wgpu 30's validator as wgpu-core builds it on a device with every feature (the timing's own validation).
fn validator() -> naga::valid::Validator {
    let mut validator = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::all(),
    );
    validator
        .subgroup_stages(naga::valid::ShaderStages::all())
        .subgroup_operations(naga::valid::SubgroupOperationSet::all());
    validator
}

/// The MSL of one stage of `module` as wgpu-hal writes it (the override pass to that entry point, then naga's MSL
/// writer with wgpu's default runtime checks), and how long that took, ms. None when naga refuses.
pub(crate) fn stage_msl(
    module: &naga::Module,
    info: &naga::valid::ModuleInfo,
    stage: naga::ShaderStage,
    entry: Option<&str>,
) -> Option<(f64, String)> {
    let name = match entry {
        Some(name) => name.to_string(),
        None => module
            .entry_points
            .iter()
            .find(|ep| ep.stage == stage)?
            .name
            .clone(),
    };
    let started = Instant::now();
    let (compacted, compacted_info) = naga::back::pipeline_constants::process_overrides(
        module,
        info,
        Some((stage, &name)),
        &naga::back::PipelineConstants::default(),
    )
    .ok()?;
    let restrict = naga::proc::BoundsCheckPolicy::Restrict;
    let options = naga::back::msl::Options {
        lang_version: (3, 0),
        bounds_check_policies: naga::proc::BoundsCheckPolicies {
            index: restrict,
            buffer: restrict,
            image_load: restrict,
            binding_array: naga::proc::BoundsCheckPolicy::Unchecked,
        },
        ..Default::default()
    };
    let pipeline = naga::back::msl::PipelineOptions {
        entry_point: Some((stage, name)),
        ..Default::default()
    };
    let (source, _) =
        naga::back::msl::write_string(&compacted, &compacted_info, &options, &pipeline).ok()?;
    Some((ms(started), source))
}

/// Suffixes `_n<nonce>` to every global, argument, local and named expression of `module` (an unnamed one gets a
/// name), so naga writes Metal source its compiler service has not seen while the program stays the same. Entry
/// points keep their names: a pipeline names them.
pub(crate) fn with_nonce(module: &mut naga::Module, nonce: u64) {
    let tag = |name: &mut Option<String>, what: &str| {
        *name = Some(format!("{}_n{nonce}", name.as_deref().unwrap_or(what)));
    };
    let function = |f: &mut naga::Function| {
        for argument in f.arguments.iter_mut() {
            tag(&mut argument.name, "arg");
        }
        for (_, local) in f.local_variables.iter_mut() {
            tag(&mut local.name, "local");
        }
        for (_, name) in f.named_expressions.iter_mut() {
            name.push_str(&format!("_n{nonce}"));
        }
    };
    for (_, global) in module.global_variables.iter_mut() {
        tag(&mut global.name, "global");
    }
    for (_, f) in module.functions.iter_mut() {
        function(f);
    }
    for entry in module.entry_points.iter_mut() {
        function(&mut entry.function);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FULL: &str = r#"
struct VsOut { @builtin(position) at: vec4f, @location(0) uv: vec2f }
@group(0) @binding(0) var<uniform> tint: vec4f;
@vertex fn vs(@builtin(vertex_index) i: u32) -> VsOut {
    let uv = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return VsOut(vec4f(uv * 2.0 - 1.0, 0.0, 1.0), uv);
}
@fragment fn fs(v: VsOut) -> @location(0) vec4f { return vec4f(v.uv, 0.0, 1.0) * tint; }
"#;

    fn parsed(source: &str) -> (naga::Module, naga::valid::ModuleInfo) {
        let module = naga::front::wgsl::parse_str(source).expect("parses");
        let info = validator().validate(&module).expect("valid");
        (module, info)
    }

    fn msl(module: &naga::Module, stage: naga::ShaderStage, entry: &str) -> String {
        let info = validator().validate(module).expect("valid after the nonce");
        stage_msl(module, &info, stage, Some(entry))
            .expect("writes")
            .1
    }

    #[test]
    fn a_nonce_changes_both_stages_metal_source_and_nothing_else() {
        let (plain, _) = parsed(FULL);
        let mut one = plain.clone();
        with_nonce(&mut one, 1);
        let mut two = plain.clone();
        with_nonce(&mut two, 2);
        for (stage, entry) in [
            (naga::ShaderStage::Vertex, "vs"),
            (naga::ShaderStage::Fragment, "fs"),
        ] {
            let (p, a, b) = (
                msl(&plain, stage, entry),
                msl(&one, stage, entry),
                msl(&two, stage, entry),
            );
            assert_ne!(p, a, "{entry}: the nonce reaches Metal's source");
            assert_ne!(a, b, "{entry}: each nonce is its own source");
            assert!(a.contains("_n1") && !p.contains("_n1"));
            // the same program: the entry points keep their names
            assert!(a.contains(entry));
        }
        assert_eq!(one.entry_points.len(), plain.entry_points.len());
    }

    #[test]
    fn the_stage_msl_is_naga_s_for_that_entry_point_only() {
        let (module, info) = parsed(FULL);
        let (_, vertex) = stage_msl(&module, &info, naga::ShaderStage::Vertex, None).expect("vs");
        assert!(vertex.contains("vertex") && !vertex.contains("fragment "));
        assert!(stage_msl(&module, &info, naga::ShaderStage::Compute, None).is_none());
    }
}
