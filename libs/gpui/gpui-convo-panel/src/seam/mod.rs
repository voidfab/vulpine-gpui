//! The Conversation Seam: a turn of speech to text, the model and text to speech drawn as one field of dots with two
//! bodies that never paint each other.
//!
//! Ported from the megafork of thinking-orbs (`voidfab/orbs`, `thinking-orbs-mega/src/seam/`, MIT; the notice is
//! LICENSE-thinking-orbs-mega beside the crate). Its terms:
//!
//! - **Inside**: your voice coming in (the microphone, speech to text). An orb, a helix or a cube by [`Variant`]; only
//!   the input level lights it.
//! - **Outside**: the reply going out (text to speech, the speakers). A closed (2,3) trefoil ([`Hull::Knot`],
//!   the default) or the first generation's globe; only the output level lights it, as a wave walking the knot.
//! - **The model's work** opens the rift down the middle and winds rails beside the knot.
//! - **Knobs** ([`knobs`]): every control by name, set by the phase or bound to a bus reading.
//!
//! The geometry ([`field`], [`knot`], [`knobs`]) is std only, like the view-model; the GPUI half is [`SeamView`]
//! (the live field, which asks for no frame at rest and draws one still under Reduce Motion) and [`board`] (every phase
//! as a still beside its knobs: what a settings window shows).

#[cfg(feature = "view")]
pub mod board;
pub mod field;
pub mod knobs;
pub mod knot;
#[cfg(feature = "view")]
pub mod view;

pub use field::{Dot, Field, FrameOpts, PhaseWeights, Pigments};
pub use knobs::{Bindings, Bus, Group, KnobId, Knobs, Reading, Source};
#[cfg(feature = "view")]
pub use view::SeamView;

/// The turn's part: it names the turn, it is not a level.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Phase {
    #[default]
    Idle,
    Listening,
    Thinking,
    Speaking,
}

impl Phase {
    pub const ALL: [Phase; 4] = [
        Phase::Idle,
        Phase::Listening,
        Phase::Thinking,
        Phase::Speaking,
    ];

    /// A host's phase word: listening or armed, thinking or processing, speaking or talking; anything else is idle.
    pub fn from_word(word: &str) -> Phase {
        match word {
            "listening" | "armed" => Phase::Listening,
            "thinking" | "processing" => Phase::Thinking,
            "speaking" | "talking" => Phase::Speaking,
            _ => Phase::Idle,
        }
    }

    /// Its words, for a screen reader and a board.
    pub fn words(self) -> &'static str {
        match self {
            Phase::Idle => "at rest",
            Phase::Listening => "listening",
            Phase::Thinking => "thinking",
            Phase::Speaking => "speaking",
        }
    }
}

/// How the two bodies sit together (a layout, not a tint).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Variant {
    /// An orb inside a compact knot.
    #[default]
    Conduit,
    /// A helix inside a wider wrap.
    Halo,
    /// A cube inside; the pointer folds the field.
    Well,
}

impl Variant {
    pub const ALL: [Variant; 3] = [Variant::Conduit, Variant::Halo, Variant::Well];

    /// The inner body it holds.
    pub fn internal(self) -> Internal {
        match self {
            Variant::Conduit => Internal::Orb,
            Variant::Halo => Internal::Helix,
            Variant::Well => Internal::Cube,
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Variant::Conduit => "conduit",
            Variant::Halo => "halo",
            Variant::Well => "well",
        }
    }
}

/// The inner body's shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Internal {
    Orb,
    Helix,
    Cube,
}

/// The outer body: the knot (the second generation, the default) or the globe (the first).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Hull {
    Globe,
    #[default]
    Knot,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hosts_phase_word_names_the_phase() {
        assert_eq!(Phase::from_word("armed"), Phase::Listening);
        assert_eq!(Phase::from_word("processing"), Phase::Thinking);
        assert_eq!(Phase::from_word("talking"), Phase::Speaking);
        assert_eq!(Phase::from_word("interrupted"), Phase::Idle);
        assert_eq!(Variant::Halo.internal(), Internal::Helix);
        assert_eq!(Variant::default(), Variant::Conduit);
        assert_eq!(Hull::default(), Hull::Knot);
    }
}
