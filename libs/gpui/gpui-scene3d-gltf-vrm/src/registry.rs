//! Registration of the existing bounded GLB reader in the shared format registry.
//!
//! Registering GLB does not register VRM, textual glTF, OBJ, or any other format. A VRM is a GLB container but needs
//! its own avatar importer; treating its extension as ordinary GLB would silently drop VRM semantics.

use std::borrow::Cow;
use std::sync::{Arc, OnceLock};

use vulpine_gpui_scene3d::registry::{FormatRegistry, RegistryError};

use crate::glb::{self, Glb, GlbError};

/// A reader returning data borrowed from the caller's model bytes.
pub type GlbReader = for<'a> fn(&'a [u8]) -> Result<Glb<'a>, GlbError>;

/// A converter's GLB bytes and any fidelity findings that must be shown with the rendered model.
///
/// Converters must refuse unsupported content rather than silently discarding it, or explicitly report any
/// intentional loss in `findings`. They receive bytes only, not a filesystem path; in-process plugins are not sandboxed.
#[derive(Debug)]
pub struct NormalizedGlb<'a> {
    /// A bounded, self-contained GLB, borrowed when no conversion is needed.
    pub bytes: Cow<'a, [u8]>,
    /// Fidelity or conversion findings to include in the renderer's report.
    pub findings: Vec<String>,
}

type Converter = dyn for<'a> Fn(&'a [u8]) -> Result<NormalizedGlb<'a>, String> + Send + Sync;

/// A consumer-supplied conversion to the GLB representation used by Meshy.
///
/// Captured state can hold explicitly supplied resources. Callers must bound that state and grant it deliberately;
/// the registry does not resolve paths or sandbox plugin code.
#[derive(Clone)]
pub struct GlbNormalizer(Arc<Converter>);

impl std::fmt::Debug for GlbNormalizer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("GlbNormalizer(..)")
    }
}

impl GlbNormalizer {
    /// Wraps a thread-safe converter, including closures with explicitly supplied state.
    pub fn new<F>(converter: F) -> Self
    where
        F: for<'a> Fn(&'a [u8]) -> Result<NormalizedGlb<'a>, String> + Send + Sync + 'static,
    {
        Self(Arc::new(converter))
    }

    /// Converts supplied bytes without passing a filename or filesystem path.
    ///
    /// # Errors
    /// Returns the converter's refusal for unsupported or invalid input.
    pub fn normalize<'a>(&self, bytes: &'a [u8]) -> Result<NormalizedGlb<'a>, String> {
        (self.0)(bytes)
    }
}

fn normalize_glb(bytes: &[u8]) -> Result<NormalizedGlb<'_>, String> {
    Ok(NormalizedGlb {
        bytes: Cow::Borrowed(bytes),
        findings: Vec::new(),
    })
}

/// Registers a zero-copy GLB pass-through for consumers that normalize multiple formats.
/// The actual GLB validation occurs in the bounded reader after normalization.
///
/// # Errors
/// Returns a duplicate-registration error if the registry already owns `glb`.
pub fn register_glb_normalizer(
    registry: &mut FormatRegistry<GlbNormalizer>,
) -> Result<(), RegistryError> {
    registry.register("glb", GlbNormalizer::new(normalize_glb))
}

/// Adds the existing GLB reader; it never replaces another registration.
///
/// # Errors
/// Returns a duplicate-registration error if the registry already owns `glb`.
pub fn register_glb(registry: &mut FormatRegistry<GlbReader>) -> Result<(), RegistryError> {
    registry.register("glb", glb::read)
}

/// Reads a known GLB through the built-in registry, preserving the original reader's output and refusal types.
///
/// # Errors
/// Returns the bounded GLB reader's error for an invalid or unsupported model, or an internal registration error.
pub fn read_glb(bytes: &[u8]) -> Result<Glb<'_>, GlbError> {
    static REGISTRY: OnceLock<Result<FormatRegistry<GlbReader>, RegistryError>> = OnceLock::new();
    let registry = REGISTRY
        .get_or_init(|| {
            let mut registry = FormatRegistry::new();
            register_glb(&mut registry)?;
            Ok(registry)
        })
        .as_ref()
        .map_err(|error| GlbError::Malformed(format!("loader registry: {error}")))?;
    let reader = registry
        .for_filename("model.glb")
        .ok_or_else(|| GlbError::Malformed("GLB loader missing".into()))?;
    reader(bytes)
}
