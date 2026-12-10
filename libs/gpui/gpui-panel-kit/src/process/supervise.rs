//! Supervision of a process panel's program (std), after samo's host (https://github.com/KJ-AIML/samo
//! at commit 55c1c0d55b, MIT), with this kit's numbers, hardened:
//!
//! - **what is supervised**: every process the program started, found by its *responsible* pid (macOS gives each
//!   process the pid of the one responsible for it; the program is made responsible for itself at its spawn, and every
//!   descendant inherits that), so a child in a process group or a session of its own (`setpgid`, `setsid`) is still
//!   counted, and killed: when the program exits, at a stop, at a limit and at the host's quit;
//! - **memory**: the physical footprint (`ri_phys_footprint`, what Activity Monitor shows, compressed memory included)
//!   of the whole set, every [`TICK`];
//! - **CPU**: every process's own time kept as it was last seen (so a worker that exits takes nothing with it) plus the
//!   time of the children each live process reaped, sampled every [`CPU_EVERY`] and averaged over [`CPU_WINDOW`]
//!   samples;
//! - **processes**: no more than the manifest's `permissions.processes` beside the program;
//! - **the temp folder**: no more than `limits.temp_mb`, measured every [`DISK_EVERY`] ticks;
//!
//! a program over any limit is stopped ([`Breach`]), rests, and starts again at most [`MAX_RESTARTS`] times
//! ([`Restarts`]); and the host's window wakes for its messages at most [`MAX_WAKES_PER_SECOND`] times a second
//! ([`WakeGate`]).

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use super::permissions::Limits;
use super::spawn::Child;

/// How often the program's memory and processes are read.
pub const TICK: Duration = Duration::from_secs(1);
/// How often its CPU is sampled, and how many samples the average holds (a minute).
pub const CPU_EVERY: Duration = Duration::from_secs(10);
pub const CPU_WINDOW: usize = 6;
/// Every how many ticks the temp folder is measured.
pub const DISK_EVERY: u32 = 2;
/// The most files and folders a temp folder may hold (more count as over its limit, whatever their size).
pub const MAX_TEMP_ENTRIES: u64 = 20_000;
/// The most restarts after a crash or a limit, until one of its pages is opened anew.
pub const MAX_RESTARTS: u32 = 3;
/// The first rest before a restart; each next one is twice the last.
pub const FIRST_REST: Duration = Duration::from_secs(2);
/// The most times a second a program's messages wake the host's window.
pub const MAX_WAKES_PER_SECOND: u32 = 4;

/// What a program and everything it started use now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Usage {
    /// CPU time so far, user and system, nanoseconds ([`CpuLedger`]: never decreasing).
    pub cpu_ns: u64,
    /// Physical footprint, bytes.
    pub footprint_bytes: u64,
    /// Live processes, the program included.
    pub processes: u32,
}

/// A limit a program went over (it is stopped for it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Breach {
    Memory { used_mb: u64, limit_mb: u32 },
    Cpu { used_pct: u32, limit_pct: u32 },
    Processes { running: u32, limit: u32 },
    TempFolder { used_mb: u64, limit_mb: u32 },
}

impl Breach {
    /// The notice a page shows: what it used, against what.
    pub fn words(&self, name: &str) -> String {
        match self {
            Breach::Memory { used_mb, limit_mb } => format!(
                "{name} was stopped: it used {used_mb} MB of memory, over its {limit_mb} MB."
            ),
            Breach::Cpu {
                used_pct,
                limit_pct,
            } => format!(
                "{name} was stopped: it used {used_pct}% of a core for a minute, over its {limit_pct}%."
            ),
            Breach::Processes { running, limit } => format!(
                "{name} was stopped: it ran {running} processes of its own, over its {limit}."
            ),
            Breach::TempFolder { used_mb, limit_mb } => format!(
                "{name} was stopped: its temp folder held {used_mb} MB, over its {limit_mb} MB."
            ),
        }
    }
}

/// Reads a program's usage and says when it goes over its limits.
#[derive(Debug)]
pub struct UsageMeter {
    limits: Limits,
    processes: u32,
    samples: VecDeque<f64>,
    last_cpu: Option<(Instant, u64)>,
}

impl UsageMeter {
    /// A meter for `limits`, and `processes` the program may run beside itself.
    pub fn new(limits: Limits, processes: u32) -> UsageMeter {
        UsageMeter {
            limits,
            processes,
            samples: VecDeque::with_capacity(CPU_WINDOW),
            last_cpu: None,
        }
    }

    /// One reading at `now`: memory and processes are checked each time, CPU once [`CPU_EVERY`] has passed since
    /// its last sample.
    pub fn feed(&mut self, now: Instant, usage: Usage) -> Option<Breach> {
        let used_mb = usage.footprint_bytes / (1 << 20);
        if used_mb > u64::from(self.limits.memory_mb) {
            return Some(Breach::Memory {
                used_mb,
                limit_mb: self.limits.memory_mb,
            });
        }
        let besides = usage.processes.saturating_sub(1);
        if besides > self.processes {
            return Some(Breach::Processes {
                running: besides,
                limit: self.processes,
            });
        }
        match self.last_cpu {
            None => self.last_cpu = Some((now, usage.cpu_ns)),
            Some((at, cpu)) if now.duration_since(at) >= CPU_EVERY => {
                let wall = now.duration_since(at).as_nanos() as f64;
                let pct = usage.cpu_ns.saturating_sub(cpu) as f64 / wall * 100.0;
                if self.samples.len() == CPU_WINDOW {
                    self.samples.pop_front();
                }
                self.samples.push_back(pct);
                self.last_cpu = Some((now, usage.cpu_ns));
                if self.samples.len() == CPU_WINDOW {
                    let average = self.samples.iter().sum::<f64>() / CPU_WINDOW as f64;
                    if average > f64::from(self.limits.cpu_pct) {
                        return Some(Breach::Cpu {
                            used_pct: average.round() as u32,
                            limit_pct: self.limits.cpu_pct,
                        });
                    }
                }
            }
            Some(_) => {}
        }
        None
    }
}

/// One process of a program's set, as one reading saw it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sample {
    pub pid: i32,
    /// It exited and its parent has not reaped it: counted for CPU, never for memory, processes or a kill.
    pub zombie: bool,
    /// When it started (with the pid, its identity: a pid is reused).
    pub start: u64,
    pub ppid: i32,
    /// Its own CPU time so far, nanoseconds.
    pub own_ns: u64,
    /// The CPU time of the children it reaped, nanoseconds.
    pub child_ns: u64,
    pub footprint_bytes: u64,
}

/// The CPU time a set of processes used, kept across their exits: each process's own time as last seen, plus the
/// time of the children each live one reaped, less what a dead process whose parent still lives already gave its
/// parent's reaped time (so a worker is counted once, whether it was seen alive or not). Never decreases.
#[derive(Debug, Default)]
pub struct CpuLedger {
    seen: HashMap<(i32, u64), Seen>,
    total: u64,
}

#[derive(Debug)]
struct Seen {
    own: u64,
    /// The most CPU time of its reaped children ever read.
    child: u64,
    ppid: i32,
    alive: bool,
}

impl CpuLedger {
    /// One reading of the set; the total so far.
    pub fn update(&mut self, samples: &[Sample]) -> u64 {
        for seen in self.seen.values_mut() {
            seen.alive = false;
        }
        let live: HashSet<i32> = samples.iter().map(|s| s.pid).collect();
        for s in samples {
            let seen = self.seen.entry((s.pid, s.start)).or_insert(Seen {
                own: 0,
                child: 0,
                ppid: s.ppid,
                alive: true,
            });
            seen.own = seen.own.max(s.own_ns);
            seen.child = seen.child.max(s.child_ns);
            seen.ppid = s.ppid;
            seen.alive = true;
        }
        // A process counts its own time; a live one also the larger of what it reaped and what its dead children
        // (theirs, own and reaped) add up to; a dead one whose parent is gone, its own and what it reaped
        // (a parent that never reaps, a zombie or a double fork hides nothing, and nothing counts twice).
        let mut dead_children: HashMap<i32, u64> = HashMap::new();
        for seen in self.seen.values() {
            if !seen.alive && live.contains(&seen.ppid) {
                *dead_children.entry(seen.ppid).or_default() += seen.own.saturating_add(seen.child);
            }
        }
        let mut total = 0u64;
        for (&(pid, _), seen) in &self.seen {
            total = total.saturating_add(if seen.alive {
                seen.own.saturating_add(
                    seen.child
                        .max(dead_children.get(&pid).copied().unwrap_or(0)),
                )
            } else if live.contains(&seen.ppid) {
                0
            } else {
                seen.own.saturating_add(seen.child)
            });
        }
        self.total = self.total.max(total);
        self.total
    }
}

/// How many restarts are left: each rests twice as long as the one before.
#[derive(Debug, Default)]
pub struct Restarts {
    done: u32,
}

impl Restarts {
    /// The rest before the next restart, or none when [`MAX_RESTARTS`] were made.
    pub fn next_rest(&mut self) -> Option<Duration> {
        if self.done >= MAX_RESTARTS {
            return None;
        }
        let rest = FIRST_REST * 2u32.pow(self.done);
        self.done += 1;
        Some(rest)
    }

    /// How many were made.
    pub fn done(&self) -> u32 {
        self.done
    }

    /// One of its pages was opened anew: the count starts over.
    pub fn reset(&mut self) {
        self.done = 0;
    }
}

/// Spaces a program's wakes of the host's window at least `1 / MAX_WAKES_PER_SECOND` apart.
#[derive(Debug, Default)]
pub struct WakeGate {
    last: Option<Instant>,
}

impl WakeGate {
    /// The window woke for this program at `now`.
    pub fn woke(&mut self, now: Instant) {
        self.last = Some(now);
    }

    /// How long to wait at `now` before the next wake.
    pub fn wait(&self, now: Instant) -> Duration {
        let spacing = Duration::from_secs(1) / MAX_WAKES_PER_SECOND;
        self.last.map_or(Duration::ZERO, |last| {
            (last + spacing).saturating_duration_since(now)
        })
    }
}

/// Whether a program that ended (`success`, `over_limit`) while its page is open rests and starts again: after a crash
/// or a limit. Nothing the program wrote decides it (review: its stderr once could).
pub fn restarts_after(success: bool, over_limit: bool) -> bool {
    !success || over_limit
}

/// The process responsible for `pid` (the program a panel started, for each of its descendants), if any.
pub fn responsible_for(pid: i32) -> Option<i32> {
    let f = responsible_fn()?;
    // SAFETY: the lookup takes a pid and returns one; an unknown pid gives -1.
    let r = unsafe { f(pid) };
    (r > 0).then_some(r)
}

/// Whether this system can supervise a panel: it must make the program responsible for itself and tell which process
/// is responsible for which (macOS 10.14 and later). Elsewhere nothing starts.
pub fn can_supervise() -> bool {
    responsible_fn().is_some()
}

type ResponsibleFor = unsafe extern "C" fn(libc::pid_t) -> libc::pid_t;

/// libSystem's `responsibility_get_pid_responsible_for_pid` (not in the public headers), looked up once.
fn responsible_fn() -> Option<ResponsibleFor> {
    static FOUND: std::sync::OnceLock<Option<ResponsibleFor>> = std::sync::OnceLock::new();
    *FOUND.get_or_init(|| {
        if !cfg!(target_os = "macos") {
            return None;
        }
        // SAFETY: dlsym with RTLD_DEFAULT and a NUL-terminated name only looks the symbol up.
        let symbol = unsafe {
            libc::dlsym(
                libc::RTLD_DEFAULT,
                c"responsibility_get_pid_responsible_for_pid".as_ptr(),
            )
        };
        // SAFETY: when present the symbol is that function, taking and returning a pid.
        (!symbol.is_null())
            .then(|| unsafe { std::mem::transmute::<*mut libc::c_void, ResponsibleFor>(symbol) })
    })
}

#[cfg(target_os = "macos")]
mod mac {
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    pub struct RusageV2 {
        pub _uuid: [u8; 16],
        pub user_time: u64,
        pub system_time: u64,
        pub _wakeups: [u64; 2],
        pub _pageins: u64,
        pub _wired_size: u64,
        pub _resident_size: u64,
        pub phys_footprint: u64,
        pub proc_start_abstime: u64,
        pub _proc_exit_abstime: u64,
        pub child_user_time: u64,
        pub child_system_time: u64,
        pub _child_rest: [u64; 4],
        pub _diskio: [u64; 2],
    }

    /// `struct proc_bsdshortinfo` (libproc.h).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    pub struct ShortInfo {
        pub _pid: u32,
        pub ppid: u32,
        pub _pgid: u32,
        pub status: u32,
        pub _comm: [u8; 16],
        pub _rest: [u32; 8],
    }

    #[repr(C)]
    #[derive(Default)]
    pub struct Timebase {
        pub numer: u32,
        pub denom: u32,
    }

    pub const RUSAGE_INFO_V2: libc::c_int = 2;
    pub const PROC_PIDT_SHORTBSDINFO: libc::c_int = 13;
    pub const PROC_UID_ONLY: u32 = 4;
    pub const SZOMB: u32 = 5;

    unsafe extern "C" {
        pub fn proc_listpids(
            kind: u32,
            info: u32,
            buffer: *mut libc::c_void,
            size: libc::c_int,
        ) -> libc::c_int;
        pub fn proc_pidinfo(
            pid: libc::c_int,
            flavor: libc::c_int,
            arg: u64,
            buffer: *mut libc::c_void,
            size: libc::c_int,
        ) -> libc::c_int;
        pub fn proc_pid_rusage(
            pid: libc::c_int,
            flavor: libc::c_int,
            buffer: *mut libc::c_void,
        ) -> libc::c_int;
        pub fn mach_timebase_info(info: *mut Timebase) -> libc::c_int;
        pub fn sandbox_check(
            pid: libc::pid_t,
            operation: *const libc::c_char,
            filter: libc::c_int,
            ...
        ) -> libc::c_int;
    }
}

/// This user's pids (the buffer grown until the list fits).
#[cfg(target_os = "macos")]
fn user_pids() -> Vec<libc::pid_t> {
    // SAFETY: getuid takes nothing and cannot fail.
    let uid = unsafe { libc::getuid() };
    let width = std::mem::size_of::<libc::pid_t>();
    // SAFETY: a null buffer of size 0 only asks how many bytes the list needs.
    let needed = unsafe { mac::proc_listpids(mac::PROC_UID_ONLY, uid, std::ptr::null_mut(), 0) };
    let mut room = usize::try_from(needed).unwrap_or(0) / width + 64;
    loop {
        let mut pids: Vec<libc::pid_t> = vec![0; room];
        let Ok(size) = libc::c_int::try_from(room * width) else {
            return Vec::new();
        };
        // SAFETY: pids is a buffer of `size` bytes for proc_listpids to fill; it returns the bytes it wrote.
        let bytes =
            unsafe { mac::proc_listpids(mac::PROC_UID_ONLY, uid, pids.as_mut_ptr().cast(), size) };
        let n = usize::try_from(bytes).unwrap_or(0) / width;
        if n < room {
            pids.truncate(n);
            pids.retain(|&p| p > 0);
            return pids;
        }
        room *= 2;
    }
}

#[cfg(target_os = "macos")]
fn short_info(pid: i32) -> Option<mac::ShortInfo> {
    let mut info = mac::ShortInfo::default();
    let want = libc::c_int::try_from(std::mem::size_of::<mac::ShortInfo>()).ok()?;
    // SAFETY: info is a ShortInfo of `want` bytes, PROC_PIDT_SHORTBSDINFO's layout.
    let got = unsafe {
        mac::proc_pidinfo(
            pid,
            mac::PROC_PIDT_SHORTBSDINFO,
            0,
            (&raw mut info).cast(),
            want,
        )
    };
    if got == want {
        return Some(info);
    }
    zombie_info(pid)
}

/// A zombie's parent and state: proc_pidinfo answers nothing for one, the kernel's process table does (measured on
/// macOS 26: a zombie child is listed, proc_pid_rusage reads it, proc_pidinfo fails).
#[cfg(target_os = "macos")]
fn zombie_info(pid: i32) -> Option<mac::ShortInfo> {
    // struct kinfo_proc (648 bytes on arm64 and x86_64): kp_proc.p_stat at 36, kp_proc.p_pid at 40,
    // kp_eproc.e_ppid at 560. The libc crate has no kinfo_proc; the pid read back checks the layout.
    const SIZE: usize = 648;
    let mut mib = [libc::CTL_KERN, libc::KERN_PROC, libc::KERN_PROC_PID, pid];
    let mut buf = [0u64; SIZE / 8];
    let mut size = SIZE;
    // SAFETY: mib names one process; buf is SIZE bytes, 8-aligned, for sysctl to fill.
    let r = unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            4,
            buf.as_mut_ptr().cast(),
            &raw mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    if r != 0 || size != SIZE {
        return None;
    }
    let bytes: Vec<u8> = buf.iter().flat_map(|w| w.to_ne_bytes()).collect();
    let int_at =
        |at: usize| i32::from_ne_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
    let status = u32::from(bytes[36]);
    (int_at(40) == pid && status == mac::SZOMB).then(|| mac::ShortInfo {
        ppid: u32::try_from(int_at(560)).unwrap_or(0),
        status,
        ..mac::ShortInfo::default()
    })
}

#[cfg(target_os = "macos")]
fn rusage(pid: i32) -> Option<mac::RusageV2> {
    let mut ri = mac::RusageV2::default();
    // SAFETY: ri is a RusageV2, RUSAGE_INFO_V2's layout, for proc_pid_rusage to fill.
    let r = unsafe { mac::proc_pid_rusage(pid, mac::RUSAGE_INFO_V2, (&raw mut ri).cast()) };
    (r == 0).then_some(ri)
}

/// Whether `pid` runs in a sandbox (any).
#[cfg(target_os = "macos")]
fn sandboxed(pid: i32) -> bool {
    // SAFETY: with no operation and no filter, sandbox_check only says whether the process is sandboxed.
    unsafe { mac::sandbox_check(pid, std::ptr::null(), 0) == 1 }
}

/// Nanoseconds per mach tick, as a fraction (the task times are ticks: nanoseconds on Intel, not on Apple silicon).
#[cfg(target_os = "macos")]
fn timebase() -> (u64, u64) {
    let mut tb = mac::Timebase::default();
    // SAFETY: tb is a valid struct for mach_timebase_info to fill.
    unsafe { mac::mach_timebase_info(&raw mut tb) };
    (u64::from(tb.numer.max(1)), u64::from(tb.denom.max(1)))
}

/// Everything one start of a program started, however it detached, and nothing else (when in doubt, leave a
/// process alone). A process is a member only with a proof: it is the program (its pid with its start time, while
/// unreaped); the program is responsible for it (macOS's responsibility, only while the program is unreaped, so a
/// reused pid proves nothing); it was a member at an earlier reading (pid with start time); its parent is a member; or,
/// adopted by launchd, its sandbox grants this run's canary path (`sandbox_check`) and denies a control path it was
/// never granted. A process without a proof is left alone, so an orphan of another program, another host's panel or a
/// permissive sandbox is never touched. (Measured on two Macs, an M3 and an M2 Max: an unprivileged host's
/// `sandbox_check` of another process's deny-default profile denies every path, the canary too, so on those Macs an
/// orphan that left before a reading saw it is left alone.)
#[derive(Debug)]
pub struct Members {
    leader: i32,
    leader_start: u64,
    reaped: Arc<std::sync::atomic::AtomicBool>,
    reap_lock: Arc<Mutex<()>>,
    /// This run's canary path (granted to its sandbox's metadata reads) and a control path never granted.
    canary: Option<(std::ffi::CString, std::ffi::CString)>,
    known: HashSet<(i32, u64)>,
}

/// The canary folder: a run's canary is `<this>/<128-bit random>`, its control `<this>/control-<another>`. Neither
/// exists; only the profile names the first.
pub const CANARY_ROOT: &str = "/private/var/empty/vulpine-run";

/// A fresh canary path and control path for one run (16 random bytes each, from the system's generator).
pub fn canary_paths() -> std::io::Result<(PathBuf, PathBuf)> {
    use std::io::Read as _;
    let mut bytes = [0u8; 32];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    let hex = |b: &[u8]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
    Ok((
        Path::new(CANARY_ROOT).join(hex(&bytes[..16])),
        Path::new(CANARY_ROOT).join(format!("control-{}", hex(&bytes[16..]))),
    ))
}

/// Whether `pid`'s sandbox proves it is this run's: it grants the canary's metadata and denies the control's.
#[cfg(target_os = "macos")]
fn proves(pid: i32, canary: &(std::ffi::CString, std::ffi::CString)) -> bool {
    const SANDBOX_FILTER_PATH: libc::c_int = 1;
    const SANDBOX_CHECK_NO_REPORT: libc::c_int = 0x4000_0000;
    let check = |path: &std::ffi::CStr| {
        // SAFETY: the operation and the path are NUL-terminated strings that outlive the call.
        unsafe {
            mac::sandbox_check(
                pid,
                c"file-read-metadata".as_ptr(),
                SANDBOX_FILTER_PATH | SANDBOX_CHECK_NO_REPORT,
                path.as_ptr(),
            )
        }
    };
    check(&canary.0) == 0 && check(&canary.1) == 1
}

impl Members {
    /// The members of the program `leader` (just started; `reaped` and `reap_lock` are its reader's), whose sandbox
    /// grants `canary` (path, control).
    pub(crate) fn new(
        leader: i32,
        reaped: Arc<std::sync::atomic::AtomicBool>,
        reap_lock: Arc<Mutex<()>>,
        canary: Option<(PathBuf, PathBuf)>,
    ) -> Members {
        use std::os::unix::ffi::OsStrExt as _;
        #[cfg(target_os = "macos")]
        let leader_start = rusage(leader).map_or(0, |r| r.proc_start_abstime);
        #[cfg(not(target_os = "macos"))]
        let leader_start = 0;
        let c = |p: &Path| std::ffi::CString::new(p.as_os_str().as_bytes()).ok();
        let canary = canary.and_then(|(run, control)| Some((c(&run)?, c(&control)?)));
        Members {
            leader,
            leader_start,
            reaped,
            reap_lock,
            canary,
            known: HashSet::new(),
        }
    }

    /// The members now (zombies included: see `Sample::zombie`), learning each.
    #[cfg(target_os = "macos")]
    fn scan(&mut self) -> Vec<(i32, u64, mac::ShortInfo, Option<mac::RusageV2>)> {
        let found = responsible_fn();
        // SAFETY: the lookup takes a pid and returns one; an unknown pid gives -1.
        let lookup = found.map(|f| move |pid: i32| unsafe { f(pid) });
        self.scan_with(lookup.as_ref().map(|f| f as &dyn Fn(i32) -> i32))
    }

    /// [`Members::scan`] with `responsible` as macOS's responsibility lookup (a test gives a fake one).
    #[cfg(target_os = "macos")]
    pub(crate) fn scan_with(
        &mut self,
        responsible: Option<&dyn Fn(i32) -> i32>,
    ) -> Vec<(i32, u64, mac::ShortInfo, Option<mac::RusageV2>)> {
        struct Proc {
            info: mac::ShortInfo,
            usage: Option<mac::RusageV2>,
            start: u64,
        }
        let procs: HashMap<i32, Proc> = user_pids()
            .into_iter()
            .filter_map(|pid| {
                let info = short_info(pid)?;
                let usage = rusage(pid);
                let start = usage.as_ref().map_or(0, |u| u.proc_start_abstime);
                Some((pid, Proc { info, usage, start }))
            })
            .collect();
        let unreaped = !self.reaped.load(Ordering::Acquire);
        let responsible = responsible.filter(|_| unreaped);
        let mut members: HashSet<i32> = HashSet::new();
        for (&pid, p) in &procs {
            let program = unreaped && pid == self.leader && p.start == self.leader_start;
            // A responsibility pid can be stale (a daemon whose app exited, the pid reused), so it proves
            // only an orphan adopted by launchd, started after the program, and sandboxed.
            let answers = responsible.is_some_and(|f| f(pid) == self.leader)
                && p.info.ppid == 1
                && p.start >= self.leader_start
                && sandboxed(pid);
            let known = self.known.contains(&(pid, p.start));
            let proven_orphan = p.info.ppid == 1
                && p.start >= self.leader_start
                && self.canary.as_ref().is_some_and(|c| proves(pid, c));
            if program || answers || known || proven_orphan {
                members.insert(pid);
            }
        }
        // A proven member's children, and theirs.
        loop {
            let before = members.len();
            for (&pid, p) in &procs {
                if !members.contains(&pid)
                    && procs.get(&(p.info.ppid as i32)).is_some_and(|parent| {
                        members.contains(&(p.info.ppid as i32)) && parent.start <= p.start
                    })
                {
                    members.insert(pid);
                }
            }
            if members.len() == before {
                break;
            }
        }
        let mut out = Vec::new();
        for pid in members {
            if let Some(p) = procs.get(&pid) {
                self.known.insert((pid, p.start));
                // Zombies too: their CPU is read (no one has reaped it yet); the caller leaves them out of the rest.
                out.push((pid, p.start, p.info, p.usage));
            }
        }
        out
    }

    /// The live members now, each with its start time.
    pub fn pids(&mut self) -> Vec<(i32, u64)> {
        #[cfg(target_os = "macos")]
        return self
            .scan()
            .into_iter()
            .filter(|(_, _, info, _)| info.status != mac::SZOMB)
            .map(|(pid, start, _, _)| (pid, start))
            .collect();
        #[cfg(not(target_os = "macos"))]
        return Vec::new();
    }
}

/// One reading of everything a program started.
#[cfg(target_os = "macos")]
pub fn census(members: &Mutex<Members>) -> Vec<Sample> {
    let (numer, denom) = timebase();
    let ns = |ticks: u64| ticks.saturating_mul(numer) / denom;
    let Ok(mut members) = members.lock() else {
        return Vec::new();
    };
    members
        .scan()
        .into_iter()
        .filter_map(|(pid, _, info, usage)| {
            let ri = usage?;
            Some(Sample {
                pid,
                zombie: info.status == mac::SZOMB,
                start: ri.proc_start_abstime,
                ppid: info.ppid as i32,
                own_ns: ns(ri.user_time.saturating_add(ri.system_time)),
                child_ns: ns(ri.child_user_time.saturating_add(ri.child_system_time)),
                footprint_bytes: ri.phys_footprint,
            })
        })
        .collect()
}

#[cfg(not(target_os = "macos"))]
pub fn census(_members: &Mutex<Members>) -> Vec<Sample> {
    Vec::new()
}

/// Kills every member, again until none is left (a forking program races the first pass); at most half a second. Each
/// pass holds the program's reap lock (its pid cannot be reaped and reused meanwhile) and kills a member only while its
/// pid still names the process it was (its start time), so nothing else is ever hit.
pub fn kill_members(members: &Mutex<Members>) {
    for _ in 0..20 {
        let Ok(mut m) = members.lock() else {
            return;
        };
        let lock = m.reap_lock.clone();
        let Ok(_held) = lock.lock() else {
            return;
        };
        let set = m.pids();
        drop(m);
        if set.is_empty() {
            return;
        }
        for (pid, start) in set {
            #[cfg(target_os = "macos")]
            if rusage(pid).map_or(0, |r| r.proc_start_abstime) != start {
                continue;
            }
            #[cfg(not(target_os = "macos"))]
            let _ = start;
            // SAFETY: kill takes two integers; the pid is a member's, its start time just checked.
            unsafe { libc::kill(pid, libc::SIGKILL) };
        }
        drop(_held);
        thread::sleep(Duration::from_millis(25));
    }
}

/// The least room left above a panel's own ask in its `RLIMIT_NPROC` for this user's other programs starting while it
/// runs (macOS counts the limit per user; the supervisor's count, every second, is the panel's own): this, or a quarter
/// of the user's processes, whichever is more.
pub const RLIMIT_HEADROOM: u64 = 256;

/// The process limit (`RLIMIT_NPROC`) a program starts under: macOS counts it per user, so it is this user's
/// processes now, the program, and the `processes` it may run, within the host's own hard limit. Another program of the
/// user starting meanwhile shrinks the panel's room (it fails closed); the supervisor's count is the panel's own.
pub fn process_limit(processes: u32) -> Result<u64, String> {
    let mut limit = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // SAFETY: limit is a valid rlimit for getrlimit to fill.
    if unsafe { libc::getrlimit(libc::RLIMIT_NPROC, &raw mut limit) } != 0 {
        return Err("the process limit could not be read".into());
    }
    let mine = user_processes().ok_or("this user's processes could not be counted")?;
    let room = RLIMIT_HEADROOM.max(mine / 4);
    Ok((mine + 1 + u64::from(processes) + room).min(limit.rlim_max))
}

/// How many processes this user runs now.
#[cfg(target_os = "macos")]
fn user_processes() -> Option<u64> {
    // SAFETY: getuid takes nothing and cannot fail.
    let uid = unsafe { libc::getuid() };
    let width = std::mem::size_of::<libc::pid_t>();
    // SAFETY: a null buffer of size 0 only asks how many bytes the list needs.
    let mut room = usize::try_from(unsafe {
        mac::proc_listpids(mac::PROC_UID_ONLY, uid, std::ptr::null_mut(), 0)
    })
    .ok()?
        / width
        + 64;
    loop {
        let mut pids: Vec<libc::pid_t> = vec![0; room];
        let size = libc::c_int::try_from(room * width).ok()?;
        // SAFETY: pids is a buffer of `size` bytes for proc_listpids to fill; it returns the bytes it wrote.
        let bytes = usize::try_from(unsafe {
            mac::proc_listpids(mac::PROC_UID_ONLY, uid, pids.as_mut_ptr().cast(), size)
        })
        .ok()?;
        let n = bytes / width;
        if n < room {
            return Some(pids[..n].iter().filter(|&&p| p > 0).count() as u64);
        }
        room *= 2;
    }
}

#[cfg(not(target_os = "macos"))]
fn user_processes() -> Option<u64> {
    None
}

/// The bytes `dir` holds on disk (not following links), up to a little over `cap`: past it, or past
/// [`MAX_TEMP_ENTRIES`] entries, the count stops (the folder is over its limit either way). A folder or an entry that
/// cannot be read counts as over the limit (a size that cannot be read is no size).
pub fn folder_bytes(dir: &Path, cap: u64) -> u64 {
    use std::os::unix::fs::MetadataExt as _;
    let mut total = 0u64;
    let mut entries = 0u64;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(folder) = stack.pop() {
        // A file or folder deleted while it is measured is no size; any other error is over.
        let gone = |e: &std::io::Error| e.kind() == std::io::ErrorKind::NotFound;
        let list = match std::fs::read_dir(&folder) {
            Ok(list) => list,
            Err(e) if gone(&e) => continue,
            Err(_) => return u64::MAX,
        };
        for entry in list {
            let entry = match entry {
                Ok(entry) => entry,
                Err(e) if gone(&e) => continue,
                Err(_) => return u64::MAX,
            };
            entries += 1;
            if entries > MAX_TEMP_ENTRIES {
                return u64::MAX;
            }
            let meta = match std::fs::symlink_metadata(entry.path()) {
                Ok(meta) => meta,
                Err(e) if gone(&e) => continue,
                Err(_) => return u64::MAX,
            };
            total = total.saturating_add(meta.blocks().saturating_mul(512));
            if total > cap {
                return total;
            }
            if meta.is_dir() {
                stack.push(entry.path());
            }
        }
    }
    total
}

/// What the watcher holds a program to.
pub(crate) struct Watch {
    pub limits: Limits,
    pub processes: u32,
    pub temp: std::path::PathBuf,
}

/// Watches everything `child` is responsible for on a thread of its own until the program is reaped: over a limit,
/// the breach is kept in `breach` (the reader says it before the exit) and the whole set is killed.
pub(crate) fn watch(
    child: Child,
    watch: Watch,
    breach: Arc<Mutex<Option<Breach>>>,
) -> std::io::Result<()> {
    let Some(members) = child.members.clone() else {
        return Err(std::io::Error::other(
            "a program with no member set cannot be supervised",
        ));
    };
    thread::Builder::new()
        .name("panel-kit-process-watch".into())
        .spawn(move || {
            let mut meter = UsageMeter::new(watch.limits, watch.processes);
            let mut ledger = CpuLedger::default();
            let temp_cap = u64::from(watch.limits.temp_mb) << 20;
            let mut tick = 0u32;
            while !child.reaped.load(Ordering::Acquire) {
                let samples = census(&members);
                let usage = Usage {
                    cpu_ns: ledger.update(&samples),
                    // Zombies count for CPU only.
                    footprint_bytes: samples
                        .iter()
                        .filter(|s| !s.zombie)
                        .map(|s| s.footprint_bytes)
                        .sum(),
                    processes: u32::try_from(samples.iter().filter(|s| !s.zombie).count())
                        .unwrap_or(u32::MAX),
                };
                let mut over = if samples.is_empty() {
                    None
                } else {
                    meter.feed(Instant::now(), usage)
                };
                tick += 1;
                if over.is_none() && tick.is_multiple_of(DISK_EVERY) {
                    let used = folder_bytes(&watch.temp, temp_cap);
                    if used > temp_cap {
                        over = Some(Breach::TempFolder {
                            used_mb: used.min(u64::MAX >> 1) >> 20,
                            limit_mb: watch.limits.temp_mb,
                        });
                    }
                }
                if let Some(over) = over {
                    if let Ok(mut slot) = breach.lock() {
                        *slot = Some(over);
                    }
                    child.kill_all();
                    return;
                }
                thread::sleep(TICK);
            }
        })
        .map(|_| ())
}

#[cfg(test)]
#[path = "supervise_tests.rs"]
mod tests;
