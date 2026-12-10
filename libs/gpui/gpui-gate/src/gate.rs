//! The native gate: a GPUI view drawn headless, its pixels held against a blessed baseline set and its accessibility
//! tree read in process. Behind the `gate` feature, which turns on gpui-fast's `test-support` (never in a shipped
//! build).
//!
//! **Capture.** gpui-fast 0.1.9 draws a window with no screen: [`Headless`] is its `HeadlessAppContext` with the
//! macOS text system (CoreText, the shipped glyphs) and the Metal headless renderer
//! (`gpui_platform::current_headless_renderer`), so `Window::render_to_image` rasterizes the frame's scene through
//! the same Metal pipeline a window presents with. No window reaches the screen, no Screen Recording grant is asked,
//! nothing takes focus (frame-capture's `HeadlessAppContext` + `capture_screenshot` on gpui-pre-wgpu, Oxikube's and
//! cloudflare-gui's `render_to_image`).
//!
//! **Baselines.** [`BaselinePolicy`] is gpui-storybook's (`baseline.rs:12-90`): `Ignore`, `Check { tolerance }` or
//! `Update`, chosen by `VULPINE_NATIVE_GATE` and never by a fallback. Unset means Check; `update` and `ignore` are
//! asked for by name and refused when `CI` is set, so CI only ever checks; a missing baseline under Check is a failure,
//! never a write. The set is stored as Vigil's visual gate stores its own: one PNG per state, `<state>@<width>.png`,
//! under `tests/visual/baselines/metal-darwin/` with a `manifest.json` holding each file's sha256 and bytes, a 900 KiB
//! budget per PNG and 8 MiB per set, in git (no LFS). A file that no longer matches its manifest is refused (re-bless,
//! never hand-edit).
//!
//! **The tree.** `Window::debug_a11y_tree_json` is the tree the window last sent to the platform adapter (rdm's
//! `ctl.rs:159-180` reads the same dump): [`Tree`] reads it, [`Tree::unnamed_controls`] lists every interactive
//! node with no name, [`name_changes`] compares two frames by AccessKit id, [`Headless::tab_walk`] moves the focus
//! the way Tab does and records where it lands, and [`Headless::activate`] reaches a control by role and label and
//! presses it from the keyboard (gpui-fusion's `session.rs` acts by role and label in process; gpui-fast's test
//! window has no AccessKit action channel, so the press goes through the focus and Space, as a keyboard user's).
//! The tree is built because the gate sets `GPUI_A11Y_ACTIVE=1` (gpui-fast `test-support`: every window builds its
//! tree as though assistive technology had asked).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Once};

use gpui::{
    point, px, size, AnyWindowHandle, App, Bounds, Entity, HeadlessAppContext, Render,
    TitlebarOptions, Window, WindowBounds, WindowHandle, WindowOptions,
};
use image::RgbaImage;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

/// The window's keyboard: Tab, reaching a control and pressing keys on it ([`Headless::tab`], [`Headless::reach`],
/// [`Headless::activate`], [`Headless::press`]); [`Headless::key`] (a named key through the window's own dispatch),
/// [`Headless::ring`] (the focus ring as pixels) and [`Headless::hover`].
mod input;
pub use input::Ring;
/// Allocations per warm repaint, counted by a test binary's own global allocator ([`alloc::Counting`]).
pub mod alloc;
/// The tree as compact lines, its diff between frames by AccessKit id, and the `By` query.
pub mod query;
pub use query::By;

/// What every gate call returns on failure: one line a test prints as its finding.
pub type GateResult<T> = Result<T, String>;

/// The manifest's schema, Vigil's (one schema for every baseline set in the repository).
pub const MANIFEST_SCHEMA: &str = "vulpine.visual-baselines.v1";
/// The set's name: the engine (the Metal headless renderer) and the OS.
pub const SET: &str = "metal-darwin";
/// The GPUI line a set is blessed with (the manifest's `pins`): the kit's `vulpine_gpui_components::PINS`, held equal to it by
/// the kit's own test (`test_gate`), written here so the gate needs no kit to bless a set.
pub const DRAWN_WITH: &str =
    "gpui-fast 0.1.17 + gpui-kit 0.10.0 (gpui-component, feature gpui-fast)";
/// The largest PNG a set may hold (Vigil's PNG_BUDGET).
pub const PNG_BUDGET: u64 = 900 * 1024;
/// The largest set (Vigil's SET_BUDGET).
pub const SET_BUDGET: u64 = 8 * 1024 * 1024;

// ------------------------------------------------------------------------------------------------ the policy

/// How far a capture may stray from its baseline: a pixel differs when any channel moves by more than
/// `per_channel`; the state fails when more than `max_ratio` of its pixels differ.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tolerance {
    pub per_channel: u8,
    pub max_ratio: f64,
}

impl Tolerance {
    /// Every pixel the same.
    pub const EXACT: Tolerance = Tolerance {
        per_channel: 0,
        max_ratio: 0.0,
    };
    /// The gate's tolerance: Vigil's drift tolerance in a channel (8 of 255) and one pixel in a thousand. The headless
    /// Metal render measured byte-identical run to run on one Mac, so this only absorbs a GPU or OS minor that moves
    /// anti-aliasing.
    pub const GATE: Tolerance = Tolerance {
        per_channel: 8,
        max_ratio: 0.001,
    };
}

/// What a capture does with its baseline (gpui-storybook's `BaselinePolicy`): nothing, compare, or replace.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BaselinePolicy {
    /// Neither read nor write a baseline (asked for by name; refused under CI).
    Ignore,
    /// Compare with the baseline; a missing baseline is a failure, never a write.
    Check { tolerance: Tolerance },
    /// Replace the baseline with this capture (asked for by name; refused under CI).
    Update,
}

impl BaselinePolicy {
    /// The policy `VULPINE_NATIVE_GATE` names: unset or `check` is Check at [`Tolerance::GATE`]; `update` and
    /// `ignore` only by name and never when `CI` is set; anything else is refused. Never a silent fallback.
    pub fn from_env() -> GateResult<Self> {
        let asked = std::env::var("VULPINE_NATIVE_GATE").ok();
        let ci = std::env::var("CI").ok();
        Self::choose(asked.as_deref(), ci.as_deref())
    }

    /// [`BaselinePolicy::from_env`]'s rule over given values (the unit tests' seam).
    pub fn choose(asked: Option<&str>, ci: Option<&str>) -> GateResult<Self> {
        let under_ci = ci.is_some_and(|v| !v.is_empty() && v != "0" && v != "false");
        match asked.map(str::trim) {
            None | Some("") | Some("check") => Ok(BaselinePolicy::Check {
                tolerance: Tolerance::GATE,
            }),
            Some("update") if under_ci => {
                Err("VULPINE_NATIVE_GATE=update refused: CI never writes baselines".into())
            }
            Some("ignore") if under_ci => {
                Err("VULPINE_NATIVE_GATE=ignore refused: CI always checks the baselines".into())
            }
            Some("update") => Ok(BaselinePolicy::Update),
            Some("ignore") => Ok(BaselinePolicy::Ignore),
            Some(other) => Err(format!(
                "VULPINE_NATIVE_GATE={other:?}: expected check, update or ignore"
            )),
        }
    }
}

// ------------------------------------------------------------------------------------------------ the compare

/// How two captures differ.
#[derive(Clone, Debug, PartialEq)]
pub struct Comparison {
    pub width: u32,
    pub height: u32,
    /// Pixels with a channel moved by more than the tolerance.
    pub differing: u64,
    /// `differing` over every pixel.
    pub ratio: f64,
    /// The largest channel move anywhere.
    pub max_delta: u8,
    /// Where the differing pixels are: (left, top, right, bottom), inclusive.
    pub bbox: Option<(u32, u32, u32, u32)>,
}

impl Comparison {
    /// Whether `tolerance` admits this difference.
    pub fn within(&self, tolerance: Tolerance) -> bool {
        self.ratio <= tolerance.max_ratio
    }
}

/// Compares `actual` with `expected` pixel by pixel; captures of different sizes are a failure, not a ratio.
pub fn compare(
    actual: &RgbaImage,
    expected: &RgbaImage,
    per_channel: u8,
) -> GateResult<Comparison> {
    if actual.dimensions() != expected.dimensions() {
        return Err(format!(
            "size {}x{} where the baseline is {}x{}",
            actual.width(),
            actual.height(),
            expected.width(),
            expected.height()
        ));
    }
    let (width, height) = actual.dimensions();
    let mut differing = 0u64;
    let mut max_delta = 0u8;
    let mut bbox: Option<(u32, u32, u32, u32)> = None;
    for (x, y, a) in actual.enumerate_pixels() {
        let e = expected.get_pixel(x, y);
        let delta =
            a.0.iter()
                .zip(e.0.iter())
                .map(|(p, q)| p.abs_diff(*q))
                .max()
                .unwrap_or(0);
        max_delta = max_delta.max(delta);
        if delta > per_channel {
            differing += 1;
            bbox = Some(match bbox {
                None => (x, y, x, y),
                Some((l, t, r, b)) => (l.min(x), t.min(y), r.max(x), b.max(y)),
            });
        }
    }
    let total = u64::from(width) * u64::from(height);
    Ok(Comparison {
        width,
        height,
        differing,
        ratio: if total == 0 {
            0.0
        } else {
            differing as f64 / total as f64
        },
        max_delta,
        bbox,
    })
}

/// The differing pixels in red over a dimmed copy of the baseline (what a reviewer opens beside the two shots).
pub fn diff_image(actual: &RgbaImage, expected: &RgbaImage, per_channel: u8) -> RgbaImage {
    let mut out = RgbaImage::new(expected.width(), expected.height());
    for (x, y, e) in expected.enumerate_pixels() {
        let a = actual.get_pixel(x, y);
        let moved =
            a.0.iter()
                .zip(e.0.iter())
                .any(|(p, q)| p.abs_diff(*q) > per_channel);
        out.put_pixel(
            x,
            y,
            if moved {
                image::Rgba([255, 0, 64, 255])
            } else {
                image::Rgba([e.0[0] / 4, e.0[1] / 4, e.0[2] / 4, 255])
            },
        );
    }
    out
}

/// A tall capture cut into bands `band` device pixels high, top to bottom (the last one shorter), so a gallery
/// longer than a PNG's budget is held as several baselines.
pub fn bands(image: &RgbaImage, band: u32) -> Vec<RgbaImage> {
    let band = band.max(1);
    (0..image.height())
        .step_by(band as usize)
        .map(|top| {
            let h = band.min(image.height() - top);
            image::imageops::crop_imm(image, 0, top, image.width(), h).to_image()
        })
        .collect()
}

/// PNG bytes at the smallest lossless setting the encoder has (a set lives in git).
pub fn encode_png(image: &RgbaImage) -> GateResult<Vec<u8>> {
    use image::codecs::png::{CompressionType, FilterType, PngEncoder};
    use image::ImageEncoder;
    let mut bytes = Vec::new();
    PngEncoder::new_with_quality(&mut bytes, CompressionType::Best, FilterType::Adaptive)
        .write_image(
            image.as_raw(),
            image.width(),
            image.height(),
            image::ExtendedColorType::Rgba8,
        )
        .map_err(|e| format!("png encode: {e}"))?;
    Ok(bytes)
}

/// The pixels of a PNG file's bytes.
pub fn decode_png(bytes: &[u8]) -> GateResult<RgbaImage> {
    image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
        .map(|i| i.to_rgba8())
        .map_err(|e| format!("png decode: {e}"))
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

// ------------------------------------------------------------------------------------------------ the set

/// One file of a blessed set.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileEntry {
    pub sha256: String,
    pub bytes: u64,
    pub width: u32,
    pub height: u32,
}

/// What a blessed set holds and how it is judged (Vigil's manifest shape, the Metal engine's fields).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub schema: String,
    pub suite: String,
    pub engine: String,
    pub set: String,
    pub platform: String,
    /// The GPUI line the set was drawn with ([`DRAWN_WITH`]).
    pub pins: String,
    pub tolerance: Tolerance,
    pub png_budget: u64,
    pub set_budget: u64,
    /// The machine that drew the set (absent in a set blessed before the stamp).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub renderer: Option<crate::gate_host::Renderer>,
    pub files: BTreeMap<String, FileEntry>,
}

/// What one state's capture did with its baseline.
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    Ignored,
    Matched(Comparison),
    Written { bytes: u64 },
}

/// A suite's baseline set on disk and the run against it: [`BaselineSet::apply`] per state, then
/// [`BaselineSet::finish`] once (it writes the manifest after an Update and fails a Check that left a baseline
/// unused, so a state removed from the suite cannot leave its file behind).
pub struct BaselineSet {
    dir: PathBuf,
    out: PathBuf,
    suite: String,
    policy: BaselinePolicy,
    manifest: Option<Manifest>,
    seen: BTreeSet<String>,
    written: BTreeMap<String, FileEntry>,
}

impl BaselineSet {
    /// The set under `dir` (`<crate>/tests/visual/baselines/metal-darwin`) for `suite`, judged by `policy`; every
    /// capture is also written under `out` (`.t/native-gate/<suite>`, ignored), with a diff beside a failure.
    pub fn open(
        dir: impl Into<PathBuf>,
        out: impl Into<PathBuf>,
        suite: &str,
        policy: BaselinePolicy,
    ) -> GateResult<Self> {
        let dir = dir.into();
        let out = out.into();
        std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
        let manifest_path = dir.join("manifest.json");
        let manifest = match std::fs::read(&manifest_path) {
            Ok(bytes) => {
                let m: Manifest = serde_json::from_slice(&bytes)
                    .map_err(|e| format!("{}: {e}", manifest_path.display()))?;
                if m.schema != MANIFEST_SCHEMA || m.suite != suite || m.set != SET {
                    return Err(format!(
                        "{}: a {} manifest for suite {:?} set {:?}, expected {MANIFEST_SCHEMA} {suite:?} {SET:?}",
                        manifest_path.display(),
                        m.schema,
                        m.suite,
                        m.set
                    ));
                }
                Some(m)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(format!("{}: {e}", manifest_path.display())),
        };
        Ok(BaselineSet {
            dir,
            out,
            suite: suite.to_string(),
            policy,
            manifest,
            seen: BTreeSet::new(),
            written: BTreeMap::new(),
        })
    }

    /// The policy this run follows.
    pub fn policy(&self) -> BaselinePolicy {
        self.policy
    }

    /// Judges (or blesses) one state's capture, `name` as `<state>@<width>`.
    pub fn apply(&mut self, name: &str, actual: &RgbaImage) -> GateResult<Outcome> {
        if !name.contains('@') || name.contains('/') || name.contains("..") {
            return Err(format!("{name:?}: a state is named <state>@<width>"));
        }
        if !self.seen.insert(name.to_string()) {
            return Err(format!("{name}: captured twice in one run"));
        }
        let png = encode_png(actual)?;
        let shot = self.out.join(format!("{name}.png"));
        std::fs::write(&shot, &png).map_err(|e| format!("{}: {e}", shot.display()))?;
        match self.policy {
            BaselinePolicy::Ignore => Ok(Outcome::Ignored),
            BaselinePolicy::Update => {
                crate::gate_host::may_bless(
                    self.manifest.as_ref().and_then(|m| m.renderer.as_ref()),
                )
                .map_err(|why| format!("{name}: {why}"))?;
                let bytes = png.len() as u64;
                if bytes > PNG_BUDGET {
                    return Err(format!(
                        "{name}: {bytes} bytes, over the {PNG_BUDGET}-byte budget (bless refused)"
                    ));
                }
                std::fs::create_dir_all(&self.dir)
                    .map_err(|e| format!("{}: {e}", self.dir.display()))?;
                let path = self.dir.join(format!("{name}.png"));
                std::fs::write(&path, &png).map_err(|e| format!("{}: {e}", path.display()))?;
                self.written.insert(
                    name.to_string(),
                    FileEntry {
                        sha256: sha256_hex(&png),
                        bytes,
                        width: actual.width(),
                        height: actual.height(),
                    },
                );
                Ok(Outcome::Written { bytes })
            }
            BaselinePolicy::Check { tolerance } => {
                let Some(manifest) = &self.manifest else {
                    return Err(format!(
                        "{name}: no baseline set at {} (bless with VULPINE_NATIVE_GATE=update; a check \
                         never writes one)",
                        self.dir.display()
                    ));
                };
                let Some(entry) = manifest.files.get(name) else {
                    return Err(format!(
                        "{name}: not in the blessed set (bless with VULPINE_NATIVE_GATE=update)"
                    ));
                };
                let path = self.dir.join(format!("{name}.png"));
                let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
                if bytes.len() as u64 != entry.bytes || sha256_hex(&bytes) != entry.sha256 {
                    return Err(format!(
                        "{name}.png changed since the bless (re-bless, never hand-edit)"
                    ));
                }
                let expected = decode_png(&bytes)?;
                let cmp = compare(actual, &expected, tolerance.per_channel)?;
                if cmp.within(tolerance) {
                    return Ok(Outcome::Matched(cmp));
                }
                let diff = self.out.join(format!("{name}.diff.png"));
                let expected_out = self.out.join(format!("{name}.expected.png"));
                let _ = std::fs::write(&expected_out, &bytes);
                if let Ok(d) = encode_png(&diff_image(actual, &expected, tolerance.per_channel)) {
                    let _ = std::fs::write(&diff, d);
                }
                let who = crate::gate_host::note_here(manifest.renderer.as_ref());
                Err(format!(
                    "{name}: {} pixels differ ({:.4} % over the {:.4} % allowed; largest channel move {}; box {:?}); \
                     the shot, the baseline and the diff are in {}{who}",
                    cmp.differing,
                    cmp.ratio * 100.0,
                    tolerance.max_ratio * 100.0,
                    cmp.max_delta,
                    cmp.bbox,
                    self.out.display()
                ))
            }
        }
    }

    /// Ends the run: under Update writes the manifest (only the states this run drew, the set under its budget);
    /// under Check fails on a blessed state this run did not capture.
    pub fn finish(self) -> GateResult<()> {
        match self.policy {
            BaselinePolicy::Ignore => Ok(()),
            BaselinePolicy::Check { .. } => {
                let unused: Vec<&String> = self
                    .manifest
                    .iter()
                    .flat_map(|m| m.files.keys())
                    .filter(|k| !self.seen.contains(*k))
                    .collect();
                if unused.is_empty() {
                    Ok(())
                } else {
                    Err(format!(
                        "blessed states this run never drew: {unused:?} (re-bless the suite)"
                    ))
                }
            }
            BaselinePolicy::Update => {
                // A refused bless writes and removes nothing (`written` is empty: the loop below would delete every
                // baseline in the set).
                crate::gate_host::may_bless(
                    self.manifest.as_ref().and_then(|m| m.renderer.as_ref()),
                )?;
                let total: u64 = self.written.values().map(|f| f.bytes).sum();
                if total > SET_BUDGET {
                    return Err(format!(
                        "the set would be {total} bytes, over the {SET_BUDGET}-byte budget"
                    ));
                }
                // A state the suite no longer draws leaves the set with its file.
                if let Some(old) = &self.manifest {
                    for name in old.files.keys().filter(|k| !self.written.contains_key(*k)) {
                        let _ = std::fs::remove_file(self.dir.join(format!("{name}.png")));
                    }
                }
                let manifest = Manifest {
                    schema: MANIFEST_SCHEMA.into(),
                    suite: self.suite.clone(),
                    engine: "metal".into(),
                    set: SET.into(),
                    platform: "darwin".into(),
                    pins: DRAWN_WITH.into(),
                    tolerance: Tolerance::GATE,
                    png_budget: PNG_BUDGET,
                    set_budget: SET_BUDGET,
                    renderer: Some(crate::gate_host::Renderer::current().clone()),
                    files: self.written,
                };
                let mut text =
                    serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?;
                text.push('\n');
                let path = self.dir.join("manifest.json");
                std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))
            }
        }
    }
}

/// Where a suite's captures go: `VULPINE_NATIVE_GATE_OUT` or `<repo>/.t/native-gate`, then the suite.
pub fn out_dir(repo_root: &Path, suite: &str) -> PathBuf {
    std::env::var_os("VULPINE_NATIVE_GATE_OUT")
        .map(PathBuf::from)
        .unwrap_or_else(|| repo_root.join(".t/native-gate"))
        .join(suite)
}

// ------------------------------------------------------------------------------------------------ the tree

/// One node of the tree a window last sent.
#[derive(Clone, Debug, PartialEq)]
pub struct TreeNode {
    /// The dump's short key (`a`, `b`, ...): stable within one frame only.
    pub key: String,
    /// AccessKit's id, from the element's global id: stable across frames.
    pub id: String,
    pub role: String,
    pub label: Option<String>,
    pub description: Option<String>,
    pub value: Option<String>,
    pub actions: Vec<String>,
    pub children: Vec<String>,
}

/// The roles a keyboard reaches and a user presses (the kit's `role_requires_keyboard_focus`, by name).
pub const CONTROL_ROLES: &[&str] = &[
    "Button",
    "DefaultButton",
    "CheckBox",
    "Switch",
    "RadioButton",
    "Link",
    "Tab",
    "Slider",
    "TextInput",
    "ComboBox",
    "MenuItem",
];

impl TreeNode {
    /// Whether a user acts on the node: a control role, or a click or focus action on any other role.
    pub fn interactive(&self) -> bool {
        CONTROL_ROLES.contains(&self.role.as_str())
            || self.actions.iter().any(|a| a == "Click" || a == "Focus")
    }

    /// Whether the node has a name that is not blank.
    pub fn named(&self) -> bool {
        self.label.as_deref().is_some_and(|l| !l.trim().is_empty())
    }
}

/// The tree a window last sent to the platform adapter (`Window::debug_a11y_tree_json`).
#[derive(Clone, Debug)]
pub struct Tree {
    pub root: Option<String>,
    /// The key of the node holding GPUI's focus, when that focus has a node.
    pub focus: Option<String>,
    pub nodes: BTreeMap<String, TreeNode>,
    pub frame_number: u64,
    pub tab_stop_count: u64,
}

fn text(v: &Value) -> Option<String> {
    v.as_str().map(str::to_string)
}

impl Tree {
    /// Reads the dump.
    pub fn parse(json: &str) -> GateResult<Tree> {
        let v: Value = serde_json::from_str(json).map_err(|e| format!("tree json: {e}"))?;
        let mut nodes = BTreeMap::new();
        for (key, n) in v["nodes"].as_object().ok_or("tree json: no nodes")? {
            let aria = &n["aria"];
            nodes.insert(
                key.clone(),
                TreeNode {
                    key: key.clone(),
                    id: text(&n["accesskit_id"]).unwrap_or_default(),
                    role: text(&aria["role"]).unwrap_or_default(),
                    label: text(&aria["label"]),
                    description: text(&aria["description"]),
                    value: text(&aria["value"]),
                    actions: aria["on_action"]
                        .as_array()
                        .map(|a| a.iter().filter_map(text).collect())
                        .unwrap_or_default(),
                    children: n["children"]
                        .as_array()
                        .map(|a| a.iter().filter_map(text).collect())
                        .unwrap_or_default(),
                },
            );
        }
        Ok(Tree {
            root: text(&v["root"]),
            focus: text(&v["gpui_focus"]),
            nodes,
            frame_number: v["frame"]["frame_number"].as_u64().unwrap_or(0),
            tab_stop_count: v["frame"]["tab_stop_count"].as_u64().unwrap_or(0),
        })
    }

    /// The nodes in reading order (depth first from the root), each once.
    pub fn preorder(&self) -> Vec<&TreeNode> {
        let mut out = Vec::new();
        let mut seen = BTreeSet::new();
        let mut stack: Vec<&str> = self.root.iter().map(String::as_str).collect();
        while let Some(key) = stack.pop() {
            if !seen.insert(key) {
                continue;
            }
            let Some(node) = self.nodes.get(key) else {
                continue;
            };
            out.push(node);
            for child in node.children.iter().rev() {
                stack.push(child);
            }
        }
        out
    }

    /// The nodes with this role and this exact name.
    pub fn find(&self, role: &str, label: &str) -> Vec<&TreeNode> {
        self.preorder()
            .into_iter()
            .filter(|n| n.role == role && n.label.as_deref() == Some(label))
            .collect()
    }

    /// The one node with this role and name, or why not.
    pub fn one(&self, role: &str, label: &str) -> GateResult<&TreeNode> {
        match self.find(role, label).as_slice() {
            [one] => Ok(one),
            [] => Err(format!("no {role} named {label:?} in the tree")),
            many => Err(format!("{} nodes are {role} {label:?}", many.len())),
        }
    }

    /// The focused node, when the focus has one.
    pub fn focused(&self) -> Option<&TreeNode> {
        self.focus.as_ref().and_then(|k| self.nodes.get(k))
    }

    /// Every interactive node with no name, as `role (id)` lines.
    pub fn unnamed_controls(&self) -> Vec<String> {
        self.preorder()
            .into_iter()
            .filter(|n| Some(&n.key) != self.root.as_ref() && n.interactive() && !n.named())
            .map(|n| format!("{} ({})", n.role, n.id))
            .collect()
    }

    /// Every node reachable from the root, by AccessKit id: (role, name).
    pub fn names(&self) -> BTreeMap<String, (String, Option<String>)> {
        self.preorder()
            .into_iter()
            .map(|n| (n.id.clone(), (n.role.clone(), n.label.clone())))
            .collect()
    }
}

/// What moved between two frames' trees: a node gone, a node new, or a node renamed (names are stable; live data
/// goes in the description or the value).
pub fn name_changes(before: &Tree, after: &Tree) -> Vec<String> {
    let (a, b) = (before.names(), after.names());
    let mut out = Vec::new();
    for (id, (role, label)) in &a {
        match b.get(id) {
            None => out.push(format!("gone: {role} {label:?} ({id})")),
            Some((r, l)) if r != role || l != label => {
                out.push(format!("renamed: {role} {label:?} -> {r} {l:?} ({id})"))
            }
            Some(_) => {}
        }
    }
    for (id, (role, label)) in &b {
        if !a.contains_key(id) {
            out.push(format!("new: {role} {label:?} ({id})"));
        }
    }
    out
}

// ------------------------------------------------------------------------------------------------ the window

/// Where one Tab landed.
#[derive(Clone, Debug, PartialEq)]
pub struct Stop {
    /// Whether GPUI holds a focus at all after the Tab.
    pub focused: bool,
    /// The node holding it (None: a focus with no node, which a screen reader announces as the whole window).
    pub node: Option<TreeNode>,
}

static FORCE_A11Y: Once = Once::new();

/// gpui-fast's headless app with the shipped text system and the Metal renderer, the tree switched on.
pub struct Headless {
    cx: HeadlessAppContext,
}

impl Headless {
    /// A headless app with the kit initialized (gpui-kit's theme, as `vulpine_gpui_components::init`): `with_init` with the
    /// kit's setup. Under `kit` only: the kit's own tests take this crate without it (one copy of the kit in a unit
    /// test) and set up their copy through [`Headless::with_init`].
    #[cfg(feature = "kit")]
    pub fn new() -> Self {
        let gate = Self::with_init(vulpine_gpui_components::init);
        // A still draws a menu or a card whole, not at the first frame of its enter; a gate that films a fade turns
        // this off (`presence::land_at_once(false)`) and holds the clock.
        vulpine_gpui_components::presence::land_at_once(true);
        gate
    }

    /// A headless app set up by `init` (a kit's `init`: its theme, its key bindings), before any window opens.
    #[expect(clippy::disallowed_methods, reason = "set once, before any app")]
    pub fn with_init(init: impl FnOnce(&mut App)) -> Self {
        FORCE_A11Y.call_once(|| {
            // SAFETY: set once, before this process's first headless app exists, to the value gpui-fast reads once (a
            // OnceLock in `fast::a11y::forced_by_env`); every gate app is made here, so no thread reads env meanwhile.
            unsafe { std::env::set_var("GPUI_A11Y_ACTIVE", "1") };
        });
        let text = Arc::new(gpui_apple::AppleTextSystem::new());
        let mut cx = HeadlessAppContext::with_platform(text, Arc::new(()), || {
            gpui_platform::current_headless_renderer()
        });
        cx.update(init);
        Headless { cx }
    }

    /// Opens a `width` x `height` window titled `title` (the tree's root names it) that never reaches the screen.
    pub fn open<V: Render + 'static>(
        &mut self,
        title: &str,
        width: f32,
        height: f32,
        build_root: impl FnOnce(&mut Window, &mut App) -> Entity<V>,
    ) -> GateResult<WindowHandle<V>> {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(0.0), px(0.0)),
                size: size(px(width), px(height)),
            })),
            titlebar: Some(TitlebarOptions {
                title: Some(title.to_string().into()),
                ..Default::default()
            }),
            focus: false,
            show: false,
            ..Default::default()
        };
        let handle = self
            .cx
            .app
            .borrow_mut()
            .open_window(options, build_root)
            .map_err(|e| format!("open_window: {e}"))?;
        self.draw(handle.into())?;
        Ok(handle)
    }

    /// The app, for a test's own updates.
    pub fn app(&mut self) -> &mut HeadlessAppContext {
        &mut self.cx
    }

    /// Runs what is pending, then draws a frame (the tree is rebuilt with it).
    pub fn draw(&mut self, window: AnyWindowHandle) -> GateResult<()> {
        self.cx.run_until_parked();
        self.cx
            .update_window(window, |_, window, cx| window.draw(cx).clear(cx))
            .map_err(|e| format!("draw: {e}"))?;
        self.cx.run_until_parked();
        Ok(())
    }

    /// The last frame's pixels, rendered by Metal (device pixels: the test window's scale is 2).
    pub fn capture(&mut self, window: AnyWindowHandle) -> GateResult<RgbaImage> {
        self.cx
            .capture_screenshot(window)
            .map_err(|e| format!("capture: {e}"))
    }

    /// The tree the last frame sent.
    pub fn tree(&mut self, window: AnyWindowHandle) -> GateResult<Tree> {
        let json = self
            .cx
            .update_window(window, |_, window, _| window.debug_a11y_tree_json())
            .map_err(|e| format!("tree: {e}"))?
            .ok_or("tree: the window has built no accessibility tree (GPUI_A11Y_ACTIVE)")?;
        Tree::parse(&json)
    }
}

#[cfg(feature = "kit")]
impl Default for Headless {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_policy_is_check_unless_asked_and_ci_never_writes() {
        let check = BaselinePolicy::Check {
            tolerance: Tolerance::GATE,
        };
        assert_eq!(BaselinePolicy::choose(None, None), Ok(check));
        assert_eq!(BaselinePolicy::choose(Some("check"), Some("1")), Ok(check));
        assert_eq!(
            BaselinePolicy::choose(Some("update"), None),
            Ok(BaselinePolicy::Update)
        );
        assert_eq!(
            BaselinePolicy::choose(Some("ignore"), Some("false")),
            Ok(BaselinePolicy::Ignore)
        );
        assert!(BaselinePolicy::choose(Some("update"), Some("true")).is_err());
        assert!(BaselinePolicy::choose(Some("ignore"), Some("1")).is_err());
        assert!(BaselinePolicy::choose(Some("bless"), None).is_err());
    }

    fn solid(w: u32, h: u32, c: [u8; 4]) -> RgbaImage {
        RgbaImage::from_pixel(w, h, image::Rgba(c))
    }

    #[test]
    fn bands_cover_the_capture_top_to_bottom() {
        let mut tall = solid(4, 10, [0, 0, 0, 255]);
        tall.put_pixel(0, 9, image::Rgba([9, 9, 9, 255]));
        let b = bands(&tall, 4);
        assert_eq!(b.iter().map(|i| i.height()).collect::<Vec<_>>(), [4, 4, 2]);
        assert_eq!(b[2].get_pixel(0, 1).0[0], 9);
    }

    #[test]
    fn the_compare_counts_moved_pixels_and_refuses_another_size() {
        let a = solid(10, 10, [10, 10, 10, 255]);
        let mut b = a.clone();
        b.put_pixel(3, 4, image::Rgba([10, 30, 10, 255]));
        b.put_pixel(5, 6, image::Rgba([14, 10, 10, 255]));
        let c = compare(&b, &a, 8).unwrap();
        assert_eq!(c.differing, 1);
        assert_eq!(c.max_delta, 20);
        assert_eq!(c.bbox, Some((3, 4, 3, 4)));
        assert!(!c.within(Tolerance::EXACT));
        assert!(c.within(Tolerance {
            per_channel: 8,
            max_ratio: 0.01
        }));
        assert!(compare(&a, &solid(10, 11, [0, 0, 0, 255]), 0).is_err());
    }

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("native-gate-unit-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn a_check_with_no_set_fails_and_writes_nothing() {
        let dir = scratch("noset");
        let set = dir.join("baselines");
        let mut run = BaselineSet::open(
            &set,
            dir.join("out"),
            "unit",
            BaselinePolicy::Check {
                tolerance: Tolerance::GATE,
            },
        )
        .unwrap();
        let err = run
            .apply("idle@1280", &solid(4, 4, [1, 2, 3, 255]))
            .unwrap_err();
        assert!(err.contains("no baseline set"), "{err}");
        assert!(!set.exists(), "a check wrote a baseline");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn update_then_check_matches_and_a_hand_edit_is_refused() {
        let dir = scratch("roundtrip");
        let set = dir.join("baselines");
        let shot = solid(6, 6, [40, 50, 60, 255]);
        let mut bless =
            BaselineSet::open(&set, dir.join("out"), "unit", BaselinePolicy::Update).unwrap();
        assert!(matches!(
            bless.apply("idle@1280", &shot),
            Ok(Outcome::Written { .. })
        ));
        bless.finish().unwrap();

        let check = BaselinePolicy::Check {
            tolerance: Tolerance::GATE,
        };
        let mut run = BaselineSet::open(&set, dir.join("out"), "unit", check).unwrap();
        assert!(matches!(
            run.apply("idle@1280", &shot),
            Ok(Outcome::Matched(_))
        ));
        run.finish().unwrap();

        // A state the run never drew is a failure at finish.
        let run = BaselineSet::open(&set, dir.join("out"), "unit", check).unwrap();
        assert!(run.finish().unwrap_err().contains("never drew"));

        // A changed capture fails with the diff written beside it.
        let mut moved = shot.clone();
        for x in 0..6 {
            moved.put_pixel(x, 0, image::Rgba([200, 50, 60, 255]));
        }
        let mut run = BaselineSet::open(&set, dir.join("out"), "unit", check).unwrap();
        let err = run.apply("idle@1280", &moved).unwrap_err();
        assert!(err.contains("6 pixels differ"), "{err}");
        assert!(dir.join("out/idle@1280.diff.png").exists());

        // A baseline edited by hand no longer matches its manifest.
        std::fs::write(
            set.join("idle@1280.png"),
            encode_png(&solid(6, 6, [0, 0, 0, 255])).unwrap(),
        )
        .unwrap();
        let mut run = BaselineSet::open(&set, dir.join("out"), "unit", check).unwrap();
        assert!(run
            .apply("idle@1280", &shot)
            .unwrap_err()
            .contains("changed since the bless"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    const DUMP: &str = r#"{
      "root": "a", "gpui_focus": "c", "active_descendant_focus": null,
      "frame": {"frame_number": 3, "tab_stop_count": 2, "node_count": 4},
      "nodes": {
        "a": {"accesskit_id": "1", "children": ["b", "d"], "aria": {"role": "Window", "label": "w"}},
        "b": {"accesskit_id": "20", "children": ["c"], "aria": {"role": "Toolbar", "label": "Actions"}},
        "c": {"accesskit_id": "30", "aria": {"role": "Button", "label": "Reset", "on_action": ["Click", "Focus"]}},
        "d": {"accesskit_id": "40", "aria": {"role": "Button", "on_action": ["Click"]}}
      }
    }"#;

    #[test]
    fn the_tree_reads_in_reading_order_and_names_its_unnamed_controls() {
        let t = Tree::parse(DUMP).unwrap();
        let order: Vec<&str> = t.preorder().iter().map(|n| n.key.as_str()).collect();
        assert_eq!(order, ["a", "b", "c", "d"]);
        assert_eq!(t.focused().unwrap().label.as_deref(), Some("Reset"));
        assert_eq!(t.one("Button", "Reset").unwrap().id, "30");
        assert!(t.one("Button", "Add").is_err());
        assert_eq!(t.unnamed_controls(), ["Button (40)"]);
        assert_eq!(t.tab_stop_count, 2);
    }

    #[test]
    fn a_renamed_node_is_a_change_and_a_new_description_is_not() {
        let a = Tree::parse(DUMP).unwrap();
        let mut b = a.clone();
        b.nodes.get_mut("c").unwrap().description = Some("3 turns".into());
        assert!(name_changes(&a, &b).is_empty());
        b.nodes.get_mut("c").unwrap().label = Some("Reset 3".into());
        assert_eq!(name_changes(&a, &b).len(), 1);
    }
}
