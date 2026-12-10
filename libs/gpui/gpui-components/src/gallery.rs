//! The kit gallery's view: the kit's theme, a labeled button row, a list and a card placeholder. A row of arc knobs
//! under the actions (a bipolar gain, a mix, a rate), each drag one edit. Every node it shows is built through the kit,
//! so its accessibility tree names each one.
//!
//! In the library, not only in `examples/kit-gallery.rs`: the native gate (`tests/native_gate.rs`) draws this same view
//! headless, captures its states and reads its tree, so what is gated is what the gallery shows. The example keeps the
//! flags and the window.

use crate::a11y::{node, Name};
use crate::elements::{button, card, card_row, list, list_row, status, toolbar};
use crate::knob::{knob, KnobState, Range};
use crate::theme::{self, ink, rgb, Tone};
use gpui::{div, px, Context, IntoElement, ParentElement, Render, Role, Styled, Window};
use gpui_component::Selectable;

/// The seed rows: what a conversation window's turn list shows (names stable, what they show in the description).
pub const SEED: [(&str, &str); 4] = [
    ("Turn 1", "weather · 1 tool"),
    ("Turn 2", "lights off · 2 tools"),
    ("Turn 3", "timer 10 min"),
    ("Turn 4", "steps today · panel"),
];

/// The card placeholder's rows (it also draws card.v1 blocks in this shell).
pub const PANEL: [(&str, &str); 3] = [
    ("Steps", "4,300"),
    ("Sleep", "7 h 12 min"),
    ("Rain", "40 %"),
];

/// The word the Gateway status shows with no link.
pub const OFFLINE: &str = "offline";

/// The knob row: (name, range, start, bipolar, unit).
pub const KNOBS: [(&str, Range, f64, bool, &str); 3] = [
    ("Gain", Range::new(-12.0, 12.0, 0.5), 0.0, true, "dB"),
    ("Mix", Range::new(0.0, 100.0, 1.0), 40.0, false, "%"),
    ("Rate", Range::new(0.25, 4.0, 0.05), 1.0, false, "\u{d7}"),
];
/// The word a link shows when its address was refused before any dial.
pub const REFUSED: &str = "refused url";

/// What the gallery's Gateway status reads: the app's link to its server, as one word. The kit dials nothing; the app
/// wires its client in.
pub trait Link {
    /// The link's state now: `bound`, `connecting`, `binding`, `reconnecting`, `held`, `stopped`, or [`REFUSED`].
    fn word(&self) -> &'static str;
}

/// The gallery: the **Actions** toolbar (Compact rows, Add row, Reset), the Gateway status, the Recent turns list
/// and the Panel card.
pub struct Gallery {
    compact: bool,
    rows: Vec<(String, String)>,
    added: usize,
    link: Option<Box<dyn Link>>,
    knobs: [f64; 3],
}

impl Gallery {
    /// A gallery whose Gateway status reads `link`, or offline with `None`.
    pub fn new(link: Option<Box<dyn Link>>) -> Self {
        Gallery {
            compact: false,
            rows: Self::seed(),
            added: 0,
            link,
            knobs: KNOBS.map(|k| k.2),
        }
    }

    fn seed() -> Vec<(String, String)> {
        SEED.iter()
            .map(|(n, s)| (n.to_string(), s.to_string()))
            .collect()
    }

    /// Whether the rows are compact (the **Compact rows** toggle).
    pub fn compact(&self) -> bool {
        self.compact
    }

    /// The knobs' values, in [`KNOBS`] order.
    pub fn knobs(&self) -> [f64; 3] {
        self.knobs
    }

    /// How many turns the list holds.
    pub fn rows(&self) -> usize {
        self.rows.len()
    }

    fn gateway_reading(&self) -> (&'static str, Tone) {
        let word = self.link.as_ref().map_or(OFFLINE, |link| link.word());
        let tone = match word {
            "bound" => Tone::Ok,
            OFFLINE => Tone::Muted,
            "held" | "stopped" | REFUSED => Tone::Bad,
            _ => Tone::Warn,
        };
        (word, tone)
    }
}

impl Render for Gallery {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let row_pad = if self.compact { 2.0 } else { 6.0 };
        let (reading, tone) = self.gateway_reading();

        let actions = toolbar("actions", "Actions")
            .child(
                button("compact", "Compact rows", "Compact rows")
                    .outline()
                    .selected(self.compact)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.compact = !this.compact;
                        cx.notify();
                    })),
            )
            .child(
                button("add", "Add a row", "Add row")
                    .outline()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.added += 1;
                        let n = this.rows.len() + 1;
                        this.rows
                            .push((format!("Turn {n}"), format!("added #{}", this.added)));
                        cx.notify();
                    })),
            )
            .child(
                button("reset", "Reset the list", "Reset")
                    .outline()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.rows = Gallery::seed();
                        cx.notify();
                    })),
            )
            .child(div().w(px(16.0)))
            .child(status("gateway", "Gateway", reading, tone));

        let mut knobs = toolbar("knobs", "Knobs").gap(px(12.0));
        for (i, (name, range, default, bipolar, unit)) in KNOBS.into_iter().enumerate() {
            let state = window.use_keyed_state(("gallery-knob", i), cx, |_, _| KnobState::new());
            let this = cx.entity().downgrade();
            let set = move |v: f64, app: &mut gpui::App| {
                let _ = this.update(app, |g, cx| {
                    g.knobs[i] = v;
                    cx.notify();
                });
            };
            let live = set.clone();
            let mut k = knob(format!("knob-{i}"), name, &state, self.knobs[i], range)
                .label(name)
                .default_value(default)
                .format(move |v| format!("{v:.2}{unit}").into())
                .parse(|t| t.replace(',', ".").parse().ok())
                .on_change(move |v, _, app| live(v, app))
                .on_commit(move |e, _, app| set(e.to, app));
            if bipolar {
                k = k.bipolar();
            }
            knobs = knobs.child(k);
        }

        // The list's name stays "Recent turns"; how many it holds is its description.
        let mut turns = list("turns", "Recent turns")
            .description(format!("{} turns", self.rows.len()))
            .flex_1()
            .min_w(px(320.0));
        for (i, (name, shows)) in self.rows.iter().enumerate() {
            turns = turns.child(
                list_row(("turn", i), Name::from(name.clone()), shows.clone()).py(px(row_pad)),
            );
        }

        let mut rows = node("panel-rows")
            .role(Role::List)
            .name("Panel rows")
            .flex()
            .flex_col();
        for (i, (name, value)) in PANEL.iter().enumerate() {
            rows = rows.child(
                card_row(("panel-row", i))
                    .role(Role::ListItem)
                    .name(*name)
                    .description(*value)
                    .py(px(row_pad))
                    .border_b_1()
                    .border_color(rgb(theme::SLATE_800))
                    .child(div().child(*name))
                    .child(
                        div()
                            .font_family(theme::MONO)
                            .text_color(ink(Tone::Accent))
                            .child(*value),
                    ),
            );
        }
        let panel = card("panel", "Panel")
            .w(px(360.0))
            .child(
                div()
                    .text_size(px(theme::SIZE_SMALL))
                    .text_color(ink(Tone::Muted))
                    .child("card.v1 blocks draw here"),
            )
            .child(rows);

        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(theme::GAP))
            .p(px(theme::PAD))
            .bg(rgb(theme::SLATE_950))
            .font_family(theme::SANS)
            .text_size(px(theme::SIZE_BODY))
            .text_color(ink(Tone::Plain))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(
                        div()
                            .text_size(px(theme::SIZE_TITLE))
                            .text_color(ink(Tone::Strong))
                            .child("Native kit"),
                    )
                    .child(
                        div()
                            .text_size(px(theme::SIZE_SMALL))
                            .text_color(ink(Tone::Muted))
                            .child(format!(
                                "every node labeled by construction · {}",
                                crate::PINS
                            )),
                    ),
            )
            .child(actions)
            .child(knobs)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap(px(theme::GAP))
                    .items_start()
                    .child(turns)
                    .child(panel),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixed(&'static str);

    impl Link for Fixed {
        fn word(&self) -> &'static str {
            self.0
        }
    }

    fn reading(link: Option<&'static str>) -> (&'static str, Tone) {
        Gallery::new(link.map(|w| Box::new(Fixed(w)) as Box<dyn Link>)).gateway_reading()
    }

    #[test]
    fn the_gateway_status_reads_the_app_s_link_and_none_is_offline() {
        assert_eq!(reading(None), (OFFLINE, Tone::Muted));
        assert_eq!(reading(Some("bound")), ("bound", Tone::Ok));
        assert_eq!(reading(Some("reconnecting")), ("reconnecting", Tone::Warn));
        assert_eq!(reading(Some("held")), ("held", Tone::Bad));
        assert_eq!(reading(Some(REFUSED)), (REFUSED, Tone::Bad));
    }
}
