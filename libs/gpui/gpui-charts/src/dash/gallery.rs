//! The cards' showcase page. Every card on its fixture, a button per look, the ink (green or amber phosphor), Replay
//! (each card's entrance again), Next data (the other fixture: what a poll's change plays) and Reduce motion.
//! `examples/dash-gallery.rs` is its window; `examples/dash_shots.rs` draws each card headless for the stills, the
//! frame strips and the frame times.

use gpui::{
    div, px, AnyView, App, AppContext, Context, Entity, IntoElement, ParentElement, Render, Styled,
    Window,
};
use gpui_component::Selectable;

use super::address::Address;
use super::budget::{Budget, Legs};
use super::fanout::Fanout;
use super::fleet::Fleet;
use super::hours::Hours;
use super::latency::Latency;
use super::peers::Peers;
use super::terminal::{Console, RouteTable};
use super::tracks::Run;
use super::traffic::TrafficWeek;
use super::{fixtures, CardColors, DashCard};
use vulpine_gpui_components::elements::{button, toolbar};
use vulpine_gpui_components::motion_trace::TimeSource;
use vulpine_gpui_looks::paint::PaintMode;

/// The cards, by the reference panel each follows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Card {
    Metrics,
    Routes,
    Budget,
    Legs,
    Run,
    Week,
    Fleet,
    Fanout,
    Latency,
    Hours,
    Address,
    Peers,
}

impl Card {
    pub const ALL: [Card; 12] = [
        Card::Metrics,
        Card::Routes,
        Card::Budget,
        Card::Legs,
        Card::Run,
        Card::Week,
        Card::Fleet,
        Card::Fanout,
        Card::Latency,
        Card::Hours,
        Card::Address,
        Card::Peers,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Card::Metrics => "metrics",
            Card::Routes => "routes",
            Card::Budget => "budget",
            Card::Legs => "legs",
            Card::Run => "tracks",
            Card::Week => "traffic",
            Card::Fleet => "fleet",
            Card::Fanout => "fanout",
            Card::Latency => "latency",
            Card::Hours => "hours",
            Card::Address => "address",
            Card::Peers => "peers",
        }
    }

    /// The reference panel it follows (its number in the inspiration index).
    pub fn reference(self) -> u32 {
        match self {
            Card::Metrics | Card::Routes => 134,
            Card::Budget | Card::Legs => 108,
            Card::Run => 59,
            Card::Week => 14,
            Card::Fleet => 12,
            Card::Fanout => 86,
            Card::Latency => 51,
            Card::Hours => 48,
            Card::Address => 43,
            Card::Peers => 78,
        }
    }
}

/// Every card as a view, built on fixture `variant`.
pub struct Cards {
    pub metrics: Entity<DashCard<Console>>,
    pub routes: Entity<DashCard<RouteTable>>,
    pub budget: Entity<DashCard<Budget>>,
    pub legs: Entity<DashCard<Legs>>,
    pub run: Entity<DashCard<Run>>,
    pub week: Entity<DashCard<TrafficWeek>>,
    pub fleet: Entity<DashCard<Fleet>>,
    pub fanout: Entity<DashCard<Fanout>>,
    pub latency: Entity<DashCard<Latency>>,
    pub hours: Entity<DashCard<Hours>>,
    pub address: Entity<DashCard<Address>>,
    pub peers: Entity<DashCard<Peers>>,
}

/// Runs `$do` on every card's `DashCard` (as `$d`) with its context (as `$cx`).
macro_rules! each_card {
    ($cards:expr, $app:expr, |$d:ident, $cx:ident| $do:expr) => {{
        let c = $cards;
        c.metrics.update($app, |$d, $cx| $do);
        c.routes.update($app, |$d, $cx| $do);
        c.budget.update($app, |$d, $cx| $do);
        c.legs.update($app, |$d, $cx| $do);
        c.run.update($app, |$d, $cx| $do);
        c.week.update($app, |$d, $cx| $do);
        c.fleet.update($app, |$d, $cx| $do);
        c.fanout.update($app, |$d, $cx| $do);
        c.latency.update($app, |$d, $cx| $do);
        c.hours.update($app, |$d, $cx| $do);
        c.address.update($app, |$d, $cx| $do);
        c.peers.update($app, |$d, $cx| $do);
    }};
}

impl Cards {
    pub fn new(
        variant: u32,
        look: PaintMode,
        ink: CardColors,
        reduce_motion: bool,
        cx: &mut App,
    ) -> Cards {
        Cards {
            metrics: cx
                .new(|_| DashCard::new(fixtures::metrics(variant), look, ink, reduce_motion)),
            routes: cx.new(|_| DashCard::new(fixtures::routes(variant), look, ink, reduce_motion)),
            budget: cx.new(|_| DashCard::new(fixtures::budget(variant), look, ink, reduce_motion)),
            legs: cx.new(|_| DashCard::new(fixtures::legs(variant), look, ink, reduce_motion)),
            run: cx.new(|_| DashCard::new(fixtures::run(variant), look, ink, reduce_motion)),
            week: cx.new(|_| DashCard::new(fixtures::week(variant), look, ink, reduce_motion)),
            fleet: cx.new(|_| DashCard::new(fixtures::fleet(variant), look, ink, reduce_motion)),
            fanout: cx.new(|_| DashCard::new(fixtures::fanout(variant), look, ink, reduce_motion)),
            latency: cx
                .new(|_| DashCard::new(fixtures::latency(variant), look, ink, reduce_motion)),
            hours: cx.new(|_| DashCard::new(fixtures::hours(variant), look, ink, reduce_motion)),
            address: cx
                .new(|_| DashCard::new(fixtures::address(variant), look, ink, reduce_motion)),
            peers: cx.new(|_| DashCard::new(fixtures::peers(variant), look, ink, reduce_motion)),
        }
    }

    /// One card's view.
    pub fn view(&self, card: Card) -> AnyView {
        match card {
            Card::Metrics => self.metrics.clone().into(),
            Card::Routes => self.routes.clone().into(),
            Card::Budget => self.budget.clone().into(),
            Card::Legs => self.legs.clone().into(),
            Card::Run => self.run.clone().into(),
            Card::Week => self.week.clone().into(),
            Card::Fleet => self.fleet.clone().into(),
            Card::Fanout => self.fanout.clone().into(),
            Card::Latency => self.latency.clone().into(),
            Card::Hours => self.hours.clone().into(),
            Card::Address => self.address.clone().into(),
            Card::Peers => self.peers.clone().into(),
        }
    }

    pub fn set_look(&self, look: PaintMode, app: &mut App) {
        each_card!(self, app, |d, cx| {
            d.set_look(look);
            cx.notify();
        });
    }

    pub fn set_ink(&self, ink: CardColors, app: &mut App) {
        each_card!(self, app, |d, cx| {
            d.set_ink(ink);
            cx.notify();
        });
    }

    pub fn set_clock(&self, clock: TimeSource, app: &mut App) {
        each_card!(self, app, |d, cx| {
            d.set_clock(clock);
            cx.notify();
        });
    }

    pub fn set_reduce_motion(&self, on: bool, app: &mut App) {
        each_card!(self, app, |d, cx| {
            d.set_reduce_motion(on);
            cx.notify();
        });
    }

    pub fn replay(&self, app: &mut App) {
        each_card!(self, app, |d, cx| {
            d.replay();
            cx.notify();
        });
    }

    /// Every card to fixture `variant` (each plays what its change cues).
    pub fn data(&self, variant: u32, app: &mut App) {
        self.metrics.update(app, |d, cx| {
            d.set(fixtures::metrics(variant));
            cx.notify();
        });
        self.routes.update(app, |d, cx| {
            d.set(fixtures::routes(variant));
            cx.notify();
        });
        self.budget.update(app, |d, cx| {
            d.set(fixtures::budget(variant));
            cx.notify();
        });
        self.legs.update(app, |d, cx| {
            d.set(fixtures::legs(variant));
            cx.notify();
        });
        self.run.update(app, |d, cx| {
            d.set(fixtures::run(variant));
            cx.notify();
        });
        self.week.update(app, |d, cx| {
            d.set(fixtures::week(variant));
            cx.notify();
        });
        self.fleet.update(app, |d, cx| {
            d.set(fixtures::fleet(variant));
            cx.notify();
        });
        self.fanout.update(app, |d, cx| {
            d.set(fixtures::fanout(variant));
            cx.notify();
        });
        self.latency.update(app, |d, cx| {
            d.set(fixtures::latency(variant));
            cx.notify();
        });
        self.hours.update(app, |d, cx| {
            d.set(fixtures::hours(variant));
            cx.notify();
        });
        self.address.update(app, |d, cx| {
            d.set(fixtures::address(variant));
            cx.notify();
        });
        self.peers.update(app, |d, cx| {
            d.set(fixtures::peers(variant));
            cx.notify();
        });
    }

    /// Whether any card still moves.
    pub fn moving(&self, app: &App) -> bool {
        self.metrics.read(app).moving()
            || self.routes.read(app).moving()
            || self.budget.read(app).moving()
            || self.legs.read(app).moving()
            || self.run.read(app).moving()
            || self.week.read(app).moving()
            || self.fleet.read(app).moving()
            || self.fanout.read(app).moving()
            || self.latency.read(app).moving()
            || self.hours.read(app).moving()
            || self.address.read(app).moving()
            || self.peers.read(app).moving()
    }
}

/// The showcase page.
pub struct DashGallery {
    cards: Cards,
    look: PaintMode,
    amber: bool,
    variant: u32,
    reduce: bool,
}

impl DashGallery {
    pub fn new(look: PaintMode, cx: &mut Context<Self>) -> Self {
        let reduce = super::system_reduce_motion();
        let cards = Cards::new(0, look, CardColors::PHOSPHOR, reduce, cx);
        cards.replay(cx);
        DashGallery {
            cards,
            look,
            amber: false,
            variant: 0,
            reduce,
        }
    }

    pub fn cards(&self) -> &Cards {
        &self.cards
    }
}

impl Render for DashGallery {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ink = if self.amber {
            CardColors::AMBER
        } else {
            CardColors::PHOSPHOR
        };
        let mut looks = toolbar("dash-looks", "Looks");
        for each in PaintMode::ALL {
            looks = looks.child(
                button(
                    ("dash-look", each as usize),
                    format!("Draw in {}", each.word()),
                    each.word(),
                )
                .outline()
                .selected(each == self.look)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.look = each;
                    this.cards.set_look(each, cx);
                    cx.notify();
                })),
            );
        }
        let controls = toolbar("dash-controls", "Cards")
            .child(
                button("dash-amber", "Amber phosphor", "Amber")
                    .outline()
                    .selected(self.amber)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.amber = !this.amber;
                        let ink = if this.amber {
                            CardColors::AMBER
                        } else {
                            CardColors::PHOSPHOR
                        };
                        this.cards.set_ink(ink, cx);
                        cx.notify();
                    })),
            )
            .child(
                button("dash-replay", "Replay every card's entrance", "Replay")
                    .outline()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.cards.replay(cx);
                        cx.notify();
                    })),
            )
            .child(
                button(
                    "dash-next",
                    "Swap every card to the other fixture",
                    "Next data",
                )
                .outline()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.variant = 1 - this.variant;
                    this.cards.data(this.variant, cx);
                    cx.notify();
                })),
            )
            .child(
                button("dash-reduce", "Reduce motion", "Reduce motion")
                    .outline()
                    .selected(self.reduce)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.reduce = !this.reduce;
                        this.cards.set_reduce_motion(this.reduce, cx);
                        cx.notify();
                    })),
            );
        let c = &self.cards;
        div()
            .size_full()
            .bg(ink.ground)
            .flex()
            .flex_col()
            .gap(px(10.0))
            .p(px(16.0))
            .child(div().flex().gap(px(16.0)).child(looks).child(controls))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_start()
                    .gap(px(6.0))
                    .child(c.metrics.clone())
                    .child(c.routes.clone())
                    .child(c.budget.clone())
                    .child(c.legs.clone())
                    .child(c.fleet.clone())
                    .child(c.fanout.clone())
                    .child(c.run.clone())
                    .child(c.week.clone())
                    .child(c.latency.clone())
                    .child(c.hours.clone())
                    .child(c.address.clone())
                    .child(c.peers.clone()),
            )
    }
}
