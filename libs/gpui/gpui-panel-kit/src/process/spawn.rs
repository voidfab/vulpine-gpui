//! Starting a panel's program (unix, libc's posix_spawn): a process group of its own (so a stop reaches what it
//! started), only the environment names in [`ENV_ALLOWED`] (copied from the host), SIGPIPE back at its default, no
//! descriptor but its three pipes, and on macOS the responsibility for it disclaimed, so the program does not inherit
//! the host app's privacy grants (Local Network, Microphone): macOS asks for the program on its own account. The
//! pid is kept outside any lock; the reader that sees stdout end reaps it, and a stop kills the group by its id.

use std::ffi::{CString, OsString};
use std::fs::File;
use std::io::{self, BufRead};
use std::os::fd::FromRawFd;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// The environment names a program is given, each with the host's value when the host has one. Everything else the
/// host has (tokens, keys, the host's own settings) stays out.
pub const ENV_ALLOWED: [&str; 4] = ["PATH", "HOME", "LANG", "TMPDIR"];

/// The host's values of [`ENV_ALLOWED`].
pub fn allowed_env() -> Vec<(OsString, OsString)> {
    std::env::vars_os()
        .filter(|(name, _)| ENV_ALLOWED.iter().any(|allowed| name == allowed))
        .collect()
}

/// A started program: its pid (also its process group's id), whether it was reaped, the lock a reap and a kill by pid
/// take (so no kill ever reaches a pid the program left for reuse), and everything it started.
#[derive(Clone, Debug)]
pub(crate) struct Child {
    pub pid: libc::pid_t,
    pub reaped: Arc<AtomicBool>,
    /// Held while the program is reaped and while anything kills by its pid.
    pub reap_lock: Arc<std::sync::Mutex<()>>,
    /// Everything the program started, however it detached (set by the sandboxed start).
    pub members: Option<Arc<std::sync::Mutex<super::supervise::Members>>>,
}

impl Child {
    /// Kills everything the program started (its group while it is unreaped, and every member that left it with
    /// `setpgid` or `setsid`), again until none is left.
    pub fn kill_all(&self) {
        self.kill_group();
        if let Some(members) = &self.members {
            super::supervise::kill_members(members);
        }
    }

    /// Kills the program's whole process group while the program is unreaped: a child it started can outlive it in the
    /// group. Once it is reaped its pid may name another process's group, so nothing is sent.
    pub fn kill_group(&self) {
        let Ok(_held) = self.reap_lock.lock() else {
            return;
        };
        if !self.reaped.load(Ordering::Acquire) {
            // SAFETY: killpg takes a pid and a signal number and touches no memory of ours; the program is unreaped
            // (the reap lock is held), so its group id is still its own.
            unsafe { libc::killpg(self.pid, libc::SIGKILL) };
        }
    }

    /// Waits for the program to exit and reaps it: whether it succeeded and its exit code (none when a signal ended
    /// it). It waits without reaping, then reaps under the reap lock, so a kill by pid never meets a reused pid.
    /// Blocking; holds no lock while it waits.
    pub fn wait(&self) -> (bool, Option<i32>) {
        loop {
            // SAFETY: siginfo_t is plain data, valid all zeroes.
            let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
            // SAFETY: info is a siginfo_t for waitid to fill; WNOWAIT leaves the program unreaped.
            let r = unsafe {
                libc::waitid(
                    libc::P_PID,
                    self.pid as libc::id_t,
                    &raw mut info,
                    libc::WEXITED | libc::WNOWAIT,
                )
            };
            let waited = r == 0;
            if !waited && io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
                continue;
            }
            // Reap under the lock, never blocking there: when waitid failed for another reason, a program not yet
            // exited is left for the next try with the lock released.
            let Ok(held) = self.reap_lock.lock() else {
                return (false, None);
            };
            let mut status: libc::c_int = 0;
            let flags = if waited { 0 } else { libc::WNOHANG };
            let r = loop {
                // SAFETY: status is a valid c_int for waitpid to write.
                let r = unsafe { libc::waitpid(self.pid, &raw mut status, flags) };
                if r == -1 && io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                break r;
            };
            if r == 0 {
                drop(held);
                thread_sleep_briefly();
                continue;
            }
            self.reaped.store(true, Ordering::Release);
            drop(held);
            if r != self.pid {
                return (false, None);
            }
            return if libc::WIFEXITED(status) {
                let code = libc::WEXITSTATUS(status);
                (code == 0, Some(code))
            } else {
                (false, None)
            };
        }
    }
}

/// A short pause before another wait (the program had not exited).
fn thread_sleep_briefly() {
    std::thread::sleep(std::time::Duration::from_millis(20));
}

/// The parent's ends of a started program's pipes.
pub(crate) struct Spawned {
    pub child: Child,
    pub stdin: File,
    pub stdout: File,
    pub stderr: File,
}

fn check(r: libc::c_int) -> io::Result<()> {
    if r == 0 {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(r))
    }
}

fn cstring(bytes: &[u8]) -> io::Result<CString> {
    CString::new(bytes)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "a NUL byte in an argument"))
}

/// A pipe whose both ends close on exec (the child gets its end through dup2, which clears the flag).
fn pipe() -> io::Result<[libc::c_int; 2]> {
    let mut fds = [0; 2];
    // SAFETY: fds is a two-int array for pipe to fill.
    if unsafe { libc::pipe(fds.as_mut_ptr()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    for fd in fds {
        // SAFETY: fd is one we just opened.
        unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) };
    }
    Ok(fds)
}

/// libSystem's `responsibility_spawnattrs_setdisclaim` (macOS 10.14 and later, not in the public headers): the spawned
/// process is responsible for itself, so TCC asks on its account instead of the host app's (what LLDB and Chromium do
/// for the processes they start). review: the supervisor finds everything a panel started by this responsibility, so a
/// macOS without it starts no panel (whether it was applied is returned).
#[cfg(target_os = "macos")]
fn disclaim(attrs: *mut libc::posix_spawnattr_t) -> bool {
    type Disclaim = unsafe extern "C" fn(*mut libc::posix_spawnattr_t, libc::c_int) -> libc::c_int;
    static FOUND: std::sync::OnceLock<Option<Disclaim>> = std::sync::OnceLock::new();
    let found = *FOUND.get_or_init(|| {
        // SAFETY: dlsym with RTLD_DEFAULT and a NUL-terminated name only looks the symbol up.
        let symbol = unsafe {
            libc::dlsym(
                libc::RTLD_DEFAULT,
                c"responsibility_spawnattrs_setdisclaim".as_ptr(),
            )
        };
        // SAFETY: when present the symbol is that function, with this signature (as LLDB declares it).
        (!symbol.is_null())
            .then(|| unsafe { std::mem::transmute::<*mut libc::c_void, Disclaim>(symbol) })
    });
    // SAFETY: attrs is an initialised attribute object the caller owns.
    found.is_some_and(|f| unsafe { f(attrs, 1) } == 0)
}

/// Whether the disclaim is found on this macOS (a test reads it).
#[cfg(all(test, target_os = "macos"))]
fn disclaim_found() -> bool {
    // SAFETY: dlsym only looks the symbol up.
    !unsafe {
        libc::dlsym(
            libc::RTLD_DEFAULT,
            c"responsibility_spawnattrs_setdisclaim".as_ptr(),
        )
    }
    .is_null()
}

unsafe extern "C" {
    /// The child's working folder (macOS 10.15, glibc 2.29).
    fn posix_spawn_file_actions_addchdir_np(
        actions: *mut libc::posix_spawn_file_actions_t,
        path: *const libc::c_char,
    ) -> libc::c_int;
}

/// macOS: every descriptor the file actions do not name is closed in the child.
#[cfg(target_os = "macos")]
const CLOEXEC_DEFAULT: libc::c_int = 0x4000;
#[cfg(not(target_os = "macos"))]
const CLOEXEC_DEFAULT: libc::c_int = 0;

/// Starts `program` with `args` in `dir` with exactly `env`, in a process group of its own. A program name with no
/// slash is looked up on the host's PATH.
pub(crate) fn spawn(
    program: &Path,
    args: &[String],
    dir: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<Spawned> {
    let path = cstring(program.as_os_str().as_bytes())?;
    let mut argv_owned = vec![path.clone()];
    for arg in args {
        argv_owned.push(cstring(arg.as_bytes())?);
    }
    let mut argv: Vec<*mut libc::c_char> =
        argv_owned.iter().map(|a| a.as_ptr().cast_mut()).collect();
    argv.push(std::ptr::null_mut());
    let mut env_owned = Vec::new();
    for (name, value) in env {
        let mut pair = name.as_bytes().to_vec();
        pair.push(b'=');
        pair.extend_from_slice(value.as_bytes());
        env_owned.push(cstring(&pair)?);
    }
    let mut envp: Vec<*mut libc::c_char> =
        env_owned.iter().map(|e| e.as_ptr().cast_mut()).collect();
    envp.push(std::ptr::null_mut());
    let dir_c = cstring(dir.as_os_str().as_bytes())?;

    let (input, output, errors) = (pipe()?, pipe()?, pipe()?);
    let close_all = |fds: &[libc::c_int]| {
        for &fd in fds {
            // SAFETY: each fd is one of ours, closed once.
            unsafe { libc::close(fd) };
        }
    };
    let child_ends = [input[0], output[1], errors[1]];
    let parent_ends = [input[1], output[0], errors[0]];

    let mut pid: libc::pid_t = 0;
    // SAFETY: the attribute and file-action objects are initialised before use and destroyed after; every pointer
    // passed lives until posix_spawn returns; argv and envp end with a null pointer.
    let spawned = unsafe {
        let mut attrs: libc::posix_spawnattr_t = std::mem::zeroed();
        let mut actions: libc::posix_spawn_file_actions_t = std::mem::zeroed();
        check(libc::posix_spawnattr_init(&mut attrs))?;
        check(libc::posix_spawn_file_actions_init(&mut actions))?;
        let result = (|| {
            let flags = libc::POSIX_SPAWN_SETPGROUP
                | libc::POSIX_SPAWN_SETSIGDEF
                | libc::POSIX_SPAWN_SETSIGMASK
                | CLOEXEC_DEFAULT;
            check(libc::posix_spawnattr_setflags(
                &mut attrs,
                flags as libc::c_short,
            ))?;
            check(libc::posix_spawnattr_setpgroup(&mut attrs, 0))?;
            let mut defaults: libc::sigset_t = std::mem::zeroed();
            libc::sigemptyset(&mut defaults);
            libc::sigaddset(&mut defaults, libc::SIGPIPE);
            check(libc::posix_spawnattr_setsigdefault(&mut attrs, &defaults))?;
            let mut mask: libc::sigset_t = std::mem::zeroed();
            libc::sigemptyset(&mut mask);
            check(libc::posix_spawnattr_setsigmask(&mut attrs, &mask))?;
            #[cfg(target_os = "macos")]
            if !disclaim(&mut attrs) {
                return Err(io::Error::other(
                    "this macOS cannot make a panel responsible for itself, so it could not be supervised",
                ));
            }
            check(libc::posix_spawn_file_actions_adddup2(
                &mut actions,
                input[0],
                0,
            ))?;
            check(libc::posix_spawn_file_actions_adddup2(
                &mut actions,
                output[1],
                1,
            ))?;
            check(libc::posix_spawn_file_actions_adddup2(
                &mut actions,
                errors[1],
                2,
            ))?;
            check(posix_spawn_file_actions_addchdir_np(
                &mut actions,
                dir_c.as_ptr(),
            ))?;
            let spawn = if program.as_os_str().as_bytes().contains(&b'/') {
                libc::posix_spawn
            } else {
                libc::posix_spawnp
            };
            check(spawn(
                &mut pid,
                path.as_ptr(),
                &actions,
                &attrs,
                argv.as_ptr(),
                envp.as_ptr(),
            ))
        })();
        libc::posix_spawn_file_actions_destroy(&mut actions);
        libc::posix_spawnattr_destroy(&mut attrs);
        result
    };
    close_all(&child_ends);
    if let Err(e) = spawned {
        close_all(&parent_ends);
        return Err(e);
    }
    // SAFETY: each parent end is an open fd we own and hand to exactly one File.
    let (stdin, stdout, stderr) = unsafe {
        (
            File::from_raw_fd(input[1]),
            File::from_raw_fd(output[0]),
            File::from_raw_fd(errors[0]),
        )
    };
    Ok(Spawned {
        child: Child {
            pid,
            reaped: Arc::new(AtomicBool::new(false)),
            reap_lock: Arc::default(),
            members: None,
        },
        stdin,
        stdout,
        stderr,
    })
}

/// One line of at most `cap` bytes into `line` (its LF and a CR before it dropped): `None` at the end of the stream,
/// `Some(true)` when the line was longer and its rest was read and dropped in buffer-sized chunks (never held).
pub(crate) fn read_line_capped(
    reader: &mut impl BufRead,
    line: &mut Vec<u8>,
    cap: usize,
) -> io::Result<Option<bool>> {
    line.clear();
    let mut over = false;
    let mut any = false;
    loop {
        let available = match reader.fill_buf() {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        if available.is_empty() {
            return Ok(any.then_some(over));
        }
        any = true;
        let end = available.iter().position(|&b| b == b'\n');
        let chunk = &available[..end.unwrap_or(available.len())];
        let room = cap.saturating_sub(line.len());
        if chunk.len() > room {
            over = true;
            line.extend_from_slice(&chunk[..room]);
        } else {
            line.extend_from_slice(chunk);
        }
        let used = end.map_or(available.len(), |i| i + 1);
        reader.consume(used);
        if end.is_some() {
            if line.last() == Some(&b'\r') {
                line.pop();
            }
            return Ok(Some(over));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_line_is_cut_and_its_rest_dropped_without_holding_it() {
        let text = format!("{}\nshort\r\nlast", "x".repeat(100_000));
        let mut reader = io::BufReader::with_capacity(1024, text.as_bytes());
        let mut line = Vec::new();
        assert_eq!(
            read_line_capped(&mut reader, &mut line, 10).unwrap(),
            Some(true)
        );
        assert_eq!(line, b"xxxxxxxxxx");
        assert!(line.capacity() < 4096, "the dropped rest was never held");
        assert_eq!(
            read_line_capped(&mut reader, &mut line, 10).unwrap(),
            Some(false)
        );
        assert_eq!(line, b"short");
        assert_eq!(
            read_line_capped(&mut reader, &mut line, 10).unwrap(),
            Some(false)
        );
        assert_eq!(line, b"last");
        assert_eq!(read_line_capped(&mut reader, &mut line, 10).unwrap(), None);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn this_macos_has_the_disclaim() {
        assert!(
            disclaim_found(),
            "responsibility_spawnattrs_setdisclaim is not in libSystem here"
        );
    }

    /// A wait whose waitid fails (not this host's child) never blocks under the reap lock: it returns, and
    /// the lock is free.
    #[test]
    fn a_wait_that_cannot_wait_returns_with_the_lock_free() {
        let child = Child {
            pid: 1,
            reaped: Arc::new(AtomicBool::new(false)),
            reap_lock: Arc::default(),
            members: None,
        };
        let started = std::time::Instant::now();
        assert_eq!(child.wait(), (false, None));
        assert!(started.elapsed() < std::time::Duration::from_secs(2));
        assert!(child.reap_lock.try_lock().is_ok());
        assert!(
            child.reaped.load(Ordering::Acquire),
            "nothing of it is ever killed by pid again"
        );
    }

    #[test]
    fn only_the_allowed_names_are_given() {
        for (name, _) in allowed_env() {
            assert!(ENV_ALLOWED.iter().any(|a| name == *a), "{name:?}");
        }
    }
}
