# shellcheck shell=bash
# The sandbox tests' probe, a process panel that tries one thing the sandbox decides and says
# what happened on its status line: "allowed" or "refused" (tests/process_sandbox.rs copies it into a panel folder of
# its own, run by /bin/bash: its /dev/tcp is the connect). Builtins only, so bash is the one program it runs unless the
# action starts one.
#
#   probe.sh read <path> | write <path> | write-tmp | tmp | exists <path> | connect <host:port> | exec <path>
# | signal <pid> | hog <MB> | fill <MB> | fork | run <program> [args...] | busy | workers
# | bg-orphan [stay] | setsid-orphan [stay] | hide <MB> | uchg
#
# It reads its first line (the host's initialize) before it acts, and exits when its stdin closes. The orphan actions
# say the orphan's pid, then exit at once unless told to stay; an orphan busy-loops for at most 60 s.
action=$1
arg=$2
IFS= read -r _first
say() {
  printf '{"method":"status.set","params":{"id":"result","text":"%s"}}\n' "$1"
}
attempt() {
  if "$@" 2>/dev/null; then say allowed; else say refused; fi
}
spin() {
  local end=$((SECONDS + $1))
  while [ "$SECONDS" -lt "$end" ]; do :; done
}
do_read() { true <"$arg"; }
do_write() { printf 'written by the probe\n' >"$arg"; }
do_write_tmp() { printf 'written by the probe\n' >"${TMPDIR%/}/probe-wrote"; }
do_exists() { [ -e "$arg" ]; }
do_connect() { true 3<>"/dev/tcp/${arg%:*}/${arg##*:}"; }
do_exec() { "$arg" </dev/null >/dev/null 2>&1; }
do_signal() { kill -CONT "$arg"; }
do_fork() { (:); }
case "$action" in
  read) attempt do_read ;;
  write) attempt do_write ;;
  write-tmp) attempt do_write_tmp ;;
  tmp) say "${TMPDIR%/}" ;;
  exists) attempt do_exists ;;
  connect) attempt do_connect ;;
  exec) attempt do_exec ;;
  signal) attempt do_signal ;;
  fork) attempt do_fork ;;
  hog)
    held=x
    while [ "${#held}" -lt $((arg * 1048576)) ]; do held="$held$held"; done
    say holding
    ;;
  uchg)
    # Locks a file of its temp folder against removal (the user-immutable flag), then says the folder.
    printf 'locked\n' >"${TMPDIR%/}/locked"
    /usr/bin/chflags uchg "${TMPDIR%/}/locked" 2>/dev/null || :
    say "${TMPDIR%/}"
    ;;
  hide)
    # Writes through a file whose folder it then makes unreadable: a size that cannot be read is no size.
    /bin/mkdir "${TMPDIR%/}/d" && exec 3>"${TMPDIR%/}/d/f"
    /bin/chmod 000 "${TMPDIR%/}/d"
    block=x
    while [ "${#block}" -lt 1048576 ]; do block="$block$block"; done
    for ((i = 0; i < arg; i++)); do printf '%s' "$block" >&3 || break; done
    say hidden
    ;;
  fill)
    block=x
    while [ "${#block}" -lt 1048576 ]; do block="$block$block"; done
    for ((i = 0; i < arg; i++)); do printf '%s' "$block" >>"${TMPDIR%/}/fill" || break; done
    say filled
    ;;
  run)
    shift
    out=$("$@" 2>/dev/null)
    out=${out//[\"\\]/ }
    say "out:${out//$'\n'/ }"
    ;;
  busy)
    say busy
    spin 600
    ;;
  workers)
    say working
    # Each worker lives a fraction of a second, far under the 10 s between CPU samples; the parent waits for each and
    # starts the next, for at most two minutes.
    end=$((SECONDS + 120))
    while [ "$SECONDS" -lt "$end" ]; do (for ((j = 0; j < 100000; j++)); do :; done); done
    ;;
  bg-orphan)
    set -m
    (spin 60) </dev/null >/dev/null 2>&1 &
    say "$!"
    # A parent that lives past a supervisor reading (2 s): its orphan is a proven member before it leaves.
    read -r -t 2 _ || :
    [ "$arg" = stay ] || exit 0
    ;;
  setsid-orphan)
    pid=$(/usr/bin/perl -MPOSIX -e 'my $p = fork; if ($p) { print "$p\n"; close(STDOUT); sleep 2; exit 0 } POSIX::setsid(); open(STDIN, "</dev/null"); open(STDOUT, ">/dev/null"); open(STDERR, ">/dev/null"); my $e = time + 60; while (time < $e) {}')
    say "$pid"
    [ "$arg" = stay ] || exit 0
    ;;
  *) say allowed ;;
esac
while IFS= read -r _; do :; done
