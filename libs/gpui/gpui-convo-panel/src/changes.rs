//! A session's Changes list, built from the model's edit and write tool results (the idea after pido's, MIT, re-derived
//! from its description; no line of it copied): an edit's unified patch is cut into hunks, a write is one all-added
//! hunk, and every file the model touched is one row, the newest first, with its added and removed counts. Plain data
//! and no toolkit: the view ([`crate::changes_view`]) draws the rows and a unified or split diff from it, and a host
//! with another toolkit reads the same list.
//!
//! Parsing is one pass over the patch's lines (linear in its size); nothing here runs at rest.

/// What one line of a hunk is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DiffKind {
    /// Unchanged: on both sides.
    Context,
    /// Only in the new file.
    Added,
    /// Only in the old file.
    Removed,
}

/// One line of a hunk: its kind, its number in the old file and in the new one (none on the side it is absent
/// from), and its text without the leading mark.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffLine {
    pub kind: DiffKind,
    pub old: Option<u32>,
    pub new: Option<u32>,
    pub text: String,
}

/// One hunk: where it starts and how long it is on each side, and its lines.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hunk {
    pub old_start: u32,
    pub old_len: u32,
    pub new_start: u32,
    pub new_len: u32,
    pub lines: Vec<DiffLine>,
}

impl Hunk {
    /// The hunk's head as a patch writes it: `@@ -12,3 +12,4 @@`.
    pub fn header(&self) -> String {
        format!(
            "@@ -{},{} +{},{} @@",
            self.old_start, self.old_len, self.new_start, self.new_len
        )
    }

    /// How many lines it adds and removes.
    pub fn stat(&self) -> (usize, usize) {
        self.lines
            .iter()
            .fold((0, 0), |(a, r), line| match line.kind {
                DiffKind::Added => (a + 1, r),
                DiffKind::Removed => (a, r + 1),
                DiffKind::Context => (a, r),
            })
    }
}

/// The first file of a unified patch: its path (the new side's, without git's `b/`; the old side's for a deleted
/// file) and its hunks. `None` when the patch names no file or holds no hunk.
///
/// A hunk ends at the next `@@`, `---` or `+++` line or at a blank line once it holds the lines its head counts (a
/// blank line it still expects is an empty context line whose leading space an editor stripped); `\ No newline at end
/// of file` is skipped; a head whose range ends past `u32::MAX` is refused; `diff --git` and `index` lines before the heads are read past.
pub fn parse_unified(patch: &str) -> Option<(String, Vec<Hunk>)> {
    parse_files(patch).into_iter().next()
}

/// Every file of a unified patch, in order (a patch of several files gives several), each with at least one hunk.
pub fn parse_files(patch: &str) -> Vec<(String, Vec<Hunk>)> {
    let mut files: Vec<(String, Vec<Hunk>)> = Vec::new();
    let mut old_path: Option<String> = None;
    let mut path: Option<String> = None;
    let mut hunks: Vec<Hunk> = Vec::new();
    let mut open: Option<(Hunk, u32, u32)> = None;
    let close = |open: &mut Option<(Hunk, u32, u32)>, hunks: &mut Vec<Hunk>| {
        if let Some((hunk, _, _)) = open.take() {
            hunks.push(hunk);
        }
    };
    let flush =
        |path: &mut Option<String>, hunks: &mut Vec<Hunk>, files: &mut Vec<(String, Vec<Hunk>)>| {
            if let Some(p) = path.take()
                && !hunks.is_empty()
            {
                files.push((p, std::mem::take(hunks)));
            }
            hunks.clear();
        };
    for line in patch.lines() {
        // A hunk that still expects lines reads a `--- ` or `+++ ` line as a removed or added line (a removed
        // `-- comment`); a hunk that has all its lines ends at it.
        let expecting = open.as_ref().is_some_and(|(hunk, old, new)| {
            u64::from(*old) < u64::from(hunk.old_start) + u64::from(hunk.old_len)
                || u64::from(*new) < u64::from(hunk.new_start) + u64::from(hunk.new_len)
        });
        if !expecting {
            if let Some(rest) = line.strip_prefix("--- ") {
                close(&mut open, &mut hunks);
                flush(&mut path, &mut hunks, &mut files);
                old_path = side_path(rest, "a/");
                continue;
            }
            if let Some(rest) = line.strip_prefix("+++ ") {
                close(&mut open, &mut hunks);
                path = side_path(rest, "b/").or_else(|| old_path.take());
                continue;
            }
        }
        if line.starts_with("@@") {
            close(&mut open, &mut hunks);
            if path.is_some()
                && let Some(hunk) = hunk_head(line)
            {
                let (old, new) = (hunk.old_start, hunk.new_start);
                open = Some((hunk, old, new));
            }
            continue;
        }
        let Some((hunk, old, new)) = open.as_mut() else {
            continue;
        };
        let (kind, text) = match line.as_bytes().first() {
            // A blank line the hunk still expects is a context line that lost its leading space.
            None if expecting => (DiffKind::Context, ""),
            None => {
                // A blank line ends a hunk that holds all its lines.
                close(&mut open, &mut hunks);
                continue;
            }
            Some(b'\\') => continue,
            Some(b' ') => (DiffKind::Context, &line[1..]),
            Some(b'+') => (DiffKind::Added, &line[1..]),
            Some(b'-') => (DiffKind::Removed, &line[1..]),
            Some(_) => {
                close(&mut open, &mut hunks);
                continue;
            }
        };
        let (o, n) = match kind {
            DiffKind::Context => (Some(*old), Some(*new)),
            DiffKind::Added => (None, Some(*new)),
            DiffKind::Removed => (Some(*old), None),
        };
        if o.is_some() {
            *old = old.saturating_add(1);
        }
        if n.is_some() {
            *new = new.saturating_add(1);
        }
        hunk.lines.push(DiffLine {
            kind,
            old: o,
            new: n,
            text: kept_text(text),
        });
    }
    close(&mut open, &mut hunks);
    flush(&mut path, &mut hunks, &mut files);
    files
}

/// A head's path: the first word after the mark, git's side prefix taken off; `/dev/null` is no path.
fn side_path(rest: &str, prefix: &str) -> Option<String> {
    let word = rest.split('\t').next().unwrap_or(rest).trim();
    if word.is_empty() || word == "/dev/null" {
        return None;
    }
    Some(word.strip_prefix(prefix).unwrap_or(word).to_string())
}

/// `@@ -a[,b] +c[,d] @@ ...`: a hunk with no lines yet; a missing length is 1.
fn hunk_head(line: &str) -> Option<Hunk> {
    let mut words = line.trim_start_matches('@').split_whitespace();
    let old = words.next()?.strip_prefix('-')?;
    let new = words.next()?.strip_prefix('+')?;
    let range = |r: &str| -> Option<(u32, u32)> {
        match r.split_once(',') {
            Some((start, len)) => Some((start.parse().ok()?, len.parse().ok()?)),
            None => Some((r.parse().ok()?, 1)),
        }
    };
    let (old_start, old_len) = range(old)?;
    let (new_start, new_len) = range(new)?;
    // A range whose last line would sit past u32::MAX is no hunk (its numbers could not be counted).
    let ends = |start: u32, len: u32| len == 0 || start.checked_add(len - 1).is_some();
    if !ends(old_start, old_len) || !ends(new_start, new_len) {
        return None;
    }
    Some(Hunk {
        old_start,
        old_len,
        new_start,
        new_len,
        lines: Vec::new(),
    })
}

/// A write of `content`: one all-added hunk, `@@ -0,0 +1,N @@` (none for an empty file). Its head counts every line;
/// it holds at most [`MAX_LINES_PER_FILE`] of them, each cut to [`MAX_LINE_BYTES`] (a generated file stays bounded).
pub fn added_hunks(content: &str) -> Vec<Hunk> {
    let total = content.lines().count();
    let lines: Vec<DiffLine> = content
        .lines()
        .take(MAX_LINES_PER_FILE)
        .enumerate()
        .map(|(n, text)| DiffLine {
            kind: DiffKind::Added,
            old: None,
            new: Some(u32::try_from(n + 1).unwrap_or(u32::MAX)),
            text: kept_text(text),
        })
        .collect();
    if lines.is_empty() {
        return Vec::new();
    }
    vec![Hunk {
        old_start: 0,
        old_len: 0,
        new_start: 1,
        new_len: u32::try_from(total).unwrap_or(u32::MAX),
        lines,
    }]
}

/// The most bytes one line keeps (a minified file's one line stays bounded); the view draws fewer.
pub const MAX_LINE_BYTES: usize = 4_096;

/// `text` cut to [`MAX_LINE_BYTES`] at a character boundary.
fn kept_text(text: &str) -> String {
    if text.len() <= MAX_LINE_BYTES {
        return text.to_string();
    }
    let mut end = MAX_LINE_BYTES;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_string()
}

/// One row of a split view: the old side's line and the new side's (a context line on both; a removed run beside the
/// added run that replaced it, line by line; a side with nothing to show is empty).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SplitRow {
    pub old: Option<DiffLine>,
    pub new: Option<DiffLine>,
}

/// A hunk's lines as split rows: removals paired with the additions after them.
pub fn split_rows(hunk: &Hunk) -> Vec<SplitRow> {
    split_rows_within(hunk, usize::MAX).0
}

/// [`split_rows`] stopped at `max` rows (a draw budget): the rows, and how many of the hunk's lines they hold (only
/// those lines are copied).
pub fn split_rows_within(hunk: &Hunk, max: usize) -> (Vec<SplitRow>, usize) {
    let mut rows = split_rows_upto(hunk, max);
    rows.truncate(max);
    let held = rows
        .iter()
        .map(|row| match (&row.old, &row.new) {
            (Some(old), Some(_)) if old.kind == DiffKind::Context => 1,
            (old, new) => usize::from(old.is_some()) + usize::from(new.is_some()),
        })
        .sum();
    (rows, held)
}

/// The rows until `max` are made (a run of removals or additions is copied only while it can still be drawn).
fn split_rows_upto(hunk: &Hunk, max: usize) -> Vec<SplitRow> {
    let mut rows = Vec::new();
    let mut removed: Vec<DiffLine> = Vec::new();
    let mut added: Vec<DiffLine> = Vec::new();
    let pair =
        |removed: &mut Vec<DiffLine>, added: &mut Vec<DiffLine>, rows: &mut Vec<SplitRow>| {
            let count = removed.len().max(added.len());
            let mut old = removed.drain(..);
            let mut new = added.drain(..);
            for _ in 0..count {
                rows.push(SplitRow {
                    old: old.next(),
                    new: new.next(),
                });
            }
        };
    for line in &hunk.lines {
        // Whether this line makes a row of its own (an addition beside a held removal shares that removal's row).
        let grows = match line.kind {
            DiffKind::Context => true,
            DiffKind::Removed => !added.is_empty() || removed.len() >= added.len(),
            DiffKind::Added => added.len() >= removed.len(),
        };
        if grows && rows.len() + removed.len().max(added.len()) >= max {
            break;
        }
        match line.kind {
            DiffKind::Removed => {
                if !added.is_empty() {
                    pair(&mut removed, &mut added, &mut rows);
                }
                removed.push(line.clone());
            }
            DiffKind::Added => added.push(line.clone()),
            DiffKind::Context => {
                pair(&mut removed, &mut added, &mut rows);
                rows.push(SplitRow {
                    old: Some(line.clone()),
                    new: Some(line.clone()),
                });
            }
        }
    }
    pair(&mut removed, &mut added, &mut rows);
    rows
}

/// What the model did to a file most recently.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ChangeKind {
    /// An edit (a patch).
    Edited,
    /// A write of the whole file.
    Written,
}

/// One file the model changed: its path, every hunk recorded for it (oldest first), the summed counts and how many
/// edits and writes made them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileChange {
    pub path: String,
    pub hunks: Vec<Hunk>,
    pub added: usize,
    pub removed: usize,
    pub edits: usize,
    pub last: ChangeKind,
    /// Lines counted in `added` and `removed` that are no longer kept (an older edit let go, or the end of a hunk past
    /// [`MAX_LINES_PER_FILE`]).
    pub cut: usize,
}

impl FileChange {
    /// The file's name, its last path segment.
    pub fn name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(&self.path)
    }

    /// The folder it is in (`""` at the top).
    pub fn folder(&self) -> &str {
        self.path.rsplit_once('/').map_or("", |(folder, _)| folder)
    }
}

/// The session's Changes list: one row per file, the file changed last first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChangeList {
    files: Vec<FileChange>,
}

/// The most files the list keeps (the oldest go first) and the most lines it keeps for one file: a session that
/// rewrites a generated file over and over stays bounded.
pub const MAX_FILES: usize = 200;
pub const MAX_LINES_PER_FILE: usize = 4_000;

impl ChangeList {
    pub fn new() -> Self {
        ChangeList::default()
    }

    /// Records `hunks` for `path` as an edit: the file's row moves to the top and its counts add up. False when
    /// there was nothing to record.
    pub fn record(&mut self, path: impl Into<String>, hunks: Vec<Hunk>) -> bool {
        self.record_as(path.into(), hunks, ChangeKind::Edited)
    }

    /// Records an edit's unified patch (every file it names). How many files it recorded.
    pub fn record_patch(&mut self, patch: &str) -> usize {
        let mut recorded = 0;
        for (path, hunks) in parse_files(patch) {
            recorded += usize::from(self.record_as(path, hunks, ChangeKind::Edited));
        }
        recorded
    }

    /// Records a write of `content` to `path` (one all-added hunk): the write is the file now, so it replaces what was
    /// kept for it, its counts included.
    pub fn record_write(&mut self, path: impl Into<String>, content: &str) -> bool {
        self.record_as(path.into(), added_hunks(content), ChangeKind::Written)
    }

    fn record_as(&mut self, path: String, hunks: Vec<Hunk>, kind: ChangeKind) -> bool {
        if path.is_empty() || hunks.is_empty() {
            return false;
        }
        let mut file = match self.files.iter().position(|f| f.path == path) {
            Some(at) => self.files.remove(at),
            None => FileChange {
                path,
                hunks: Vec::new(),
                added: 0,
                removed: 0,
                edits: 0,
                last: kind,
                cut: 0,
            },
        };
        if kind == ChangeKind::Written {
            file.hunks.clear();
            (file.added, file.removed, file.cut) = (0, 0, 0);
        }
        for hunk in &hunks {
            let (a, r) = hunk.stat();
            // A write's head counts lines it did not keep.
            let counted = usize::try_from(hunk.new_len).unwrap_or(usize::MAX);
            let (a, cut) = if kind == ChangeKind::Written {
                (counted.max(a), counted.saturating_sub(a))
            } else {
                (a, 0)
            };
            file.added += a;
            file.removed += r;
            file.cut += cut;
        }
        file.hunks.extend(hunks);
        file.edits += 1;
        file.last = kind;
        let mut lines: usize = file.hunks.iter().map(|h| h.lines.len()).sum();
        while lines > MAX_LINES_PER_FILE && file.hunks.len() > 1 {
            let gone = file.hunks.remove(0).lines.len();
            lines -= gone;
            file.cut += gone;
        }
        if lines > MAX_LINES_PER_FILE
            && let Some(only) = file.hunks.first_mut()
        {
            // One hunk over the cap (a patch's): its end is let go.
            file.cut += lines - MAX_LINES_PER_FILE;
            only.lines.truncate(MAX_LINES_PER_FILE);
        }
        self.files.insert(0, file);
        self.files.truncate(MAX_FILES);
        true
    }

    /// The rows, the file changed last first.
    pub fn files(&self) -> &[FileChange] {
        &self.files
    }

    /// The row for `path`.
    pub fn file(&self, path: &str) -> Option<&FileChange> {
        self.files.iter().find(|f| f.path == path)
    }

    /// Lines added and removed across every file.
    pub fn stat(&self) -> (usize, usize) {
        self.files
            .iter()
            .fold((0, 0), |(a, r), f| (a + f.added, r + f.removed))
    }

    pub fn len(&self) -> usize {
        self.files.len()
    }

    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    /// Empties the list (a new session).
    pub fn clear(&mut self) -> bool {
        let had = !self.files.is_empty();
        self.files.clear();
        had
    }
}
