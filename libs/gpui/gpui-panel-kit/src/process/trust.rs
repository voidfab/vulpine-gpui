//! Trusting a process panel before it runs (std): a person says yes once to each new or changed program, and a folder
//! anyone else can write is refused outright. The host shows nothing of a program and starts nothing until they trust
//! it, and the card says plainly what the sandbox ([`super::sandbox`]) lets it do and what it keeps from it: the yes
//! grants what the manifest asks (`permissions`), and nothing more.
//!
//! - [`check_permissions`]: the panels folder, the panel's folder, its `panel.json` and every file its `run` names
//!   in the folder must be the person's (their uid) and not writable by the group or by others (unix modes); a run
//!   word that names a file in the folder without `./` is refused, so every folder file a run reaches is covered.
//! - [`fingerprint`]: SHA-256 over `panel.json` and those files, so a change to any of them asks again. It does not
//!   cover the files those import, nor an interpreter found on PATH (`python3`): trusting a panel trusts its folder
//!   and the person's own interpreters.
//! - [`TrustStore`]: where a host keeps the yes (by process id and fingerprint); [`MemoryTrust`] for a test or a
//!   window that keeps nothing, [`FileTrust`] for a file the host names.

use std::collections::HashMap;
use std::io::Write as _;
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;

use sha2::{Digest, Sha256};

use super::{ProcessManifest, MANIFEST_FILE};

/// The words of a run that name files in the panel's folder (`./panel.py`).
pub fn folder_files(manifest: &ProcessManifest) -> impl Iterator<Item = &str> {
    manifest
        .run
        .iter()
        .map(String::as_str)
        .filter(|word| Path::new(word).components().next() == Some(Component::CurDir))
}

/// Every path the person must own alone, and why each is refused (owned by someone else, writable by the group or
/// others, missing), and every run word that names a folder file without `./` (it would run unfingerprinted).
pub fn check_permissions(dir: &Path, manifest: &ProcessManifest) -> Vec<String> {
    let mut out = Vec::new();
    for word in &manifest.run {
        let path = Path::new(word);
        let dotted = path.components().next() == Some(Component::CurDir);
        if !dotted && !path.is_absolute() && dir.join(path).exists() {
            out.push(format!(
                "run: {word:?} is a file in the panel folder; name it \"./{word}\" so the trust covers it"
            ));
        }
    }
    let mut paths: Vec<PathBuf> = Vec::new();
    if let Some(parent) = dir.parent() {
        paths.push(parent.to_path_buf());
    }
    paths.push(dir.to_path_buf());
    paths.push(dir.join(MANIFEST_FILE));
    paths.extend(folder_files(manifest).map(|f| dir.join(f)));
    for path in paths {
        match std::fs::metadata(&path) {
            Ok(meta) => {
                if !owned_by_you(&meta) {
                    out.push(format!(
                        "{}: another user owns it; only yours run",
                        path.display()
                    ));
                } else if writable_by_others(&meta) {
                    out.push(format!(
                        "{}: the group or others may change it; only you may (chmod go-w)",
                        path.display()
                    ));
                }
            }
            Err(e) => out.push(format!("{}: {e}", path.display())),
        }
    }
    out
}

#[cfg(unix)]
fn writable_by_others(meta: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt as _;
    meta.permissions().mode() & 0o022 != 0
}

#[cfg(not(unix))]
fn writable_by_others(_: &std::fs::Metadata) -> bool {
    false
}

#[cfg(unix)]
fn owned_by_you(meta: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt as _;
    // SAFETY: getuid takes nothing and cannot fail.
    meta.uid() == unsafe { libc::getuid() }
}

#[cfg(not(unix))]
fn owned_by_you(_: &std::fs::Metadata) -> bool {
    true
}

/// SHA-256 (hex) over `panel.json` and each file the run names in the folder, each with its name.
pub fn fingerprint(dir: &Path, manifest: &ProcessManifest) -> Result<String, String> {
    let mut hash = Sha256::new();
    let mut add = |name: &str| -> Result<(), String> {
        let bytes = std::fs::read(dir.join(name)).map_err(|e| format!("{name}: {e}"))?;
        hash.update((name.len() as u64).to_le_bytes());
        hash.update(name.as_bytes());
        hash.update((bytes.len() as u64).to_le_bytes());
        hash.update(&bytes);
        Ok(())
    };
    add(MANIFEST_FILE)?;
    for file in folder_files(manifest) {
        add(file)?;
    }
    Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Where a host keeps which programs a person trusted.
pub trait TrustStore: Send + Sync {
    /// Whether process `id` was trusted as it is now (`fingerprint`).
    fn trusted(&self, id: &str, fingerprint: &str) -> bool;
    /// The person trusted process `id` as it is now.
    fn trust(&self, id: &str, fingerprint: &str);
}

/// Trust kept in memory only (a test, a gate, a window that keeps nothing on disk).
#[derive(Default)]
pub struct MemoryTrust(Mutex<HashMap<String, String>>);

impl TrustStore for MemoryTrust {
    fn trusted(&self, id: &str, fingerprint: &str) -> bool {
        self.0
            .lock()
            .is_ok_and(|m| m.get(id).is_some_and(|f| f == fingerprint))
    }

    fn trust(&self, id: &str, fingerprint: &str) {
        if let Ok(mut m) = self.0.lock() {
            m.insert(id.to_string(), fingerprint.to_string());
        }
    }
}

/// Trust kept in a file, one `<id> <fingerprint>` line per process (written whole, readable by the person alone).
pub struct FileTrust {
    path: PathBuf,
}

impl FileTrust {
    pub fn new(path: impl Into<PathBuf>) -> FileTrust {
        FileTrust { path: path.into() }
    }

    fn read(&self) -> HashMap<String, String> {
        std::fs::read_to_string(&self.path)
            .unwrap_or_default()
            .lines()
            .filter_map(|line| line.split_once(' '))
            .map(|(id, fp)| (id.to_string(), fp.trim().to_string()))
            .collect()
    }
}

impl TrustStore for FileTrust {
    fn trusted(&self, id: &str, fingerprint: &str) -> bool {
        self.read().get(id).is_some_and(|f| f == fingerprint)
    }

    fn trust(&self, id: &str, fingerprint: &str) {
        if let Some(dir) = self.path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let written = (|| {
            // One writer at a time (two windows, two Admins): an exclusive lock on a file beside it, held while the
            // file is read, changed and replaced.
            let lock = private_open(&self.path.with_extension("lock"), false)?;
            lock_exclusive(&lock)?;
            let mut all = self.read();
            all.insert(id.to_string(), fingerprint.to_string());
            let mut lines: Vec<String> = all.iter().map(|(i, f)| format!("{i} {f}\n")).collect();
            lines.sort();
            // A temp of its own (created new, 0600), then renamed over the file.
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos());
            let tmp = self
                .path
                .with_extension(format!("tmp-{}-{nanos}", std::process::id()));
            let mut file = private_open(&tmp, true)?;
            let done = file
                .write_all(lines.concat().as_bytes())
                .and_then(|()| file.sync_all())
                .and_then(|()| std::fs::rename(&tmp, &self.path));
            if done.is_err() {
                let _ = std::fs::remove_file(&tmp);
            }
            done
        })();
        if let Err(e) = written {
            eprintln!("process panels: could not keep the trust of {id:?}: {e}");
        }
    }
}

/// A file opened for writing, readable by the person alone (0600); `new`: created here, never an existing one.
fn private_open(path: &Path, new: bool) -> std::io::Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true);
    if new {
        options.create_new(true);
    } else {
        options.create(true);
    }
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)
}

#[cfg(unix)]
fn lock_exclusive(file: &std::fs::File) -> std::io::Result<()> {
    use std::os::fd::AsRawFd as _;
    loop {
        // SAFETY: flock on a descriptor we hold open; released when the file closes.
        if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX) } == 0 {
            return Ok(());
        }
        let e = std::io::Error::last_os_error();
        if e.kind() != std::io::ErrorKind::Interrupted {
            return Err(e);
        }
    }
}

#[cfg(not(unix))]
fn lock_exclusive(_: &std::fs::File) -> std::io::Result<()> {
    Ok(())
}

/// The button that trusts a program and starts it.
pub const TRUST_BUTTON: &str = "Trust and start";

/// What a page says before its program is trusted (nothing of the program shows, and nothing runs, until then): what
/// the sandbox allows and denies, what the manifest asks beyond it, its limits, and what it runs.
pub fn prompt_words(manifest: &ProcessManifest) -> Vec<String> {
    let mut words = vec![
        format!("{} is a program from your panels folder.", manifest.name),
        "It runs in a sandbox: of your files it reads only its own folder and a temp folder of its own, and it writes only that temp folder. Beside them it reads the system and the interpreter it runs with."
            .into(),
        "It cannot read your home folder or the keys in it, or see which files are there.".into(),
    ];
    words.extend(manifest.permissions.words());
    words.push(manifest.limits.words());
    words.extend([
        "Trusting it grants what this card lists, for its whole folder and the interpreter it runs with.".into(),
        format!("It runs: {}", manifest.run.join(" ")),
        "Nothing starts until you trust it, and a change to it asks again.".into(),
        TRUST_BUTTON.into(),
    ]);
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    fn panel_dir(name: &str) -> (PathBuf, ProcessManifest) {
        let root = std::env::temp_dir().join(format!(
            "gpui-panel-kit-trust-{}-{name}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        let dir = root.join("sky");
        std::fs::create_dir_all(&dir).unwrap();
        let json = r#"{"id":"sky","name":"Sky","protocol":1,"run":["python3","./panel.py"],
            "contributes":{"panels":[{"id":"sky","label":"Sky","line":"Stars"}]}}"#;
        std::fs::write(dir.join(MANIFEST_FILE), json).unwrap();
        std::fs::write(dir.join("panel.py"), "print(1)\n").unwrap();
        #[cfg(unix)]
        for path in [&root, &dir] {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        #[cfg(unix)]
        for file in [MANIFEST_FILE, "panel.py"] {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(dir.join(file), std::fs::Permissions::from_mode(0o644))
                .unwrap();
        }
        let manifest = ProcessManifest::read(&dir).unwrap();
        (dir, manifest)
    }

    #[test]
    fn a_change_to_the_manifest_or_its_program_changes_the_fingerprint() {
        let (dir, manifest) = panel_dir("fp");
        let first = fingerprint(&dir, &manifest).unwrap();
        assert_eq!(first.len(), 64);
        assert_eq!(fingerprint(&dir, &manifest).unwrap(), first);
        std::fs::write(dir.join("panel.py"), "print(2)\n").unwrap();
        let second = fingerprint(&dir, &manifest).unwrap();
        assert_ne!(second, first);
        std::fs::remove_file(dir.join("panel.py")).unwrap();
        assert!(fingerprint(&dir, &manifest)
            .unwrap_err()
            .starts_with("./panel.py"));
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_or_file_others_may_write_is_refused() {
        use std::os::unix::fs::PermissionsExt as _;
        let (dir, manifest) = panel_dir("perm");
        assert_eq!(check_permissions(&dir, &manifest), Vec::<String>::new());
        for (path, mode) in [
            (dir.join("panel.py"), 0o664),
            (dir.join(MANIFEST_FILE), 0o646),
            (dir.clone(), 0o775),
            (dir.parent().unwrap().to_path_buf(), 0o777),
        ] {
            let before = std::fs::metadata(&path).unwrap().permissions().mode();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
            let problems = check_permissions(&dir, &manifest);
            assert_eq!(problems.len(), 1, "{}: {problems:#?}", path.display());
            assert!(problems[0].contains("only you may"), "{}", problems[0]);
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(before)).unwrap();
        }
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }

    #[test]
    fn the_card_says_the_boundary_before_its_button() {
        let (dir, manifest) = panel_dir("words");
        let words = prompt_words(&manifest);
        let button = words.iter().position(|w| w == TRUST_BUTTON).unwrap();
        let before = words[..button].join(" ");
        // What the sandbox allows and denies, in plain words, and nothing it no longer is.
        for fact in [
            "sandbox",
            "reads only its own folder",
            "temp folder",
            "cannot read your home folder",
            "keys",
            "no network",
            "may not start other programs",
            "may not start processes of its own",
            "MB in its temp folder",
            "MB of memory",
            "of a core",
            "grants what this card lists",
            "whole folder",
            "interpreter",
        ] {
            assert!(
                before.contains(fact),
                "{fact:?} is not said before the button: {before}"
            );
        }
        for gone in ["not sandboxed", "runs as you"] {
            assert!(
                !before.contains(gone),
                "{gone:?} is no longer true: {before}"
            );
        }
        assert_eq!(button, words.len() - 1, "the button comes last");
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }

    #[test]
    fn the_card_names_every_grant_the_manifest_asks() {
        let (dir, _) = panel_dir("asks");
        let json = r#"{"id":"sky","name":"Sky","protocol":1,"run":["python3","./panel.py"],
            "permissions":{"network":["localhost:8080","*:443"],"exec":["/usr/bin/sips"],"processes":2},
            "limits":{"memory_mb":64,"cpu_pct":10,"temp_mb":16},
            "contributes":{"panels":[{"id":"sky","label":"Sky","line":"Stars"}]}}"#;
        let manifest = ProcessManifest::parse(json).unwrap();
        let before = prompt_words(&manifest).join(" ");
        for fact in [
            "this Mac on port 8080",
            "any host on port 443",
            "/usr/bin/sips",
            "64 MB",
            "10% of a core",
            "16 MB in its temp folder",
            "up to 2 processes",
            // A port grant is every host's port, this Mac's and the local network's too.
            "this Mac and on your local network",
            "other services there included",
        ] {
            assert!(before.contains(fact), "{fact:?}: {before}");
        }
        assert!(!before.contains("no network"), "{before}");
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }

    #[test]
    fn a_folder_file_named_without_its_dot_is_refused() {
        let (dir, mut manifest) = panel_dir("bare");
        manifest.run = vec!["python3".into(), "panel.py".into()];
        let problems = check_permissions(&dir, &manifest);
        assert_eq!(problems.len(), 1, "{problems:#?}");
        assert!(
            problems[0].contains("name it \"./panel.py\""),
            "{}",
            problems[0]
        );
        // The same file named with its dot is checked and fingerprinted.
        manifest.run = vec!["python3".into(), "./panel.py".into()];
        assert_eq!(check_permissions(&dir, &manifest), Vec::<String>::new());
        assert_eq!(folder_files(&manifest).collect::<Vec<_>>(), ["./panel.py"]);
        // A bare word that names nothing in the folder (an interpreter, a flag) is left alone.
        manifest.run = vec!["python3".into(), "-u".into(), "./panel.py".into()];
        assert_eq!(check_permissions(&dir, &manifest), Vec::<String>::new());
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }

    #[cfg(unix)]
    #[test]
    fn a_file_of_yours_is_yours_and_roots_is_not() {
        let (dir, _) = panel_dir("owner");
        assert!(owned_by_you(
            &std::fs::metadata(dir.join("panel.py")).unwrap()
        ));
        // SAFETY: getuid takes nothing and cannot fail.
        if unsafe { libc::getuid() } != 0 {
            assert!(!owned_by_you(&std::fs::metadata("/").unwrap()));
        }
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }

    #[test]
    fn trust_is_kept_by_id_and_fingerprint() {
        let memory = MemoryTrust::default();
        assert!(!memory.trusted("sky", "a"));
        memory.trust("sky", "a");
        assert!(memory.trusted("sky", "a"));
        assert!(!memory.trusted("sky", "b"), "a change asks again");
        let path =
            std::env::temp_dir().join(format!("gpui-panel-kit-trust-file-{}", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let file = FileTrust::new(&path);
        assert!(!file.trusted("sky", "a"));
        file.trust("sky", "a");
        file.trust("moon", "c");
        file.trust("sky", "b");
        let again = FileTrust::new(&path);
        assert!(
            again.trusted("sky", "b") && again.trusted("moon", "c") && !again.trusted("sky", "a")
        );
        // Writers in parallel lose nothing (the lock), and leave no temp behind.
        let writers: Vec<_> = (0..8)
            .map(|i| {
                let path = path.clone();
                std::thread::spawn(move || FileTrust::new(path).trust(&format!("p{i}"), "f"))
            })
            .collect();
        for w in writers {
            w.join().unwrap();
        }
        assert!((0..8).all(|i| again.trusted(&format!("p{i}"), "f")));
        let stem = path.file_name().unwrap().to_string_lossy().into_owned();
        let temps = std::fs::read_dir(path.parent().unwrap())
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with(&format!("{stem}.tmp"))
            })
            .count();
        assert_eq!(temps, 0);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            assert_eq!(
                std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(path.with_extension("lock"));
    }
}
