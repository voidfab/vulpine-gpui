//! A status LED: one small dot whose color says its mode, labeled by construction. The shadow Admin's phase LED on each
//! voice connection; library-shaped: the caller names it and picks the mode, nothing here knows what it reports.
//!
//! [`Led::new`] is the web voice UI's `phaseLed`: a blinking or watching LED under reduced
//! motion holds steady on. The dot is drawn steady in every mode (the gate's pictures stay still); the mode and
//! whether it would move are its value, for a screen reader and the gate's tree.

use gpui::{px, ElementId, Role, Styled};

use crate::a11y::{labeled, Name, Node};
use crate::theme::{self, ink, rgb, Tone};

/// What the LED shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LedMode {
    Off,
    On,
    Blinking,
    Watch,
}

impl LedMode {
    /// The mode's word (`PhaseLedMode`).
    pub fn word(self) -> &'static str {
        match self {
            LedMode::Off => "off",
            LedMode::On => "on",
            LedMode::Blinking => "blinking",
            LedMode::Watch => "watch",
        }
    }
}

/// Whether the viewer asked for reduced motion (a LED's pattern and vulpine-gpui-charts' honeycomb backdrop).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MotionPreference {
    #[default]
    Full,
    Reduced,
}

/// A LED's mode after the viewer's motion setting, and whether it moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Led {
    pub mode: LedMode,
    pub animated: bool,
}

impl Led {
    /// `phaseLed`: under reduced motion a blinking or watching LED is steady on; otherwise those two move.
    pub fn new(mode: LedMode, motion: MotionPreference) -> Led {
        let moving = matches!(mode, LedMode::Blinking | LedMode::Watch);
        match motion {
            MotionPreference::Full => Led {
                mode,
                animated: moving,
            },
            MotionPreference::Reduced if moving => Led {
                mode: LedMode::On,
                animated: false,
            },
            MotionPreference::Reduced => Led {
                mode,
                animated: false,
            },
        }
    }

    /// The node's value: the mode, and "moving" when it would.
    pub fn says(self) -> String {
        if self.animated {
            format!("{} (moving)", self.mode.word())
        } else {
            self.mode.word().to_string()
        }
    }
}

/// The dot's diameter in points (the Admin's `h-2.5 w-2.5`).
pub const DIAMETER: f32 = 10.0;

/// The mode's color: off slate, on emerald, watch amber, blinking sky.
pub fn color(mode: LedMode) -> gpui::Rgba {
    match mode {
        LedMode::Off => rgb(theme::SLATE_500),
        LedMode::On => ink(Tone::Ok),
        LedMode::Watch => ink(Tone::Warn),
        LedMode::Blinking => ink(Tone::Info),
    }
}

/// The LED: `Role::Image` named `name`, its value [`Led::says`].
pub fn led(id: impl Into<ElementId>, name: impl Into<Name>, state: Led) -> Node {
    labeled(id, Role::Image, name)
        .value(state.says())
        .flex_none()
        .w(px(DIAMETER))
        .h(px(DIAMETER))
        .rounded(px(DIAMETER / 2.0))
        .bg(color(state.mode))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::a11y::read_back;

    #[test]
    fn reduced_motion_holds_a_moving_led_steady_on_as_phase_led_does() {
        for (mode, full, reduced) in [
            (LedMode::Off, (LedMode::Off, false), (LedMode::Off, false)),
            (LedMode::On, (LedMode::On, false), (LedMode::On, false)),
            (
                LedMode::Blinking,
                (LedMode::Blinking, true),
                (LedMode::On, false),
            ),
            (LedMode::Watch, (LedMode::Watch, true), (LedMode::On, false)),
        ] {
            let f = Led::new(mode, MotionPreference::Full);
            let r = Led::new(mode, MotionPreference::Reduced);
            assert_eq!((f.mode, f.animated), full, "{mode:?} full");
            assert_eq!((r.mode, r.animated), reduced, "{mode:?} reduced");
        }
    }

    #[test]
    fn the_led_is_named_and_says_its_mode() {
        let node = read_back(led(
            "led",
            "Phase LED",
            Led::new(LedMode::Watch, MotionPreference::Full),
        ))
        .expect("a node");
        assert_eq!(
            (node.role(), node.label(), node.value()),
            (Role::Image, Some("Phase LED"), Some("watch (moving)"))
        );
        assert_ne!(color(LedMode::Off), color(LedMode::On));
    }
}
