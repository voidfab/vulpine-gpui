//! When a web panel's WebContent process stops: the reason in words and what the panel does next.
//!
//! A WKWebView draws its page in a WebContent process of its own. When that process ends (out of memory, over its CPU
//! limit, a crash) the panel goes blank and nothing said so: `webpanel` had no termination handling.
//! WebKit tells the navigation delegate twice over: the public `webViewWebContentProcessDidTerminate:` (wry 0.55.1's
//! `with_on_web_content_process_terminate_handler`) gives the event, and the private
//! `_webView:webContentProcessDidTerminateWithReason:` (WKNavigationDelegatePrivate, the reasons enumerated in
//! webkit-private-headers' `WKProcessStatePrivate.h:163-219`) gives the reason. The live half (`live.rs`) listens to
//! both; this half is pure and tested in every build: the reason's words (a footer's and the Admin's), and the recovery
//! policy.
//!
//! **Recovery ships on** ([`ReloadPolicy::default`]): the panel reloads its page, at most [`RELOADS_PER_MINUTE`] times
//! a minute; past that, or when the app itself ended the process, it stays blank with its words.
//! `PanelOptions::recover` (`live.rs`) is the labeled switch that turns the reload off.

use std::time::{Duration, Instant};

/// How many reloads a panel makes in [`RELOAD_WINDOW`] before it gives up (a page that crashes its process on load
/// would otherwise reload forever).
pub const RELOADS_PER_MINUTE: usize = 3;
/// The window [`RELOADS_PER_MINUTE`] counts over.
pub const RELOAD_WINDOW: Duration = Duration::from_secs(60);

/// Why the WebContent process ended: `_WKProcessTerminationReason` (macOS 10.14+; the shared-process limit 15.2+).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// 0: the process went over its memory limit.
    MemoryLimit,
    /// 1: the process went over its CPU limit (a runaway script).
    CpuLimit,
    /// 2: the app ended it (a closed panel, a reset): intentional.
    RequestedByClient,
    /// 3: the process crashed.
    Crash,
    /// 4: a shared WebContent process crashed too often.
    SharedProcessCrashLimit,
    /// The private callback did not come (only the public event did): the reason is unknown.
    Unreported,
    /// A value this build does not know (a newer macOS).
    Other(i64),
}

impl Reason {
    /// The reason from the SPI's raw value; `None` when only the public event came.
    pub fn from_raw(raw: Option<i64>) -> Reason {
        match raw {
            None => Reason::Unreported,
            Some(0) => Reason::MemoryLimit,
            Some(1) => Reason::CpuLimit,
            Some(2) => Reason::RequestedByClient,
            Some(3) => Reason::Crash,
            Some(4) => Reason::SharedProcessCrashLimit,
            Some(other) => Reason::Other(other),
        }
    }

    /// A stable token for receipts, logs and the Admin's row.
    pub fn slug(self) -> &'static str {
        match self {
            Reason::MemoryLimit => "memory-limit",
            Reason::CpuLimit => "cpu-limit",
            Reason::RequestedByClient => "requested-by-app",
            Reason::Crash => "crash",
            Reason::SharedProcessCrashLimit => "shared-process-crash-limit",
            Reason::Unreported => "unreported",
            Reason::Other(_) => "other",
        }
    }

    /// The words a footer and the Admin show (no codes, no hex: a voice may read them).
    pub fn words(self) -> &'static str {
        match self {
            Reason::MemoryLimit => "the page ran out of memory and its process was stopped",
            Reason::CpuLimit => "the page used too much processor time and its process was stopped",
            Reason::RequestedByClient => "the app closed the page's process",
            Reason::Crash => "the page's process crashed",
            Reason::SharedProcessCrashLimit => "the page's shared process crashed too often",
            Reason::Unreported => "the page's process stopped for a reason WebKit did not give",
            Reason::Other(_) => "the page's process stopped for a reason this build does not know",
        }
    }
}

/// What the panel does after a termination.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Recovery {
    /// It loads its page again.
    Reload,
    /// It stays blank: recovery is off.
    Off,
    /// It stays blank: the app ended the process on purpose.
    Intended,
    /// It stays blank: it already reloaded [`RELOADS_PER_MINUTE`] times in the last minute.
    GaveUp,
}

impl Recovery {
    /// The words after the reason's.
    pub fn words(self) -> &'static str {
        match self {
            Recovery::Reload => "the panel loaded its page again",
            Recovery::Off => "the panel stays blank (recovery is off)",
            Recovery::Intended => "the panel stays blank",
            Recovery::GaveUp => "the panel stays blank after three reloads in a minute",
        }
    }
}

/// The panel's recovery policy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReloadPolicy {
    /// Reload after a termination (on by default; `PanelOptions::recover` in the live half).
    pub reload: bool,
    pub max_reloads: usize,
    pub window: Duration,
}

impl Default for ReloadPolicy {
    fn default() -> Self {
        ReloadPolicy {
            reload: true,
            max_reloads: RELOADS_PER_MINUTE,
            window: RELOAD_WINDOW,
        }
    }
}

/// One termination: why, what the panel did, and how many the panel has seen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Termination {
    pub reason: Reason,
    pub recovery: Recovery,
    /// The panel's terminations so far, this one included.
    pub count: u64,
}

impl Termination {
    /// One line: the reason's words, then the recovery's ("the page's process crashed; the panel loaded its page
    /// again").
    pub fn line(&self) -> String {
        format!("{}; {}", self.reason.words(), self.recovery.words())
    }
}

/// A panel's terminations: decides each one's recovery under the policy.
#[derive(Debug, Default)]
pub struct Ledger {
    policy: ReloadPolicy,
    reloads: Vec<Instant>,
    count: u64,
    last: Option<Termination>,
}

impl Ledger {
    pub fn new(policy: ReloadPolicy) -> Self {
        Ledger {
            policy,
            ..Ledger::default()
        }
    }

    /// Records a termination at `now` and decides what the panel does.
    pub fn record(&mut self, reason: Reason, now: Instant) -> Termination {
        self.count += 1;
        let window = self.policy.window;
        self.reloads
            .retain(|at| now.saturating_duration_since(*at) < window);
        let recovery = if reason == Reason::RequestedByClient {
            Recovery::Intended
        } else if !self.policy.reload {
            Recovery::Off
        } else if self.reloads.len() >= self.policy.max_reloads {
            Recovery::GaveUp
        } else {
            self.reloads.push(now);
            Recovery::Reload
        };
        let event = Termination {
            reason,
            recovery,
            count: self.count,
        };
        self.last = Some(event);
        event
    }

    /// The last termination, if any.
    pub fn last(&self) -> Option<Termination> {
        self.last
    }

    /// How many terminations the panel has seen.
    pub fn count(&self) -> u64 {
        self.count
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_spi_reason_has_words_and_a_stable_slug() {
        let all = [0, 1, 2, 3, 4].map(|raw| Reason::from_raw(Some(raw)));
        assert_eq!(
            all,
            [
                Reason::MemoryLimit,
                Reason::CpuLimit,
                Reason::RequestedByClient,
                Reason::Crash,
                Reason::SharedProcessCrashLimit
            ]
        );
        assert_eq!(Reason::from_raw(None), Reason::Unreported);
        assert_eq!(Reason::from_raw(Some(9)), Reason::Other(9));
        let mut slugs: Vec<&str> = all.iter().map(|r| r.slug()).collect();
        slugs.push(Reason::Unreported.slug());
        slugs.push(Reason::Other(9).slug());
        let mut unique = slugs.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), slugs.len(), "one slug per reason");
        for r in all
            .iter()
            .chain([Reason::Unreported, Reason::Other(9)].iter())
        {
            let w = r.words();
            assert!(w.starts_with("the "), "{w}");
            assert!(
                !w.chars().any(|c| c.is_ascii_digit()),
                "no codes in words a voice may read: {w}"
            );
        }
    }

    #[test]
    fn a_crash_reloads_until_the_minute_is_full() {
        let t0 = Instant::now();
        let mut ledger = Ledger::new(ReloadPolicy::default());
        for i in 0..RELOADS_PER_MINUTE {
            let e = ledger.record(Reason::Crash, t0 + Duration::from_secs(i as u64));
            assert_eq!(e.recovery, Recovery::Reload, "reload {i}");
        }
        let e = ledger.record(Reason::MemoryLimit, t0 + Duration::from_secs(10));
        assert_eq!(e.recovery, Recovery::GaveUp);
        assert_eq!(e.count, RELOADS_PER_MINUTE as u64 + 1);
        assert_eq!(
            e.line(),
            "the page ran out of memory and its process was stopped; the panel stays blank after three reloads in a minute"
        );
        // A minute after the first reloads, the window has room again.
        let e = ledger.record(Reason::Crash, t0 + Duration::from_secs(61));
        assert_eq!(e.recovery, Recovery::Reload);
        assert_eq!(ledger.last(), Some(e));
        assert_eq!(ledger.count(), RELOADS_PER_MINUTE as u64 + 2);
    }

    #[test]
    fn the_app_s_own_ending_and_the_switch_never_reload() {
        let now = Instant::now();
        let mut on = Ledger::new(ReloadPolicy::default());
        assert_eq!(
            on.record(Reason::RequestedByClient, now).recovery,
            Recovery::Intended
        );
        let mut off = Ledger::new(ReloadPolicy {
            reload: false,
            ..ReloadPolicy::default()
        });
        let e = off.record(Reason::Crash, now);
        assert_eq!(e.recovery, Recovery::Off);
        assert_eq!(
            e.line(),
            "the page's process crashed; the panel stays blank (recovery is off)"
        );
        assert!(ReloadPolicy::default().reload, "recovery ships on");
    }
}
