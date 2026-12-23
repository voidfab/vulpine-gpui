//! How a list of rows changed, as the fewest edits a virtual list (GPUI's `ListState`) can take
//! while keeping its scroll: nothing ([`SplicePlan::Same`]), one or more splices ([`SplicePlan::Splice`]: replace the old rows in
//! a range with so many new ones), or a full reset when the two lists share nothing ([`SplicePlan::Reset`]). A prepend
//! (older turns loaded above), an append (a new turn), a top trim (the log's cap) and an edit in the middle each come
//! out as one splice, so only the rows that changed are measured again; the kept prefix and suffix keep their
//! measured heights and the reader's place.
//!
//! Keys only: the caller names each row by what keeps its identity (a client id first, a server id second, so a
//! pending row keeps its place when the server's id arrives). Which rows' heights changed (the window-signature
//! hash, so a notify that changed nothing does no re-layout) stays the caller's. O(n) compares per data change and
//! none at rest. After parla's timeline splices (MPL-2.0: the idea alone, written fresh; no code is taken).

use std::ops::Range;

/// What a list's change asks of a virtual list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SplicePlan {
    /// The keys are the same: nothing to measure again.
    Same,
    /// Nothing is shared: measure everything (the scroll goes to the caller's default).
    Reset,
    /// In order, each (old range, how many new rows replace it), with indices in the OLD list (apply from the last,
    /// or adjust; [`SplicePlan::Splice`] holds one entry for every change this planner makes today).
    Splice(Vec<(Range<usize>, usize)>),
}

impl SplicePlan {
    /// Rows that will be measured again (the new rows the splices bring in; every new row on a reset).
    pub fn measured(&self, new_len: usize) -> usize {
        match self {
            SplicePlan::Same => 0,
            SplicePlan::Reset => new_len,
            SplicePlan::Splice(edits) => edits.iter().map(|(_, n)| n).sum(),
        }
    }
}

/// The plan from `old` to `new`: the shared prefix and suffix are kept, the middle is one splice; two lists that
/// share neither a first nor a last key are a reset.
pub fn plan<K: PartialEq>(old: &[K], new: &[K]) -> SplicePlan {
    if old == new {
        return SplicePlan::Same;
    }
    let prefix = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let room = old.len().min(new.len()) - prefix;
    let suffix = old
        .iter()
        .rev()
        .zip(new.iter().rev())
        .take(room)
        .take_while(|(a, b)| a == b)
        .count();
    if prefix == 0 && suffix == 0 && !old.is_empty() && !new.is_empty() {
        return SplicePlan::Reset;
    }
    let removed = prefix..old.len() - suffix;
    let added = new.len() - suffix - prefix;
    SplicePlan::Splice(vec![(removed, added)])
}

/// `old` with `plan` applied, taking the new rows from `new` (what a list holds after the splice). A test's oracle
/// and a host's check.
pub fn apply<K: Clone + PartialEq>(old: &[K], new: &[K], plan: &SplicePlan) -> Vec<K> {
    match plan {
        SplicePlan::Same => old.to_vec(),
        SplicePlan::Reset => new.to_vec(),
        SplicePlan::Splice(edits) => {
            let mut out = old.to_vec();
            // From the last, so an earlier range keeps its indices; a range's new rows start where it starts.
            for (range, n) in edits.iter().rev() {
                let fresh = new[range.start..range.start + n].iter().cloned();
                out.splice(range.clone(), fresh);
            }
            out
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(old: &[u32], new: &[u32]) -> SplicePlan {
        let p = plan(old, new);
        assert_eq!(apply(old, new, &p), new, "the plan rebuilds the new list");
        p
    }

    #[test]
    fn a_prepend_is_one_splice_at_the_top() {
        let p = check(&[3, 4, 5], &[1, 2, 3, 4, 5]);
        assert_eq!(p, SplicePlan::Splice(vec![(0..0, 2)]));
        assert_eq!(p.measured(5), 2, "only the two older rows are measured");
    }

    #[test]
    fn an_append_is_one_splice_at_the_foot() {
        let p = check(&[1, 2, 3], &[1, 2, 3, 4]);
        assert_eq!(p, SplicePlan::Splice(vec![(3..3, 1)]));
        assert_eq!(p.measured(4), 1);
    }

    #[test]
    fn a_top_trim_removes_rows_and_measures_none() {
        let p = check(&[1, 2, 3, 4, 5], &[3, 4, 5]);
        assert_eq!(p, SplicePlan::Splice(vec![(0..2, 0)]));
        assert_eq!(p.measured(3), 0);
    }

    #[test]
    fn a_middle_delete_keeps_the_prefix_and_suffix() {
        let p = check(&[1, 2, 3, 4, 5], &[1, 2, 5]);
        assert_eq!(p, SplicePlan::Splice(vec![(2..4, 0)]));
        let edit = check(&[1, 2, 3, 4, 5], &[1, 2, 9, 4, 5]);
        assert_eq!(
            edit,
            SplicePlan::Splice(vec![(2..3, 1)]),
            "one row changed: one row"
        );
    }

    #[test]
    fn disjoint_lists_reset_and_equal_lists_do_nothing() {
        assert_eq!(check(&[1, 2, 3], &[7, 8]), SplicePlan::Reset);
        assert_eq!(check(&[1, 2, 3], &[1, 2, 3]), SplicePlan::Same);
        assert_eq!(check(&[], &[1, 2]), SplicePlan::Splice(vec![(0..0, 2)]));
        assert_eq!(check(&[1, 2], &[]), SplicePlan::Splice(vec![(0..2, 0)]));
        // A repeated key is not counted twice in the prefix and the suffix.
        assert_eq!(
            check(&[1, 1], &[1, 1, 1]),
            SplicePlan::Splice(vec![(2..2, 1)])
        );
    }

    #[test]
    fn a_pending_rows_key_keeps_its_place_when_the_server_answers() {
        // The caller keys by client id first: the server's id arriving changes no key.
        let old = ["c1", "c2", "c3"];
        let new = ["c1", "c2", "c3"];
        assert_eq!(plan(&old, &new), SplicePlan::Same);
    }
}
