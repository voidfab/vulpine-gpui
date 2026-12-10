//! A process panel's manifest, `panel.json` in its folder (std plus serde_json): what the host lists before the
//! process runs (its panels, the statuses and the pictures they show) and how to start it. Strict where pi-gpui's
//! `parse_manifest` is strict (a protocol number that does not match, an empty `run`) and stricter about
//! `contributes`: a key this host does not know is refused, so a panel never silently loses a part of itself.

use std::path::Path;

use serde_json::{Map, Value};

use super::permissions::{Limits, Permissions};
use crate::manifest::{is_feed_name, is_id, word_problem};
use crate::{MAX_LABEL, MAX_LINE};

/// The protocol this host speaks. A manifest written for another is not loaded; the number moves only when a message
/// changes incompatibly (a new message, or a new field, never moves it: unknown ones are ignored).
pub const PROTOCOL: u32 = 1;
/// The file a process panel's folder holds.
pub const MANIFEST_FILE: &str = "panel.json";
/// The contributions protocol 1 knows.
pub const CONTRIBUTES: [&str; 3] = ["panels", "status", "views"];
/// The most characters a process's name, a status's label or a picture's title may have.
pub const MAX_NAME: usize = 48;
/// A picture's declared size, points, each side.
pub const VIEW_SIDES: std::ops::RangeInclusive<u32> = 16..=2048;
/// An id of a status or a picture: at most this many characters.
const MAX_PART_ID: usize = 32;

/// A program that draws panels: started on the first open of one of them, spoken to in JSON lines.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProcessManifest {
    /// The folder's name (a panel id: lower case words joined by single hyphens).
    pub id: String,
    /// What the host calls it in a notice ("Clock stopped with an error").
    pub name: String,
    pub protocol: u32,
    /// The program and its arguments; `./x` is relative to the folder, anything else is found as the system finds it.
    pub run: Vec<String>,
    pub contributes: Contributes,
    /// What it asks of the sandbox beyond its own folder (none by default).
    pub permissions: Permissions,
    /// Its memory and CPU limits (the defaults when it names none).
    pub limits: Limits,
}

/// What the host shows before the process starts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Contributes {
    /// The pages, at least one; the first is where a status or a picture that names none goes.
    pub panels: Vec<PanelSpec>,
    pub status: Vec<StatusSpec>,
    pub views: Vec<ViewSpec>,
}

/// One page of the host's sidebar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PanelSpec {
    /// The process's id, or it and more words (`clock`, `clock-world`).
    pub id: String,
    /// The sidebar's word (at most [`MAX_LABEL`]).
    pub label: String,
    /// The header's line (at most [`MAX_LINE`]).
    pub line: String,
    /// The host's feeds it is sent while it is open (the host decides which names it admits).
    pub feeds: Vec<String>,
}

/// A status line a panel shows: its label from the start, its words from the process.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatusSpec {
    pub id: String,
    pub label: String,
    /// The panel that shows it.
    pub panel: String,
}

/// A picture a panel shows: the process sends its frames.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ViewSpec {
    pub id: String,
    pub title: String,
    /// Its size in points (the frame is drawn into it, keeping its own aspect).
    pub width: u32,
    pub height: u32,
    pub panel: String,
}

impl ProcessManifest {
    /// `text` read as a manifest, or every rule it breaks, in words.
    pub fn parse(text: &str) -> Result<ProcessManifest, Vec<String>> {
        let value: Value =
            serde_json::from_str(text).map_err(|e| vec![format!("{MANIFEST_FILE}: {e}")])?;
        let Some(top) = value.as_object() else {
            return Err(vec![format!("{MANIFEST_FILE}: a JSON object")]);
        };
        // The protocol first: a manifest for another protocol is not read further (its other rules may differ).
        let protocol = top.get("protocol").and_then(Value::as_u64);
        if protocol != Some(u64::from(PROTOCOL)) {
            return Err(vec![format!(
                "written for panel protocol {}, but this host speaks protocol {PROTOCOL}",
                protocol.map_or_else(|| "?".to_string(), |p| p.to_string())
            )]);
        }
        let mut out = Vec::new();
        let id = text_of(top, "id");
        if !is_id(&id) {
            out.push(format!(
                "id {id:?}: lower case words joined by single hyphens, starting with a letter, at most 32 characters"
            ));
        }
        let name = text_of(top, "name");
        out.extend(word_problem("name", &name, MAX_NAME));
        let run: Vec<String> = top
            .get("run")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|part| part.as_str().map(str::to_string))
            .collect();
        if run.first().is_none_or(|program| program.trim().is_empty()) {
            out.push("run: the program to start and its arguments, a list of words".into());
        }
        for word in &run {
            if Path::new(word)
                .components()
                .any(|c| c == std::path::Component::ParentDir)
            {
                out.push(format!("run: {word:?} leaves the panel folder"));
            }
        }
        let contributes = contributes(top.get("contributes"), &id, &mut out);
        let permissions = Permissions::parse(top.get("permissions"), &mut out);
        let limits = Limits::parse(top.get("limits"), &mut out);
        if out.is_empty() {
            Ok(ProcessManifest {
                id,
                name,
                protocol: PROTOCOL,
                run,
                contributes,
                permissions,
                limits,
            })
        } else {
            Err(out)
        }
    }

    /// The manifest in `dir`, whose name must be its id.
    pub fn read(dir: &Path) -> Result<ProcessManifest, Vec<String>> {
        let text = std::fs::read_to_string(dir.join(MANIFEST_FILE))
            .map_err(|e| vec![format!("{MANIFEST_FILE}: {e}")])?;
        let manifest = ProcessManifest::parse(&text)?;
        let folder = dir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if folder != manifest.id {
            return Err(vec![format!(
                "the folder {folder:?} holds the process {:?}: name the folder by its id",
                manifest.id
            )]);
        }
        Ok(manifest)
    }

    /// The panel `id`.
    pub fn panel(&self, id: &str) -> Option<&PanelSpec> {
        self.contributes.panels.iter().find(|p| p.id == id)
    }

    /// The statuses panel `id` shows, in the manifest's order.
    pub fn status_of<'a>(&'a self, id: &'a str) -> impl Iterator<Item = &'a StatusSpec> + 'a {
        self.contributes
            .status
            .iter()
            .filter(move |s| s.panel == id)
    }

    /// The pictures panel `id` shows, in the manifest's order.
    pub fn views_of<'a>(&'a self, id: &'a str) -> impl Iterator<Item = &'a ViewSpec> + 'a {
        self.contributes.views.iter().filter(move |v| v.panel == id)
    }

    /// The first panel's id: where a status, a picture or a table that names none goes.
    pub fn first_panel(&self) -> &str {
        self.contributes
            .panels
            .first()
            .map_or("", |p| p.id.as_str())
    }
}

/// A process panel folder found under a root.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub dir: std::path::PathBuf,
    pub manifest: ProcessManifest,
}

/// Every folder under `root` that holds a [`MANIFEST_FILE`], in name order, and every rule a folder breaks (prefixed
/// with its name). A folder whose name starts with `_` or `.` is skipped (a template, a draft); a folder without the
/// file is not a process panel and is left alone (a compiled panel's folder, notes). A missing root holds none.
pub fn discover(root: &Path) -> (Vec<Found>, Vec<String>) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return (Vec::new(), Vec::new());
    };
    let mut dirs: Vec<std::path::PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.join(MANIFEST_FILE).is_file())
        .filter(|p| {
            p.file_name()
                .is_some_and(|n| !n.to_string_lossy().starts_with(['_', '.']))
        })
        .collect();
    dirs.sort();
    let mut found = Vec::new();
    let mut problems = Vec::new();
    for dir in dirs {
        let name = dir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        match ProcessManifest::read(&dir) {
            Ok(manifest) => found.push(Found { dir, manifest }),
            Err(found_problems) => {
                problems.extend(found_problems.into_iter().map(|p| format!("{name}: {p}")))
            }
        }
    }
    (found, problems)
}

/// The string at `key`, or empty.
fn text_of(object: &Map<String, Value>, key: &str) -> String {
    object
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// Whether `id` names a status or a picture: lower case letters, digits, `_`, `-` and `.`, at most 32.
fn is_part_id(id: &str) -> bool {
    id.len() <= MAX_PART_ID && is_feed_name(id)
}

/// The objects of the array at `key` of `contributes` (a missing key: none; anything else: a problem).
fn entries<'a>(
    contributes: &'a Map<String, Value>,
    key: &str,
    out: &mut Vec<String>,
) -> Vec<&'a Map<String, Value>> {
    match contributes.get(key) {
        None => Vec::new(),
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(|item| {
                let object = item.as_object();
                if object.is_none() {
                    out.push(format!("contributes.{key}: each entry is an object"));
                }
                object
            })
            .collect(),
        Some(_) => {
            out.push(format!("contributes.{key}: a list"));
            Vec::new()
        }
    }
}

/// The panel an entry names (`panel`), or the first; a name no panel has is a problem.
fn panel_of(
    entry: &Map<String, Value>,
    what: &str,
    panels: &[PanelSpec],
    out: &mut Vec<String>,
) -> String {
    let first = panels.first().map_or("", |p| p.id.as_str());
    match entry.get("panel").and_then(Value::as_str) {
        None => first.to_string(),
        Some(named) if panels.iter().any(|p| p.id == named) => named.to_string(),
        Some(named) => {
            out.push(format!("{what}: no panel {named:?} in contributes.panels"));
            first.to_string()
        }
    }
}

/// The `contributes` object read, its problems added to `out`.
fn contributes(value: Option<&Value>, id: &str, out: &mut Vec<String>) -> Contributes {
    let Some(contributes) = value.and_then(Value::as_object) else {
        out.push("contributes: an object with at least one panel".into());
        return Contributes::default();
    };
    for key in contributes.keys() {
        if !CONTRIBUTES.contains(&key.as_str()) {
            out.push(format!(
                "contributes.{key}: not a contribution this host knows ({})",
                CONTRIBUTES.join(", ")
            ));
        }
    }
    let mut panels: Vec<PanelSpec> = Vec::new();
    for entry in entries(contributes, "panels", out) {
        let pid = text_of(entry, "id");
        let what = format!("panel {pid:?}");
        if !is_id(&pid) {
            out.push(format!("{what}: lower case words joined by single hyphens"));
        } else if is_id(id) && pid != id && !pid.starts_with(&format!("{id}-")) {
            out.push(format!("{what}: its id starts with the process's ({id:?})"));
        }
        if panels.iter().any(|p| p.id == pid) {
            out.push(format!("{what} is listed twice"));
        }
        let label = text_of(entry, "label");
        let line = text_of(entry, "line");
        out.extend(word_problem("label", &label, MAX_LABEL).map(|p| format!("{what}: {p}")));
        out.extend(word_problem("line", &line, MAX_LINE).map(|p| format!("{what}: {p}")));
        let mut feeds: Vec<String> = Vec::new();
        for feed in entry
            .get("feeds")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let name = feed.as_str().unwrap_or_default().to_string();
            if !is_feed_name(&name) {
                out.push(format!(
                    "{what}: feed {name:?}: lower case letters, digits, '_', '-' and '.'"
                ));
            } else if feeds.contains(&name) {
                out.push(format!("{what}: feed {name:?} is listed twice"));
            } else {
                feeds.push(name);
            }
        }
        panels.push(PanelSpec {
            id: pid,
            label,
            line,
            feeds,
        });
    }
    if panels.is_empty() {
        out.push("contributes.panels: at least one panel".into());
    }
    let mut status: Vec<StatusSpec> = Vec::new();
    for entry in entries(contributes, "status", out) {
        let sid = text_of(entry, "id");
        let what = format!("status {sid:?}");
        if !is_part_id(&sid) {
            out.push(format!(
                "{what}: lower case letters, digits, '_', '-' and '.', at most 32"
            ));
        }
        if status.iter().any(|s| s.id == sid) {
            out.push(format!("{what} is listed twice"));
        }
        let label = text_of(entry, "label");
        out.extend(word_problem("label", &label, MAX_LABEL).map(|p| format!("{what}: {p}")));
        let panel = panel_of(entry, &what, &panels, out);
        status.push(StatusSpec {
            id: sid,
            label,
            panel,
        });
    }
    let mut views: Vec<ViewSpec> = Vec::new();
    for entry in entries(contributes, "views", out) {
        let vid = text_of(entry, "id");
        let what = format!("view {vid:?}");
        if !is_part_id(&vid) {
            out.push(format!(
                "{what}: lower case letters, digits, '_', '-' and '.', at most 32"
            ));
        }
        if views.iter().any(|v| v.id == vid) {
            out.push(format!("{what} is listed twice"));
        }
        let title = text_of(entry, "title");
        out.extend(word_problem("title", &title, MAX_NAME).map(|p| format!("{what}: {p}")));
        let side = |key: &str, default: u32, out: &mut Vec<String>| {
            let n = entry
                .get(key)
                .map_or(Some(u64::from(default)), Value::as_u64)
                .unwrap_or(0);
            let n = u32::try_from(n).unwrap_or(0);
            if !VIEW_SIDES.contains(&n) {
                out.push(format!(
                    "{what}: {key} {n}: {} to {} points",
                    VIEW_SIDES.start(),
                    VIEW_SIDES.end()
                ));
            }
            n
        };
        let width = side("width", 320, out);
        let height = side("height", 180, out);
        let panel = panel_of(entry, &what, &panels, out);
        views.push(ViewSpec {
            id: vid,
            title,
            width,
            height,
            panel,
        });
    }
    Contributes {
        panels,
        status,
        views,
    }
}

#[cfg(test)]
#[path = "manifest_tests.rs"]
mod tests;
