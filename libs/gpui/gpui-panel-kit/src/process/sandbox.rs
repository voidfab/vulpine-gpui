//! The sandbox a process panel's program runs in: a Seatbelt profile generated per start from the manifest,
//! applied by `/usr/bin/sandbox-exec` around the program.
//!
//! What the profile holds (`(deny default)`, then only these):
//!
//! - **reads**: the panel's folder; a temp folder of its own (made per start, removed at exit); the system's libraries,
//!   frameworks and shared data; the program and its interpreter's install (a Python.framework; a Homebrew keg, its
//!   runtime dependencies' kegs and the prefix's `lib` and `opt`, never its `etc` or `var`). Metadata too is denied by
//!   default: beyond those it sees only the folders on the way to them, so not even whether a file exists in the home
//!   folder, under any name (`/System/Volumes/Data/...`, another letter case: the kernel checks the real path);
//! - **writes**: the temp folder and `/dev/null`;
//! - **programs**: the program, its interpreter (a `#!` line, the `/bin/sh` trampoline, Apple's developer-tools stub
//!   resolved to the tool it stands for) and the manifest's `permissions.exec`; nothing in the temp folder. Every one of
//!   them, and every install folder it reads, lives in the system's or the developer tools' folders ([`TOOL_ROOTS`]) and
//!   never in the home folder: anything else is refused before launch;
//! - **processes**: no fork unless the manifest asks (`permissions.processes`), and then `RLIMIT_NPROC` is set before
//!   the profile applies and the supervisor counts them;
//! - **network**: none, unless the manifest asks (`permissions.network`) and the person granted it on the trust card;
//! - **sysctls**: only named ones (the CPU, the memory size, the OS version), never the host name or another
//!   process's arguments;
//! - **signals**: to itself and its own children only; no Apple Events, no other app's services.
//!
//! Every path reaches the profile as a `-D` parameter, never spliced into its text, so a folder name cannot add a rule.
//! It fails closed: with no sandbox (not macOS, `sandbox-exec` missing), no home folder to keep out, or a profile the
//! kernel refuses (tried on `/usr/bin/true` before the program), nothing starts and the caller says why.
//!
//! Why Seatbelt and not an App Sandbox helper: per-port network rules (an App Sandbox client is all or nothing), no
//! security-scoped bookmark per folder, an interpreter that lives outside a container still runs, and the profile and
//! its tests prove the rules in one place. `sandbox-exec` is deprecated but shipped (Chromium, Bazel and Nix builds use
//! it); a signed launcher calling `sandbox_init` could take the same profile.

use std::ffi::{OsStr, OsString};
use std::io::Read as _;
use std::os::unix::ffi::OsStrExt as _;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use super::permissions::{Limits, Net, Permissions};

/// The program that applies a profile and then runs the panel's program in its place (same pid).
pub const LAUNCHER: &str = "/usr/bin/sandbox-exec";
/// The shell that sets the process limit, then becomes `sandbox-exec` (same pid).
const WRAPPER: &str = "/bin/bash";
/// The program a profile is tried on before the panel's own runs.
const PREFLIGHT: &str = "/usr/bin/true";

/// The fixed half of every profile: deny by default, and what every program needs to load (the system's libraries, the
/// shared cache, the time zones, `/dev/null`, the named sysctls).
pub const FIXED: &str = include_str!("panel.sb");

/// Where a program, an interpreter, a granted program or an install it reads may live: the system's folders and the
/// usual homes of developer tools (Apple's, Homebrew's, MacPorts', python.org's). Never anything under the home folder.
pub const TOOL_ROOTS: [&str; 12] = [
    "/bin",
    "/sbin",
    "/usr/bin",
    "/usr/sbin",
    "/usr/libexec",
    "/usr/lib",
    "/System",
    "/Library/Developer/CommandLineTools",
    "/Library/Frameworks/Python.framework",
    "/opt/homebrew",
    "/usr/local",
    "/opt/local",
];

/// What a granted `*:<port>` also reads, to find a host by name and check its certificate.
const NAME_LOOKUP_FILES: [&str; 5] = [
    "/private/etc/hosts",
    "/private/etc/resolv.conf",
    "/private/var/run/resolv.conf",
    "/private/etc/services",
    "/private/etc/protocols",
];
const NAME_LOOKUP_TREES: [&str; 1] = ["/private/etc/ssl"];

/// Homebrew's OpenSSL certificate bundle, which a granted `*:<port>` also reads, and the folder its link may point into.
const HOMEBREW_CERTS: &str = "/opt/homebrew/etc/openssl@3/cert.pem";
const HOMEBREW_ETC: &str = "/opt/homebrew/etc";

/// The certificate files an any-host port reads: the bundle `link` names, and the file it resolves to when that file
/// lies inside `root` (Homebrew's cert.pem is a link into its own etc; a link anywhere else adds nothing).
pub fn certificate_files(link: &Path, root: &Path) -> Vec<PathBuf> {
    let mut files = vec![link.to_path_buf()];
    if let (Ok(target), Ok(root)) = (link.canonicalize(), root.canonicalize())
        && target.starts_with(&root)
        && target != link
    {
        files.push(target);
    }
    files
}

/// Where Apple's developer tools are when `xcode-select` names none.
const DEFAULT_DEVELOPER_DIR: &str = "/Library/Developer/CommandLineTools";

/// The rules of one start, every path real (symlinks resolved, `/var` as `/private/var`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rules {
    /// The panel's folder: read, never written.
    pub panel: PathBuf,
    /// The run's own temp folder: read and written (its HOME and TMPDIR).
    pub temp: PathBuf,
    /// The person's home folder: nothing the panel runs or reads beyond its own folder may live there.
    pub home: PathBuf,
    /// Folders read and mapped beyond the system's (an interpreter's install).
    pub read_trees: Vec<PathBuf>,
    /// Files read and mapped (the program, each program it may start).
    pub read_files: Vec<PathBuf>,
    /// Programs it may start, each exactly.
    pub exec_files: Vec<PathBuf>,
    /// Folders whose programs it may start (an interpreter that re-executes itself, as Python.framework does).
    pub exec_trees: Vec<PathBuf>,
    pub network: Vec<Net>,
    /// How many processes it may run beside its program (0: no fork).
    pub processes: u32,
    /// This run's canary path, whose metadata its sandbox alone grants (a proof of membership).
    pub canary: Option<PathBuf>,
}

fn push_unique(list: &mut Vec<PathBuf>, path: PathBuf) {
    if !list.contains(&path) {
        list.push(path);
    }
}

/// `path` with its symlinks resolved, or as it is when it cannot be (it is named exactly either way).
fn real(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

/// Whether `path` (real) lies in [`TOOL_ROOTS`] or in an Xcode's developer folder.
pub fn in_tool_roots(path: &Path) -> bool {
    if TOOL_ROOTS.iter().any(|root| path.starts_with(root)) {
        return true;
    }
    // /Applications/Xcode<anything>.app/Contents/Developer
    let parts: Vec<&OsStr> = path.components().map(|c| c.as_os_str()).collect();
    parts.len() > 4
        && parts[1] == "Applications"
        && parts[2].to_string_lossy().starts_with("Xcode")
        && parts[2].to_string_lossy().ends_with(".app")
        && parts[3] == "Contents"
        && parts[4] == "Developer"
}

impl Rules {
    /// The rules for `program` (found by [`resolve`]) run in `panel` with `temp` as its own and what `permissions`
    /// grants. Refused, before anything starts: a program, an interpreter, a granted program or an install folder under
    /// `home` (the person's) or outside [`TOOL_ROOTS`] (the program may also be a file of the panel's own folder).
    pub fn for_run(
        panel: &Path,
        temp: &Path,
        home: &Path,
        program: &Path,
        permissions: &Permissions,
    ) -> Result<Rules, String> {
        let mut rules = Rules {
            panel: real(panel),
            temp: real(temp),
            home: real(home),
            network: permissions.network.clone(),
            processes: permissions.processes,
            ..Rules::default()
        };
        rules.add_program(program, true, "the program")?;
        for granted in &permissions.exec {
            rules.placed(granted, "permissions.exec", false)?;
            if !granted.is_file() {
                return Err(format!(
                    "permissions.exec: {}: no such program here",
                    granted.display()
                ));
            }
            rules.add_program(granted, false, "permissions.exec")?;
        }
        Ok(rules)
    }

    /// Refuses `path` (as named and as it resolves) under the home folder or outside the tool folders; a file of the
    /// panel's own folder passes when `own` allows it.
    fn placed(&self, path: &Path, what: &str, own: bool) -> Result<(), String> {
        for p in [path.to_path_buf(), real(path)] {
            if own && p.starts_with(&self.panel) {
                continue;
            }
            if p.starts_with(&self.home) {
                return Err(format!(
                    "{what} {}: it is in the home folder, which a panel never reads or runs",
                    path.display()
                ));
            }
            if !in_tool_roots(&p) {
                return Err(format!(
                    "{what} {}: not in the system's or the developer tools' folders",
                    path.display()
                ));
            }
        }
        Ok(())
    }

    /// A program it may start: exactly, with what it needs to run (its `#!` interpreter, its install, the shell's
    /// trampoline), each refused when it lives where a panel may not reach.
    fn add_program(
        &mut self,
        program: &Path,
        with_install: bool,
        what: &str,
    ) -> Result<(), String> {
        self.placed(program, what, what == "the program")?;
        let found = real(program);
        for path in [program.to_path_buf(), found.clone()] {
            push_unique(&mut self.exec_files, path.clone());
            push_unique(&mut self.read_files, path);
        }
        if with_install {
            let install = install_of(&found);
            for tree in install.exec_tree.iter().chain(&install.read_trees) {
                self.placed(tree, "the interpreter's install", false)?;
            }
            if let Some(tree) = install.exec_tree {
                push_unique(&mut self.exec_trees, tree);
            }
            for tree in install.read_trees {
                push_unique(&mut self.read_trees, tree);
            }
        }
        if found == Path::new("/bin/sh") {
            // macOS's /bin/sh runs the shell /private/var/select/sh names (bash, dash or zsh).
            let shell = real(Path::new("/private/var/select/sh"));
            self.placed(&shell, "the shell /bin/sh runs", false)?;
            push_unique(&mut self.exec_files, shell.clone());
            push_unique(&mut self.read_files, shell);
        }
        if let Some(interpreter) = shebang(&found)
            && interpreter != found
            && !self.exec_files.contains(&interpreter)
        {
            self.add_program(&interpreter, true, "the interpreter")?;
        }
        Ok(())
    }

    /// The profile's text and its `-D` parameters (every path is one; the text names none).
    pub fn profile(&self) -> (String, Vec<(String, String)>) {
        let mut params: Vec<(String, String)> = Vec::new();
        let mut param = |prefix: &str, path: &Path| -> String {
            let name = format!("{prefix}{}", params.len());
            params.push((name.clone(), path.to_string_lossy().into_owned()));
            format!("(param \"{name}\")")
        };
        let panel = format!("(subpath {})", param("P", &self.panel));
        let temp = format!("(subpath {})", param("T", &self.temp));
        let mut own: Vec<String> = self
            .read_trees
            .iter()
            .map(|t| format!("(subpath {})", param("R", t)))
            .collect();
        own.extend(
            self.read_files
                .iter()
                .map(|f| format!("(literal {})", param("F", f))),
        );
        // Metadata is denied by default (the fixed half allows the system's own folders): the folders on the way to
        // what it may read are the only other names it sees.
        let mut ways: Vec<PathBuf> = Vec::new();
        for mine in [&self.panel, &self.temp]
            .into_iter()
            .chain(&self.read_trees)
            .chain(&self.read_files)
        {
            for ancestor in mine.ancestors().skip(1) {
                push_unique(&mut ways, ancestor.to_path_buf());
            }
        }
        let ways: Vec<String> = ways
            .iter()
            .map(|w| format!("(literal {})", param("W", w)))
            .collect();
        let mut text = String::from(FIXED);
        text.push_str(&format!("(allow file-read-metadata {})\n", ways.join(" ")));
        text.push_str(&format!("(allow file-read* file-map-executable {panel})\n"));
        text.push_str(&format!("(allow file-read* {temp})\n"));
        if !own.is_empty() {
            text.push_str(&format!(
                "(allow file-read* file-map-executable {})\n",
                own.join(" ")
            ));
        }
        text.push_str(&format!("(allow file-write* {temp})\n"));
        // No mode changes in the temp folder (a folder made unreadable would hide its size),
        // nor flag changes (a uchg file would outlive the run's cleanup).
        text.push_str(&format!("(deny file-write-mode file-write-flags {temp})\n"));
        if let Some(canary) = &self.canary {
            text.push_str(&format!(
                "(allow file-read-metadata (literal {}))\n",
                param("RUN", canary)
            ));
        }
        let mut exec: Vec<String> = self
            .exec_files
            .iter()
            .map(|f| format!("(literal {})", param("X", f)))
            .collect();
        exec.extend(
            self.exec_trees
                .iter()
                .map(|t| format!("(subpath {})", param("XT", t))),
        );
        text.push_str(&format!("(allow process-exec {})\n", exec.join(" ")));
        if self.processes > 0 {
            text.push_str("(allow process-fork)\n");
        }
        for rule in &self.network {
            // Ports come from a u16, never from the manifest's text.
            text.push_str(&match rule {
                Net::Local(port) => {
                    format!("(allow network-outbound (remote tcp \"localhost:{port}\"))\n")
                }
                Net::Any(port) => format!("(allow network-outbound (remote tcp \"*:{port}\"))\n"),
            });
        }
        if self.network.iter().any(|n| matches!(n, Net::Any(_))) {
            let certs = certificate_files(Path::new(HOMEBREW_CERTS), Path::new(HOMEBREW_ETC));
            let files: Vec<String> = NAME_LOOKUP_FILES
                .iter()
                .map(|f| format!("(literal \"{f}\")"))
                .chain(certs.iter().map(|c| format!("(literal {})", param("C", c))))
                .chain(
                    NAME_LOOKUP_TREES
                        .iter()
                        .map(|t| format!("(subpath \"{t}\")")),
                )
                .collect();
            text.push_str(&format!("(allow file-read* {})\n", files.join(" ")));
            text.push_str(
                "(allow network-outbound (literal \"/private/var/run/mDNSResponder\"))\n\
                 (allow mach-lookup (global-name \"com.apple.dnssd.service\"))\n",
            );
        }
        (text, params)
    }

    /// `sandbox-exec`'s arguments that run `program` with `args` under these rules (`extra` is appended to the profile:
    /// a test's broken rule, the preflight's `/usr/bin/true`).
    pub(crate) fn launch_args(
        &self,
        program: &Path,
        args: &[String],
        extra: &str,
    ) -> Result<Vec<String>, String> {
        let (mut profile, params) = self.profile();
        profile.push_str(extra);
        let mut out = Vec::new();
        for (name, value) in params {
            out.push("-D".to_string());
            out.push(format!("{name}={value}"));
        }
        out.extend(["-p".to_string(), profile, "--".to_string()]);
        out.push(
            program
                .to_str()
                .ok_or_else(|| format!("{}: not a UTF-8 path", program.display()))?
                .to_string(),
        );
        out.extend(args.iter().cloned());
        Ok(out)
    }
}

/// What an interpreter's install adds: a folder whose programs it may start, and folders it reads.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Install {
    pub exec_tree: Option<PathBuf>,
    pub read_trees: Vec<PathBuf>,
}

/// The install `program` (a real path) belongs to: its `.framework` (Python.framework re-executes a program inside
/// itself); for a Homebrew keg (`<prefix>/Cellar/<formula>/<version>`) the keg, the kegs of its runtime dependencies
/// (its `INSTALL_RECEIPT.json`; Python's ssl links OpenSSL's keg), and the prefix's `lib` (site-packages) and `opt`,
/// never the prefix's `etc` or `var`; or the folder above a `bin` that is not the system's.
pub fn install_of(program: &Path) -> Install {
    let mut install = Install::default();
    if let Some(framework) = program
        .ancestors()
        .find(|a| a.extension().is_some_and(|e| e == "framework"))
    {
        install.exec_tree = Some(framework.to_path_buf());
        install.read_trees.push(framework.to_path_buf());
    }
    let parts: Vec<Component> = program.components().collect();
    if let Some(cellar) = parts.iter().position(|c| c.as_os_str() == "Cellar") {
        let prefix: PathBuf = parts[..cellar].iter().collect();
        if prefix.components().count() > 1 && parts.len() > cellar + 2 {
            let keg: PathBuf = parts[..cellar + 3].iter().collect();
            push_unique(&mut install.read_trees, keg.clone());
            for dep in homebrew_dependencies(&keg, &prefix) {
                push_unique(&mut install.read_trees, dep);
            }
            push_unique(&mut install.read_trees, prefix.join("lib"));
            push_unique(&mut install.read_trees, prefix.join("opt"));
        }
    } else if install.exec_tree.is_none() {
        let bin = program.parent();
        let above = bin.and_then(Path::parent);
        if let (Some(bin), Some(above)) = (bin, above) {
            let system = [Path::new("/"), Path::new("/usr"), Path::new("/private")];
            if bin.file_name().is_some_and(|n| n == "bin") && !system.contains(&above) {
                // Its libraries and shared data, never the whole folder.
                install.read_trees.push(above.join("lib"));
                install.read_trees.push(above.join("share"));
            }
        }
    }
    install
}

/// The kegs a Homebrew keg's runtime dependencies resolve to (`<prefix>/opt/<name>`, real), from its receipt.
fn homebrew_dependencies(keg: &Path, prefix: &Path) -> Vec<PathBuf> {
    let Ok(text) = std::fs::read_to_string(keg.join("INSTALL_RECEIPT.json")) else {
        return Vec::new();
    };
    let Ok(receipt) = serde_json::from_str::<serde_json::Value>(&text) else {
        return Vec::new();
    };
    receipt["runtime_dependencies"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|dep| dep["full_name"].as_str())
        .filter(|name| {
            !name.is_empty()
                && Path::new(name)
                    .components()
                    .all(|c| matches!(c, Component::Normal(_)))
        })
        .filter_map(|name| prefix.join("opt").join(name).canonicalize().ok())
        .filter(|keg| keg.starts_with(prefix))
        .collect()
}

/// The interpreter a script's `#!` line names (`/usr/bin/env name` found on the system's own folders), if any.
pub fn shebang(program: &Path) -> Option<PathBuf> {
    let mut head = [0u8; 256];
    let n = std::fs::File::open(program).ok()?.read(&mut head).ok()?;
    let line = head[..n].strip_prefix(b"#!")?;
    let line = &line[..line.iter().position(|&b| b == b'\n').unwrap_or(line.len())];
    let line = std::str::from_utf8(line).ok()?;
    let mut words = line.split_whitespace();
    let first = PathBuf::from(words.next()?);
    if first == Path::new("/usr/bin/env") {
        let name = words.find(|w| !w.starts_with('-'))?;
        return find_on(name, Some(OsStr::new("/usr/bin:/bin:/usr/sbin:/sbin")));
    }
    first.is_absolute().then_some(first)
}

/// An executable file named `name` in the folders of `path_var`.
fn find_on(name: &str, path_var: Option<&OsStr>) -> Option<PathBuf> {
    std::env::split_paths(path_var?)
        .filter(|d| d.is_absolute())
        .map(|d| d.join(name))
        .find(|p| {
            std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        })
}

/// Where Apple's developer tools are: `xcode-select`'s choice, else the Command Line Tools.
fn developer_dir() -> PathBuf {
    Path::new("/private/var/db/xcode_select_link")
        .canonicalize()
        .unwrap_or_else(|_| PathBuf::from(DEFAULT_DEVELOPER_DIR))
}

/// The program a run's first word names: `./x` in the panel's folder, an absolute path as itself, a bare name on the
/// host's `path_var`; and Apple's `/usr/bin` stub for a developer tool (`python3`, which would run `xcrun` and
/// `xcodebuild`) resolved to the tool it stands for, so the sandbox names one program, not a toolchain.
pub fn resolve(dir: &Path, name: &str, path_var: Option<&OsStr>) -> Result<PathBuf, String> {
    resolve_in(dir, name, path_var, &developer_dir())
}

/// [`resolve`] with the developer tools at `developer`.
pub fn resolve_in(
    dir: &Path,
    name: &str,
    path_var: Option<&OsStr>,
    developer: &Path,
) -> Result<PathBuf, String> {
    let named = Path::new(name);
    if named.components().any(|c| c == Component::ParentDir) {
        return Err(format!("{name}: a program never leaves the panel folder"));
    }
    let found = if named.components().next() == Some(Component::CurDir) {
        dir.join(name)
    } else if named.is_absolute() {
        named.to_path_buf()
    } else {
        find_on(name, path_var).ok_or_else(|| format!("{name}: not found on PATH"))?
    };
    if found.parent() == Some(Path::new("/usr/bin"))
        && let Some(file) = found.file_name()
    {
        let tool = developer.join("usr/bin").join(file);
        if tool.is_file() {
            return Ok(tool);
        }
    }
    Ok(found)
}

/// The person's home folder, from the user database (not `HOME`, which a host may have changed).
pub fn person_home() -> Option<PathBuf> {
    let mut buffer: Vec<libc::c_char> = vec![0; 4096];
    // SAFETY: passwd is plain data getpwuid_r fills; buffer outlives the call and is the size we pass.
    let mut passwd: libc::passwd = unsafe { std::mem::zeroed() };
    let mut found: *mut libc::passwd = std::ptr::null_mut();
    // SAFETY: every pointer is valid for the call; getuid cannot fail.
    let r = unsafe {
        libc::getpwuid_r(
            libc::getuid(),
            &mut passwd,
            buffer.as_mut_ptr(),
            buffer.len(),
            &mut found,
        )
    };
    if r != 0 || found.is_null() || passwd.pw_dir.is_null() {
        return None;
    }
    // SAFETY: pw_dir points into buffer, a NUL-terminated string getpwuid_r wrote.
    let dir = unsafe { std::ffi::CStr::from_ptr(passwd.pw_dir) };
    let dir = PathBuf::from(OsStr::from_bytes(dir.to_bytes()));
    Some(real(&dir))
}

/// A fresh temp folder for one start of process `id` (0700, under the system temp folder; removed at exit by the
/// reader that sees the program end).
pub(crate) fn make_temp(id: &str) -> std::io::Result<PathBuf> {
    use std::os::unix::fs::DirBuilderExt as _;
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let base = std::env::temp_dir().canonicalize()?;
    loop {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = base.join(format!("vulpine-panel-{id}-{}-{n}", std::process::id()));
        match std::fs::DirBuilder::new().mode(0o700).create(&dir) {
            Ok(()) => return Ok(dir),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
}

/// How one start is launched: the wrapper that sets the process and file-size limits and becomes `sandbox-exec`, its
/// arguments, the program's environment, and this run's canary (path, control) for the supervisor's proofs.
#[derive(Debug)]
pub(crate) struct Launch {
    pub launcher: PathBuf,
    pub args: Vec<String>,
    pub env: Vec<(OsString, OsString)>,
    pub canary: (PathBuf, PathBuf),
}

/// The launch of `program` with `args` from `panel`, with `temp` as its own, under the rules of `permissions` and the
/// file-size limit of `limits`, the host's `env` narrowed: PATH and LANG kept, HOME and TMPDIR the temp folder, PWD the
/// panel's folder (so a shell does not walk the folders above it). Fails closed when this system has no sandbox, no
/// home folder to keep out, or a profile the kernel refuses.
pub(crate) fn launch(
    panel: &Path,
    temp: &Path,
    program: &Path,
    args: &[String],
    asks: (&Permissions, &Limits),
    env: &[(OsString, OsString)],
    extra: &str,
) -> Result<Launch, String> {
    launch_as(
        person_home(),
        panel,
        temp,
        (program, args),
        asks,
        env,
        extra,
    )
}

/// [`launch`] with the person's home folder given (`None`: it could not be found) and the program with its arguments.
pub(crate) fn launch_as(
    home: Option<PathBuf>,
    panel: &Path,
    temp: &Path,
    (program, args): (&Path, &[String]),
    (permissions, limits): (&Permissions, &Limits),
    env: &[(OsString, OsString)],
    extra: &str,
) -> Result<Launch, String> {
    if !cfg!(target_os = "macos") {
        return Err(
            "process panels run only in the macOS sandbox, and this system has none".into(),
        );
    }
    if !Path::new(LAUNCHER).is_file() {
        return Err(format!(
            "the sandbox ({LAUNCHER}) is missing, so nothing starts"
        ));
    }
    let home =
        home.ok_or("your home folder could not be found, so the sandbox cannot keep it out")?;
    let mut rules = Rules::for_run(panel, temp, &home, program, permissions)?;
    let canary =
        super::supervise::canary_paths().map_err(|e| format!("no canary for this run: {e}"))?;
    rules.canary = Some(canary.0.clone());
    preflight(&rules, extra)?;
    let limit = super::supervise::process_limit(permissions.processes)?;
    // ulimit -f counts 1024-byte blocks in bash: no one file outgrows the temp folder's limit.
    let file_blocks = u64::from(limits.temp_mb) * 1024;
    let mut wrapped = vec![
        "-c".to_string(),
        "ulimit -u \"$1\" && ulimit -f \"$2\" || exit 70; shift 2; exec \"$@\"".to_string(),
        "panel-limit".to_string(),
        limit.to_string(),
        file_blocks.to_string(),
        LAUNCHER.to_string(),
    ];
    wrapped.extend(rules.launch_args(program, args, extra)?);
    let mut out: Vec<(OsString, OsString)> = env
        .iter()
        .filter(|(name, _)| name == "PATH" || name == "LANG")
        .cloned()
        .collect();
    let temp = rules.temp.clone().into_os_string();
    let mut tmpdir = temp.clone();
    tmpdir.push("/");
    out.push(("HOME".into(), temp));
    out.push(("TMPDIR".into(), tmpdir));
    out.push(("PWD".into(), rules.panel.clone().into_os_string()));
    Ok(Launch {
        launcher: PathBuf::from(WRAPPER),
        args: wrapped,
        env: out,
        canary,
    })
}

/// The profile tried on `/usr/bin/true` before the program runs: a profile the kernel refuses fails the start here,
/// with `sandbox-exec`'s words, so a later exit is always the program's own (and restarts never read its stderr).
fn preflight(rules: &Rules, extra: &str) -> Result<(), String> {
    let allow_true = format!(
        "{extra}(allow process-exec (literal \"{PREFLIGHT}\"))\n(allow file-read* file-map-executable (literal \"{PREFLIGHT}\"))\n(allow file-read-metadata (literal \"/usr/bin\"))\n"
    );
    let args = rules.launch_args(Path::new(PREFLIGHT), &[], &allow_true)?;
    let out = std::process::Command::new(LAUNCHER)
        .args(&args)
        .env_clear()
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| format!("the sandbox could not be tried: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        let said = String::from_utf8_lossy(&out.stderr);
        Err(format!(
            "the sandbox refused this panel's profile: {}",
            said.lines().next().unwrap_or("no reason given")
        ))
    }
}

#[cfg(test)]
#[path = "sandbox_tests.rs"]
mod tests;
