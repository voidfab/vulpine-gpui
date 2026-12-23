//! A live plan card (feature `plan-run`): the steps of a run (an agent's, a pipeline's) in order, each marked where it
//! stands, the one under way sweeping a wedge with its words shimmering and its seconds beside them, its sub-steps
//! unfolding beneath it on a branch of the spine and turning to their past tense as they finish ("Querying fee
//! endpoints" becomes "Queried 6 endpoints"), a finished step's check popping in while its sub-steps fold away and the
//! card eases shorter, a step that asks the person first marked with a lock and a badge.
//!
//! - [`RunStep`], [`SubStep`]: words and marks in (`vulpine_gpui_motion::plan_run::Standing`, named from its own crate): a key stable
//!   across draws, a name, the seconds it took or has taken (the host's clock, never one of its own), an optional
//!   badge ("Asks first"), and its sub-steps, each with its doing words and, once finished, its done words.
//! - [`plan`]: the card, `Role::List` named by the host, "2 of 5 done" its value; each step a `Role::ListItem` named by
//!   its words, its mark (or its badge) the value.
//! - **A card that opens is drawn whole**: only what changes after its first draw moves.
//! - **0 frames at rest.** A frame asks the next only while a share is on its way or a step works (its wedge sweeps);
//!   never while a gate or a capture holds the clock (`crate::presence::hold_clock`), which steps it itself.
//! - **Reduce Motion** (`presence::lands_at_once`): every change lands at once, the wedge holds at a quarter and the
//!   words do not shimmer; nothing is asked.
//! - **Colors.** [`PlanInk`]: none of a host's types; [`PlanInk::night`] is a dark card.
//!
//! Beside [`crate::checklist`] (a setup window's rows, each with its fix) and [`crate::steps`] (a flow's rail): this is
//! a run you watch, not a list you work through.

use gpui::{
    canvas, div, point, px, size, AnyElement, App, Bounds, ElementId, FontWeight, HighlightStyle,
    Hsla, InteractiveElement, IntoElement, ParentElement, PathBuilder, Pixels, Point, RenderOnce,
    Rgba, Role, SharedString, Styled, StyledText, Window,
};

use vulpine_gpui_motion::plan_run::{shimmer, sweep, Headway, Memory, Standing, StepIn};

use crate::a11y::{labeled, Name};
use crate::presence::{self, blend};
use crate::theme;

/// The card's inner padding, sides and ends, in points.
pub const PAD: (f32, f32) = (20.0, 14.0);
/// A step's row, in points.
pub const STEP_H: f32 = 32.0;
/// A sub-step's row, open, in points.
pub const LINE_H: f32 = 24.0;
/// Room above and below a step's open sub-steps, in points.
pub const LINES_PAD: f32 = 4.0;
/// A step's mark: its radius, in points.
pub const MARK_R: f32 = 8.0;
/// How far right of the spine the sub-steps' branch runs, in points.
pub const JOG: f32 = 14.0;
/// Where the words start, right of the card's inner edge, in points.
pub const WORDS_X: f32 = 2.0 * MARK_R + 16.0;
/// The card's corner, in points.
pub const CORNER: f32 = 14.0;

/// A sub-step: what it is doing, and (once finished) what it did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubStep {
    key: SharedString,
    doing: SharedString,
    done: Option<SharedString>,
}

impl SubStep {
    /// A sub-step under way, `key` unique within its step.
    pub fn doing(key: impl Into<SharedString>, words: impl Into<SharedString>) -> SubStep {
        SubStep {
            key: key.into(),
            doing: words.into(),
            done: None,
        }
    }

    /// The sub-step finished, saying `words` (its past tense: "Queried 6 endpoints").
    #[must_use]
    pub fn done(mut self, words: impl Into<SharedString>) -> SubStep {
        self.done = Some(words.into());
        self
    }

    fn finished(&self) -> bool {
        self.done.is_some()
    }
}

/// One step of the run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunStep {
    key: SharedString,
    name: SharedString,
    mark: Standing,
    secs: Option<u32>,
    badge: Option<SharedString>,
    lines: Vec<SubStep>,
}

impl RunStep {
    /// A step `key` (stable across draws) saying `name`, at `mark`.
    pub fn new(
        key: impl Into<SharedString>,
        name: impl Into<SharedString>,
        mark: Standing,
    ) -> RunStep {
        RunStep {
            key: key.into(),
            name: name.into(),
            mark,
            secs: None,
            badge: None,
            lines: Vec::new(),
        }
    }

    /// The seconds it took (done) or has taken so far (working), drawn at the right.
    #[must_use]
    pub fn secs(mut self, secs: u32) -> RunStep {
        self.secs = Some(secs);
        self
    }

    /// A badge at the right in place of the seconds ("Asks first", "Blocked"), in the mark's ink.
    #[must_use]
    pub fn badge(mut self, words: impl Into<SharedString>) -> RunStep {
        self.badge = Some(words.into());
        self
    }

    /// Its sub-steps, in order (shown while it works or is stuck).
    #[must_use]
    pub fn lines(mut self, lines: impl IntoIterator<Item = SubStep>) -> RunStep {
        self.lines = lines.into_iter().collect();
        self
    }

    /// Its key.
    pub fn key(&self) -> &SharedString {
        &self.key
    }

    /// Its words.
    pub fn name(&self) -> &SharedString {
        &self.name
    }

    /// Where it stands.
    pub fn mark(&self) -> Standing {
        self.mark
    }

    /// How many sub-steps it has.
    pub fn line_count(&self) -> usize {
        self.lines.len()
    }

    /// How many of its sub-steps finished.
    pub fn finished_count(&self) -> usize {
        self.lines.iter().filter(|l| l.finished()).count()
    }

    /// The word a screen reader hears for its mark (its badge first).
    fn said(&self) -> SharedString {
        self.badge.clone().unwrap_or_else(|| {
            match self.mark {
                Standing::Waiting => "waiting",
                Standing::Working => "under way",
                Standing::Done => "done",
                Standing::Asks => "asks first",
                Standing::Stuck => "stopped",
            }
            .into()
        })
    }
}

/// The card's inks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlanInk {
    /// The card's ground and its edge.
    pub card: Rgba,
    pub edge: Rgba,
    /// Words that lead (a step that asks first, the band of the shimmer), words of a finished step, words still to
    /// come, and the faintest (the spine, an empty ring, a finished step's seconds).
    pub strong: Rgba,
    pub text: Rgba,
    pub dim: Rgba,
    pub faint: Rgba,
    /// The marks: under way, done (and the spine it has run), asks first, stuck; and the check on a done mark.
    pub working: Rgba,
    pub done: Rgba,
    pub asks: Rgba,
    pub stuck: Rgba,
    pub check: Rgba,
}

impl PlanInk {
    /// A dark card: graphite, amber under way, blue done.
    pub fn night() -> PlanInk {
        PlanInk {
            card: gpui::rgb(0x0015_1516),
            edge: gpui::rgb(0x002a_2a2c),
            strong: gpui::rgb(0x00f2_f2f2),
            text: gpui::rgb(0x00a6_a6a8),
            dim: gpui::rgb(0x0066_6669),
            faint: gpui::rgb(0x003d_3d40),
            working: gpui::rgb(0x00f0_a83c),
            done: gpui::rgb(0x003b_82f6),
            asks: gpui::rgb(0x003b_82f6),
            stuck: gpui::rgb(0x00ef_5f5f),
            check: gpui::rgb(0x00ff_ffff),
        }
    }

    fn mark(&self, mark: Standing) -> Rgba {
        match mark {
            Standing::Waiting => self.faint,
            Standing::Working => self.working,
            Standing::Done => self.done,
            Standing::Asks => self.asks,
            Standing::Stuck => self.stuck,
        }
    }

    /// A badge's ink: amber for a step that asks first, the mark's otherwise.
    fn badge(&self, mark: Standing) -> Rgba {
        match mark {
            Standing::Asks | Standing::Waiting | Standing::Working => self.working,
            other => self.mark(other),
        }
    }
}

/// `ink` at `share` of its alpha.
fn faded(ink: Rgba, share: f32) -> Rgba {
    Rgba {
        a: ink.a * share.clamp(0.0, 1.0),
        ..ink
    }
}

/// The live plan card `id` (unique in the window: it keeps what it has seen under it), named `name` for a screen
/// reader, of `steps`.
pub fn plan(
    id: impl Into<SharedString>,
    name: impl Into<SharedString>,
    steps: impl IntoIterator<Item = RunStep>,
) -> PlanCard {
    PlanCard {
        id: id.into(),
        name: name.into(),
        steps: steps.into_iter().collect(),
        ink: PlanInk::night(),
    }
}

/// A live plan card ([`plan`]).
#[derive(IntoElement)]
pub struct PlanCard {
    id: SharedString,
    name: SharedString,
    steps: Vec<RunStep>,
    ink: PlanInk,
}

impl PlanCard {
    /// Other inks than [`PlanInk::night`].
    #[must_use]
    pub fn ink(mut self, ink: PlanInk) -> PlanCard {
        self.ink = ink;
        self
    }
}

/// Where each step's parts sit this draw, in points from the card's top-left: its mark's center and its sub-steps'
/// block (top, height, and each sub-step's center).
#[derive(Clone, Debug, PartialEq)]
struct Placed {
    mark_y: f32,
    block: (f32, f32),
    lines: Vec<f32>,
}

/// The card's height and where each step sits, from this draw's shares.
fn place(frame: &Headway) -> (f32, Vec<Placed>) {
    let mut y = PAD.1;
    let mut out = Vec::with_capacity(frame.steps.len());
    for step in &frame.steps {
        let mark_y = y + STEP_H / 2.0;
        y += STEP_H;
        let rows: f32 = step.lines.iter().map(|l| l.open * LINE_H).sum();
        let height = if rows > 0.0 {
            step.lines_open * (rows + 2.0 * LINES_PAD)
        } else {
            0.0
        };
        let mut at = y + LINES_PAD * step.lines_open;
        let lines = step
            .lines
            .iter()
            .map(|l| {
                let h = l.open * LINE_H * step.lines_open;
                let centre = at + h / 2.0;
                at += h;
                centre
            })
            .collect();
        out.push(Placed {
            mark_y,
            block: (y, height),
            lines,
        });
        y += height;
    }
    (y + PAD.1, out)
}

/// A step's words with a band of `lit` crossing `dim` at `centre` (a share of the words' width).
fn shimmered(words: &SharedString, dim: Rgba, lit: Rgba, centre: f32) -> StyledText {
    let chars = words.chars().count().max(1) as f32;
    let mut runs: Vec<(std::ops::Range<usize>, HighlightStyle)> = Vec::new();
    for (i, (at, c)) in words.char_indices().enumerate() {
        let pos = (i as f32 + 0.5) / chars;
        let near = (1.0 - (pos - centre).abs() / 0.22).clamp(0.0, 1.0);
        let ink: Hsla = blend(dim, lit, near * near * (3.0 - 2.0 * near)).into();
        runs.push((
            at..at + c.len_utf8(),
            HighlightStyle {
                color: Some(ink),
                ..HighlightStyle::default()
            },
        ));
    }
    StyledText::new(words.clone()).with_highlights(runs)
}

/// A smooth jog from `(x0, y0)` to `(x1, y1)` (the spine stepping out to the sub-steps' branch and back).
fn jog(line: &mut PathBuilder, from: Point<Pixels>, to: Point<Pixels>) {
    let mid = (from.y + to.y) / 2.0;
    line.cubic_bezier_to(to, point(from.x, mid), point(to.x, mid));
}

/// The spine, the branches and every mark, painted over the card's box.
fn paint_marks(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    frame: &Headway,
    placed: &[Placed],
    ink: PlanInk,
    wedge: f32,
) {
    let o = bounds.origin;
    let x = PAD.0 + MARK_R;
    let at = |dx: f32, dy: f32| point(o.x + px(dx), o.y + px(dy));
    // The spine between each mark and the next, out along a branch past a step's open sub-steps.
    for (i, pair) in placed.windows(2).enumerate() {
        let (here, next) = (&pair[0], &pair[1]);
        let step = &frame.steps[i];
        let colour = if step.mark == Standing::Done {
            ink.done
        } else {
            ink.faint
        };
        let (top, bottom) = (here.mark_y + MARK_R + 2.0, next.mark_y - MARK_R - 2.0);
        if bottom <= top {
            continue;
        }
        let mut line = PathBuilder::stroke(px(1.5));
        line.move_to(at(x, top));
        let (block_top, block_h) = here.block;
        if block_h > 4.0 {
            let reach = JOG * step.lines_open;
            let (out_at, back_at) = (block_top + 2.0, block_top + block_h - 2.0);
            line.line_to(at(x, out_at.max(top)));
            jog(
                &mut line,
                at(x, out_at.max(top)),
                at(x + reach, out_at + 8.0),
            );
            line.line_to(at(x + reach, (back_at - 8.0).max(out_at + 8.0)));
            jog(
                &mut line,
                at(x + reach, (back_at - 8.0).max(out_at + 8.0)),
                at(x, back_at.min(bottom)),
            );
        }
        line.line_to(at(x, bottom));
        if let Ok(path) = line.build() {
            window.paint_path(path, colour);
        }
        // A dot on the branch for each sub-step: the one still doing in the working ink.
        for (j, centre) in here.lines.iter().enumerate() {
            let shown = step.lines[j];
            let share = shown.open * step.lines_open;
            if share <= 0.05 {
                continue;
            }
            let live = shown.tense < 1.0 && step.mark == Standing::Working;
            let dot = if live {
                blend(ink.working, ink.dim, shown.tense)
            } else {
                ink.dim
            };
            disc(
                window,
                at(x + JOG * step.lines_open, *centre),
                2.6 * share,
                faded(dot, share),
            );
        }
    }
    for (step, place) in frame.steps.iter().zip(placed) {
        let c = at(x, place.mark_y);
        let colour = ink.mark(step.mark);
        match step.mark {
            Standing::Waiting => ring(window, c, MARK_R - 0.5, colour, 1.5),
            Standing::Working => {
                ring(window, c, MARK_R - 0.5, colour, 1.5);
                pie(window, c, MARK_R - 3.5, wedge, colour);
            }
            Standing::Done => {
                let r = MARK_R * step.pop;
                disc(window, c, r, colour);
                let s = step.pop.max(0.0);
                let mut tick = PathBuilder::stroke(px(1.7 * s.min(1.0)));
                tick.move_to(point(c.x - px(3.6 * s), c.y + px(0.1 * s)));
                tick.line_to(point(c.x - px(1.0 * s), c.y + px(2.6 * s)));
                tick.line_to(point(c.x + px(3.8 * s), c.y - px(2.6 * s)));
                if let Ok(path) = tick.build() {
                    window.paint_path(path, ink.check);
                }
            }
            Standing::Asks => {
                ring(window, c, MARK_R - 0.5, colour, 1.5);
                // A lock: a body and its shackle.
                let body = Bounds::new(point(c.x - px(3.0), c.y - px(0.6)), size(px(6.0), px(4.6)));
                window.paint_quad(gpui::fill(body, colour).corner_radii(px(1.0)));
                let mut shackle = PathBuilder::stroke(px(1.3));
                shackle.move_to(point(c.x - px(1.9), c.y - px(0.4)));
                shackle.line_to(point(c.x - px(1.9), c.y - px(1.9)));
                shackle.cubic_bezier_to(
                    point(c.x + px(1.9), c.y - px(1.9)),
                    point(c.x - px(1.9), c.y - px(4.4)),
                    point(c.x + px(1.9), c.y - px(4.4)),
                );
                shackle.line_to(point(c.x + px(1.9), c.y - px(0.4)));
                if let Ok(path) = shackle.build() {
                    window.paint_path(path, colour);
                }
            }
            Standing::Stuck => {
                ring(window, c, MARK_R - 0.5, colour, 1.5);
                let bar = Bounds::new(point(c.x - px(0.8), c.y - px(4.0)), size(px(1.6), px(4.8)));
                window.paint_quad(gpui::fill(bar, colour).corner_radii(px(0.8)));
                disc(window, point(c.x, c.y + px(2.9)), 0.95, colour);
            }
        }
    }
}

fn disc(window: &mut Window, c: Point<Pixels>, r: f32, ink: Rgba) {
    if r <= 0.0 {
        return;
    }
    let b = Bounds::new(
        point(c.x - px(r), c.y - px(r)),
        size(px(2.0 * r), px(2.0 * r)),
    );
    window.paint_quad(gpui::fill(b, ink).corner_radii(px(r)));
}

fn ring(window: &mut Window, c: Point<Pixels>, r: f32, ink: Rgba, width: f32) {
    let b = Bounds::new(
        point(c.x - px(r), c.y - px(r)),
        size(px(2.0 * r), px(2.0 * r)),
    );
    window.paint_quad(gpui::quad(
        b,
        px(r),
        gpui::transparent_black(),
        px(width),
        ink,
        gpui::BorderStyle::Solid,
    ));
}

/// A wedge of `share` of a turn from twelve o'clock, clockwise.
fn pie(window: &mut Window, c: Point<Pixels>, r: f32, share: f32, ink: Rgba) {
    let share = share.clamp(0.0, 1.0);
    if share <= 0.01 {
        return;
    }
    if share >= 0.995 {
        disc(window, c, r, ink);
        return;
    }
    let steps = (share * 32.0).ceil().max(2.0) as usize;
    let mut points = vec![c];
    for i in 0..=steps {
        let a =
            std::f32::consts::TAU * share * i as f32 / steps as f32 - std::f32::consts::FRAC_PI_2;
        points.push(point(c.x + px(r * a.cos()), c.y + px(r * a.sin())));
    }
    let mut fill = PathBuilder::fill();
    fill.add_polygon(&points, true);
    if let Ok(path) = fill.build() {
        window.paint_path(path, ink);
    }
}

impl RenderOnce for PlanCard {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let now = presence::clock_secs();
        let still = presence::lands_at_once(cx);
        let memory = window.use_keyed_state(
            ElementId::Name(format!("{}-plan", self.id).into()),
            cx,
            |_, _| Memory::default(),
        );
        let plan: Vec<StepIn> = self
            .steps
            .iter()
            .map(|s| StepIn {
                key: s.key.to_string(),
                mark: s.mark,
                lines: s
                    .lines
                    .iter()
                    .map(|l| (l.key.to_string(), l.finished()))
                    .collect(),
            })
            .collect();
        let frame = memory.update(cx, |m, _| m.observe(&plan, now, still));
        if frame.moving && !still && !presence::clock_held() {
            presence::ask_frame(window);
        }
        let (height, placed) = place(&frame);
        let wedge = if still { 0.25 } else { sweep(now) };
        let band = if still { -1.0 } else { shimmer(now) };
        let ink = self.ink;
        let done = self
            .steps
            .iter()
            .filter(|s| s.mark == Standing::Done)
            .count();
        let mut column = div().flex().flex_col().pt(px(PAD.1));
        for (i, step) in self.steps.iter().enumerate() {
            column = column.child(step_rows(&self.id, step, &frame, i, band, ink));
        }
        let marks = {
            let frame = frame.clone();
            canvas(
                |_, _, _| (),
                move |bounds, (), window: &mut Window, _: &mut App| {
                    paint_marks(window, bounds, &frame, &placed, ink, wedge);
                },
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full()
        };
        labeled(
            ElementId::Name(self.id.clone()),
            Role::List,
            Name::from(self.name.clone()),
        )
        .value(SharedString::from(format!(
            "{done} of {} done",
            self.steps.len()
        )))
        .relative()
        .w_full()
        .h(px(height))
        .overflow_hidden()
        .rounded(px(CORNER))
        .border_1()
        .border_color(ink.edge)
        .bg(ink.card)
        .font_family(theme::SANS)
        .child(column)
        .child(marks)
    }
}

/// One step's row and its sub-steps' block.
fn step_rows(
    id: &str,
    step: &RunStep,
    frame: &Headway,
    i: usize,
    band: f32,
    ink: PlanInk,
) -> AnyElement {
    let shown = &frame.steps[i];
    let words_ink = match step.mark {
        Standing::Waiting => ink.dim,
        Standing::Done => ink.text,
        Standing::Working => ink.text,
        Standing::Asks | Standing::Stuck => ink.strong,
    };
    let words: AnyElement = if step.mark == Standing::Working && band > -1.0 {
        div()
            .text_color(ink.text)
            .child(shimmered(&step.name, ink.text, ink.strong, band))
            .into_any_element()
    } else {
        div()
            .text_color(words_ink)
            .child(step.name.clone())
            .into_any_element()
    };
    let right: Option<AnyElement> = if let Some(badge) = &step.badge {
        let tone = ink.badge(step.mark);
        Some(
            div()
                .px(px(9.0))
                .py(px(2.0))
                .rounded(px(9.0))
                .bg(faded(tone, 0.16))
                .text_color(tone)
                .text_size(px(12.5))
                .font_weight(FontWeight::MEDIUM)
                .child(badge.clone())
                .into_any_element(),
        )
    } else {
        step.secs.map(|s| {
            div()
                .text_size(px(13.0))
                .text_color(if step.mark == Standing::Working {
                    ink.text
                } else {
                    ink.dim
                })
                .child(format!("{s}s"))
                .into_any_element()
        })
    };
    let head = labeled(
        ElementId::Name(format!("{id}-step-{}", step.key).into()),
        Role::ListItem,
        Name::from(step.name.clone()),
    )
    .value(step.said())
    .h(px(STEP_H))
    .pl(px(PAD.0 + WORDS_X))
    .pr(px(PAD.0))
    .flex()
    .flex_row()
    .items_center()
    .justify_between()
    .text_size(px(14.5))
    .child(words)
    .children(right);
    let rows: f32 = shown.lines.iter().map(|l| l.open * LINE_H).sum();
    let block_h = if rows > 0.0 {
        shown.lines_open * (rows + 2.0 * LINES_PAD)
    } else {
        0.0
    };
    let mut block = div()
        .h(px(block_h))
        .overflow_hidden()
        .pt(px(LINES_PAD * shown.lines_open))
        .flex()
        .flex_col();
    if block_h > 0.0 {
        for (line, out) in step.lines.iter().zip(&shown.lines) {
            let share = out.open * shown.lines_open;
            let live = out.tense < 1.0 && step.mark == Standing::Working;
            let doing_ink = if live { ink.text } else { ink.dim };
            let mut row = div()
                .relative()
                .h(px(LINE_H * share))
                .overflow_hidden()
                .pl(px(PAD.0 + WORDS_X))
                .text_size(px(13.5));
            let doing = div()
                .absolute()
                .left(px(PAD.0 + WORDS_X))
                .top(px((LINE_H * share - LINE_H) / 2.0))
                .h(px(LINE_H))
                .flex()
                .items_center()
                .text_color(faded(doing_ink, share * (1.0 - out.tense)))
                .child(line.doing.clone());
            row = row.child(doing);
            if let Some(done) = &line.done {
                row = row.child(
                    div()
                        .absolute()
                        .left(px(PAD.0 + WORDS_X))
                        .top(px((LINE_H * share - LINE_H) / 2.0))
                        .h(px(LINE_H))
                        .flex()
                        .items_center()
                        .text_color(faded(ink.dim, share * out.tense))
                        .child(done.clone()),
                );
            }
            block = block.child(row);
        }
    }
    div()
        .id(ElementId::Name(format!("{id}-block-{}", step.key).into()))
        .flex()
        .flex_col()
        .child(head)
        .child(block)
        .into_any_element()
}

#[path = "plan_run_sample.rs"]
pub mod sample;

#[cfg(test)]
#[path = "plan_run_tests.rs"]
mod tests;
