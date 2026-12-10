//! A panel's manifest: the words a host lists it by and the feeds it reads (std only; a build script reads none of it,
//! the host's tests do).

/// The most characters a sidebar word may have (it sits beside a 256 pt sidebar's icon and badge).
pub const MAX_LABEL: usize = 24;
/// The most characters a header line may have (one line under the title at the host's narrowest width).
pub const MAX_LINE: usize = 96;
/// The most characters an id may have.
const MAX_ID: usize = 32;

/// One named source of JSON the panel reads. The host answers it; the Admin admits only its read-only commands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Feed {
    /// The host's name for the source (the Admin: a read of its own health).
    pub name: &'static str,
    /// Read at most this often, ms; 0: as often as the host reads (the Admin: every poll cycle).
    pub every_ms: u64,
}

impl Feed {
    /// A feed read as often as the host reads.
    pub const fn new(name: &'static str) -> Feed {
        Feed { name, every_ms: 0 }
    }

    /// The same feed read at most every `ms`.
    pub const fn every(self, ms: u64) -> Feed {
        Feed {
            every_ms: ms,
            ..self
        }
    }
}

/// What a host lists a panel by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Manifest {
    /// Lower case words joined by single hyphens (`turn-pulse`); the panel's folder has the same name.
    pub id: &'static str,
    /// The sidebar's and the header's word (at most [`MAX_LABEL`] characters).
    pub label: &'static str,
    /// The line under the header: what the panel is for, in plain words (at most [`MAX_LINE`] characters).
    pub line: &'static str,
    /// The feeds it reads while it is open.
    pub feeds: &'static [Feed],
    /// An unfinished panel: a host lists it only while its Labs switch is on (a direct open still draws it), so a panel
    /// can ship before it is ready without reaching everyone's sidebar.
    pub labs: bool,
}

/// The problem with a one-line word a host lists (a label, a line), or `None`: `what` names it in the words.
pub(crate) fn word_problem(what: &str, text: &str, max: usize) -> Option<String> {
    if text.trim().is_empty() {
        Some(format!("{what} is empty"))
    } else if text.trim() != text || text.contains('\n') {
        Some(format!("{what} {text:?}: one line, no space at either end"))
    } else if text.chars().count() > max {
        Some(format!(
            "{what} {text:?}: {} characters, at most {max}",
            text.chars().count()
        ))
    } else {
        None
    }
}

/// Whether `name` is a feed name: lower case letters, digits, `_`, `-` and `.`.
pub(crate) fn is_feed_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '-' | '.'))
}

/// Whether `id` is a panel id: lower case ASCII letters and digits in words joined by single hyphens, starting with a
/// letter, at most 32 characters.
pub fn is_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_ID
        && id.starts_with(|c: char| c.is_ascii_lowercase())
        && !id.ends_with('-')
        && !id.contains("--")
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

impl Manifest {
    /// The fields a panel need not spell, so a field the contract gains later breaks no panel: a panel writes
    /// its id, label, line and feeds, then `..Manifest::DEFAULT` (an empty id and words, no feeds, not Labs). Alone it
    /// is not a good manifest (`problems` names its empty id and words).
    pub const DEFAULT: Manifest = Manifest {
        id: "",
        label: "",
        line: "",
        feeds: &[],
        labs: false,
    };

    /// The same manifest marked Labs (an unfinished panel a host lists only while its Labs switch is on):
    /// `Manifest { id, label, line, feeds, ..Manifest::DEFAULT }.labs()`.
    pub const fn labs(self) -> Manifest {
        Manifest { labs: true, ..self }
    }

    /// Every rule this manifest breaks, in words (empty: a good manifest). The host adds its own (an id or a word it
    /// already uses, a feed it does not admit).
    pub fn problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        if !is_id(self.id) {
            out.push(format!(
                "id {:?}: lower case words joined by single hyphens, starting with a letter, at most {MAX_ID} characters",
                self.id
            ));
        }
        out.extend(word_problem("label", self.label, MAX_LABEL));
        out.extend(word_problem("line", self.line, MAX_LINE));
        for (i, feed) in self.feeds.iter().enumerate() {
            if !is_feed_name(feed.name) {
                out.push(format!(
                    "feed {:?}: lower case letters, digits, '_', '-' and '.'",
                    feed.name
                ));
            }
            if self.feeds[..i].iter().any(|f| f.name == feed.name) {
                out.push(format!("feed {:?} is listed twice", feed.name));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: Manifest = Manifest {
        id: "turn-pulse",
        label: "Turn pulse",
        line: "How fast each reply came today",
        feeds: &[Feed::new("get_admin_performance").every(30_000)],
        ..Manifest::DEFAULT
    };

    #[test]
    fn ids_are_hyphenated_lower_case_words() {
        for good in ["pulse", "turn-pulse", "a1", "room-2-lights"] {
            assert!(is_id(good), "{good}");
        }
        for bad in [
            "",
            "Pulse",
            "turn_pulse",
            "-pulse",
            "pulse-",
            "turn--pulse",
            "2pulse",
            "turn pulse",
            "_template",
            "a-very-long-panel-id-that-goes-on",
        ] {
            assert!(!is_id(bad), "{bad}");
        }
    }

    const BAD: Manifest = Manifest {
        id: "Turn Pulse",
        label: " ",
        line: "a line that runs on and on and on and on and on and on and on and on and on and on and past the end",
        feeds: &[Feed::new("get_admin_performance"), Feed::new("get_admin_performance"), Feed::new("Bad Name")],
        ..Manifest::DEFAULT
    };

    #[test]
    fn a_good_manifest_has_no_problem_and_a_bad_one_names_each() {
        assert_eq!(GOOD.problems(), Vec::<String>::new());
        let problems = BAD.problems();
        assert_eq!(problems.len(), 5, "{problems:#?}");
        assert!(
            problems[0].starts_with("id \"Turn Pulse\""),
            "{}",
            problems[0]
        );
        assert_eq!(problems[1], "label is empty");
        assert!(problems[2].contains("at most 96"), "{}", problems[2]);
        assert!(problems[3].contains("listed twice"), "{}", problems[3]);
        assert!(
            problems[4].starts_with("feed \"Bad Name\""),
            "{}",
            problems[4]
        );
    }

    /// A panel that spells only its words and feeds is not Labs, and the default alone is not a panel.
    #[test]
    fn the_default_fills_what_a_panel_leaves_out() {
        let good = GOOD;
        assert!(!good.labs, "not Labs unless a panel says so");
        let marked = good.labs();
        assert_eq!((marked.labs, marked.id), (true, good.id));
        assert!(!Manifest::DEFAULT.problems().is_empty());
    }

    #[test]
    fn a_feeds_cadence_is_its_own() {
        assert_eq!(Feed::new("x").every_ms, 0);
        assert_eq!(
            Feed::new("x").every(4_000),
            Feed {
                name: "x",
                every_ms: 4_000
            }
        );
    }
}
