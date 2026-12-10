//! A file saved through the platform's save panel: the shadow Admin's "Export redacted JSON". Library-shaped: the
//! caller hands over the bytes and a suggested name; the user picks where they go.
//!
//! Nothing is written without the panel: [`save_through_panel`] writes only to the path the panel answers, and a
//! closed or canceled panel writes nothing ([`write_chosen`] is the one write, and it takes the panel's answer).

use std::path::{Path, PathBuf};

use gpui::{App, AsyncWindowContext, Window};

/// What became of a save.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Saved {
    /// Written to this path.
    To(PathBuf),
    /// The panel was closed without a path: nothing was written.
    Canceled,
    /// The panel or the write failed, in words.
    Failed(String),
}

/// Writes `bytes` to the panel's answer, or nothing when it gave none.
pub fn write_chosen(choice: Option<&Path>, bytes: &[u8]) -> Saved {
    let Some(path) = choice else {
        return Saved::Canceled;
    };
    match std::fs::write(path, bytes) {
        Ok(()) => Saved::To(path.to_path_buf()),
        Err(e) => Saved::Failed(format!("could not write {}: {e}", path.display())),
    }
}

/// Where the panel opens: the home's Downloads folder (where a browser's download lands), else the root.
pub fn default_directory(home: Option<PathBuf>) -> PathBuf {
    home.map_or_else(|| PathBuf::from("/"), |h| h.join("Downloads"))
}

/// Opens the save panel at `directory` with `suggested_name`, writes `bytes` where the user says, then calls `done`
/// on the window's thread with what happened.
pub fn save_through_panel(
    window: &mut Window,
    app: &mut App,
    directory: &Path,
    suggested_name: &str,
    bytes: Vec<u8>,
    done: impl FnOnce(Saved, &mut AsyncWindowContext) + 'static,
) {
    let chosen = app.prompt_for_new_path(directory, Some(suggested_name));
    window
        .spawn(app, async move |cx| {
            let saved = match chosen.await {
                Ok(Ok(path)) => write_chosen(path.as_deref(), &bytes),
                Ok(Err(e)) => Saved::Failed(format!("the save panel did not open: {e}")),
                Err(_) => Saved::Canceled,
            };
            done(saved, cx);
        })
        .detach();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_written_without_the_panels_path() {
        let dir = std::env::temp_dir().join(format!("native-kit-save-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let before = std::fs::read_dir(&dir).unwrap().count();
        assert_eq!(write_chosen(None, b"{}"), Saved::Canceled);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), before);
        let path = dir.join("export.json");
        assert_eq!(
            write_chosen(Some(&path), b"{\"a\":1}"),
            Saved::To(path.clone())
        );
        assert_eq!(std::fs::read(&path).unwrap(), b"{\"a\":1}");
        let missing = dir.join("no-such-folder").join("x.json");
        assert!(matches!(
            write_chosen(Some(&missing), b"{}"),
            Saved::Failed(_)
        ));
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(
            default_directory(Some(PathBuf::from("home"))),
            PathBuf::from("home/Downloads")
        );
        assert_eq!(default_directory(None), PathBuf::from("/"));
    }
}
