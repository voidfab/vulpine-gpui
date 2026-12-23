//! A block's inline Markdown read into plain text and the marks on it: bold, italic, strike, inline code and links, for
//! the panel to draw as one styled text instead of showing the marks.
//!
//! The parse is ours (no dependency, about the CommonMark subset a reply uses): `**bold**` or `__bold__`,
//! `*italic*` or `_italic_` (an underscore inside a word, as in `snake_case`, is a letter), `***both***`,
//! `~~strike~~`, `` `code` `` (any run of backticks, closed by the same run; nothing inside is read), links written
//! `[words](https://…)` or `<https://…>` and bare `https://…` addresses, and a backslash before punctuation. A link
//! opens only for http, https and mailto; any other destination draws its words plain. A mark counts only once its
//! closer is in the text: while a reply streams, an unclosed `**` stays literal in the tail block and turns bold
//! when its closer arrives. Emphasis is matched as CommonMark matches it (a delimiter stack, the rule of three, two
//! marks may close on one run: `**bold *both***`), with one difference for streaming: a closing run that ends the
//! text and is shorter than its opener waits (`**Signal*` stays literal rather than flick to italic and back).
//! Inside a code span whose closing backtick has not arrived, marks are read as marks until it does (CommonMark's
//! reading of the prefix).
//!
//! The words are only drawn: what the gateway speaks and sends is the reply's text, never this. [`Inline::source_offset`]
//! maps a drawn byte back to the source (a click, a word clock).
//!
//! The shape of the result (text plus range tables, nested marks composing) follows mdhtml2gpui's `Runs` builder
//! (AnswerDotAI, src/inline.rs, Apache-2.0); the GPUI half is `inline_runs.rs`.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;

#[cfg(feature = "inline")]
#[path = "inline_runs.rs"]
mod runs;
#[cfg(feature = "view")]
pub(crate) use runs::styled_with_layout;
#[cfg(feature = "inline")]
pub use runs::{runs, source_offset, styled, styled_linked, InlineLook, LinkNodes, Runs};

/// The marks on a stretch of text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Marks {
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    /// Inline code: the mono family on a chip.
    pub code: bool,
    /// Part of a link's words.
    pub link: bool,
}

impl Marks {
    fn any(self) -> bool {
        self != Marks::default()
    }
}

/// A block's words with their marks: the text drawn, its marked stretches and its links.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Inline {
    /// The words as drawn, marks removed.
    pub text: String,
    /// The marked stretches of `text`, in order and never overlapping, each with every mark it carries.
    pub spans: Vec<(Range<usize>, Marks)>,
    /// Each link's words in `text` and where it goes, in order.
    pub links: Vec<(Range<usize>, String)>,
    /// Where each stretch copied from the source starts: (in `text`, in the source).
    map: Vec<(usize, usize)>,
}

impl Inline {
    /// True when nothing in the source was a mark: the text is the source, unchanged.
    pub fn is_plain(&self) -> bool {
        self.spans.is_empty() && self.links.is_empty() && self.map.len() <= 1
    }

    /// The source byte that the drawn byte `rendered` came from (past the end maps past the source's last copy).
    pub fn source_offset(&self, rendered: usize) -> usize {
        let at = self.map.partition_point(|(r, _)| *r <= rendered);
        match at.checked_sub(1).and_then(|i| self.map.get(i)) {
            Some((r, s)) => s + (rendered - r),
            None => rendered,
        }
    }

    fn copy(&mut self, src: &str, from: usize, to: usize, marks: Marks) {
        if from >= to {
            return;
        }
        let start = self.text.len();
        match self.map.last() {
            Some((r, s)) if s + (start - r) == from => {}
            _ => self.map.push((start, from)),
        }
        self.text.push_str(&src[from..to]);
        let end = self.text.len();
        if !marks.any() {
            return;
        }
        match self.spans.last_mut() {
            Some((range, m)) if range.end == start && *m == marks => range.end = end,
            _ => self.spans.push((start..end, marks)),
        }
    }
}

/// Reads `src`'s inline marks.
pub fn parse(src: &str) -> Inline {
    let mut out = Inline::default();
    Reader {
        src,
        failed: Default::default(),
    }
    .read(&mut out, 0, src.len(), Marks::default(), false);
    out
}

/// The destinations a link may open: http, https and mailto, whatever their case.
pub fn openable(url: &str) -> bool {
    let lower = url.get(..8).unwrap_or(url).to_ascii_lowercase();
    lower.starts_with("https://") || lower.starts_with("http://") || lower.starts_with("mailto:")
}

/// The longest a link's address may run, in bytes: past it the `[` is text.
const LINK_DEST_MAX: usize = 2048;

fn punct(c: char) -> bool {
    c.is_ascii_punctuation() || (!c.is_alphanumeric() && !c.is_whitespace() && !c.is_control())
}

fn with(a: Marks, b: Marks) -> Marks {
    Marks {
        bold: a.bold || b.bold,
        italic: a.italic || b.italic,
        strike: a.strike || b.strike,
        code: a.code || b.code,
        link: a.link || b.link,
    }
}

const CODE: Marks = Marks {
    bold: false,
    italic: false,
    strike: false,
    code: true,
    link: false,
};
const LINK: Marks = Marks {
    bold: false,
    italic: false,
    strike: false,
    code: false,
    link: true,
};

/// One piece of a range, before its emphasis is matched.
enum Piece {
    /// Source bytes drawn as they are.
    Text(Range<usize>),
    /// Inline code's words.
    Code(Range<usize>),
    /// A link's words (read again inside it) and its address, when it opens.
    Link {
        words: Range<usize>,
        url: Option<Range<usize>>,
    },
    /// An address drawn as a link of itself.
    Auto(Range<usize>),
    /// A run of `*`, `_` or `~~` (an index into the runs).
    Run(usize),
}

/// A run of delimiters and what the matching took of it.
struct Run {
    c: u8,
    at: usize,
    len: usize,
    open: bool,
    close: bool,
    /// Taken from its start as a closer, and from its end as an opener.
    left: usize,
    right: usize,
    piece: usize,
}

impl Run {
    fn rest(&self) -> usize {
        self.len - self.left - self.right
    }
}

struct Reader<'a> {
    src: &'a str,
    /// Code-span searches that found no closer: (backticks, end of the range) -> the earliest start that failed. The
    /// search is a pure property of the bytes, so a later one for the same run inside the failed one fails too.
    failed: RefCell<HashMap<(usize, usize), usize>>,
}

impl Reader<'_> {
    fn bytes(&self) -> &[u8] {
        self.src.as_bytes()
    }

    fn run_len(&self, i: usize, end: usize, c: u8) -> usize {
        self.bytes()[i..end].iter().take_while(|b| **b == c).count()
    }

    fn before(&self, i: usize) -> Option<char> {
        self.src[..i].chars().next_back()
    }

    fn after(&self, i: usize) -> Option<char> {
        self.src[i..].chars().next()
    }

    /// (can open, can close) for the delimiter run at `i..i + n`, by CommonMark's flanking rules.
    fn flanks(&self, c: u8, i: usize, n: usize) -> (bool, bool) {
        let (prev, next) = (self.before(i), self.after(i + n));
        let loose = |c: Option<char>| c.is_none_or(|c| c.is_whitespace() || punct(c));
        let left =
            next.is_some_and(|c| !c.is_whitespace()) && (!next.is_some_and(punct) || loose(prev));
        let right =
            prev.is_some_and(|c| !c.is_whitespace()) && (!prev.is_some_and(punct) || loose(next));
        if c == b'_' {
            (
                left && (!right || prev.is_some_and(punct)),
                right && (!left || next.is_some_and(punct)),
            )
        } else {
            (left, right)
        }
    }

    /// A code span opened by `n` backticks at `i`: where its closing run starts.
    fn code_close(&self, i: usize, n: usize, end: usize) -> Option<usize> {
        let from = i + n;
        if self
            .failed
            .borrow()
            .get(&(n, end))
            .is_some_and(|at| *at <= from)
        {
            return None;
        }
        let mut j = from;
        while j < end {
            if self.bytes()[j] == b'`' {
                let m = self.run_len(j, end, b'`');
                if m == n {
                    return Some(j);
                }
                j += m;
            } else {
                j += 1;
            }
        }
        let mut failed = self.failed.borrow_mut();
        let at = failed.entry((n, end)).or_insert(from);
        *at = (*at).min(from);
        None
    }

    /// Each `[` in the range and its matching `]`, in one pass (escapes and code spans skipped).
    fn brackets(&self, start: usize, end: usize) -> HashMap<usize, usize> {
        let b = self.bytes();
        let (mut open, mut pairs) = (Vec::new(), HashMap::new());
        let mut j = start;
        while j < end {
            match b[j] {
                b'\\' => j += 2,
                b'`' => {
                    let n = self.run_len(j, end, b'`');
                    j = self.code_close(j, n, end).map_or(j + n, |close| close + n);
                }
                b'[' => {
                    open.push(j);
                    j += 1;
                }
                b']' => {
                    if let Some(at) = open.pop() {
                        pairs.insert(at, j);
                    }
                    j += 1;
                }
                _ => j += 1,
            }
        }
        pairs
    }

    /// A link at `i` (its `[`): (its words, its address, where it ends). The address may hold balanced parens.
    fn link(
        &self,
        i: usize,
        end: usize,
        brackets: &HashMap<usize, usize>,
    ) -> Option<(Range<usize>, Range<usize>, usize)> {
        let b = self.bytes();
        let close = *brackets.get(&i)?;
        if close == i + 1 || b.get(close + 1) != Some(&b'(') {
            return None;
        }
        let from = close + 2;
        let (mut k, mut depth) = (from, 0usize);
        loop {
            if k >= end || k - from > LINK_DEST_MAX {
                return None;
            }
            match b[k] {
                b'(' => depth += 1,
                b')' if depth == 0 => break,
                b')' => depth -= 1,
                b'\\' => k += 1,
                b'[' | b']' | b'<' => return None,
                x if x.is_ascii_whitespace() => return None,
                _ => {}
            }
            k += 1;
        }
        (k > from).then(|| (i + 1..close, from..k, k + 1))
    }

    /// A bare address at `i` (`http://` or `https://` after no letter): where it ends, closing punctuation left out.
    fn bare(&self, i: usize, end: usize) -> Option<usize> {
        let rest = &self.src[i..end];
        let scheme = ["https://", "http://"]
            .into_iter()
            .find(|s| rest.starts_with(s))?;
        if self
            .before(i)
            .is_some_and(|c| c.is_alphanumeric() || c == '<')
        {
            return None;
        }
        // A link's destination still streaming (`[words](https://…` before its `)`) stays literal: linking the address
        // now would flick to the words once the `)` lands.
        if self.src[..i].ends_with("](") {
            return None;
        }
        let mut stop = rest
            .find(|c: char| c.is_whitespace() || c == '<')
            .unwrap_or(rest.len());
        // Counted once and kept as the tail is trimmed: a recount per trimmed character was quadratic.
        let opens = rest[..stop].matches('(').count();
        let mut closes = rest[..stop].matches(')').count();
        while stop > scheme.len() {
            let last = rest[..stop].chars().next_back()?;
            if ".,:;!?'\"*_~".contains(last) || (last == ')' && closes > opens) {
                if last == ')' {
                    closes -= 1;
                }
                stop -= last.len_utf8();
            } else {
                break;
            }
        }
        (stop > scheme.len()).then_some(i + stop)
    }

    /// The range cut into pieces: text, code, links, addresses and delimiter runs.
    fn pieces(&self, start: usize, end: usize, in_link: bool) -> (Vec<Piece>, Vec<Run>) {
        let b = self.bytes();
        let brackets = if in_link {
            HashMap::new()
        } else {
            self.brackets(start, end)
        };
        let (mut pieces, mut runs) = (Vec::new(), Vec::new());
        let (mut i, mut plain) = (start, start);
        let flush = |pieces: &mut Vec<Piece>, from: usize, to: usize| {
            if from < to {
                pieces.push(Piece::Text(from..to));
            }
        };
        while i < end {
            match b[i] {
                b'\\' if i + 1 < end && b[i + 1].is_ascii_punctuation() => {
                    flush(&mut pieces, plain, i);
                    pieces.push(Piece::Text(i + 1..i + 2));
                    i += 2;
                    plain = i;
                }
                b'`' => {
                    let n = self.run_len(i, end, b'`');
                    let Some(close) = self.code_close(i, n, end) else {
                        i += n;
                        continue;
                    };
                    flush(&mut pieces, plain, i);
                    let (mut from, mut to) = (i + n, close);
                    let inner = &self.src[from..to];
                    if inner.len() > 1
                        && inner.starts_with(' ')
                        && inner.ends_with(' ')
                        && !inner.trim().is_empty()
                    {
                        from += 1;
                        to -= 1;
                    }
                    pieces.push(Piece::Code(from..to));
                    i = close + n;
                    plain = i;
                }
                b'!' if !in_link && b.get(i + 1) == Some(&b'[') => {
                    // A picture's words in its place: the panel draws no image inside a line.
                    match self.link(i + 1, end, &brackets) {
                        Some((words, _, after)) => {
                            flush(&mut pieces, plain, i);
                            pieces.push(Piece::Link { words, url: None });
                            i = after;
                            plain = i;
                        }
                        None => i += 1,
                    }
                }
                b'[' if !in_link => match self.link(i, end, &brackets) {
                    Some((words, dest, after)) => {
                        flush(&mut pieces, plain, i);
                        let url = openable(&self.src[dest.clone()]).then_some(dest);
                        pieces.push(Piece::Link { words, url });
                        i = after;
                        plain = i;
                    }
                    None => i += 1,
                },
                b'<' if !in_link => {
                    let rest = &self.src[i + 1..end];
                    let gt = rest.find(|c: char| c == '>' || c.is_whitespace() || c == '<');
                    match gt {
                        Some(g) if rest.as_bytes()[g] == b'>' && openable(&rest[..g]) => {
                            flush(&mut pieces, plain, i);
                            pieces.push(Piece::Auto(i + 1..i + 1 + g));
                            i += g + 2;
                            plain = i;
                        }
                        _ => i += 1,
                    }
                }
                b'h' if !in_link => match self.bare(i, end) {
                    Some(stop) => {
                        flush(&mut pieces, plain, i);
                        pieces.push(Piece::Auto(i..stop));
                        i = stop;
                        plain = i;
                    }
                    None => i += 1,
                },
                c @ (b'*' | b'_' | b'~') => {
                    let n = self.run_len(i, end, c);
                    let (open, close) = self.flanks(c, i, n);
                    if (c == b'~' && n != 2) || !(open || close) {
                        i += n;
                        continue;
                    }
                    flush(&mut pieces, plain, i);
                    runs.push(Run {
                        c,
                        at: i,
                        len: n,
                        open,
                        close,
                        left: 0,
                        right: 0,
                        piece: pieces.len(),
                    });
                    pieces.push(Piece::Run(runs.len() - 1));
                    i += n;
                    plain = i;
                }
                _ => i += 1,
            }
        }
        flush(&mut pieces, plain, end);
        (pieces, runs)
    }

    /// CommonMark's emphasis matching over the runs: (opener, closer, the mark) for each match.
    fn matches(&self, runs: &mut [Run]) -> Vec<(usize, usize, Marks)> {
        let mut stack: Vec<usize> = Vec::new();
        // The stack's floor for a closer that found no opener: (char, the closer can open, its length mod 3).
        let mut floor: HashMap<(u8, bool, usize), usize> = HashMap::new();
        let mut found = Vec::new();
        for k in 0..runs.len() {
            if runs[k].close {
                while runs[k].rest() > 0 {
                    let key = (runs[k].c, runs[k].open, runs[k].len % 3);
                    let bottom = floor.get(&key).copied().unwrap_or(0).min(stack.len());
                    let closer = &runs[k];
                    let hit = (bottom..stack.len()).rev().find(|&s| {
                        let o = &runs[stack[s]];
                        let three = (o.close || closer.open)
                            && (o.len + closer.len).is_multiple_of(3)
                            && !(o.len.is_multiple_of(3) && closer.len.is_multiple_of(3));
                        o.c == closer.c && o.rest() > 0 && (o.c == b'~' || !three)
                    });
                    let Some(s) = hit else {
                        floor.insert(key, stack.len());
                        break;
                    };
                    let o = stack[s];
                    let (o_rest, c_rest) = (runs[o].rest(), runs[k].rest());
                    // Streaming: a closer that ends the text and is shorter than its opener may still grow.
                    if runs[k].at + runs[k].len == self.src.len() && c_rest < o_rest {
                        break;
                    }
                    let take = if runs[k].c == b'~' || (o_rest >= 2 && c_rest >= 2) {
                        2
                    } else {
                        1
                    };
                    let mut mark = Marks::default();
                    match (runs[k].c, take) {
                        (b'~', _) => mark.strike = true,
                        (_, 2) => mark.bold = true,
                        _ => mark.italic = true,
                    }
                    runs[o].right += take;
                    runs[k].left += take;
                    found.push((o, k, mark));
                    stack.truncate(s + 1);
                    if runs[o].rest() == 0 {
                        stack.pop();
                    }
                    // A floor is a stack height: once the stack shrinks below it, openers pushed later sit under the
                    // stale height and would be skipped. Floors only fall, so this stays amortised
                    // linear.
                    for v in floor.values_mut() {
                        *v = (*v).min(stack.len());
                    }
                }
            }
            if runs[k].open && runs[k].rest() > 0 {
                stack.push(k);
            }
        }
        found
    }

    fn read(&self, out: &mut Inline, start: usize, end: usize, marks: Marks, in_link: bool) {
        let (pieces, mut runs) = self.pieces(start, end, in_link);
        let found = self.matches(&mut runs);
        // How many matches of each kind hold each piece: added after the opener's piece, taken off at the closer's.
        let mut held = vec![[0i32; 3]; pieces.len() + 1];
        for (o, k, mark) in &found {
            let kind = usize::from(mark.italic) + 2 * usize::from(mark.strike);
            held[runs[*o].piece + 1][kind] += 1;
            held[runs[*k].piece][kind] -= 1;
        }
        let mut now = [0i32; 3];
        for (n, piece) in pieces.iter().enumerate() {
            for (kind, count) in now.iter_mut().enumerate() {
                *count += held[n][kind];
            }
            let here = with(
                marks,
                Marks {
                    bold: now[0] > 0,
                    italic: now[1] > 0,
                    strike: now[2] > 0,
                    ..Marks::default()
                },
            );
            match piece {
                Piece::Text(r) => out.copy(self.src, r.start, r.end, here),
                Piece::Code(r) => out.copy(self.src, r.start, r.end, with(here, CODE)),
                Piece::Link { words, url } => match url {
                    Some(url) => {
                        let at = out.text.len();
                        self.read(out, words.start, words.end, with(here, LINK), true);
                        out.links
                            .push((at..out.text.len(), self.src[url.clone()].to_string()));
                    }
                    None => self.read(out, words.start, words.end, here, true),
                },
                Piece::Auto(r) => {
                    let at = out.text.len();
                    out.copy(self.src, r.start, r.end, with(here, LINK));
                    out.links
                        .push((at..out.text.len(), self.src[r.clone()].to_string()));
                }
                Piece::Run(k) => {
                    let run = &runs[*k];
                    out.copy(
                        self.src,
                        run.at + run.left,
                        run.at + run.len - run.right,
                        here,
                    );
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "inline_tests.rs"]
mod tests;
