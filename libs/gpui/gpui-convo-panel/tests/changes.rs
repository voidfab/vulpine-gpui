//! The Changes list's model, read as the model's edit and write results feed it (no toolkit).

use vulpine_gpui_convo_panel::changes::{
    added_hunks, parse_files, parse_unified, split_rows, ChangeKind, ChangeList, DiffKind,
};

/// An edit's patch with two hunks in `src/a.rs`: three lines added, one removed.
const TWO_HUNKS: &str = concat!(
    "diff --git a/src/a.rs b/src/a.rs\n",
    "index 1111111..2222222 100644\n",
    "--- a/src/a.rs\n",
    "+++ b/src/a.rs\n",
    "@@ -1,3 +1,4 @@\n",
    " use std::fmt;\n",
    "+use std::io;\n",
    " \n",
    " fn main() {\n",
    "@@ -10,4 +11,5 @@ fn main() {\n",
    "     let a = 1;\n",
    "-    let b = 2;\n",
    "+    let b = 3;\n",
    "+    let c = 4;\n",
    "     println!(\"{a}\");\n",
    " }\n",
);

#[test]
fn a_two_hunk_patch_parses_to_its_path_two_hunks_and_its_counts() {
    let (path, hunks) = parse_unified(TWO_HUNKS).expect("a patch");
    assert_eq!(path, "src/a.rs", "git's b/ prefix is taken off");
    assert_eq!(hunks.len(), 2);
    let (added, removed) = hunks.iter().fold((0, 0), |(a, r), h| {
        let (ha, hr) = h.stat();
        (a + ha, r + hr)
    });
    assert_eq!((added, removed), (3, 1));
    assert_eq!(hunks[0].header(), "@@ -1,3 +1,4 @@");
    assert_eq!(hunks[1].header(), "@@ -10,4 +11,5 @@");
}

#[test]
fn every_line_carries_its_old_and_new_number() {
    let (_, hunks) = parse_unified(TWO_HUNKS).unwrap();
    let h = &hunks[1];
    let numbers: Vec<(DiffKind, Option<u32>, Option<u32>)> =
        h.lines.iter().map(|l| (l.kind, l.old, l.new)).collect();
    assert_eq!(
        numbers,
        vec![
            (DiffKind::Context, Some(10), Some(11)),
            (DiffKind::Removed, Some(11), None),
            (DiffKind::Added, None, Some(12)),
            (DiffKind::Added, None, Some(13)),
            (DiffKind::Context, Some(12), Some(14)),
            (DiffKind::Context, Some(13), Some(15)),
        ]
    );
    assert_eq!(
        h.lines[2].text, "    let b = 3;",
        "the mark is taken off, the indent kept"
    );
}

#[test]
fn a_write_of_four_lines_is_one_all_added_hunk() {
    let hunks = added_hunks("one\ntwo\nthree\nfour\n");
    assert_eq!(hunks.len(), 1);
    assert_eq!(hunks[0].header(), "@@ -0,0 +1,4 @@");
    assert_eq!(hunks[0].stat(), (4, 0));
    assert!(hunks[0]
        .lines
        .iter()
        .all(|l| l.kind == DiffKind::Added && l.old.is_none()));
    assert_eq!(hunks[0].lines[3].new, Some(4));
    assert!(added_hunks("").is_empty(), "an empty write shows nothing");
}

#[test]
fn two_patches_for_one_path_are_one_row_with_summed_counts() {
    let mut list = ChangeList::new();
    assert_eq!(list.record_patch(TWO_HUNKS), 1);
    let second = "--- a/src/a.rs\n+++ b/src/a.rs\n@@ -20,2 +20,1 @@\n-gone\n kept\n";
    assert_eq!(list.record_patch(second), 1);
    assert_eq!(list.len(), 1, "one row per file");
    let file = &list.files()[0];
    assert_eq!((file.added, file.removed), (3, 2));
    assert_eq!(file.edits, 2);
    assert_eq!(file.hunks.len(), 3);
    assert_eq!(list.stat(), (3, 2));
}

#[test]
fn the_file_changed_last_is_the_first_row() {
    let mut list = ChangeList::new();
    list.record_patch(TWO_HUNKS);
    assert!(list.record_write("docs/notes.md", "# Notes\n"));
    assert!(list.record("src/b.rs", added_hunks("x\n")));
    let order: Vec<&str> = list.files().iter().map(|f| f.path.as_str()).collect();
    assert_eq!(order, ["src/b.rs", "docs/notes.md", "src/a.rs"]);
    list.record_patch(TWO_HUNKS);
    assert_eq!(
        list.files()[0].path,
        "src/a.rs",
        "an edit moves its row to the top"
    );
    assert_eq!(
        list.file("docs/notes.md").unwrap().last,
        ChangeKind::Written
    );
    assert_eq!(list.files()[0].name(), "a.rs");
    assert_eq!(list.files()[0].folder(), "src");
    assert_eq!(list.file("docs/notes.md").unwrap().folder(), "docs");
}

#[test]
fn a_blank_line_ends_a_hunk_and_no_newline_is_skipped() {
    let patch = "--- a/x.txt\n+++ b/x.txt\n@@ -1,1 +1,1 @@\n-old\n\\ No newline at end of file\n+new\n\n+not a line of the hunk\n";
    let (path, hunks) = parse_unified(patch).unwrap();
    assert_eq!(path, "x.txt");
    assert_eq!(hunks[0].lines.len(), 2, "{:?}", hunks[0].lines);
    assert_eq!(hunks[0].stat(), (1, 1));
}

#[test]
fn a_hunk_still_expecting_lines_reads_dashes_as_a_removed_line() {
    let patch = "--- a/q.sql\n+++ b/q.sql\n@@ -1,2 +1,1 @@\n--- a comment\n select 1;\n";
    let (_, hunks) = parse_unified(patch).unwrap();
    assert_eq!(hunks[0].lines[0].kind, DiffKind::Removed);
    assert_eq!(hunks[0].lines[0].text, "-- a comment");
}

#[test]
fn a_deleted_file_keeps_its_old_path_and_a_patch_of_two_files_gives_two() {
    let patch = "--- a/gone.rs\n+++ /dev/null\n@@ -1,1 +0,0 @@\n-fn gone() {}\n--- a/kept.rs\n+++ b/kept.rs\n@@ -1 +1 @@\n-a\n+b\n";
    let files = parse_files(patch);
    let paths: Vec<&str> = files.iter().map(|(p, _)| p.as_str()).collect();
    assert_eq!(paths, ["gone.rs", "kept.rs"]);
    assert_eq!(
        files[1].1[0].header(),
        "@@ -1,1 +1,1 @@",
        "a missing length is 1"
    );
    assert!(parse_unified("no patch here").is_none());
    assert!(
        parse_unified("--- a/x\n+++ b/x\n").is_none(),
        "a file with no hunk is no change"
    );
}

#[test]
fn split_rows_pair_each_removal_with_the_addition_that_replaced_it() {
    let (_, hunks) = parse_unified(TWO_HUNKS).unwrap();
    let rows = split_rows(&hunks[1]);
    // context, (-b=2 | +b=3), (empty | +c=4), context, context
    assert_eq!(rows.len(), 5);
    assert_eq!(rows[1].old.as_ref().unwrap().text, "    let b = 2;");
    assert_eq!(rows[1].new.as_ref().unwrap().text, "    let b = 3;");
    assert!(rows[2].old.is_none());
    assert_eq!(rows[2].new.as_ref().unwrap().new, Some(13));
    assert_eq!(rows[0].old, rows[0].new, "a context line is on both sides");
}

#[test]
fn the_list_stays_bounded() {
    let mut list = ChangeList::new();
    for n in 0..(vulpine_gpui_convo_panel::changes::MAX_FILES + 5) {
        list.record_write(format!("f{n}.txt"), "x\n");
    }
    assert_eq!(list.len(), vulpine_gpui_convo_panel::changes::MAX_FILES);
    assert_eq!(
        list.files()[0].path,
        format!("f{}.txt", vulpine_gpui_convo_panel::changes::MAX_FILES + 4)
    );
    let big: String = (0..3000).map(|n| format!("line {n}\n")).collect();
    list.record_write("big.txt", &big);
    list.record_write("big.txt", &big);
    let kept: usize = list
        .file("big.txt")
        .unwrap()
        .hunks
        .iter()
        .map(|h| h.lines.len())
        .sum();
    assert!(
        kept <= vulpine_gpui_convo_panel::changes::MAX_LINES_PER_FILE,
        "{kept}"
    );
    assert!(list.clear() && list.is_empty());
}

// Of: one big write, a stripped blank context line, a crafted head, a re-write.

#[test]
fn one_ten_thousand_line_write_is_kept_within_the_cap() {
    let mut list = ChangeList::new();
    let big: String = (0..10_000).map(|n| format!("line {n}\n")).collect();
    assert!(list.record_write("gen/big.rs", &big));
    let file = list.file("gen/big.rs").unwrap();
    let kept: usize = file.hunks.iter().map(|h| h.lines.len()).sum();
    assert!(
        kept <= vulpine_gpui_convo_panel::changes::MAX_LINES_PER_FILE,
        "one write keeps at most the cap: {kept}"
    );
    assert_eq!(file.added, 10_000, "the count stays the write's own");
}

#[test]
fn a_one_megabyte_line_is_kept_cut() {
    let mut list = ChangeList::new();
    let line = "x".repeat(1 << 20);
    assert!(list.record_write("min.js", &format!("{line}\n")));
    let kept = &list.file("min.js").unwrap().hunks[0].lines[0].text;
    assert!(
        kept.len() <= 4096,
        "a line is kept cut: {} bytes",
        kept.len()
    );
}

#[test]
fn a_blank_line_inside_a_hunk_that_expects_lines_is_an_empty_context_line() {
    // An editor stripped the context line's leading space.
    let patch = "--- a/x.rs\n+++ b/x.rs\n@@ -1,3 +1,4 @@\n fn a() {}\n\n+fn b() {}\n fn c() {}\n";
    let (_, hunks) = parse_unified(patch).unwrap();
    let kinds: Vec<DiffKind> = hunks[0].lines.iter().map(|l| l.kind).collect();
    assert_eq!(
        kinds,
        [
            DiffKind::Context,
            DiffKind::Context,
            DiffKind::Added,
            DiffKind::Context
        ]
    );
    assert_eq!(hunks[0].lines[1].text, "");
    assert_eq!(hunks[0].lines[3].new, Some(4));
}

#[test]
fn a_head_past_u32_does_not_panic() {
    let patch = "--- a/x\n+++ b/x\n@@ -4294967295,2 +1 @@\n-a\n-b\n+c\n";
    let parsed = parse_unified(patch);
    assert!(
        parsed.is_none(),
        "a head whose end overflows is refused: {parsed:?}"
    );
    let edge = "--- a/x\n+++ b/x\n@@ -4294967295 +4294967295 @@\n-a\n+b\n";
    let (_, hunks) = parse_unified(edge).expect("a head ending at u32::MAX parses");
    assert_eq!(hunks[0].lines[0].old, Some(u32::MAX));
}

#[test]
fn a_second_write_of_a_file_replaces_its_lines() {
    let mut list = ChangeList::new();
    list.record_write("docs/a.md", "one\ntwo\n");
    list.record_write("docs/a.md", "one\ntwo\nthree\n");
    let file = list.file("docs/a.md").unwrap();
    assert_eq!(file.hunks.len(), 1, "the newer write is the file");
    assert_eq!((file.added, file.removed), (3, 0));
    assert_eq!(file.edits, 2);
    // An edit after a write adds to it.
    list.record_patch("--- a/docs/a.md\n+++ b/docs/a.md\n@@ -3 +3 @@\n-three\n+four\n");
    let file = list.file("docs/a.md").unwrap();
    assert_eq!((file.hunks.len(), file.added, file.removed), (2, 4, 1));
}
