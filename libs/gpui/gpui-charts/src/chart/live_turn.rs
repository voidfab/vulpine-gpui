//! The live turn charts' sample page: one voice turn told six ways, each a chart of this crate, all stepped
//! by the one frame rule ([`super::settle`]) on the page's one [`StepClock`] (`examples/chart-gallery.rs --live-turn`,
//! `tests/live_turn_gate.rs`):
//!
//! - **a live line** ([`super::live`]): each turn's "commit to the model's first text" as a new reading, the tip gliding
//!   to it, the range easing, a burst on a spike, the momentum in words;
//! - **a binned strip and trend badges** ([`super::strip`], [`super::trend`]): the turn's first three legs as lanes
//!   over its timeline with the budget line, and each leg's change since the last turn as a badge that needs no color;
//! - **a level meter** ([`super::meter`]): the reply's level on two LED ladders with a held peak;
//! - **a waterfall** ([`super::waterfall`], [`super::diag`]): the six legs cascading against their ceilings, a chip
//!   naming a leg that was not measured;
//! - **a replay** ([`super::replay`]): the six legs lit one after another in 900 ms, the ones ahead faded to the lowest
//!   alpha their words still read at;
//! - **a flow graph** ([`super::flow`]): the turn's lanes (hearing, the model, a tool) as motes running source to sink.
//!
//! The numbers are a fixture: six turn legs' p50s and budgets as a voice gateway's admin reports them, varied over
//! eight turns. Nothing is read. A turn runs [`TURN`] from [`LiveTurn::play_turn`]; the page asks frames while it runs and while anything it
//! started still moves, then none. Under Reduce Motion a turn lands at once and nothing asks a frame.

use std::time::{Duration, Instant};

use gpui::{div, px, Context, Div, IntoElement, ParentElement, Render, Styled, Window};

use super::budget::{seconds, Allowance};
use super::chart;
use super::diag::Diagnostic;
use super::flow::{FlowGraph, FlowInk, FlowTarget};
use super::foundations::PageTime;
use super::live::{LiveLine, LiveOpts};
use super::meter::{LadderInk, LedLadder, MeterFall, Needle, FLOOR_DB};
use super::replay::{fade_floor, Replay, ReplayRole, TEXT_RATIO};
use super::settle::{ask, StepClock};
use super::strip::{bin, BinStrip, StripCache, StripKey};
use super::trend::trend;
use super::waterfall::{Waterfall, WaterfallInk};
use vulpine_gpui_components::look::with_alpha;
use vulpine_gpui_components::theme::{self, rgb};
use vulpine_gpui_looks::paint::PaintMode;

/// The page's size, px.
pub const SIZE: (f32, f32) = (1200.0, 760.0);
/// How long a turn runs on the page.
pub const TURN: Duration = Duration::from_millis(1600);
/// The cards the charts sit on, the page's ground and the words.
pub const CARD: u32 = 0x0016_1a21;
pub const GROUND: u32 = 0x000b_0d12;
pub const WORDS: u32 = 0x00e8_eaee;
pub const MUTED: u32 = 0x0098_9ea8;
pub const FOX: u32 = 0x00ff_7a3d;
pub const SKY: u32 = 0x006e_c1ff;
pub const LEAF: u32 = 0x009b_e27a;
pub const RED: u32 = 0x00ff_5a5a;
pub const AMBER: u32 = 0x00ff_b13d;

/// The six legs: title, p50 and budget (ms), an example turn.
pub const LEGS: [(&str, f32, f32); 6] = [
    ("speech end to commit", 960.0, 1000.0),
    ("commit to first text", 1290.0, 1300.0),
    ("first text to first audio", 370.0, 400.0),
    ("first audio to audible", 300.0, 350.0),
    ("a tool round", 40.0, 50.0),
    ("render to drawn", 9.0, 50.0),
];

/// Each fixture turn's legs as multiples of the p50s; a NaN is a leg not measured.
const TURNS: [[f32; 6]; 8] = [
    [1.00, 1.00, 1.00, 1.00, 1.0, 1.0],
    [0.95, 1.12, 0.92, 1.02, 1.4, 0.8],
    [1.04, 0.88, 1.05, 0.97, f32::NAN, 1.1],
    [0.90, 1.30, 0.98, 1.05, 0.6, 1.0],
    [1.08, 0.95, 1.10, 0.93, 1.1, 0.9],
    [0.97, 1.60, 0.95, 1.00, 2.0, 1.3],
    [1.01, 0.92, 1.02, 0.99, 0.8, 1.0],
    [0.99, 1.05, 0.97, 1.01, 1.2, 0.9],
];

/// Turn `k`'s legs as allowances (the leg's time this turn against its budget).
pub fn turn_legs(k: usize) -> Vec<Allowance> {
    let f = TURNS[k % TURNS.len()];
    LEGS.iter()
        .zip(f)
        .map(|((title, p50, budget), m)| Allowance::new(*title, p50 * m, *budget))
        .collect()
}

/// The strip's events for turn `k`: one every 10 ms over the first three legs (lane 0, 1, 2), then lane 3 (no row:
/// counted, lights nothing) out to the axis, so a bin's place is its time.
pub fn strip_events(k: usize) -> (Vec<(usize, usize)>, f32) {
    let legs = turn_legs(k);
    let budget: f32 = LEGS[..3].iter().map(|l| l.2).sum();
    let spent: f32 = legs[..3].iter().map(|l| l.tail_ms).sum();
    let axis = spent.max(budget) * 1.05;
    let mut events = Vec::new();
    let mut edge = 0.0;
    let ends: Vec<f32> = legs[..3]
        .iter()
        .map(|l| {
            edge += l.tail_ms;
            edge
        })
        .collect();
    let mut ms = 0.0;
    let mut seq = 0;
    while ms < axis {
        let lane = ends.iter().position(|e| ms < *e).unwrap_or(3);
        events.push((seq, lane));
        seq += 1;
        ms += 10.0;
    }
    (events, budget / axis)
}

/// The reply's level at `t` s into a turn, two channels: silence, then speech from 0.35 s to 1.45 s.
pub fn level_at(t: f32) -> [f32; 2] {
    if !(0.35..1.45).contains(&t) {
        return [FLOOR_DB; 2];
    }
    let s = t - 0.35;
    let body = -16.0 + 7.0 * (s * 9.0).sin() + 4.0 * (s * 23.0).sin();
    let accent = if (0.55..0.62).contains(&s) { 10.0 } else { 0.0 };
    [body + accent, body - 2.0 + accent * 0.7]
}

/// The turn's lanes at `t` s: hearing and the model busy while the turn runs, a tool lane when the turn had a tool
/// round; none after.
pub fn lanes_at(t: f32, legs: &[Allowance]) -> Vec<FlowTarget> {
    if !(0.15..1.4).contains(&t) {
        return Vec::new();
    }
    let mut out = vec![
        FlowTarget {
            key: 1,
            active: t < 0.7,
            speed: legs[0].tail_ms / 10.0,
        },
        FlowTarget {
            key: 2,
            active: true,
            speed: legs[1].tail_ms / 10.0,
        },
    ];
    if legs[4].tail_ms.is_finite() && (0.5..1.1).contains(&t) {
        out.push(FlowTarget {
            key: 3,
            active: true,
            speed: legs[4].tail_ms * 4.0,
        });
    }
    out
}

/// The page.
pub struct LiveTurn {
    pub look: PaintMode,
    pub reduce: bool,
    time: PageTime,
    clock: StepClock,
    turns: usize,
    started: Option<Duration>,
    stepped: Option<Duration>,
    live: LiveLine,
    cache: StripCache,
    needles: [Needle; 2],
    flow: FlowGraph,
    replay: Replay,
    moving: bool,
}

impl LiveTurn {
    /// The page in `look` on a clock that moves as `time` says, the first turn shown at rest.
    pub fn new(look: PaintMode, time: PageTime) -> LiveTurn {
        let mut opts = LiveOpts::new(24.0, rgb(FOX));
        opts.reference = Some((LEGS[1].2, with_alpha(rgb(MUTED), 0.9)));
        opts.min_span = 200.0;
        opts.formatter = seconds;
        let mut live = LiveLine::new(opts);
        for i in 0..18 {
            let t = i as f32;
            live.push(
                f64::from(i) - 18.0,
                LEGS[1].1 * (1.0 + 0.06 * (t * 0.8).sin() - 0.03 * (t * 1.7).cos()),
            );
        }
        live.push(0.0, turn_legs(0)[1].tail_ms);
        live.step(0.0);
        LiveTurn {
            look,
            reduce: false,
            time,
            clock: StepClock::new(),
            turns: 1,
            started: None,
            stepped: None,
            live,
            cache: StripCache::default(),
            needles: [Needle::default(); 2],
            flow: FlowGraph::new(),
            replay: Replay::new(LEGS.len()),
            moving: false,
        }
    }

    /// Under Reduce Motion: a turn lands at once.
    pub fn reduced(mut self, reduce: bool) -> LiveTurn {
        self.reduce = reduce;
        self.live.opts.reduce_motion = reduce;
        self.replay = Replay::new(LEGS.len()).reduced(reduce);
        self
    }

    /// The page's clock: what every chart on it reads.
    pub fn clock(&self) -> &StepClock {
        &self.clock
    }

    /// Steps the clock on by a frame of `dt` (cut to its cap, as a stall is); a [`PageTime::Wall`] page also moves
    /// itself each draw.
    pub fn advance(&mut self, dt: Duration) {
        self.clock.advance(dt);
    }

    /// The turn shown (0-based).
    pub fn turn(&self) -> usize {
        self.turns - 1
    }

    /// The next fixture turn begins now.
    pub fn play_turn(&mut self) {
        let k = self.turns;
        self.turns += 1;
        self.live.push(k as f64, turn_legs(k)[1].tail_ms);
        self.replay.play(&self.clock);
        self.started = Some(self.clock.now());
        if self.reduce {
            // The turn lands at once: its loudest moment held still.
            let loud = (0..40)
                .map(|i| level_at(0.35 + i as f32 * 0.0275))
                .fold([FLOOR_DB; 2], |a, b| [a[0].max(b[0]), a[1].max(b[1])]);
            for (n, l) in self.needles.iter_mut().zip(loud) {
                *n = Needle {
                    level_db: l,
                    hold_db: l,
                    held_s: 0.0,
                };
            }
        }
    }

    /// Whether anything moved at the last draw (it asked a frame).
    pub fn moving(&self) -> bool {
        self.moving
    }

    /// Steps every chart to the clock's moment, by the clock's time since the last step; whether anything still moves.
    fn step(&mut self) -> bool {
        let now = self.clock.now();
        let dt_ms = self
            .stepped
            .map_or(0.0, |at| now.saturating_sub(at).as_secs_f32() * 1000.0);
        self.stepped = Some(now);
        let t = self.started.map(|s| now.saturating_sub(s).as_secs_f32());
        let running = !self.reduce && t.is_some_and(|t| t < TURN.as_secs_f32());
        let legs = turn_legs(self.turn());
        let live = self.live.step(dt_ms).moving;
        let mut meter = false;
        if !self.reduce {
            let levels = t.map_or([FLOOR_DB; 2], level_at);
            let fall = MeterFall {
                fall_db_per_s: 30.0,
                hold_s: 0.8,
            };
            for (n, l) in self.needles.iter_mut().zip(levels) {
                meter |= fall.step(n, dt_ms / 1000.0, l);
            }
        }
        let targets = match t {
            Some(t) if running => lanes_at(t, &legs),
            _ => Vec::new(),
        };
        let flow = self.flow.step(&targets, dt_ms / 1000.0, self.reduce).moving;
        let replay = self.replay.running();
        if !running {
            self.started = None;
        }
        running || live || meter || flow || replay
    }
}

/// A diagnostic chip in the legs' own names ("a tool round: no time measured, drawn as a gap"); the diagnostic's own
/// sentence when it names no leg.
fn chip_words(d: &Diagnostic, legs: &[Allowance]) -> String {
    let names: Vec<&str> = d
        .rows
        .iter()
        .filter_map(|&i| legs.get(i))
        .map(|l| l.label.as_str())
        .collect();
    if names.is_empty() {
        d.chip().to_owned()
    } else {
        format!("{}: no time measured, drawn as a gap", names.join(", "))
    }
}

fn words(text: impl Into<gpui::SharedString>, size: f32, color: u32) -> Div {
    div()
        .text_size(px(size))
        .text_color(rgb(color))
        .child(text.into())
}

fn panel(title: &'static str, body: impl IntoElement) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .p(px(12.0))
        .rounded(px(8.0))
        .bg(rgb(CARD))
        .w(px(SIZE.0 / 3.0 - 16.0))
        .h(px(SIZE.1 / 2.0 - 18.0))
        .child(words(title, theme::SIZE_SMALL, MUTED))
        .child(div().flex_1().flex().flex_col().gap(px(6.0)).child(body))
}

impl Render for LiveTurn {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        if self.time == PageTime::Wall {
            self.clock.tick(Instant::now());
        }
        let moving = self.step();
        let roles = self.replay.step(&self.clock);
        self.moving = moving || roles.moving;
        ask(window, self.moving);
        let look = self.look;
        let k = self.turn();
        let legs = turn_legs(k);
        let before = turn_legs(k + TURNS.len() - 1);

        // The live line.
        let live = panel(
            "Commit to the model's first text, turn by turn",
            div()
                .flex_1()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(words(self.live.says(), theme::SIZE_HEADING, WORDS))
                .child(
                    chart(
                        "live-turn-live",
                        "First text, live",
                        self.live.says(),
                        look,
                        self.live.chart(),
                    )
                    .flex_1(),
                ),
        );

        // The strip and the trend badges.
        let (events, budget_share) = strip_events(k);
        let lanes = [
            ("speech end to commit", rgb(SKY)),
            ("commit to first text", rgb(FOX)),
            ("first text to first audio", rgb(LEAF)),
        ];
        let strip: BinStrip = self
            .cache
            .get(
                StripKey {
                    revision: k as u64,
                    events: events.len(),
                },
                || bin(&events, &lanes, 256).mark(budget_share, rgb(WORDS)),
            )
            .clone();
        let badges = div()
            .flex()
            .flex_col()
            .gap(px(3.0))
            .children((0..3).map(|i| {
                let tr = trend(
                    before[i]
                        .tail_ms
                        .is_finite()
                        .then_some(f64::from(before[i].tail_ms)),
                    legs[i]
                        .tail_ms
                        .is_finite()
                        .then_some(f64::from(legs[i].tail_ms)),
                    20.0,
                );
                div()
                    .flex()
                    .justify_between()
                    .child(words(LEGS[i].0, theme::SIZE_TINY, MUTED))
                    .child(words(tr.badge_text("ms", 0), theme::SIZE_TINY, WORDS))
            }));
        let trace = panel(
            "The turn's first three legs, with the budget line",
            div()
                .flex_1()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    chart("live-turn-strip", "Turn trace", strip.says(), look, strip).h(px(120.0)),
                )
                .child(badges),
        );

        // The meter.
        let ink = LadderInk {
            low: rgb(LEAF),
            mid: rgb(AMBER),
            high: rgb(RED),
            track: rgb(GROUND),
        };
        let ladder = LedLadder::new(self.needles.to_vec(), ink);
        let meter = panel(
            "The reply's level, with its held peak",
            div()
                .flex_1()
                .flex()
                .gap(px(14.0))
                .child(
                    chart(
                        "live-turn-meter",
                        "Reply level",
                        ladder.says(),
                        look,
                        ladder.clone(),
                    )
                    .w(px(56.0))
                    .h_full(),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .justify_end()
                        .child(words(ladder.says(), theme::SIZE_HEADING, WORDS))
                        .child(words("-12 dB amber, -3 dB red", theme::SIZE_TINY, MUTED)),
                ),
        );

        // The waterfall.
        let fall = Waterfall::new(
            legs.clone(),
            WaterfallInk {
                bar: rgb(SKY),
                over: rgb(RED),
                tick: rgb(WORDS),
                total: rgb(FOX),
                track: rgb(0x001c_2129),
            },
        )
        .total(true);
        let chips = fall.diagnostics();
        let labels = div().flex().flex_col().w(px(128.0)).children(
            legs.iter()
                .map(|l| l.label.clone())
                .chain(["total".to_owned()])
                .map(|l| {
                    div()
                        .flex_1()
                        .flex()
                        .items_center()
                        .child(words(l, theme::SIZE_TINY, MUTED))
                }),
        );
        let waterfall = panel(
            "Where the turn's time went",
            div()
                .flex_1()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(words(fall.says(), theme::SIZE_SMALL, WORDS))
                .child(
                    div().flex_1().flex().child(labels).child(
                        chart(
                            "live-turn-waterfall",
                            "Turn waterfall",
                            fall.says(),
                            look,
                            fall,
                        )
                        .flex_1(),
                    ),
                )
                .children(chips.first().map(|d| {
                    div()
                        .px(px(8.0))
                        .py(px(3.0))
                        .rounded(px(10.0))
                        .border_1()
                        .border_color(rgb(RED))
                        .child(words(chip_words(d, &legs), theme::SIZE_TINY, WORDS))
                })),
        );

        // The replay.
        let floor = fade_floor(rgb(WORDS), rgb(CARD), TEXT_RATIO);
        let cards =
            div()
                .flex()
                .flex_col()
                .gap(px(5.0))
                .children(legs.iter().zip(roles.now.iter()).map(|(leg, role)| {
                    let a = role.alpha(floor);
                    let ms = if leg.tail_ms.is_finite() {
                        seconds(leg.tail_ms)
                    } else {
                        "not measured".into()
                    };
                    let current = *role == ReplayRole::Current;
                    div()
                        .flex()
                        .justify_between()
                        .px(px(10.0))
                        .py(px(6.0))
                        .rounded(px(6.0))
                        .bg(with_alpha(rgb(GROUND), a))
                        .border_1()
                        .border_color(if current {
                            rgb(FOX)
                        } else {
                            with_alpha(rgb(GROUND), 0.0)
                        })
                        .child(
                            div()
                                .text_size(px(theme::SIZE_SMALL))
                                .text_color(with_alpha(rgb(WORDS), a))
                                .child(leg.label.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(theme::SIZE_SMALL))
                                .text_color(with_alpha(
                                    if current { rgb(FOX) } else { rgb(WORDS) },
                                    a,
                                ))
                                .child(ms),
                        )
                }));
        let replay = panel("The turn's path, replayed", cards);

        // The flow graph.
        let flow_chart = self.flow.chart(
            FlowInk {
                ends: rgb(0x002a_3039),
                lane: rgb(WORDS),
                fastest: rgb(FOX),
                faint: rgb(MUTED),
            },
            !self.reduce,
        );
        let flow = panel(
            "What ran during the turn",
            div()
                .flex_1()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(words(self.flow.says(), theme::SIZE_SMALL, WORDS))
                .child(
                    chart(
                        "live-turn-flow",
                        "Turn lanes",
                        self.flow.says(),
                        look,
                        flow_chart,
                    )
                    .flex_1(),
                ),
        );

        div()
            .size_full()
            .bg(rgb(GROUND))
            .font_family(theme::SANS)
            .p(px(12.0))
            .flex()
            .flex_wrap()
            .gap(px(12.0))
            .child(live)
            .child(trace)
            .child(meter)
            .child(waterfall)
            .child(replay)
            .child(flow)
    }
}

#[cfg(test)]
mod tests {
    use super::super::lint::{lint, ChartSpec};
    use super::*;

    #[test]
    fn the_fixture_turns_say_what_the_page_shows() {
        assert_eq!(turn_legs(0)[1].tail_ms, 1290.0);
        assert!(
            turn_legs(1)[1].over(),
            "turn 1's first text is over its 1.30 s"
        );
        assert!(
            turn_legs(2)[4].tail_ms.is_nan(),
            "turn 2 did not measure its tool round"
        );
        let fall = Waterfall::new(
            turn_legs(2),
            WaterfallInk {
                bar: rgb(SKY),
                over: rgb(RED),
                tick: rgb(WORDS),
                total: rgb(FOX),
                track: rgb(CARD),
            },
        );
        assert_eq!(
            chip_words(&fall.diagnostics()[0], &turn_legs(2)),
            "a tool round: no time measured, drawn as a gap",
            "the chip names the leg, not the field"
        );
        let (events, share) = strip_events(0);
        assert!(
            events.len() > 250 && share > 0.0 && share <= 1.0,
            "{} {share}",
            events.len()
        );
        assert_eq!(level_at(0.0), [FLOOR_DB; 2]);
        assert!(level_at(0.9)[0] > -30.0);
        assert!(
            lanes_at(2.0, &turn_legs(0)).is_empty(),
            "nothing runs after the turn"
        );
        assert_eq!(lanes_at(0.8, &turn_legs(0)).len(), 3);
        assert_eq!(
            lanes_at(0.8, &turn_legs(2)).len(),
            2,
            "no tool lane without a tool round"
        );
    }

    /// A draw's chart work during a turn, without GPUI: the page's step and the six charts' shapes at the page's chart
    /// sizes, every 16 ms through a whole turn (101 draws), 20 turns; the median and the slowest draw in µs, one JSON
    /// line. Run by name, in release.
    #[test]
    #[ignore = "measures; run by name"]
    fn live_turn_step_cost() {
        use super::super::Chart;
        let ink = LadderInk {
            low: rgb(LEAF),
            mid: rgb(AMBER),
            high: rgb(RED),
            track: rgb(GROUND),
        };
        let fall_ink = WaterfallInk {
            bar: rgb(SKY),
            over: rgb(RED),
            tick: rgb(WORDS),
            total: rgb(FOX),
            track: rgb(CARD),
        };
        let flow_ink = FlowInk {
            ends: rgb(CARD),
            lane: rgb(WORDS),
            fastest: rgb(FOX),
            faint: rgb(MUTED),
        };
        let mut page = LiveTurn::new(PaintMode::Flat, PageTime::Pinned);
        let mut draws = Vec::new();
        let mut shapes = 0;
        for _ in 0..20 {
            page.play_turn();
            for _ in 0..=100 {
                page.advance(Duration::from_millis(16));
                let t0 = Instant::now();
                page.step();
                let roles = page.replay.step(&page.clock);
                let k = page.turn();
                let (events, share) = strip_events(k);
                let strip = page
                    .cache
                    .get(
                        StripKey {
                            revision: k as u64,
                            events: events.len(),
                        },
                        || bin(&events, &[("a", rgb(SKY))], 256).mark(share, rgb(WORDS)),
                    )
                    .clone();
                let n = page
                    .live
                    .chart()
                    .shapes(PaintMode::Flat, 352.0, 220.0)
                    .len()
                    + strip.shapes(PaintMode::Flat, 352.0, 120.0).len()
                    + LedLadder::new(page.needles.to_vec(), ink)
                        .shapes(PaintMode::Flat, 56.0, 300.0)
                        .len()
                    + Waterfall::new(turn_legs(k), fall_ink)
                        .total(true)
                        .shapes(PaintMode::Flat, 220.0, 260.0)
                        .len()
                    + page
                        .flow
                        .chart(flow_ink, true)
                        .shapes(PaintMode::Flat, 352.0, 260.0)
                        .len()
                    + roles.now.len();
                draws.push(t0.elapsed().as_secs_f64() * 1e6);
                shapes = shapes.max(n);
            }
        }
        draws.sort_by(f64::total_cmp);
        println!(
            "{{\"draws\":{},\"median_us\":{:.1},\"p99_us\":{:.1},\"max_us\":{:.1},\"most_shapes\":{shapes}}}",
            draws.len(),
            draws[draws.len() / 2],
            draws[draws.len() * 99 / 100],
            draws[draws.len() - 1]
        );
    }

    #[test]
    fn the_page_charts_pass_the_chart_lint() {
        // One series each, no legend, one axis, at most four hues, and words that say the point.
        let page = LiveTurn::new(PaintMode::Flat, PageTime::Pinned);
        let specs = [
            ChartSpec {
                series: 1,
                legend: false,
                y_axes: 1,
                hues: 2,
                says: page.live.says(),
            },
            ChartSpec {
                series: 3,
                legend: false,
                y_axes: 0,
                hues: 4,
                says: bin(&strip_events(0).0, &[], 256).says(),
            },
            ChartSpec {
                series: 1,
                legend: false,
                y_axes: 0,
                hues: 4,
                says: Waterfall::new(
                    turn_legs(0),
                    WaterfallInk {
                        bar: rgb(SKY),
                        over: rgb(RED),
                        tick: rgb(WORDS),
                        total: rgb(FOX),
                        track: rgb(CARD),
                    },
                )
                .says(),
            },
        ];
        for spec in specs {
            assert!(lint(&spec).is_empty(), "{spec:?}: {:?}", lint(&spec));
        }
    }
}
