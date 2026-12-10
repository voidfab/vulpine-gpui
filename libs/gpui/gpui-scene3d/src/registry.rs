//! Format selection for renderer-supplied model loaders.
//!
//! The registry selects a caller-supplied loader by filename extension; it does not inspect, trust, or load a file.
//! The loader type is chosen by the consumer, so this boundary does not force polygon meshes, avatars, or splats into
//! one representation. Loader implementations remain responsible for bounds, validation, and diagnostics.

use std::collections::BTreeMap;
use std::fmt;
use std::path::Path;

/// A format registration that could not be admitted.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum RegistryError {
    /// Extensions must be nonempty ASCII alphanumeric strings, without a leading dot.
    InvalidExtension(String),
    /// A format cannot silently replace the loader already registered for it.
    Duplicate(String),
}

impl fmt::Display for RegistryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidExtension(extension) => write!(f, "invalid model extension {extension:?}"),
            Self::Duplicate(extension) => {
                write!(f, "model extension {extension:?} already has a loader")
            }
        }
    }
}

impl std::error::Error for RegistryError {}

/// Explicit extension-to-loader registrations. The consumer chooses the loader type and its output contract.
#[derive(Debug)]
pub struct FormatRegistry<L> {
    entries: BTreeMap<String, L>,
}

impl<L> Default for FormatRegistry<L> {
    fn default() -> Self {
        Self {
            entries: BTreeMap::new(),
        }
    }
}

impl<L> FormatRegistry<L> {
    /// An empty registry; no file format is implicitly admitted.
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers an extension without its leading dot. Matching is case-insensitive.
    ///
    /// # Errors
    /// Returns an error for invalid extensions or an existing registration, which is never replaced.
    pub fn register(&mut self, extension: &str, loader: L) -> Result<(), RegistryError> {
        if extension.is_empty()
            || extension.len() > 32
            || !extension.bytes().all(|b| b.is_ascii_alphanumeric())
        {
            return Err(RegistryError::InvalidExtension(extension.to_owned()));
        }
        let key = extension.to_ascii_lowercase();
        if self.entries.contains_key(&key) {
            return Err(RegistryError::Duplicate(key));
        }
        self.entries.insert(key, loader);
        Ok(())
    }

    /// Looks up a filename's final extension. This does not open the file or validate its contents.
    pub fn for_filename(&self, name: &str) -> Option<&L> {
        let extension = Path::new(name).extension()?.to_str()?;
        if extension.bytes().all(|b| !b.is_ascii_uppercase()) {
            self.entries.get(extension)
        } else {
            self.entries.get(&extension.to_ascii_lowercase())
        }
    }

    /// Number of explicitly registered extensions.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether no format is registered.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}
