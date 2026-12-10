//! What a process panel asks of the sandbox, in its `panel.json` beside `contributes`. Nothing is granted that the
//! manifest does not ask for, and the trust card lists every ask before the person says yes: trusting the program
//! grants them (the fingerprint covers `panel.json`, so a changed ask asks again).
//!
//! - `permissions.network`: outbound TCP the program may open, each `localhost:<port>` (a service on this Mac) or
//!   `*:<port>` (any host on that port, with name lookups). The Seatbelt profile language names no other host, so a
//!   panel cannot ask for one host on the internet: it asks for a port. None by default.
//! - `permissions.exec`: other programs it may run, each an absolute path. None by default: it runs only its own
//!   program and that program's interpreter.
//! - `permissions.processes`: how many processes it may run beside its program; 0 by default, and then it may not fork.
//! - `limits`: its memory (`memory_mb`, physical footprint), CPU (`cpu_pct` of one core, averaged over a minute) and
//!   temp folder (`temp_mb`), each within [`MAX_LIMITS`]; a program over any is stopped, rested and started again
//!   ([`super::supervise`]).
//!
//! After [samo](https://github.com/KJ-AIML/samo)'s manifest (permissions and limits declared, shown before enabling;
//! MIT, at commit 55c1c0d55b), with this kit's numbers.

use std::path::{Component, PathBuf};

use serde_json::{Map, Value};

/// The keys `permissions` knows; another is refused, so an ask is never silently dropped.
pub const PERMISSIONS: [&str; 3] = ["exec", "network", "processes"];
/// The keys `limits` knows.
pub const LIMITS: [&str; 3] = ["cpu_pct", "memory_mb", "temp_mb"];
/// The most processes a manifest may ask to run besides its program (`permissions.processes`).
pub const MAX_PROCESSES: u32 = 32;
/// The most network asks and exec asks a manifest may hold (each is a line on the trust card).
pub const MAX_ASKS: usize = 8;

/// One outbound TCP rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Net {
    /// `localhost:<port>`: a service on this Mac.
    Local(u16),
    /// `*:<port>`: any host on that port (and the name lookups to find it).
    Any(u16),
}

impl Net {
    /// `localhost:<port>` or `*:<port>`, the port 1 to 65535.
    pub fn parse(text: &str) -> Option<Net> {
        let (host, port) = text.rsplit_once(':')?;
        let port: u16 = port.parse().ok().filter(|p| *p > 0)?;
        match host {
            "localhost" => Some(Net::Local(port)),
            "*" => Some(Net::Any(port)),
            _ => None,
        }
    }

    /// The rule as the manifest writes it.
    pub fn text(self) -> String {
        match self {
            Net::Local(port) => format!("localhost:{port}"),
            Net::Any(port) => format!("*:{port}"),
        }
    }

    /// The rule in a person's words, for the trust card.
    pub fn words(self) -> String {
        match self {
            Net::Local(port) => format!("this Mac on port {port} (any service there)"),
            Net::Any(port) => format!("any host on port {port}"),
        }
    }
}

/// What a panel asks of the sandbox beyond its own folder.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Permissions {
    pub network: Vec<Net>,
    /// Absolute paths of other programs it may run (each under the system's or the developer tools' folders).
    pub exec: Vec<PathBuf>,
    /// How many processes it may run at once besides its program (0: it may not fork at all).
    pub processes: u32,
}

/// A program's resource limits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Memory (the physical footprint) of everything it started, megabytes.
    pub memory_mb: u32,
    /// CPU of everything it started, percent of one core, averaged over [`super::supervise::CPU_WINDOW`] samples.
    pub cpu_pct: u32,
    /// What its temp folder may hold, megabytes.
    pub temp_mb: u32,
}

/// The limits a manifest that names none gets.
pub const DEFAULT_LIMITS: Limits = Limits {
    memory_mb: 256,
    cpu_pct: 25,
    temp_mb: 64,
};

/// The most a manifest may ask for: a panel is a page of a window, not a workload.
pub const MAX_LIMITS: Limits = Limits {
    memory_mb: 1024,
    cpu_pct: 100,
    temp_mb: 1024,
};

impl Default for Limits {
    fn default() -> Limits {
        DEFAULT_LIMITS
    }
}

impl Permissions {
    /// The `permissions` object of a manifest, its problems added to `out`. A missing key asks for nothing.
    pub(crate) fn parse(value: Option<&Value>, out: &mut Vec<String>) -> Permissions {
        let Some(value) = value else {
            return Permissions::default();
        };
        let Some(object) = value.as_object() else {
            out.push("permissions: an object (network, exec)".into());
            return Permissions::default();
        };
        unknown_keys("permissions", object, &PERMISSIONS, out);
        let mut network = Vec::new();
        for text in strings(object, "network", out) {
            match Net::parse(&text) {
                Some(rule) if network.contains(&rule) => {
                    out.push(format!("permissions.network: {text:?} is listed twice"));
                }
                Some(rule) => network.push(rule),
                None => out.push(format!(
                    "permissions.network: {text:?}: localhost:<port> or *:<port> (the sandbox names no other host)"
                )),
            }
        }
        let mut exec: Vec<PathBuf> = Vec::new();
        for text in strings(object, "exec", out) {
            let path = PathBuf::from(&text);
            if !path.is_absolute() || path.components().any(|c| c == Component::ParentDir) {
                out.push(format!(
                    "permissions.exec: {text:?}: an absolute path to a program, with no '..'"
                ));
            } else if exec.contains(&path) {
                out.push(format!("permissions.exec: {text:?} is listed twice"));
            } else {
                exec.push(path);
            }
        }
        for (key, len) in [("network", network.len()), ("exec", exec.len())] {
            if len > MAX_ASKS {
                out.push(format!("permissions.{key}: at most {MAX_ASKS}"));
            }
        }
        let processes = match object.get("processes") {
            None => 0,
            Some(v) => match v.as_u64().and_then(|n| u32::try_from(n).ok()) {
                Some(n) if n <= MAX_PROCESSES => n,
                _ => {
                    out.push(format!(
                        "permissions.processes: a whole number from 0 to {MAX_PROCESSES}"
                    ));
                    0
                }
            },
        };
        Permissions {
            network,
            exec,
            processes,
        }
    }

    /// Whether it asks for anything beyond its own folder.
    pub fn is_empty(&self) -> bool {
        self.network.is_empty() && self.exec.is_empty() && self.processes == 0
    }

    /// The trust card's lines about what it may reach.
    pub fn words(&self) -> Vec<String> {
        let network = if self.network.is_empty() {
            "It has no network.".to_string()
        } else {
            let rules: Vec<String> = self.network.iter().map(|n| n.words()).collect();
            // A port is every host's port: one on this Mac and on the local network too.
            format!(
                "It may connect to {}. A port grant reaches that port on this Mac and on your local network too, other services there included.",
                rules.join(", ")
            )
        };
        let exec = if self.exec.is_empty() {
            "It may not start other programs.".to_string()
        } else {
            let paths: Vec<String> = self.exec.iter().map(|p| p.display().to_string()).collect();
            format!("It may also start {}.", paths.join(", "))
        };
        let processes = match self.processes {
            0 => "It may not start processes of its own.".to_string(),
            1 => "It may run 1 process of its own beside itself.".to_string(),
            n => format!("It may run up to {n} processes of its own beside itself."),
        };
        vec![network, exec, processes]
    }
}

impl Limits {
    /// The `limits` object of a manifest (each missing key its default), its problems added to `out`.
    pub(crate) fn parse(value: Option<&Value>, out: &mut Vec<String>) -> Limits {
        let Some(value) = value else {
            return DEFAULT_LIMITS;
        };
        let Some(object) = value.as_object() else {
            out.push("limits: an object (memory_mb, cpu_pct, temp_mb)".into());
            return DEFAULT_LIMITS;
        };
        unknown_keys("limits", object, &LIMITS, out);
        let mut one = |key: &str, default: u32, max: u32| match object.get(key) {
            None => default,
            Some(v) => match v.as_u64().and_then(|n| u32::try_from(n).ok()) {
                Some(n) if (1..=max).contains(&n) => n,
                _ => {
                    out.push(format!("limits.{key}: a whole number from 1 to {max}"));
                    default
                }
            },
        };
        Limits {
            memory_mb: one("memory_mb", DEFAULT_LIMITS.memory_mb, MAX_LIMITS.memory_mb),
            cpu_pct: one("cpu_pct", DEFAULT_LIMITS.cpu_pct, MAX_LIMITS.cpu_pct),
            temp_mb: one("temp_mb", DEFAULT_LIMITS.temp_mb, MAX_LIMITS.temp_mb),
        }
    }

    /// The trust card's line about them.
    pub fn words(&self) -> String {
        format!(
            "If it uses more than {} MB of memory, more than {}% of a core for a minute or more than {} MB in its temp folder, it is stopped and started again, at most {} times.",
            self.memory_mb,
            self.cpu_pct,
            self.temp_mb,
            super::supervise::MAX_RESTARTS
        )
    }
}

fn unknown_keys(what: &str, object: &Map<String, Value>, known: &[&str], out: &mut Vec<String>) {
    for key in object.keys() {
        if !known.contains(&key.as_str()) {
            out.push(format!(
                "{what}.{key}: not something this host knows ({})",
                known.join(", ")
            ));
        }
    }
}

/// The strings of the list at `key` (missing: none; anything else: a problem).
fn strings(object: &Map<String, Value>, key: &str, out: &mut Vec<String>) -> Vec<String> {
    match object.get(key) {
        None => Vec::new(),
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(|item| {
                let text = item.as_str();
                if text.is_none() {
                    out.push(format!("permissions.{key}: each entry is a string"));
                }
                text.map(str::to_string)
            })
            .collect(),
        Some(_) => {
            out.push(format!("permissions.{key}: a list of strings"));
            Vec::new()
        }
    }
}
