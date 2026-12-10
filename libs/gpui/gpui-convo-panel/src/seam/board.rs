//! The seam's board: every phase as a still beside the knobs it sets, and what drives the bound ones. What a settings
//! window shows of the field (the megafork's admin panel, read only): nothing moves, so it asks for no frame.
//!
//! A host fills a [`BoardLook`] from its theme and draws [`board`]; [`board_words`] is every word it draws, in reading
//! order (a host's copy and parity tests read the board through it).

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    canvas, div, px, AnyElement, App, Bounds, FontWeight, IntoElement, ParentElement, Pixels, Rgba,
    Role, SharedString, Styled, Window,
};

use super::field::{Dot, Field, FrameOpts, Pigments};
use super::knobs::{Bindings, Group, KnobId, Knobs};
use super::view::paint_dots;
use super::{Hull, Phase, Variant};
use crate::a11y::labeled;

/// The host's colours and type for the board.
#[derive(Clone, Debug, PartialEq)]
pub struct BoardLook {
    /// The stills' ground.
    pub well: Rgba,
    pub card: Rgba,
    pub edge: Rgba,
    pub text: Rgba,
    pub strong: Rgba,
    pub soft: Rgba,
    pub muted: Rgba,
    pub accent: Rgba,
    pub sans: SharedString,
    pub mono: SharedString,
    pub heading: f32,
    pub body: f32,
    pub small: f32,
    /// A dark ground (the field's dark palette) or a light one.
    pub dark: bool,
}

/// The levels the board shows each phase at: half loudness for the voice while listening and the reply while
/// speaking.
pub const LEVEL: f32 = 0.5;

/// A still's side, points.
pub const STILL: f32 = 150.0;

fn levels(phase: Phase) -> (f32, f32) {
    match phase {
        Phase::Listening => (LEVEL, 0.0),
        Phase::Speaking => (0.0, LEVEL),
        _ => (0.0, 0.0),
    }
}

/// The phase's heading on the board.
pub fn heading(phase: Phase) -> &'static str {
    match phase {
        Phase::Idle => "At rest",
        Phase::Listening => "Listening",
        Phase::Thinking => "Thinking",
        Phase::Speaking => "Speaking",
    }
}

/// What moves in the phase, in plain words.
pub fn what_moves(phase: Phase) -> &'static str {
    match phase {
        Phase::Idle => "The knot turns slowly and a few motes come and go.",
        Phase::Listening => "Your voice swells the inside; nothing you say reaches the knot.",
        Phase::Thinking => "The rift opens down the middle and five rails wind beside the knot.",
        Phase::Speaking => "The reply walks along the knot as a wave; the inside stays quiet.",
    }
}

/// The knobs `phase` sets at the board's levels, with the field's own bindings read.
pub fn knobs_at(phase: Phase) -> Knobs {
    let (input, output) = levels(phase);
    let manual = Knobs::for_phase(phase, input, output);
    let out = super::Bus {
        rms: output,
        ..Default::default()
    };
    let inp = super::Bus {
        rms: input,
        ..Default::default()
    };
    Bindings::auto().resolve(&manual, &inp, &out)
}

/// The still of `phase`: a field settled for three seconds, drawn at the board's size.
pub fn still(phase: Phase, variant: Variant, generation: Hull, dark: bool) -> Rc<[Dot]> {
    type Kept = Vec<((Phase, Variant, Hull, bool), Rc<[Dot]>)>;
    thread_local! {
        static STILLS: RefCell<Kept> = const { RefCell::new(Vec::new()) };
    }
    let key = (phase, variant, generation, dark);
    if let Some(dots) = STILLS.with(|s| {
        s.borrow()
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, d)| d.clone())
    }) {
        return dots;
    }
    let (input, output) = levels(phase);
    let mut field = Field::new(0x5ea4);
    let knobs = knobs_at(phase);
    let dt = 1.0 / 60.0;
    for _ in 0..180 {
        field.step(dt, phase, input, output, generation, Some(knobs));
    }
    let opts = FrameOpts {
        palette: if dark {
            Pigments::dark()
        } else {
            Pigments::light()
        },
        ..FrameOpts::new(variant, generation, 3.0)
    };
    let dots: Rc<[Dot]> = field.frame(360.0, &opts).into();
    STILLS.with(|s| s.borrow_mut().push((key, dots.clone())));
    dots
}

/// The line that says what drives the bound knobs.
pub fn bindings_line() -> String {
    let mut groups: Vec<(Vec<&'static str>, String)> = Vec::new();
    for (knob, source) in Bindings::auto().iter() {
        let words = source.words();
        match groups.last_mut() {
            Some((names, w)) if *w == words => names.push(knob.label()),
            _ => groups.push((vec![knob.label()], words)),
        }
    }
    let parts: Vec<String> = groups
        .iter()
        .map(|(names, words)| {
            let verb = if names.len() > 1 { "follow" } else { "follows" };
            format!("{} {verb} {words}", names.join(" and "))
        })
        .collect();
    format!("Bound: {}.", parts.join("; "))
}

fn value(v: f32) -> String {
    format!("{v:.2}")
}

/// Every word [`board`] draws, in reading order.
pub fn board_words(variant: Variant, generation: Hull) -> Vec<String> {
    let mut out = vec![
        format!("The seam, {}", layout_words(variant, generation)),
        "Your voice lights the inside, the reply the knot, the brain's work the rift. They never paint each other.".into(),
    ];
    for phase in Phase::ALL {
        out.push(heading(phase).into());
        out.push(what_moves(phase).into());
    }
    out.push("Knobs by phase".into());
    out.push(format!(
        "Listening and speaking at half loudness. {}",
        bindings_line()
    ));
    // the table's column heads
    out.extend(Phase::ALL.iter().map(|p| heading(*p).to_string()));
    for group in Group::ALL {
        out.push(group.word().into());
        for knob in KnobId::ALL.iter().filter(|k| k.group() == group) {
            out.push(knob.label().into());
            out.extend(Phase::ALL.iter().map(|p| value(knobs_at(*p).get(*knob))));
        }
    }
    out
}

fn layout_words(variant: Variant, generation: Hull) -> String {
    let inside = match variant {
        Variant::Conduit => "an orb",
        Variant::Halo => "a helix",
        Variant::Well => "a cube",
    };
    let outside = match generation {
        Hull::Knot => "a knot",
        Hull::Globe => "a globe",
    };
    format!("{inside} inside {outside}")
}

/// The board, in the host's look: the four stills, then the knob table.
pub fn board(look: &BoardLook, variant: Variant, generation: Hull) -> AnyElement {
    let card = |id: &'static str, name: &'static str| {
        labeled(id, Role::Group, name)
            .flex()
            .flex_col()
            .gap(px(12.0))
            .p(px(16.0))
            .rounded(px(8.0))
            .bg(look.card)
            .border_1()
            .border_color(look.edge)
    };
    let words = board_words(variant, generation);
    let head = card("seam-head", "The seam")
        .child(
            div()
                .text_size(px(look.heading))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(look.strong)
                .child(words[0].clone()),
        )
        .child(
            div()
                .text_size(px(look.body))
                .text_color(look.soft)
                .child(words[1].clone()),
        )
        .child(
            div().flex().flex_row().flex_wrap().gap(px(12.0)).children(
                Phase::ALL
                    .iter()
                    .map(|&phase| phase_tile(look, phase, variant, generation)),
            ),
        );
    let header_row = div()
        .flex()
        .flex_row()
        .gap(px(8.0))
        .py(px(4.0))
        .border_b_1()
        .border_color(look.edge)
        .text_size(px(look.small))
        .text_color(look.muted)
        .child(div().w(px(132.0)))
        .children(
            Phase::ALL
                .iter()
                .map(|p| div().w(px(72.0)).child(heading(*p))),
        );
    let mut table = card("seam-knobs", "Knobs by phase")
        .child(
            div()
                .text_size(px(look.heading))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(look.strong)
                .child("Knobs by phase"),
        )
        .child(
            div()
                .text_size(px(look.small))
                .text_color(look.soft)
                .child(format!(
                    "Listening and speaking at half loudness. {}",
                    bindings_line()
                )),
        )
        .child(header_row);
    for group in Group::ALL {
        table = table.child(
            div()
                .pt(px(6.0))
                .text_size(px(look.small))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(look.accent)
                .child(group.word()),
        );
        for &knob in KnobId::ALL.iter().filter(|k| k.group() == group) {
            let values = Phase::ALL.map(|p| knobs_at(p).get(knob));
            table = table.child(
                div()
                    .flex()
                    .flex_row()
                    .gap(px(8.0))
                    .text_size(px(look.small))
                    .child(div().w(px(132.0)).text_color(look.text).child(knob.label()))
                    .children(values.iter().map(|v| {
                        let lit = *v > 0.005;
                        div()
                            .w(px(72.0))
                            .font_family(look.mono.clone())
                            .text_color(if lit { look.strong } else { look.muted })
                            .child(value(*v))
                    })),
            );
        }
    }
    div()
        .flex()
        .flex_col()
        .gap(px(16.0))
        .child(head)
        .child(table)
        .into_any_element()
}

fn phase_tile(
    look: &BoardLook,
    phase: Phase,
    variant: Variant,
    generation: Hull,
) -> impl IntoElement {
    let dots = still(phase, variant, generation, look.dark);
    labeled(("seam-phase", phase as usize), Role::Group, heading(phase))
        .flex()
        .flex_col()
        .gap(px(6.0))
        .w(px(STILL + 16.0))
        .child(
            labeled(
                ("seam-still", phase as usize),
                Role::Image,
                format!("The seam {}", phase.words()),
            )
            .size(px(STILL))
            .rounded(px(6.0))
            .bg(look.well)
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
                        paint_dots(window, bounds, &dots, 360.0)
                    },
                )
                .size_full(),
            ),
        )
        .child(
            div()
                .text_size(px(look.body))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(look.strong)
                .child(heading(phase)),
        )
        .child(
            div()
                .text_size(px(look.small))
                .text_color(look.soft)
                .child(what_moves(phase)),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_board_names_each_phase_and_each_knob_once() {
        let words = board_words(Variant::Conduit, Hull::Knot);
        assert_eq!(words[0], "The seam, an orb inside a knot");
        for phase in Phase::ALL {
            assert_eq!(
                words.iter().filter(|w| *w == heading(phase)).count(),
                2,
                "a tile and a column: {phase:?}"
            );
        }
        for knob in KnobId::ALL {
            assert_eq!(
                words.iter().filter(|w| *w == knob.label()).count(),
                1,
                "{knob:?}"
            );
        }
        assert_eq!(
            words.len(),
            2 + 8 + 2 + 4 + Group::ALL.len() + KnobId::ALL.len() * 5
        );
    }

    #[test]
    fn the_bindings_read_in_plain_words() {
        assert_eq!(
            bindings_line(),
            "Bound: rail threads and rail speed follow the brain's work; wave follows the reply's loudness."
        );
        let think = knobs_at(Phase::Thinking);
        assert!(
            (think.rail_threads - 0.8).abs() < 1e-6,
            "the rails follow the brain's work"
        );
        assert!(
            (knobs_at(Phase::Speaking).wave - LEVEL).abs() < 1e-6,
            "the wave follows the reply"
        );
        assert_eq!(
            knobs_at(Phase::Listening).wave,
            0.0,
            "your voice never moves the wave"
        );
    }

    #[test]
    fn a_still_is_drawn_once_and_kept() {
        let a = still(Phase::Thinking, Variant::Halo, Hull::Knot, true);
        let b = still(Phase::Thinking, Variant::Halo, Hull::Knot, true);
        assert!(!a.is_empty());
        assert!(
            Rc::ptr_eq(&a, &b),
            "the cache hands out the same dots, no copy"
        );
        assert_ne!(a, still(Phase::Idle, Variant::Halo, Hull::Knot, true));
    }
}
