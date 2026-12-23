//! A scene as data: named cues on [`crate::flow`]'s choreography, loaded from a few lines of text, read at any time
//! as a pure function, and a playhead that fires each cue once going forward and unfires it once going back.
//!
//! A [`SceneCue`] names a host action by a string key (`arm.level`, `page.go`) and an eased move of one number from `from`
//! to `to` over `secs`. Cues sit in `seq`, `all` and `stagger` blocks (the flow's own `Seq`, `All` and `Stagger`), wait
//! with `wait`, and an `at` block starts its cues at a time inside the block around it. The sheet's end is the flow's own
//! rest time, nothing added. Every action key is checked against the host's list when the sheet loads, so a typo is a
//! refusal that names it, never a cue that silently does nothing.
//!
//! The text form, one item a line (`#` starts a comment, blank lines are skipped, the top level is a `seq`):
//!
//! ```text
//! cue  NAME ACTION FROM TO SECS [EASING]   # EASING: linear (the default), ease, ease-in, ease-out, ease-in-out,
//!                                          #   cubic-bezier(x1,y1,x2,y2)
//! wait SECS
//! seq | all | stagger GAP | at SECS        # opens a block, closed by `end`
//! end
//! ```
//!
//! Blocks nest 64 deep at most, in a file and in code.
//!
//! [`CueSheet::state`] answers every cue's state at a time (fired, its progress, its eased value) from the flow alone, so
//! the same time always gives the same states, in any order, scrubbed or played. A [`FiredCues`] keeps only which cues
//! were fired at the last time it was told, and answers the edges between that and a new time: fires in start order
//! going forward, unfires latest first going back, nothing for the same time again. A host acts on the edges (a
//! one-shot) or reads the value each frame (a continuous move), and needs no frames once [`CueSheet::needs_frame`] says
//! the scene rests. Our own code; numbers and strings in, no toolkit.

use std::fmt;

use crate::easing::Easing;
use crate::flow::Choreography;

/// How deep a sheet's blocks may nest. Reading, playing and dropping a sheet go down its blocks one call each, so a
/// file's depth is a bound on the stack it takes.
const NESTING_MAX: usize = 64;

/// The error of blocks nested deeper than [`NESTING_MAX`].
fn too_deep(line: usize) -> SheetError {
    SheetError::Syntax {
        line,
        what: format!("blocks nest {NESTING_MAX} deep at most"),
    }
}

/// Whether `part`'s blocks nest deeper than `left`.
fn deeper_than(part: &SheetPart, left: usize) -> bool {
    match part {
        SheetPart::Cue(_) | SheetPart::Wait(_) => false,
        SheetPart::At(_, parts)
        | SheetPart::Seq(parts)
        | SheetPart::All(parts)
        | SheetPart::Stagger(_, parts) => {
            left == 0 || parts.iter().any(|p| deeper_than(p, left - 1))
        }
    }
}

/// One cue: a host action, by its key, and an eased move from `from` to `to` over `secs`.
#[derive(Clone, Debug, PartialEq)]
pub struct SceneCue {
    /// The cue's own name, unique in its sheet.
    pub name: String,
    /// The host action it drives, one of the keys the sheet was loaded with.
    pub action: String,
    pub from: f64,
    pub to: f64,
    pub secs: f64,
    pub easing: Easing,
}

/// A sheet before it is checked: cues in blocks (see the module).
#[derive(Clone, Debug, PartialEq)]
pub enum SheetPart {
    Cue(SceneCue),
    /// Nothing happens for this many seconds.
    Wait(f64),
    /// The parts one after another, starting this many seconds into the block around it.
    At(f64, Vec<SheetPart>),
    /// The parts one after another.
    Seq(Vec<SheetPart>),
    /// The parts together, until the longest ends.
    All(Vec<SheetPart>),
    /// Part `i` starts at `i ×` the gap.
    Stagger(f64, Vec<SheetPart>),
}

/// A cue's state at one time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CueState {
    /// Its move has started.
    pub fired: bool,
    /// Its share of `secs` gone, 0 to 1 (1 for a cue of no length once fired).
    pub progress: f64,
    /// The eased value: `from` before it fires, `to` once it lands.
    pub value: f64,
}

/// A cue crossed between two times: fired going forward, unfired going back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CueEdge {
    /// The cue's index in [`CueSheet::cues`].
    pub cue: usize,
    pub fired: bool,
}

/// Why a sheet did not load. `line` is 1-based in the text form, 0 for a sheet built in code.
#[derive(Clone, Debug, PartialEq)]
pub enum SheetError {
    /// A cue names an action the host does not have.
    UnknownAction {
        line: usize,
        cue: String,
        action: String,
    },
    /// Two cues share a name.
    DuplicateName { line: usize, cue: String },
    /// The text is not the form (the message says what was wrong and quotes the word).
    Syntax { line: usize, what: String },
}

impl fmt::Display for SheetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SheetError::UnknownAction { line, cue, action } => {
                write!(
                    f,
                    "line {line}: cue `{cue}` names unknown action `{action}`"
                )
            }
            SheetError::DuplicateName { line, cue } => {
                write!(f, "line {line}: the cue name `{cue}` is used twice")
            }
            SheetError::Syntax { line, what } => write!(f, "line {line}: {what}"),
        }
    }
}

impl std::error::Error for SheetError {}

/// A checked scene: its cues, the flow they make, and when each starts.
#[derive(Clone, Debug, PartialEq)]
pub struct CueSheet {
    cues: Vec<SceneCue>,
    starts: Vec<f64>,
    flow: Choreography,
}

impl CueSheet {
    /// A sheet from its text form (see the module), every action checked against `actions`.
    pub fn parse(text: &str, actions: &[&str]) -> Result<CueSheet, SheetError> {
        let (root, lines) = parse_parts(text)?;
        CueSheet::check(root, actions, &lines)
    }

    /// A sheet from parts built in code, every action checked against `actions`.
    pub fn build(root: SheetPart, actions: &[&str]) -> Result<CueSheet, SheetError> {
        if deeper_than(&root, NESTING_MAX) {
            return Err(too_deep(0));
        }
        CueSheet::check(root, actions, &[])
    }

    fn check(root: SheetPart, actions: &[&str], lines: &[usize]) -> Result<CueSheet, SheetError> {
        let mut cues = Vec::new();
        let mut starts = Vec::new();
        let flow = lower(root, 0.0, &mut cues, &mut starts);
        for (i, cue) in cues.iter().enumerate() {
            let line = lines.get(i).copied().unwrap_or(0);
            if !actions.contains(&cue.action.as_str()) {
                return Err(SheetError::UnknownAction {
                    line,
                    cue: cue.name.clone(),
                    action: cue.action.clone(),
                });
            }
            if cues[..i].iter().any(|c| c.name == cue.name) {
                return Err(SheetError::DuplicateName {
                    line,
                    cue: cue.name.clone(),
                });
            }
        }
        Ok(CueSheet { cues, starts, flow })
    }

    /// The cues, in the order they appear.
    pub fn cues(&self) -> &[SceneCue] {
        &self.cues
    }

    /// The flow the cues make: cue `i` moves slot `i`.
    pub fn flow(&self) -> &Choreography {
        &self.flow
    }

    /// When cue `i` starts, seconds from the sheet's start.
    pub fn start(&self, i: usize) -> f64 {
        self.starts.get(i).copied().unwrap_or(f64::INFINITY)
    }

    /// The cue named `name`.
    pub fn index(&self, name: &str) -> Option<usize> {
        self.cues.iter().position(|c| c.name == name)
    }

    /// When the scene comes to rest: the flow's own rest time.
    pub fn end(&self) -> f64 {
        self.flow.duration().unwrap_or(0.0)
    }

    /// Whether a host should ask another frame at `t`: only while the scene has not come to rest.
    pub fn needs_frame(&self, t: f64) -> bool {
        self.flow.needs_frame(t)
    }

    /// Every cue's state at `t` (a pure function of `t`).
    pub fn state(&self, t: f64) -> Vec<CueState> {
        let mut out = Vec::new();
        self.state_into(t, &mut out);
        out
    }

    /// [`CueSheet::state`] into a buffer a host keeps.
    pub fn state_into(&self, t: f64, out: &mut Vec<CueState>) {
        let mut slots = vec![f64::NAN; self.cues.len()];
        self.flow.at(t, &mut slots);
        out.clear();
        out.extend(self.cues.iter().enumerate().map(|(i, cue)| {
            let fired = !slots[i].is_nan();
            let progress = match (fired, cue.secs > 0.0) {
                (false, _) => 0.0,
                (true, false) => 1.0,
                (true, true) => ((t - self.starts[i]) / cue.secs).clamp(0.0, 1.0),
            };
            CueState {
                fired,
                progress,
                value: if fired { slots[i] } else { cue.from },
            }
        }));
    }
}

/// Which cues were fired at the last time a host told it: the edges to a new time (see the module).
#[derive(Clone, Debug, PartialEq)]
pub struct FiredCues {
    fired: Vec<bool>,
    order: Vec<usize>,
}

impl FiredCues {
    /// A playhead before the sheet starts: nothing fired.
    pub fn new(sheet: &CueSheet) -> FiredCues {
        let mut order: Vec<usize> = (0..sheet.cues.len()).collect();
        order.sort_by(|a, b| sheet.starts[*a].total_cmp(&sheet.starts[*b]).then(a.cmp(b)));
        FiredCues {
            fired: vec![false; sheet.cues.len()],
            order,
        }
    }

    /// Which cues are fired, by index.
    pub fn fired(&self) -> &[bool] {
        &self.fired
    }

    /// Moves to `t`: the cues fired since (in start order) or unfired since (latest first). The same time again
    /// answers nothing.
    pub fn seek(&mut self, sheet: &CueSheet, t: f64) -> Vec<CueEdge> {
        let now: Vec<bool> = sheet.state(t).iter().map(|c| c.fired).collect();
        let mut edges = Vec::new();
        for &i in self.order.iter().rev() {
            if self.fired[i] && !now[i] {
                edges.push(CueEdge {
                    cue: i,
                    fired: false,
                });
            }
        }
        for &i in &self.order {
            if !self.fired[i] && now[i] {
                edges.push(CueEdge {
                    cue: i,
                    fired: true,
                });
            }
        }
        self.fired = now;
        edges
    }
}

/// The flow for `part` starting at `offset` seconds; its cues and their start times pushed in order.
fn lower(
    part: SheetPart,
    offset: f64,
    cues: &mut Vec<SceneCue>,
    starts: &mut Vec<f64>,
) -> Choreography {
    match part {
        SheetPart::Cue(cue) => {
            let slot = cues.len();
            let flow = Choreography::tween(slot, cue.from, cue.to, cue.secs, cue.easing);
            starts.push(offset);
            cues.push(cue);
            flow
        }
        SheetPart::Wait(secs) => Choreography::Wait(secs.max(0.0)),
        SheetPart::At(at, parts) => {
            let at = at.max(0.0);
            Choreography::Seq(vec![
                Choreography::Wait(at),
                lower(SheetPart::Seq(parts), offset + at, cues, starts),
            ])
        }
        SheetPart::Seq(parts) => {
            let mut start = offset;
            let mut flows = Vec::with_capacity(parts.len());
            for part in parts {
                let flow = lower(part, start, cues, starts);
                start += flow.duration().unwrap_or(0.0);
                flows.push(flow);
            }
            Choreography::Seq(flows)
        }
        SheetPart::All(parts) => Choreography::All(
            parts
                .into_iter()
                .map(|p| lower(p, offset, cues, starts))
                .collect(),
        ),
        SheetPart::Stagger(gap, parts) => {
            let gap = gap.max(0.0);
            Choreography::Stagger(
                gap,
                parts
                    .into_iter()
                    .enumerate()
                    .map(|(i, p)| lower(p, offset + gap * i as f64, cues, starts))
                    .collect(),
            )
        }
    }
}

/// A block being read: what opened it, on which line, and its parts so far.
struct Open {
    kind: Block,
    line: usize,
    parts: Vec<SheetPart>,
}

#[derive(Clone, Copy)]
enum Block {
    Seq,
    All,
    Stagger(f64),
    At(f64),
}

impl Block {
    fn word(self) -> &'static str {
        match self {
            Block::Seq => "seq",
            Block::All => "all",
            Block::Stagger(_) => "stagger",
            Block::At(_) => "at",
        }
    }

    fn close(self, parts: Vec<SheetPart>) -> SheetPart {
        match self {
            Block::Seq => SheetPart::Seq(parts),
            Block::All => SheetPart::All(parts),
            Block::Stagger(gap) => SheetPart::Stagger(gap, parts),
            Block::At(at) => SheetPart::At(at, parts),
        }
    }
}

/// The text form read into parts, with each cue's line in cue order.
fn parse_parts(text: &str) -> Result<(SheetPart, Vec<usize>), SheetError> {
    let mut stack = vec![Open {
        kind: Block::Seq,
        line: 0,
        parts: Vec::new(),
    }];
    let mut lines = Vec::new();
    for (n, raw) in text.lines().enumerate() {
        let line = n + 1;
        let words: Vec<&str> = raw
            .split('#')
            .next()
            .unwrap_or("")
            .split_whitespace()
            .collect();
        let Some((&head, args)) = words.split_first() else {
            continue;
        };
        let syntax = |what: String| SheetError::Syntax { line, what };
        let want = |n: usize| {
            if args.len() == n {
                Ok(())
            } else {
                Err(syntax(format!(
                    "`{head}` takes {n} word(s), not {}: `{}`",
                    args.len(),
                    words.join(" ")
                )))
            }
        };
        // the top level is the first of the open blocks
        if matches!(head, "seq" | "all" | "stagger" | "at") && stack.len() > NESTING_MAX {
            return Err(too_deep(line));
        }
        let part = match head {
            "cue" => {
                if !(5..=6).contains(&args.len()) {
                    return Err(syntax(format!(
                        "`cue` takes NAME ACTION FROM TO SECS [EASING], not `{}`",
                        words.join(" ")
                    )));
                }
                let secs = number(args[4], line)?;
                if secs < 0.0 {
                    return Err(syntax(format!(
                        "a cue's seconds are 0 or more, not {}",
                        args[4]
                    )));
                }
                lines.push(line);
                Some(SheetPart::Cue(SceneCue {
                    name: args[0].to_string(),
                    action: args[1].to_string(),
                    from: number(args[2], line)?,
                    to: number(args[3], line)?,
                    secs,
                    easing: match args.get(5) {
                        Some(word) => easing(word, line)?,
                        None => Easing::Linear,
                    },
                }))
            }
            "wait" => {
                want(1)?;
                Some(SheetPart::Wait(seconds(args[0], line)?))
            }
            "seq" | "all" => {
                want(0)?;
                stack.push(Open {
                    kind: if head == "seq" {
                        Block::Seq
                    } else {
                        Block::All
                    },
                    line,
                    parts: Vec::new(),
                });
                None
            }
            "stagger" | "at" => {
                want(1)?;
                let secs = seconds(args[0], line)?;
                stack.push(Open {
                    kind: if head == "at" {
                        Block::At(secs)
                    } else {
                        Block::Stagger(secs)
                    },
                    line,
                    parts: Vec::new(),
                });
                None
            }
            "end" => {
                want(0)?;
                if stack.len() < 2 {
                    return Err(syntax("an `end` with no block open".into()));
                }
                let done = stack.pop().expect("a block is open");
                Some(done.kind.close(done.parts))
            }
            other => {
                return Err(syntax(format!(
                    "unknown word `{other}` (cue, wait, seq, all, stagger, at, end)"
                )))
            }
        };
        if let Some(part) = part {
            stack
                .last_mut()
                .expect("the top level is always open")
                .parts
                .push(part);
        }
    }
    if stack.len() > 1 {
        let open = stack.last().expect("a block is open");
        return Err(SheetError::Syntax {
            line: open.line,
            what: format!("the `{}` opened here has no `end`", open.kind.word()),
        });
    }
    let top = stack.pop().expect("the top level");
    Ok((SheetPart::Seq(top.parts), lines))
}

fn number(word: &str, line: usize) -> Result<f64, SheetError> {
    word.parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .ok_or_else(|| SheetError::Syntax {
            line,
            what: format!("`{word}` is not a number"),
        })
}

fn seconds(word: &str, line: usize) -> Result<f64, SheetError> {
    let v = number(word, line)?;
    if v < 0.0 {
        return Err(SheetError::Syntax {
            line,
            what: format!("seconds are 0 or more, not {word}"),
        });
    }
    Ok(v)
}

fn easing(word: &str, line: usize) -> Result<Easing, SheetError> {
    let bad = || {
        SheetError::Syntax {
        line,
        what: format!(
            "unknown easing `{word}` (linear, ease, ease-in, ease-out, ease-in-out, cubic-bezier(x1,y1,x2,y2))"
        ),
    }
    };
    Ok(match word {
        "linear" => Easing::Linear,
        "ease" => Easing::Ease,
        "ease-in" => Easing::EaseIn,
        "ease-out" => Easing::EaseOut,
        "ease-in-out" => Easing::EaseInOut,
        _ => {
            let inner = word
                .strip_prefix("cubic-bezier(")
                .and_then(|w| w.strip_suffix(')'))
                .ok_or_else(bad)?;
            let v: Vec<f64> = inner
                .split(',')
                .map(|w| w.trim().parse::<f64>().ok().filter(|v| v.is_finite()))
                .collect::<Option<Vec<f64>>>()
                .ok_or_else(bad)?;
            let [x1, y1, x2, y2] = v[..] else {
                return Err(bad());
            };
            Easing::CubicBezier(x1, y1, x2, y2)
        }
    })
}

#[cfg(test)]
#[path = "cue_sheet_tests.rs"]
mod tests;
