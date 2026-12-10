//! A reply's words cut into blocks: paragraphs, headings, list items and fenced code.
//!
//! Line based, with no state beyond "inside a fence": a blank line ends a paragraph; `#` to `######` and a space start
//! a heading; `- `, `* `, `+ ` or `1. ` start a list item; a line starting with three backticks opens or closes a
//! fence. Inline marks stay in the text; the view reads and draws them ([`crate::inline`]). The same prefix always cuts
//! the same way up to its last block, so a reply that streams changes only its tail block.

/// What a block is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BlockKind {
    Paragraph,
    /// A heading of this level (1 to 6).
    Heading(u8),
    /// A list item, its marker dropped from the text.
    Item,
    /// Fenced code, the fence lines dropped from the text.
    Code,
}

impl BlockKind {
    /// The block's stable accessibility name.
    pub fn name(self) -> &'static str {
        match self {
            BlockKind::Paragraph => "Paragraph",
            BlockKind::Heading(_) => "Heading",
            BlockKind::Item => "List item",
            BlockKind::Code => "Code",
        }
    }
}

/// One block of a reply: its kind and its words (without the markers).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TextBlock {
    pub kind: BlockKind,
    pub text: String,
}

impl TextBlock {
    pub fn new(kind: BlockKind, text: impl Into<String>) -> Self {
        TextBlock {
            kind,
            text: text.into(),
        }
    }
}

fn heading(line: &str) -> Option<(u8, &str)> {
    let hashes = line.bytes().take_while(|b| *b == b'#').count();
    let level = u8::try_from(hashes).ok().filter(|l| (1..=6).contains(l))?;
    line[hashes..]
        .starts_with(' ')
        .then(|| (level, line[hashes..].trim()))
}

fn item(line: &str) -> Option<&str> {
    let trimmed = line.trim_start();
    if let Some(rest) = ["- ", "* ", "+ "]
        .iter()
        .find_map(|marker| trimmed.strip_prefix(marker))
    {
        return Some(rest);
    }
    let digits = trimmed.bytes().take_while(u8::is_ascii_digit).count();
    if (1..=3).contains(&digits) {
        return trimmed[digits..].strip_prefix(". ");
    }
    None
}

/// Cuts `text` into blocks.
pub fn blocks(text: &str) -> Vec<TextBlock> {
    let mut out = Vec::new();
    let mut open: Option<TextBlock> = None;
    let mut fence = false;
    for line in text.split('\n') {
        if line.trim_start().starts_with("```") {
            if fence {
                out.push(
                    open.take()
                        .unwrap_or_else(|| TextBlock::new(BlockKind::Code, "")),
                );
            } else {
                out.extend(open.take());
                open = Some(TextBlock::new(BlockKind::Code, ""));
            }
            fence = !fence;
            continue;
        }
        if fence {
            let block = open.get_or_insert_with(|| TextBlock::new(BlockKind::Code, ""));
            if !block.text.is_empty() {
                block.text.push('\n');
            }
            block.text.push_str(line);
            continue;
        }
        if line.trim().is_empty() {
            out.extend(open.take());
            continue;
        }
        if let Some((level, words)) = heading(line) {
            out.extend(open.take());
            out.push(TextBlock::new(BlockKind::Heading(level), words));
            continue;
        }
        if let Some(words) = item(line) {
            out.extend(open.take());
            open = Some(TextBlock::new(BlockKind::Item, words));
            continue;
        }
        match &mut open {
            Some(block) => {
                block.text.push(' ');
                block.text.push_str(line.trim());
            }
            None => open = Some(TextBlock::new(BlockKind::Paragraph, line.trim())),
        }
    }
    out.extend(open);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cuts_paragraphs_headings_items_and_code() {
        let text = "## Plan\nFirst line\nsame paragraph\n\n- one\n- two\n```rust\nfn a() {}\n\nlet b = 1;\n```\nend";
        let got = blocks(text);
        let kinds: Vec<BlockKind> = got.iter().map(|b| b.kind).collect();
        assert_eq!(
            kinds,
            [
                BlockKind::Heading(2),
                BlockKind::Paragraph,
                BlockKind::Item,
                BlockKind::Item,
                BlockKind::Code,
                BlockKind::Paragraph,
            ]
        );
        assert_eq!(got[1].text, "First line same paragraph");
        assert_eq!(got[3].text, "two");
        assert_eq!(got[4].text, "fn a() {}\n\nlet b = 1;");
    }

    #[test]
    fn a_growing_reply_changes_only_its_tail() {
        let whole = "One.\n\nTwo words here.\n\n- a list item";
        let full = blocks(whole);
        for end in 1..whole.len() {
            let part = blocks(&whole[..end]);
            if part.len() < 2 {
                continue;
            }
            assert_eq!(
                part[..part.len() - 1],
                full[..part.len() - 1],
                "prefix of {end} bytes"
            );
        }
    }

    #[test]
    fn an_open_fence_holds_what_streamed_so_far() {
        let got = blocks("Look:\n```\nlet a = 1;");
        assert_eq!(got.len(), 2);
        assert_eq!(got[1], TextBlock::new(BlockKind::Code, "let a = 1;"));
        assert_eq!(BlockKind::Code.name(), "Code");
    }
}
