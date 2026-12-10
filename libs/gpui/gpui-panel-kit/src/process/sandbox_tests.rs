//! The profile's rules, where a program may live and the program's resolution, without starting anything; and starts
//! whose profile the kernel refuses, which must not run the program.

use super::*;

fn temp_root(name: &str) -> PathBuf {
    let root =
        std::env::temp_dir().join(format!("gpui-panel-kit-sbxu-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    root.canonicalize().unwrap()
}

fn permissions(network: Vec<Net>, exec: Vec<PathBuf>, processes: u32) -> Permissions {
    Permissions {
        network,
        exec,
        processes,
    }
}

/// A throwaway home folder, a panel folder in it (as the Admin's panels folder is) and a temp folder beside.
fn place(name: &str) -> (PathBuf, PathBuf, PathBuf, PathBuf) {
    let root = temp_root(name);
    let home = root.join("home");
    let panel = home.join("panels/sky");
    let temp = root.join("t");
    std::fs::create_dir_all(&panel).unwrap();
    std::fs::create_dir_all(&temp).unwrap();
    (root, home, panel, temp)
}

#[test]
fn the_profile_denies_by_default_and_names_no_path_in_its_text() {
    let (root, home, panel, temp) = place("text");
    let rules = Rules::for_run(
        &panel,
        &temp,
        &home,
        Path::new("/bin/sh"),
        &Permissions::default(),
    )
    .unwrap();
    let (text, params) = rules.profile();
    assert!(text.contains("(version 1)\n(deny default)\n"), "{text}");
    assert!(
        !text.contains(root.to_str().unwrap()),
        "every path is a parameter: {text}"
    );
    assert!(
        !text.contains("network-outbound"),
        "no network unless granted: {text}"
    );
    assert!(!text.contains("(allow default)"));
    // No file's metadata by default, no fork, and only named sysctls.
    assert!(!text.contains("(allow file-read-metadata)"), "{text}");
    assert!(!text.contains("(allow process-fork)"), "{text}");
    assert!(!text.contains("(allow sysctl-read)"), "{text}");
    assert!(
        !text.contains("kern.hostname") && !text.contains("kern.proc"),
        "{text}"
    );
    // The folders on the way to the panel are the only names it sees in the home folder.
    let names: Vec<&str> = params.iter().map(|(_, v)| v.as_str()).collect();
    assert!(names.contains(&home.to_str().unwrap()));
    assert!(names.contains(&home.join("panels").to_str().unwrap()));
    // The program, and the shell /bin/sh runs, may start; nothing else.
    assert!(rules.exec_files.contains(&PathBuf::from("/bin/sh")));
    assert!(rules.exec_trees.is_empty(), "{:?}", rules.exec_trees);
    // Writes: the temp folder and /dev/null.
    let temp_param = params
        .iter()
        .find(|(_, v)| v == temp.to_str().unwrap())
        .unwrap()
        .0
        .clone();
    // Writes: the temp folder and /dev/null (and no mode change in the temp folder).
    let writes: Vec<&str> = text
        .lines()
        .filter(|l| l.starts_with("(allow file-write"))
        .collect();
    assert_eq!(writes.len(), 2, "{writes:?}");
    assert!(
        writes.iter().any(|w| w.contains("(literal \"/dev/null\")")),
        "{writes:?}"
    );
    assert!(
        writes
            .iter()
            .any(|w| w.contains(&format!("(subpath (param \"{temp_param}\"))"))),
        "{writes:?}"
    );
    // A manifest that asks for processes may fork.
    let forks = Rules::for_run(
        &panel,
        &temp,
        &home,
        Path::new("/bin/sh"),
        &permissions(vec![], vec![], 2),
    )
    .unwrap();
    assert!(forks.profile().0.contains("(allow process-fork)"));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_granted_port_is_the_only_network_and_an_any_host_port_adds_name_lookups() {
    let (root, home, panel, temp) = place("net");
    let rules = Rules::for_run(
        &panel,
        &temp,
        &home,
        Path::new("/bin/sh"),
        &permissions(vec![Net::Local(8080)], vec![], 0),
    )
    .unwrap();
    let (text, _) = rules.profile();
    assert!(text.contains("(remote tcp \"localhost:8080\")"), "{text}");
    assert!(!text.contains("mDNSResponder"));
    let (text, _) = Rules::for_run(
        &panel,
        &temp,
        &home,
        Path::new("/bin/sh"),
        &permissions(vec![Net::Any(443)], vec![], 0),
    )
    .unwrap()
    .profile();
    assert!(text.contains("(remote tcp \"*:443\")"), "{text}");
    assert!(text.contains("mDNSResponder"));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_granted_program_must_exist_in_the_tool_folders_and_is_named_exactly() {
    let (root, home, panel, temp) = place("exec");
    let missing = permissions(
        vec![],
        vec![PathBuf::from("/usr/bin/no-such-program-here")],
        0,
    );
    let why = Rules::for_run(&panel, &temp, &home, Path::new("/bin/sh"), &missing).unwrap_err();
    assert!(why.contains("no such program"), "{why}");
    let ls = permissions(vec![], vec![PathBuf::from("/bin/ls")], 0);
    let rules = Rules::for_run(&panel, &temp, &home, Path::new("/bin/sh"), &ls).unwrap();
    assert!(rules.exec_files.contains(&PathBuf::from("/bin/ls")));
    // Outside the system's and the developer tools' folders: refused, whether it exists or not.
    std::fs::write(root.join("tool"), "").unwrap();
    let outside = permissions(vec![], vec![root.join("tool")], 0);
    let why = Rules::for_run(&panel, &temp, &home, Path::new("/bin/sh"), &outside).unwrap_err();
    assert!(
        why.contains("not in the system's or the developer tools' folders"),
        "{why}"
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// Nothing a panel runs or reads beyond its own folder may live in the home folder: an exec grant, a program
/// found on PATH, a `#!` interpreter, an install.
#[test]
fn nothing_in_the_home_folder_is_run_or_read_but_the_panels_own_folder() {
    let (root, home, panel, temp) = place("home");
    let keys = home.join(".ssh/x");
    let grant = permissions(vec![], vec![keys.clone()], 0);
    let why = Rules::for_run(&panel, &temp, &home, Path::new("/bin/sh"), &grant).unwrap_err();
    assert!(
        why.contains("home folder") && why.contains(".ssh"),
        "refused before it is even looked for: {why}"
    );
    // A program PATH finds in the home folder.
    std::fs::create_dir_all(home.join("bin")).unwrap();
    std::fs::write(home.join("bin/tool"), "#!/bin/sh\n").unwrap();
    let why = Rules::for_run(
        &panel,
        &temp,
        &home,
        &home.join("bin/tool"),
        &Permissions::default(),
    )
    .unwrap_err();
    assert!(why.contains("home folder"), "{why}");
    // A script of the panel's own runs; its interpreter may not live in the home folder.
    std::fs::write(panel.join("ok.sh"), "#!/bin/sh\n").unwrap();
    assert!(Rules::for_run(
        &panel,
        &temp,
        &home,
        &panel.join("ok.sh"),
        &Permissions::default()
    )
    .is_ok());
    std::fs::write(
        panel.join("bad.sh"),
        format!("#!{}\n", home.join("bin/tool").display()),
    )
    .unwrap();
    let why = Rules::for_run(
        &panel,
        &temp,
        &home,
        &panel.join("bad.sh"),
        &Permissions::default(),
    )
    .unwrap_err();
    assert!(
        why.contains("the interpreter") && why.contains("home folder"),
        "{why}"
    );
    // An install in the home folder (a pyenv-style Python): refused as a program and as a read.
    std::fs::create_dir_all(home.join("py/bin")).unwrap();
    std::fs::write(home.join("py/bin/python3"), "").unwrap();
    assert!(Rules::for_run(
        &panel,
        &temp,
        &home,
        &home.join("py/bin/python3"),
        &Permissions::default()
    )
    .is_err());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_tool_folders_are_the_systems_and_the_developer_tools() {
    for yes in [
        "/bin/sh",
        "/usr/bin/perl",
        "/opt/homebrew/Cellar/python@3.13/3.13.1/bin/python3",
        "/Library/Developer/CommandLineTools/usr/bin/python3",
        "/Applications/Xcode.app/Contents/Developer/usr/bin/python3",
        "/Applications/Xcode-beta.app/Contents/Developer/usr/bin/python3",
    ] {
        assert!(in_tool_roots(Path::new(yes)), "{yes}");
    }
    for no in [
        "/Users/someone/bin/x",
        "/Applications/Xcode.app/Contents/MacOS/Xcode",
        "/Applications/Other.app/Contents/Developer/x",
        "/srv/other/x",
        "/opt/other/x",
    ] {
        assert!(!in_tool_roots(Path::new(no)), "{no}");
    }
}

#[test]
fn an_install_is_its_framework_its_homebrew_keg_or_the_folder_above_its_bin() {
    let framework = Path::new("/opt/homebrew/Cellar/python@3.13/3.13.1/Frameworks/Python.framework/Versions/3.13/bin/python3.13");
    let install = install_of(framework);
    assert_eq!(
        install.exec_tree.as_deref(),
        Some(Path::new(
            "/opt/homebrew/Cellar/python@3.13/3.13.1/Frameworks/Python.framework"
        ))
    );
    // The keg, the prefix's lib and opt, never the whole prefix (its etc and var hold data).
    assert!(install
        .read_trees
        .contains(&PathBuf::from("/opt/homebrew/Cellar/python@3.13/3.13.1")));
    assert!(install
        .read_trees
        .contains(&PathBuf::from("/opt/homebrew/lib")));
    assert!(install
        .read_trees
        .contains(&PathBuf::from("/opt/homebrew/opt")));
    assert!(!install.read_trees.contains(&PathBuf::from("/opt/homebrew")));
    let apple = install_of(Path::new(
        "/Library/Developer/CommandLineTools/Library/Frameworks/Python3.framework/Versions/3.9/bin/python3.9",
    ));
    assert_eq!(
        apple.exec_tree.as_deref(),
        Some(Path::new(
            "/Library/Developer/CommandLineTools/Library/Frameworks/Python3.framework"
        ))
    );
    let plain = install_of(Path::new("/opt/tools/python/3.12.1/bin/python3.12"));
    assert_eq!(
        plain.exec_tree, None,
        "a plain install starts only its program"
    );
    assert_eq!(
        install_of(Path::new("/bin/sh")),
        Install::default(),
        "the system's folders add nothing"
    );
    assert_eq!(install_of(Path::new("/usr/bin/env")), Install::default());
}

#[test]
fn a_homebrew_kegs_runtime_dependencies_are_read_from_its_receipt() {
    let root = temp_root("brew");
    let keg = root.join("Cellar/python@3/3.1");
    let ssl = root.join("Cellar/openssl@3/3.0");
    std::fs::create_dir_all(keg.join("bin")).unwrap();
    std::fs::create_dir_all(&ssl).unwrap();
    std::fs::create_dir_all(root.join("opt")).unwrap();
    std::os::unix::fs::symlink(&ssl, root.join("opt/openssl@3")).unwrap();
    std::fs::write(
        keg.join("INSTALL_RECEIPT.json"),
        r#"{"runtime_dependencies":[{"full_name":"openssl@3"},{"full_name":"../../escape"},{"full_name":"gone@1"}]}"#,
    )
    .unwrap();
    let install = install_of(&keg.join("bin/python3"));
    assert!(install.read_trees.contains(&keg));
    assert!(
        install.read_trees.contains(&ssl),
        "{:?}",
        install.read_trees
    );
    assert_eq!(
        install.read_trees.len(),
        4,
        "the keg, OpenSSL's keg, lib and opt: {:?}",
        install.read_trees
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_program_is_found_in_its_folder_on_path_or_as_apples_tool_and_never_above_its_folder() {
    let root = temp_root("resolve");
    let panel = root.join("sky");
    std::fs::create_dir_all(&panel).unwrap();
    assert_eq!(
        resolve_in(&panel, "./panel.py", None, &root).unwrap(),
        panel.join("./panel.py")
    );
    // A run word that climbs out of the folder (built, not written: the library's boundary check reads literals).
    let climbing = Path::new("..").join("x");
    assert!(resolve_in(&panel, climbing.to_str().unwrap(), None, &root)
        .unwrap_err()
        .contains("never leaves"));
    assert_eq!(
        resolve_in(&panel, "/bin/sh", None, &root).unwrap(),
        PathBuf::from("/bin/sh")
    );
    assert_eq!(
        resolve_in(&panel, "sh", Some(OsStr::new("relative:/bin")), &root).unwrap(),
        PathBuf::from("/bin/sh"),
        "a relative PATH entry is skipped"
    );
    assert!(resolve_in(
        &panel,
        "no-such-program-here",
        Some(OsStr::new("/bin")),
        &root
    )
    .is_err());
    // Apple's /usr/bin stub resolves to the developer tool it stands for, when that tool is there.
    let developer = root.join("dev");
    std::fs::create_dir_all(developer.join("usr/bin")).unwrap();
    std::fs::write(developer.join("usr/bin/true"), "").unwrap();
    assert_eq!(
        resolve_in(&panel, "/usr/bin/true", None, &developer).unwrap(),
        developer.join("usr/bin/true")
    );
    assert_eq!(
        resolve_in(&panel, "/usr/bin/false", None, &developer).unwrap(),
        PathBuf::from("/usr/bin/false")
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_scripts_interpreter_is_its_hash_bang_line() {
    let root = temp_root("shebang");
    std::fs::write(root.join("a"), "#!/bin/sh -e\necho\n").unwrap();
    std::fs::write(root.join("b"), "#!/usr/bin/env -S sh\n").unwrap();
    std::fs::write(root.join("c"), "echo no line\n").unwrap();
    assert_eq!(shebang(&root.join("a")), Some(PathBuf::from("/bin/sh")));
    assert_eq!(shebang(&root.join("b")), Some(PathBuf::from("/bin/sh")));
    assert_eq!(shebang(&root.join("c")), None);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_temp_folder_is_new_and_private_each_start() {
    use std::os::unix::fs::PermissionsExt as _;
    let a = make_temp("sky").unwrap();
    let b = make_temp("sky").unwrap();
    assert_ne!(a, b);
    assert_eq!(
        std::fs::metadata(&a).unwrap().permissions().mode() & 0o777,
        0o700
    );
    let _ = std::fs::remove_dir(&a);
    let _ = std::fs::remove_dir(&b);
}

fn run(launch: &Launch) -> std::process::Output {
    std::process::Command::new(&launch.launcher)
        .args(&launch.args)
        .env_clear()
        .envs(launch.env.iter().map(|(k, v)| (k, v)))
        .output()
        .unwrap()
}

/// Design test 7: a profile the kernel refuses fails the start before the program runs, with `sandbox-exec`'s words.
#[cfg(target_os = "macos")]
#[test]
fn a_profile_that_cannot_be_applied_never_runs_the_program() {
    let root = temp_root("broken");
    let marker = root.join("t/ran");
    std::fs::create_dir_all(root.join("t")).unwrap();
    let args = vec!["-c".to_string(), format!("echo ran > {}", marker.display())];
    let why = launch(
        &root,
        &root.join("t"),
        Path::new("/bin/sh"),
        &args,
        (&Permissions::default(), &Limits::default()),
        &[],
        "(allow no-such-operation)\n",
    )
    .expect_err("refused before the program");
    assert!(why.contains("refused this panel's profile"), "{why}");
    assert!(!marker.exists(), "the program ran outside a sandbox");
    // The same launch with a sound profile runs it, through the wrapper that sets its process limit.
    let sound = launch(
        &root,
        &root.join("t"),
        Path::new("/bin/sh"),
        &args,
        (&Permissions::default(), &Limits::default()),
        &[],
        "",
    )
    .unwrap();
    assert_eq!(sound.launcher, Path::new(WRAPPER));
    let out = run(&sound);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(marker.exists());
    let _ = std::fs::remove_dir_all(&root);
}

/// With no home folder to keep out, nothing starts.
#[test]
fn no_home_folder_means_no_start() {
    let root = temp_root("nohome");
    let why = launch_as(
        None,
        &root,
        &root,
        (Path::new("/bin/sh"), &[]),
        (&Permissions::default(), &Limits::default()),
        &[],
        "",
    )
    .expect_err("refused");
    assert!(
        why.contains("home folder") || why.contains("macOS sandbox"),
        "{why}"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[cfg(target_os = "macos")]
#[test]
fn the_program_gets_the_temp_folder_as_home_and_no_host_name_but_path_and_lang() {
    let root = temp_root("env");
    let host = vec![
        (OsString::from("PATH"), OsString::from("/usr/bin:/bin")),
        (OsString::from("HOME"), OsString::from("/the/persons/home")),
        (OsString::from("LANG"), OsString::from("en_US.UTF-8")),
        (OsString::from("SECRET_TOKEN"), OsString::from("never")),
    ];
    // A failed launch fails this test.
    let launch = launch(
        &root,
        &root,
        Path::new("/bin/sh"),
        &[],
        (&Permissions::default(), &Limits::default()),
        &host,
        "",
    )
    .expect("a launch on this Mac");
    let names: Vec<String> = launch
        .env
        .iter()
        .map(|(n, _)| n.to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, ["PATH", "LANG", "HOME", "TMPDIR", "PWD"]);
    let home = &launch.env[2].1;
    assert_eq!(Path::new(home), root.as_path());
    let _ = std::fs::remove_dir_all(&root);
}

/// A plain install (no framework, no keg) reads only its lib and share, never the whole folder.
#[test]
fn a_plain_install_reads_only_its_lib_and_share() {
    let plain = install_of(Path::new("/opt/tools/python/3.12.1/bin/python3.12"));
    assert_eq!(
        plain.read_trees,
        [
            PathBuf::from("/opt/tools/python/3.12.1/lib"),
            PathBuf::from("/opt/tools/python/3.12.1/share")
        ]
    );
}

/// An any-host port reads Homebrew's OpenSSL certificates (the one file), and no boot arguments are
/// readable.
#[test]
fn an_any_host_port_reads_the_homebrew_certificates_and_no_sysctl_says_the_boot_arguments() {
    let (root, home, panel, temp) = place("certs");
    let (text, params) = Rules::for_run(
        &panel,
        &temp,
        &home,
        Path::new("/bin/sh"),
        &permissions(vec![Net::Any(443)], vec![], 0),
    )
    .unwrap()
    .profile();
    let named = |p: &str| text.contains(p) || params.iter().any(|(_, v)| v == p);
    assert!(named("/opt/homebrew/etc/openssl@3/cert.pem"), "{text}");
    assert!(!named("/opt/homebrew/etc/openssl@3/private"), "{text}");
    assert!(!text.contains("kern.bootargs"), "{text}");
    let _ = std::fs::remove_dir_all(&root);
}

/// A file's mode in the temp folder never changes (a folder made unreadable would hide its size).
#[test]
fn the_temp_folder_s_modes_never_change() {
    let (root, home, panel, temp) = place("modes");
    let (text, params) = Rules::for_run(
        &panel,
        &temp,
        &home,
        Path::new("/bin/sh"),
        &Permissions::default(),
    )
    .unwrap()
    .profile();
    let t = params
        .iter()
        .find(|(_, v)| v == temp.to_str().unwrap())
        .unwrap()
        .0
        .clone();
    assert!(
        text.contains(&format!(
            "(deny file-write-mode file-write-flags (subpath (param \"{t}\")))"
        )),
        "{text}"
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// Homebrew's cert.pem is a link; the file it points to is read too, but only inside Homebrew's etc.
#[test]
fn the_certificate_links_target_is_read_only_inside_homebrews_etc() {
    let root = temp_root("certs-link");
    let etc = root.join("etc");
    std::fs::create_dir_all(etc.join("openssl@3")).unwrap();
    std::fs::create_dir_all(etc.join("ca-certificates")).unwrap();
    std::fs::write(etc.join("ca-certificates/cert.pem"), "certs\n").unwrap();
    let link = etc.join("openssl@3/cert.pem");
    std::os::unix::fs::symlink(etc.join("ca-certificates/cert.pem"), &link).unwrap();
    assert_eq!(
        certificate_files(&link, &etc),
        [link.clone(), etc.join("ca-certificates/cert.pem")]
    );
    // A link that points out of Homebrew's etc names only itself.
    std::fs::write(root.join("elsewhere.pem"), "x\n").unwrap();
    std::fs::remove_file(&link).unwrap();
    std::os::unix::fs::symlink(root.join("elsewhere.pem"), &link).unwrap();
    assert_eq!(certificate_files(&link, &etc), std::slice::from_ref(&link));
    let _ = std::fs::remove_dir_all(&root);
}

/// No flag changes in the temp folder either (a uchg file would outlive the run's cleanup).
#[test]
fn the_temp_folder_s_flags_never_change() {
    let (root, home, panel, temp) = place("flags");
    let (text, params) = Rules::for_run(
        &panel,
        &temp,
        &home,
        Path::new("/bin/sh"),
        &Permissions::default(),
    )
    .unwrap()
    .profile();
    let t = params
        .iter()
        .find(|(_, v)| v == temp.to_str().unwrap())
        .unwrap()
        .0
        .clone();
    assert!(
        text.contains(&format!(
            "(deny file-write-mode file-write-flags (subpath (param \"{t}\")))"
        )),
        "{text}"
    );
    let _ = std::fs::remove_dir_all(&root);
}
