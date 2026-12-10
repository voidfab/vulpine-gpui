//! The program (std): started lazily ([`super::spawn`]: its own process group, a cleared environment, its privacy
//! responsibility disclaimed on macOS), read and written on threads of their own so a full pipe never blocks the UI,
//! stopped by closing its stdin (the signal to exit) with its group killed after a grace. After pi-gpui's
//! `jsonl.rs`: stdout is split strictly on LF, a line that is not a message is kept as [`Event::Malformed`], the
//! reader blocks when the host falls behind (a bounded channel: the program slows down instead of the host buffering
//! without limit), and the last lines of stderr ride the exit.
//!
//! Memory is bounded: a stdout line over [`MAX_LINE_BYTES`] is dropped in buffer-sized chunks, a message that is not a
//! frame is dropped over [`MAX_MESSAGE_BYTES`] before it is parsed, a stderr line is cut at [`MAX_STDERR_LINE`], and a
//! frame never waits in the queue: the reader decodes it (at most twice its view's declared size each side) into the
//! view's one mailbox slot, replacing an untaken one, and the host takes the latest.
//!
//! Every start is sandboxed ([`super::sandbox`]: its folder, a temp folder of its own, nothing of the home folder, no
//! network or other program unless granted) and supervised ([`super::supervise`]: over its memory or CPU limit its
//! group is killed and [`Event::Limit`] comes before its exit). There is no unsandboxed start.

use std::collections::{HashMap, VecDeque};
use std::ffi::OsString;
use std::io::{BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use super::permissions::{Limits, Permissions};
use super::sandbox;
use super::spawn::{allowed_env, read_line_capped, spawn, Child, Spawned};
use super::supervise::{self, Breach};
use super::wire::{decode_frame, Out, Picture};
use super::ProcessManifest;

/// The reader's queue toward the host: when it is full the reader waits, so the program's pipe fills and it slows.
pub const EVENT_QUEUE: usize = 1024;
/// The stderr lines kept for the exit's notice, and the most bytes of each.
pub const STDERR_TAIL: usize = 40;
pub const MAX_STDERR_LINE: usize = 4096;
/// How long a program has to exit after its stdin closes before its process group is killed.
pub const SHUTDOWN_GRACE: Duration = Duration::from_secs(3);
/// The longest line read from stdout (a bigger one is dropped as malformed: a frame is at most 16 MiB of base64).
pub const MAX_LINE_BYTES: usize = (16 << 20) + 4096;
/// The longest message that is not a frame (a bigger one is dropped before its parse).
pub const MAX_MESSAGE_BYTES: usize = 64 << 10;

/// What the reader threads deliver to the host.
#[derive(Debug)]
pub enum Event {
    Out(Out),
    /// A frame for view `view_id` waits in its mailbox ([`ProcessHandle::take_frame`]).
    Frame {
        view_id: String,
    },
    /// A stdout line that is not a message, kept for the log (its first 120 bytes).
    Malformed(String),
    /// The program went over a limit and its group was killed (its [`Event::Exited`] follows).
    Limit(Breach),
    /// The program ended: how, and the last lines of its stderr.
    Exited {
        success: bool,
        code: Option<i32>,
        stderr_tail: String,
    },
}

/// The latest decoded frame of each view, not yet taken by the host.
type Mailbox = Arc<Mutex<HashMap<String, Result<Picture, String>>>>;

/// A panel's program, not started until [`ProcessHandle::start`] (the host calls it on the first open).
pub struct ProcessHandle {
    id: String,
    dir: PathBuf,
    run: Vec<String>,
    permissions: Permissions,
    limits: Limits,
    /// Each declared view's size in points.
    views: Arc<HashMap<String, (u32, u32)>>,
    running: Option<Running>,
}

struct Running {
    lines: mpsc::Sender<String>,
    child: Child,
    frames: Mailbox,
}

/// A program asked to stop (its stdin closed): [`finish_stopping`] waits for it, then kills its group.
pub struct Stopping {
    child: Child,
}

/// A handle to `manifest`'s program in `dir`; nothing runs yet.
pub fn spawn_lazy(manifest: &ProcessManifest, dir: &Path) -> ProcessHandle {
    ProcessHandle {
        id: manifest.id.clone(),
        dir: dir.to_path_buf(),
        run: manifest.run.clone(),
        permissions: manifest.permissions.clone(),
        limits: manifest.limits,
        views: Arc::new(
            manifest
                .contributes
                .views
                .iter()
                .map(|v| (v.id.clone(), (v.width, v.height)))
                .collect(),
        ),
        running: None,
    }
}

/// A started program in its sandbox: its pipes and the temp folder it was given (removed by whoever sees it exit).
pub(crate) struct Sandboxed {
    pub spawned: Spawned,
    pub temp: PathBuf,
}

/// Starts the program `run` names in `dir` (the real path of process `id`'s folder) in its sandbox, with what
/// `permissions` grants and the host's `env` narrowed ([`sandbox::launch`]). Nothing starts when the sandbox cannot be
/// set up; the temp folder goes with a failed start.
pub(crate) fn start_sandboxed(
    dir: &Path,
    id: &str,
    run: &[String],
    asks: (&Permissions, &Limits),
    env: &[(OsString, OsString)],
) -> Result<Sandboxed, String> {
    if !supervise::can_supervise() {
        return Err(
            "this system cannot tell which processes a panel started, so nothing starts".into(),
        );
    }
    let (name, args) = run.split_first().ok_or("run: no program")?;
    let path_var = env
        .iter()
        .find(|(n, _)| n == "PATH")
        .map(|(_, v)| v.as_os_str());
    let program =
        sandbox::resolve(dir, name, path_var).map_err(|e| format!("could not start {e}"))?;
    if !program.is_file() {
        return Err(format!(
            "could not start {name}: no such program ({})",
            program.display()
        ));
    }
    let temp = sandbox::make_temp(id).map_err(|e| format!("no temp folder for {name}: {e}"))?;
    let started = sandbox::launch(dir, &temp, &program, args, asks, env, "").and_then(|launch| {
        let mut spawned = spawn(&launch.launcher, &launch.args, dir, &launch.env)
            .map_err(|e| format!("could not start {name}: {e}"))?;
        // Everything it starts is followed from now on, however it detaches.
        let child = &spawned.child;
        let members = supervise::Members::new(
            child.pid,
            child.reaped.clone(),
            child.reap_lock.clone(),
            Some(launch.canary),
        );
        spawned.child.members = Some(Arc::new(Mutex::new(members)));
        Ok(spawned)
    });
    match started {
        Ok(spawned) => Ok(Sandboxed { spawned, temp }),
        Err(why) => {
            let _ = std::fs::remove_dir_all(&temp);
            Err(why)
        }
    }
}

impl ProcessHandle {
    /// Whether the program runs (started and not yet seen to exit by the host: see [`ProcessHandle::exited`]).
    pub fn is_running(&self) -> bool {
        self.running.is_some()
    }

    /// The running program's pid, which is also its process group's id.
    pub fn pid(&self) -> Option<i32> {
        self.running.as_ref().map(|r| r.child.pid)
    }

    /// Starts the program with `first` as its first line (the host's `initialize`), with the host's
    /// [`super::ENV_ALLOWED`] environment, and returns its events. A program that already runs is left alone
    /// (`Ok(None)`).
    pub fn start(
        &mut self,
        first: String,
    ) -> Result<Option<async_channel::Receiver<Event>>, String> {
        self.start_with(first, &allowed_env())
    }

    /// [`ProcessHandle::start`] with exactly `env`.
    pub fn start_with(
        &mut self,
        first: String,
        env: &[(OsString, OsString)],
    ) -> Result<Option<async_channel::Receiver<Event>>, String> {
        if self.running.is_some() {
            return Ok(None);
        }
        let dir = self
            .dir
            .canonicalize()
            .map_err(|e| format!("{}: {e}", self.dir.display()))?;
        let Sandboxed { spawned, temp } = start_sandboxed(
            &dir,
            &self.id,
            &self.run,
            (&self.permissions, &self.limits),
            env,
        )?;
        let child = spawned.child.clone();
        let breach: Arc<Mutex<Option<Breach>>> = Arc::default();
        let tail = Arc::new(Mutex::new(VecDeque::new()));
        let (lines, queued) = mpsc::channel::<String>();
        // The first line goes before anything else the host queued.
        let _ = lines.send(first);
        let stdin = spawned.stdin;
        let started = thread::Builder::new()
            .name("panel-kit-process-in".into())
            .spawn(move || write_lines(stdin, queued))
            .and_then(|_| {
                let stderr_tail = tail.clone();
                let stderr = spawned.stderr;
                thread::Builder::new()
                    .name("panel-kit-process-err".into())
                    .spawn(move || collect_stderr(stderr, stderr_tail))
            });
        let frames: Mailbox = Arc::default();
        let (events, received) = async_channel::bounded(EVENT_QUEUE);
        let started = started.and_then(|_| {
            let (reader_child, views, mailbox) =
                (child.clone(), self.views.clone(), frames.clone());
            let stdout = spawned.stdout;
            let ending = Ending {
                temp: temp.clone(),
                breach: breach.clone(),
            };
            thread::Builder::new()
                .name("panel-kit-process-out".into())
                .spawn(move || {
                    read_lines(stdout, events, reader_child, tail, &views, &mailbox, ending)
                })
        });
        let started = started.and_then(|_| {
            let watch = supervise::Watch {
                limits: self.limits,
                processes: self.permissions.processes,
                temp: temp.clone(),
            };
            supervise::watch(child.clone(), watch, breach.clone())
        });
        if let Err(e) = started {
            child.kill_all();
            let _ = std::fs::remove_dir_all(&temp);
            return Err(e.to_string());
        }
        self.running = Some(Running {
            lines,
            child,
            frames,
        });
        Ok(Some(received))
    }

    /// Queues one line for the program (written on its own thread: a full pipe never blocks the caller).
    pub fn send(&self, line: String) -> Result<(), String> {
        self.running
            .as_ref()
            .ok_or_else(|| "the program is not running".to_string())?
            .lines
            .send(line)
            .map_err(|_| "the program takes no more input".to_string())
    }

    /// The latest frame of view `view_id` the reader decoded since the last take.
    pub fn take_frame(&self, view_id: &str) -> Option<Result<Picture, String>> {
        self.running.as_ref()?.frames.lock().ok()?.remove(view_id)
    }

    /// The host saw [`Event::Exited`]: the handle forgets the program (the next [`ProcessHandle::start`] starts it
    /// again).
    pub fn exited(&mut self) {
        self.running = None;
    }

    /// Asks the program to exit (its stdin closes) and returns it to be waited for ([`finish_stopping`]).
    pub fn begin_stop(&mut self) -> Option<Stopping> {
        let Running { lines, child, .. } = self.running.take()?;
        drop(lines);
        Some(Stopping { child })
    }

    /// Asks the program to exit and, on a thread of its own, kills its process group if it has not after
    /// [`SHUTDOWN_GRACE`]. (At the app's quit the host calls [`finish_stopping`] instead, which waits in place: a
    /// thread does not outlive the app.)
    pub fn stop(&mut self) {
        if let Some(stopping) = self.begin_stop() {
            let _ = thread::Builder::new()
                .name("panel-kit-process-stop".into())
                .spawn(move || finish_stopping(vec![stopping], SHUTDOWN_GRACE));
        }
    }
}

impl Drop for ProcessHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Waits up to `grace` for every stopping program to exit, then kills the process group of each still there.
pub fn finish_stopping(all: Vec<Stopping>, grace: Duration) {
    let deadline = Instant::now() + grace;
    while Instant::now() < deadline && all.iter().any(|s| !s.child.reaped.load(Ordering::Acquire)) {
        thread::sleep(Duration::from_millis(25));
    }
    for stopping in &all {
        stopping.child.kill_all();
    }
}

fn write_lines(mut stdin: std::fs::File, lines: mpsc::Receiver<String>) {
    for line in lines {
        let written = stdin
            .write_all(line.as_bytes())
            .and_then(|()| stdin.write_all(b"\n"))
            .and_then(|()| stdin.flush());
        if written.is_err() {
            return;
        }
    }
    // The host let go: returning drops stdin, the program's signal to exit.
}

fn collect_stderr(stderr: impl Read, tail: Arc<Mutex<VecDeque<String>>>) {
    let mut reader = BufReader::new(stderr);
    let mut line = Vec::new();
    while let Ok(Some(_)) = read_line_capped(&mut reader, &mut line, MAX_STDERR_LINE) {
        if let Ok(mut tail) = tail.lock() {
            if tail.len() == STDERR_TAIL {
                tail.pop_front();
            }
            tail.push_back(String::from_utf8_lossy(&line).into_owned());
        }
    }
}

/// What the reader does when the program ends: says a limit it went over, and removes its temp folder.
struct Ending {
    temp: PathBuf,
    breach: Arc<Mutex<Option<Breach>>>,
}

/// Whether a line over [`MAX_MESSAGE_BYTES`] may be a frame (the only message that size): it names the method. review:
/// a line over the cap passes only when it opens as a frame, `{"method":"view.frame"` with any spaces between the
/// tokens; those words anywhere else in it never do (a frame over 64 KiB must name its method first).
fn may_be_frame(line: &[u8]) -> bool {
    let mut rest = line;
    for token in [&b"{"[..], b"\"method\"", b":", b"\"view.frame\""] {
        rest = rest.trim_ascii_start();
        let Some(after) = rest.strip_prefix(token) else {
            return false;
        };
        rest = after;
    }
    true
}

fn read_lines(
    stdout: impl Read,
    events: async_channel::Sender<Event>,
    child: Child,
    tail: Arc<Mutex<VecDeque<String>>>,
    views: &HashMap<String, (u32, u32)>,
    mailbox: &Mailbox,
    ending: Ending,
) {
    let mut reader = BufReader::new(stdout);
    let mut line = Vec::new();
    loop {
        let event = match read_line_capped(&mut reader, &mut line, MAX_LINE_BYTES) {
            Ok(None) | Err(_) => break,
            Ok(Some(true)) => {
                Event::Malformed(format!("a line over {MAX_LINE_BYTES} bytes, dropped"))
            }
            Ok(Some(false)) if line.is_empty() => continue,
            Ok(Some(false)) if line.len() > MAX_MESSAGE_BYTES && !may_be_frame(&line) => {
                Event::Malformed(format!(
                    "a message over {MAX_MESSAGE_BYTES} bytes that is not a frame, dropped"
                ))
            }
            Ok(Some(false)) => match Out::parse_line(&line) {
                // Only a declared view's frame is decoded; any other is dropped here, before its cost.
                Ok(Out::Frame {
                    view_id,
                    mime,
                    data,
                }) => {
                    let Some(&(w, h)) = views.get(&view_id) else {
                        continue;
                    };
                    let picture = decode_frame(mime, &data, w * 2, h * 2);
                    let Ok(mut slots) = mailbox.lock() else {
                        break;
                    };
                    // One slot per view: an untaken frame is replaced, and only an empty slot wakes the host.
                    if slots.insert(view_id.clone(), picture).is_some() {
                        continue;
                    }
                    Event::Frame { view_id }
                }
                Ok(_) if line.len() > MAX_MESSAGE_BYTES => Event::Malformed(format!(
                    "a message over {MAX_MESSAGE_BYTES} bytes that is not a frame, dropped"
                )),
                Ok(out) => Event::Out(out),
                Err(why) => Event::Malformed(format!(
                    "{why}: {}",
                    String::from_utf8_lossy(&line[..line.len().min(120)])
                )),
            },
        };
        // Blocking here is the backpressure: the host is behind, so stop reading.
        if events.send_blocking(event).is_err() {
            return;
        }
    }
    // Reaped without any lock held: a stop kills the group by its id meanwhile. review: everything it started goes with
    // it, while its pid is still held (unreaped) so no reused pid is hit; a child in a group or a session of its own
    // included.
    child.kill_all();
    let (success, code) = child.wait();
    let _ = std::fs::remove_dir_all(&ending.temp);
    let over = ending.breach.lock().ok().and_then(|mut b| b.take());
    if let Some(over) = over {
        let _ = events.send_blocking(Event::Limit(over));
    }
    // Give the stderr thread a moment to drain the last lines.
    thread::sleep(Duration::from_millis(100));
    let stderr_tail = tail
        .lock()
        .map(|t| t.iter().cloned().collect::<Vec<_>>().join("\n"))
        .unwrap_or_default();
    let _ = events.send_blocking(Event::Exited {
        success,
        code,
        stderr_tail,
    });
}

#[cfg(test)]
mod tests {
    use super::may_be_frame;

    /// The 64 KiB cap on a message that is not a frame is passed only by a line that starts as a frame (its
    /// first key the method `view.frame`), never by those words anywhere in it.
    #[test]
    fn only_a_line_that_starts_as_a_frame_may_pass_the_message_cap() {
        assert!(may_be_frame(br#"{"method":"view.frame","params":{}}"#));
        assert!(may_be_frame(
            br#" { "method" : "view.frame" , "params":{}}"#
        ));
        assert!(!may_be_frame(
            br#"{"method":"status.set","params":{"x":"view.frame"}}"#
        ));
        assert!(!may_be_frame(
            br#"{"params":{"data":"AAAA"},"method":"view.frame"}"#
        ));
        assert!(!may_be_frame(br#"{"method":"view.frames"}"#));
    }
}
