//! When an interface sound may play, and what it means: a closed role contract (sensory-ui's seventeen roles, MIT)
//! mapped onto the cues, and the policy an app checks before every play. UI sounds are opt-in: the policy is off until
//! the person turns it on, and silent in quiet hours and while muted.
//!
//! Nothing here plays: the app asks [`Policy::may_play`], and only on `Ok` plays the samples it rendered for the role.

use std::fmt;

use crate::cue::{Cue, Emphasis};

/// What a sound is for, in the words of the interface that plays it. Code names a role; the theme decides the sound.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Role {
    InteractionTap,
    InteractionSubtle,
    InteractionToggle,
    InteractionConfirm,
    OverlayOpen,
    OverlayClose,
    OverlayExpand,
    OverlayCollapse,
    NavigationForward,
    NavigationBackward,
    NavigationTab,
    NotificationInfo,
    NotificationSuccess,
    NotificationWarning,
    NotificationError,
    /// Celebration: off unless [`Policy::heroes`] is on, as in sensory-ui.
    HeroComplete,
    HeroMilestone,
}

impl Role {
    pub const ALL: [Role; 17] = [
        Role::InteractionTap,
        Role::InteractionSubtle,
        Role::InteractionToggle,
        Role::InteractionConfirm,
        Role::OverlayOpen,
        Role::OverlayClose,
        Role::OverlayExpand,
        Role::OverlayCollapse,
        Role::NavigationForward,
        Role::NavigationBackward,
        Role::NavigationTab,
        Role::NotificationInfo,
        Role::NotificationSuccess,
        Role::NotificationWarning,
        Role::NotificationError,
        Role::HeroComplete,
        Role::HeroMilestone,
    ];

    /// The role's name in sensory-ui's contract (`interaction.tap`).
    pub const fn name(self) -> &'static str {
        match self {
            Role::InteractionTap => "interaction.tap",
            Role::InteractionSubtle => "interaction.subtle",
            Role::InteractionToggle => "interaction.toggle",
            Role::InteractionConfirm => "interaction.confirm",
            Role::OverlayOpen => "overlay.open",
            Role::OverlayClose => "overlay.close",
            Role::OverlayExpand => "overlay.expand",
            Role::OverlayCollapse => "overlay.collapse",
            Role::NavigationForward => "navigation.forward",
            Role::NavigationBackward => "navigation.backward",
            Role::NavigationTab => "navigation.tab",
            Role::NotificationInfo => "notification.info",
            Role::NotificationSuccess => "notification.success",
            Role::NotificationWarning => "notification.warning",
            Role::NotificationError => "notification.error",
            Role::HeroComplete => "hero.complete",
            Role::HeroMilestone => "hero.milestone",
        }
    }

    pub fn from_name(name: &str) -> Option<Role> {
        Role::ALL.into_iter().find(|role| role.name() == name)
    }

    /// Celebration roles, which play only when the policy lets heroes through.
    pub const fn is_hero(self) -> bool {
        matches!(self, Role::HeroComplete | Role::HeroMilestone)
    }

    /// The play a role makes: its cue, its emphasis and whether it runs backwards (a glide falling instead of rising).
    pub const fn sound(self) -> Sound {
        let (cue, emphasis, back) = match self {
            Role::InteractionTap => (Cue::Tap, Emphasis::Normal, false),
            Role::InteractionSubtle => (Cue::Tap, Emphasis::Subtle, false),
            Role::InteractionToggle => (Cue::Toggle, Emphasis::Normal, false),
            Role::InteractionConfirm => (Cue::Tap, Emphasis::Strong, false),
            Role::OverlayOpen => (Cue::Open, Emphasis::Normal, false),
            Role::OverlayClose => (Cue::Close, Emphasis::Normal, false),
            Role::OverlayExpand => (Cue::Open, Emphasis::Subtle, false),
            Role::OverlayCollapse => (Cue::Close, Emphasis::Subtle, false),
            Role::NavigationForward => (Cue::Navigate, Emphasis::Normal, false),
            Role::NavigationBackward => (Cue::Navigate, Emphasis::Normal, true),
            Role::NavigationTab => (Cue::Select, Emphasis::Normal, false),
            Role::NotificationInfo => (Cue::Ready, Emphasis::Subtle, false),
            Role::NotificationSuccess => (Cue::Success, Emphasis::Normal, false),
            Role::NotificationWarning => (Cue::Warning, Emphasis::Normal, false),
            Role::NotificationError => (Cue::Error, Emphasis::Normal, false),
            Role::HeroComplete => (Cue::Success, Emphasis::Strong, false),
            Role::HeroMilestone => (Cue::Ready, Emphasis::Strong, false),
        };
        Sound {
            cue,
            emphasis,
            back,
        }
    }
}

impl fmt::Display for Role {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.pad(self.name())
    }
}

/// What a role plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Sound {
    pub cue: Cue,
    pub emphasis: Emphasis,
    /// Played going back: the cue's glides fall instead of rising.
    pub back: bool,
}

/// A daily window in local time, `"HH:MM-HH:MM"`, that may wrap midnight (`"22:00-06:00"`), as the gateway's
/// `quiet_hours` is written. A window that starts where it ends is empty.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct QuietHours {
    start: u16,
    end: u16,
}

impl QuietHours {
    /// From minutes after midnight, each under 1,440.
    pub fn new(start: u16, end: u16) -> Option<QuietHours> {
        (start < 1440 && end < 1440).then_some(QuietHours { start, end })
    }

    /// `"22:00-06:00"`; `None` for anything else.
    pub fn parse(text: &str) -> Option<QuietHours> {
        let minute = |part: &str| -> Option<u16> {
            let (hours, minutes) = part.trim().split_once(':')?;
            let (hours, minutes) = (hours.parse::<u16>().ok()?, minutes.parse::<u16>().ok()?);
            (hours < 24 && minutes < 60).then_some(hours * 60 + minutes)
        };
        let (start, end) = text.split_once('-')?;
        QuietHours::new(minute(start)?, minute(end)?)
    }

    /// Whether `minute` (after local midnight) falls inside the window.
    pub fn contains(self, minute: u16) -> bool {
        let minute = minute % 1440;
        if self.start <= self.end {
            (self.start..self.end).contains(&minute)
        } else {
            minute >= self.start || minute < self.end
        }
    }
}

/// Why a sound stays silent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Silence {
    /// The person has not turned interface sounds on (the default).
    Off,
    /// Inside quiet hours.
    QuietHours,
    /// The app, or the Mac's output, is muted.
    Muted,
    /// A celebration role while heroes are off.
    Hero,
}

/// What an app checks before every play. Off by default: [`Policy::default`] lets nothing through.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Policy {
    pub enabled: bool,
    pub quiet_hours: Option<QuietHours>,
    pub muted: bool,
    /// Celebration roles (`hero.*`) too; off by default, as in sensory-ui.
    pub heroes: bool,
}

impl Policy {
    /// May `role` play at `minute` after local midnight? `Ok` only when the person turned sounds on, it is outside
    /// quiet hours and nothing is muted.
    pub fn may_play(&self, role: Role, minute: u16) -> Result<(), Silence> {
        if !self.enabled {
            return Err(Silence::Off);
        }
        if self.muted {
            return Err(Silence::Muted);
        }
        if self.quiet_hours.is_some_and(|quiet| quiet.contains(minute)) {
            return Err(Silence::QuietHours);
        }
        if role.is_hero() && !self.heroes {
            return Err(Silence::Hero);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_policy_lets_nothing_play() {
        let policy = Policy::default();
        for role in Role::ALL {
            for minute in [0, 600, 1439] {
                assert_eq!(
                    policy.may_play(role, minute),
                    Err(Silence::Off),
                    "{role} at {minute}"
                );
            }
        }
    }

    #[test]
    fn a_turned_on_policy_is_silent_in_quiet_hours_and_when_muted() {
        let quiet = QuietHours::parse("22:00-06:00").expect("a quiet-hours window");
        let on = Policy {
            enabled: true,
            quiet_hours: Some(quiet),
            ..Policy::default()
        };
        assert_eq!(on.may_play(Role::InteractionTap, 12 * 60), Ok(()));
        assert_eq!(
            on.may_play(Role::InteractionTap, 23 * 60),
            Err(Silence::QuietHours)
        );
        assert_eq!(
            on.may_play(Role::InteractionTap, 5 * 60 + 59),
            Err(Silence::QuietHours)
        );
        assert_eq!(on.may_play(Role::InteractionTap, 6 * 60), Ok(()));
        let muted = Policy { muted: true, ..on };
        assert_eq!(
            muted.may_play(Role::NotificationError, 12 * 60),
            Err(Silence::Muted)
        );
        assert_eq!(on.may_play(Role::HeroComplete, 12 * 60), Err(Silence::Hero));
        let heroes = Policy { heroes: true, ..on };
        assert_eq!(heroes.may_play(Role::HeroComplete, 12 * 60), Ok(()));
    }

    #[test]
    fn quiet_hours_read_as_the_gateway_writes_them() {
        assert_eq!(QuietHours::parse("09:30-17:00"), QuietHours::new(570, 1020));
        let day = QuietHours::parse("09:30-17:00").expect("a day window");
        assert!(
            day.contains(570) && day.contains(1019) && !day.contains(1020) && !day.contains(569)
        );
        let empty = QuietHours::parse("08:00-08:00").expect("an empty window");
        assert!(!empty.contains(480));
        for bad in [
            "",
            "22:00",
            "24:00-06:00",
            "22:60-06:00",
            "22-06",
            "ten-six",
        ] {
            assert_eq!(QuietHours::parse(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn every_role_names_itself_and_plays_its_cue() {
        use Cue::*;
        use Emphasis::*;
        // the whole contract, written out: a change to any role's sound is a change to this table
        let table = [
            ("interaction.tap", Tap, Normal, false),
            ("interaction.subtle", Tap, Subtle, false),
            ("interaction.toggle", Toggle, Normal, false),
            ("interaction.confirm", Tap, Strong, false),
            ("overlay.open", Open, Normal, false),
            ("overlay.close", Close, Normal, false),
            ("overlay.expand", Open, Subtle, false),
            ("overlay.collapse", Close, Subtle, false),
            ("navigation.forward", Navigate, Normal, false),
            ("navigation.backward", Navigate, Normal, true),
            ("navigation.tab", Select, Normal, false),
            ("notification.info", Ready, Subtle, false),
            ("notification.success", Success, Normal, false),
            ("notification.warning", Warning, Normal, false),
            ("notification.error", Error, Normal, false),
            ("hero.complete", Success, Strong, false),
            ("hero.milestone", Ready, Strong, false),
        ];
        assert_eq!(table.len(), Role::ALL.len());
        for (role, (name, cue, emphasis, back)) in Role::ALL.into_iter().zip(table) {
            assert_eq!(role.name(), name);
            assert_eq!(Role::from_name(name), Some(role));
            assert_eq!(
                role.sound(),
                Sound {
                    cue,
                    emphasis,
                    back
                },
                "{name}"
            );
        }
        assert_eq!(Role::ALL.iter().filter(|role| role.is_hero()).count(), 2);
    }
}
