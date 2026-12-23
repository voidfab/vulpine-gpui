//! A file path on one line that keeps what a reader needs when it does not fit. The file name is
//! what identifies the row, so it stays whole; the folder gives way first, cut at its START (the end of a folder,
//! nearest the file, says the most) and drawn faint. Only a file name that alone overflows is cut, at its end. When
//! anything is cut the whole path is the row's description (and its tooltip, for a host that draws one), so nothing
//! is lost to a screen reader.
//!
//! [`fit`] is the pure layout in characters (a monospace line); [`path_line`] draws it in the host's two inks.
//! Written fresh after gpui-design-system's path row (AGPL-3.0: the technique only, no code is taken).

use gpui::{div, px, AnyElement, IntoElement, ParentElement, Rgba, Role, Styled};

use crate::a11y::labeled;

/// The ellipsis a cut part starts or ends with.
pub const ELLIPSIS: char = '\u{2026}';

/// A path laid out in a line so many characters wide.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PathFit {
    /// The folder as drawn (with its trailing separator), empty when it has no room.
    pub folder: String,
    pub folder_cut: bool,
    /// The file name as drawn.
    pub file: String,
    pub file_cut: bool,
    /// The whole path, when anything is cut.
    pub tooltip: Option<String>,
}

fn tail(text: &str, keep: usize) -> String {
    let n = text.chars().count();
    text.chars().skip(n.saturating_sub(keep)).collect()
}

/// `path` in a line `max_chars` wide: the folder cut at its start before the file is cut at its end.
pub fn fit(path: &str, max_chars: usize) -> PathFit {
    let split = path.rfind('/').map_or(0, |at| at + 1);
    let (folder, file) = path.split_at(split);
    let (folder_n, file_n) = (folder.chars().count(), file.chars().count());
    if folder_n + file_n <= max_chars {
        return PathFit {
            folder: folder.to_string(),
            folder_cut: false,
            file: file.to_string(),
            file_cut: false,
            tooltip: None,
        };
    }
    let whole = Some(path.to_string());
    if file_n <= max_chars {
        let room = max_chars - file_n;
        // One character for the ellipsis and at least one of the folder, or no folder at all.
        let folder = if room >= 2 {
            format!("{ELLIPSIS}{}", tail(folder, room - 1))
        } else {
            String::new()
        };
        return PathFit {
            folder,
            folder_cut: true,
            file: file.to_string(),
            file_cut: false,
            tooltip: whole,
        };
    }
    let kept: String = file.chars().take(max_chars.saturating_sub(1)).collect();
    PathFit {
        folder: String::new(),
        folder_cut: folder_n > 0,
        file: format!("{kept}{ELLIPSIS}"),
        file_cut: true,
        tooltip: whole,
    }
}

/// A monospace character's advance as a share of the font size (the kit's mono faces sit near 0.6).
pub const MONO_ADVANCE: f32 = 0.6;

/// The path row: `path` in a line `width` points wide at `mono_px`, the folder in `faint` and the file in `ink`;
/// named by the path and, when cut, described by the whole of it.
pub fn path_line(
    id: &'static str,
    path: &str,
    mono_px: f32,
    width: f32,
    faint: Rgba,
    ink: Rgba,
) -> AnyElement {
    let chars = (width / (mono_px * MONO_ADVANCE)).floor().max(1.0) as usize;
    let f = fit(path, chars);
    let mut row = labeled(id, Role::ListItem, path.to_string());
    if let Some(whole) = &f.tooltip {
        row = row.description(format!("cut to fit; the whole path is {whole}"));
    }
    row.flex()
        .flex_row()
        .w(px(width))
        .overflow_hidden()
        .whitespace_nowrap()
        .text_size(px(mono_px))
        .child(div().text_color(faint).child(f.folder))
        .child(div().text_color(ink).child(f.file))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    const PATH: &str = "kits/forms/src/panels/looks/draw_samples.rs";

    #[test]
    fn a_path_that_fits_is_drawn_whole() {
        let f = fit(PATH, 60);
        assert_eq!(f.folder, "kits/forms/src/panels/looks/");
        assert_eq!(f.file, "draw_samples.rs");
        assert!(!f.folder_cut && !f.file_cut && f.tooltip.is_none());
    }

    #[test]
    fn a_narrow_line_cuts_the_folder_at_its_start() {
        let f = fit(PATH, 30);
        assert_eq!(f.file, "draw_samples.rs", "the file stays whole");
        assert_eq!(f.folder, "\u{2026}/panels/looks/");
        assert_eq!(f.folder.chars().count() + f.file.chars().count(), 30);
        assert!(f.folder_cut && !f.file_cut);
        assert_eq!(f.tooltip.as_deref(), Some(PATH));
    }

    #[test]
    fn only_a_file_that_alone_overflows_is_cut() {
        let f = fit(PATH, 10);
        assert_eq!(f.folder, "");
        assert_eq!(f.file, "draw_samp\u{2026}");
        assert!(f.folder_cut && f.file_cut);
        assert_eq!(f.tooltip.as_deref(), Some(PATH));
        // Room for the file and one more: no folder (an ellipsis alone says nothing).
        let snug = fit(PATH, 16);
        assert_eq!(
            (snug.folder.as_str(), snug.file.as_str()),
            ("", "draw_samples.rs")
        );
        assert!(snug.folder_cut);
    }

    #[test]
    fn a_bare_file_name_has_no_folder_to_cut() {
        let f = fit("README.md", 5);
        assert_eq!(f.file, "READ\u{2026}");
        assert!(!f.folder_cut);
    }
}
