//! What a process panel shows (std): the manifest's statuses and pictures from the start, the program's words, frames
//! and tables as they arrive, and one notice. Generic over the host's picture type, so the GPUI half keeps textures
//! here and a test keeps plain pictures. When the program exits everything it showed is dropped
//! ([`Shown::on_exit_clear`], returning the pictures for the host to free), and a crash leaves one notice.

use super::wire::{one_line, Out, Row, Tone, MAX_NOTICE, MAX_TABLES};
use super::{ProcessManifest, ViewSpec};

/// Where the program is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RunState {
    /// Not started: it starts when one of its pages opens.
    Idle,
    Running,
    /// It exited cleanly; it starts again when one of its pages opens.
    Stopped,
    /// It exited with an error (the notice says which); it starts again when one of its pages opens.
    Crashed,
    /// It could not be started (the notice says why).
    Unstartable,
}

/// A declared status: its label always, its words while the program sets them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatusLine {
    pub id: String,
    pub label: String,
    pub panel: String,
    pub text: Option<String>,
    pub tone: Tone,
    pub busy: bool,
}

/// A table the program sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tabular {
    pub id: String,
    pub panel: String,
    pub title: String,
    pub rows: Vec<Row>,
}

/// The panel's one notice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub text: String,
    pub tone: Tone,
}

/// A declared picture and its last frame.
pub struct View<P> {
    pub spec: ViewSpec,
    pub frame: Option<P>,
}

/// A process's panels as they stand.
pub struct Shown<P> {
    name: String,
    first_panel: String,
    pub run: RunState,
    statuses: Vec<StatusLine>,
    views: Vec<View<P>>,
    tables: Vec<Tabular>,
    notice: Option<Notice>,
}

/// What a page says while its program has not started, has stopped or could not start.
pub const STARTS_ON_OPEN: &str = "It starts when this page opens.";
/// A status with no words from the program yet.
pub const WAITING: &str = "waiting";
/// A picture with no frame yet.
pub const NO_PICTURE: &str = "No picture yet.";

impl<P> Shown<P> {
    /// The manifest's statuses and pictures, nothing from a program yet.
    pub fn new(manifest: &ProcessManifest) -> Shown<P> {
        Shown {
            name: manifest.name.clone(),
            first_panel: manifest.first_panel().to_string(),
            run: RunState::Idle,
            statuses: manifest
                .contributes
                .status
                .iter()
                .map(|s| StatusLine {
                    id: s.id.clone(),
                    label: s.label.clone(),
                    panel: s.panel.clone(),
                    text: None,
                    tone: Tone::Plain,
                    busy: false,
                })
                .collect(),
            views: manifest
                .contributes
                .views
                .iter()
                .map(|spec| View {
                    spec: spec.clone(),
                    frame: None,
                })
                .collect(),
            tables: Vec::new(),
            notice: None,
        }
    }

    /// The program started: an old notice goes.
    pub fn started(&mut self) {
        self.run = RunState::Running;
        self.notice = None;
    }

    /// The program could not start: why, as the notice.
    pub fn could_not_start(&mut self, why: &str) {
        self.run = RunState::Unstartable;
        self.notice = Some(Notice {
            text: one_line(&format!("{} could not start: {why}", self.name), MAX_NOTICE),
            tone: Tone::Bad,
        });
    }

    /// The host's own notice (a limit the program went over, a restart to come), in place of any other.
    pub fn note(&mut self, text: &str, tone: Tone) {
        self.notice = Some(Notice {
            text: one_line(text, MAX_NOTICE),
            tone,
        });
    }

    /// One message applied; whether anything shown changed (a log line or an unknown method changes nothing).
    pub fn apply(&mut self, out: Out) -> bool {
        match out {
            Out::Status {
                id,
                text,
                tone,
                busy,
            } => match self.statuses.iter_mut().find(|s| s.id == id) {
                Some(line) => {
                    let next = (Some(text), tone, busy);
                    let changed = (line.text.as_ref(), line.tone, line.busy)
                        != (next.0.as_ref(), next.1, next.2);
                    (line.text, line.tone, line.busy) = next;
                    changed
                }
                // Only a declared status: the host listed it before the program ran.
                None => false,
            },
            Out::StatusClear { id } => self
                .statuses
                .iter_mut()
                .find(|s| s.id == id)
                .is_some_and(|line| line.text.take().is_some()),
            Out::Notify { message, tone } => {
                let next = Some(Notice {
                    text: message,
                    tone,
                });
                let changed = self.notice != next;
                self.notice = next;
                changed
            }
            Out::Rows {
                id,
                panel,
                title,
                rows,
            } => {
                let panel = panel.unwrap_or_else(|| self.first_panel.clone());
                let table = Tabular {
                    id,
                    panel,
                    title,
                    rows,
                };
                let full = self.tables.len() >= MAX_TABLES;
                match self.tables.iter_mut().find(|t| t.id == table.id) {
                    Some(old) if *old == table => false,
                    Some(old) => {
                        *old = table;
                        true
                    }
                    None if !full => {
                        self.tables.push(table);
                        true
                    }
                    None => false,
                }
            }
            // The reader decodes frames ([`Shown::set_frame`]); a log line is the host's.
            Out::Frame { .. } | Out::Log { .. } | Out::Unknown(_) => false,
        }
    }

    /// A decoded frame for view `view_id`: `Ok` with the frame it replaced (the host frees it), or `Err` with the
    /// frame itself when no declared view has that id (never shown, so nothing to free).
    pub fn set_frame(&mut self, view_id: &str, frame: P) -> Result<Option<P>, P> {
        match self.views.iter_mut().find(|v| v.spec.id == view_id) {
            Some(view) => Ok(view.frame.replace(frame)),
            None => Err(frame),
        }
    }

    /// The program exited: everything it showed goes (the frames are returned for the host to free), and a crash
    /// becomes one notice with stderr's last line.
    pub fn on_exit_clear(&mut self, success: bool, code: Option<i32>, stderr_tail: &str) -> Vec<P> {
        for line in &mut self.statuses {
            line.text = None;
            line.tone = Tone::Plain;
            line.busy = false;
        }
        self.tables.clear();
        let frames = self
            .views
            .iter_mut()
            .filter_map(|v| v.frame.take())
            .collect();
        if success {
            self.run = RunState::Stopped;
            self.notice = None;
        } else {
            self.run = RunState::Crashed;
            let last = stderr_tail
                .lines()
                .rev()
                .find(|l| !l.trim().is_empty())
                .unwrap_or_default();
            let how = code.map_or_else(|| "it was stopped".to_string(), |c| format!("exit {c}"));
            let text = if last.is_empty() {
                format!("{} stopped with an error ({how}).", self.name)
            } else {
                format!(
                    "{} stopped with an error ({how}): {}",
                    self.name,
                    last.trim()
                )
            };
            self.notice = Some(Notice {
                text: one_line(&text, MAX_NOTICE),
                tone: Tone::Bad,
            });
        }
        frames
    }

    /// Panel `panel`'s statuses, in the manifest's order.
    pub fn statuses<'a>(&'a self, panel: &'a str) -> impl Iterator<Item = &'a StatusLine> + 'a {
        self.statuses.iter().filter(move |s| s.panel == panel)
    }

    /// Panel `panel`'s pictures, in the manifest's order.
    pub fn views<'a>(&'a self, panel: &'a str) -> impl Iterator<Item = &'a View<P>> + 'a {
        self.views.iter().filter(move |v| v.spec.panel == panel)
    }

    /// Panel `panel`'s tables, in the order they first came.
    pub fn tables<'a>(&'a self, panel: &'a str) -> impl Iterator<Item = &'a Tabular> + 'a {
        self.tables.iter().filter(move |t| t.panel == panel)
    }

    pub fn notice(&self) -> Option<&Notice> {
        self.notice.as_ref()
    }

    /// The line under a page about its program.
    pub fn run_line(&self) -> String {
        match self.run {
            RunState::Idle => format!("{} runs as its own program. {STARTS_ON_OPEN}", self.name),
            RunState::Running => format!("{} runs as its own program.", self.name),
            RunState::Stopped => format!("{} stopped. {STARTS_ON_OPEN}", self.name),
            RunState::Crashed | RunState::Unstartable => {
                STARTS_ON_OPEN.replace("starts", "starts again")
            }
        }
    }

    /// Every word panel `panel` draws, in reading order (the host's tests and copy rules read it).
    pub fn words(&self, panel: &str) -> Vec<String> {
        let mut out = Vec::new();
        for line in self.statuses(panel) {
            out.push(line.label.clone());
            out.push(line.text.clone().unwrap_or_else(|| WAITING.into()));
        }
        for view in self.views(panel) {
            out.push(view.spec.title.clone());
            if view.frame.is_none() {
                out.push(NO_PICTURE.into());
            }
        }
        for table in self.tables(panel) {
            if !table.title.is_empty() {
                out.push(table.title.clone());
            }
            for row in &table.rows {
                out.push(row.label.clone());
                if !row.value.is_empty() {
                    out.push(row.value.clone());
                }
            }
        }
        if let Some(notice) = &self.notice {
            out.push(notice.text.clone());
        }
        out.push(self.run_line());
        out
    }
}

#[cfg(test)]
#[path = "shown_tests.rs"]
mod tests;
