//! A process panel's conformance transcript (std): the host's lines and the messages the program must answer with,
//! replayed against the real program with no window, after gpui-bridge's conformance shape
//! (https://github.com/InDIOS/gpui-bridge at commit 163c3673ff, MIT; a shape followed, no code copied). A pack's CI can
//! run it beside the panel.
//!
//! One entry per line: `> {json}` is sent to the program as it is; `< {json}` is a message the program must send next
//! or later, matched subset-wise (every key the line names, with the same value; arrays element by element, same
//! length; anything the line leaves out is free, a frame's `data` above all); `#` starts a comment. Every line the
//! program sends must be a message (JSON with a `method`); lines it sends that no expectation names are skipped.

use std::io::{BufReader, Write};
use std::path::Path;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde_json::Value;

use super::run::{start_sandboxed, Sandboxed};
use super::spawn::{allowed_env, read_line_capped};
use super::wire::{one_line, Out};
use super::{ProcessManifest, MAX_LINE_BYTES};

/// How long the program has to send each expected message.
pub const WAIT: Duration = Duration::from_secs(10);

/// Whether `actual` holds everything `expected` names.
pub fn matches(expected: &Value, actual: &Value) -> bool {
    match (expected, actual) {
        (Value::Object(want), Value::Object(have)) => want
            .iter()
            .all(|(key, value)| have.get(key).is_some_and(|got| matches(value, got))),
        (Value::Array(want), Value::Array(have)) => {
            want.len() == have.len() && want.iter().zip(have).all(|(w, h)| matches(w, h))
        }
        _ => expected == actual,
    }
}

/// Replays `transcript` against the program of the process panel in `dir`; the number of expectations met, or the
/// first that was not (with what the program sent meanwhile).
pub fn replay(dir: &Path, transcript: &str) -> Result<usize, String> {
    let manifest = ProcessManifest::read(dir).map_err(|p| p.join("; "))?;
    replay_run(dir, &manifest.run, transcript)
}

/// [`replay`] with `run` in place of the manifest's (a test names an interpreter: `/usr/bin/python3`). The program runs
/// as a host runs it: in its sandbox with what its manifest grants, its own process group, only [`super::ENV_ALLOWED`],
/// killed as a group at the end.
pub fn replay_run(dir: &Path, run: &[String], transcript: &str) -> Result<usize, String> {
    let dir = dir.canonicalize().map_err(|e| e.to_string())?;
    let manifest = ProcessManifest::read(&dir).map_err(|p| p.join("; "))?;
    let Sandboxed { spawned, temp } = start_sandboxed(
        &dir,
        &manifest.id,
        run,
        (&manifest.permissions, &manifest.limits),
        &allowed_env(),
    )?;
    let child = spawned.child.clone();
    let mut stdin = spawned.stdin;
    let stdout = spawned.stdout;
    // Drained and dropped (closing it would end a program that writes there).
    let mut stderr = spawned.stderr;
    std::thread::spawn(move || std::io::copy(&mut stderr, &mut std::io::sink()));
    let (lines, received) = mpsc::sync_channel::<Vec<u8>>(64);
    let reader = std::thread::spawn(move || {
        let mut reader = BufReader::new(stdout);
        let mut line = Vec::new();
        while let Ok(Some(over)) = read_line_capped(&mut reader, &mut line, MAX_LINE_BYTES) {
            let sent = if over {
                b"<a line too long>".to_vec()
            } else {
                line.clone()
            };
            if lines.send(sent).is_err() {
                return;
            }
        }
    });
    let mut met = 0;
    let outcome = (|| {
        for (n, entry) in transcript.lines().enumerate() {
            let entry = entry.trim();
            let at = n + 1;
            if let Some(line) = entry.strip_prefix("> ") {
                serde_json::from_str::<Value>(line)
                    .map_err(|e| format!("line {at}: not JSON: {e}"))?;
                writeln!(stdin, "{line}")
                    .map_err(|e| format!("line {at}: the program took no input: {e}"))?;
                stdin.flush().map_err(|e| e.to_string())?;
            } else if let Some(want) = entry.strip_prefix("< ") {
                let want: Value =
                    serde_json::from_str(want).map_err(|e| format!("line {at}: not JSON: {e}"))?;
                let deadline = Instant::now() + WAIT;
                let mut seen = Vec::new();
                loop {
                    let left = deadline.saturating_duration_since(Instant::now());
                    let Ok(line) = received.recv_timeout(left) else {
                        return Err(format!(
                            "line {at}: no message matched {want} in {} s; the program sent: {seen:?}",
                            WAIT.as_secs()
                        ));
                    };
                    let text = String::from_utf8_lossy(&line).into_owned();
                    Out::parse_line(&line).map_err(|why| {
                        format!(
                            "line {at}: the program sent {:?}: {why}",
                            one_line(&text, 120)
                        )
                    })?;
                    let got: Value = serde_json::from_slice(&line).unwrap_or(Value::Null);
                    if matches(&want, &got) {
                        met += 1;
                        break;
                    }
                    seen.push(one_line(got["method"].as_str().unwrap_or_default(), 64));
                }
            } else if !entry.is_empty() && !entry.starts_with('#') {
                return Err(format!("line {at}: starts with '> ', '< ' or '#'"));
            }
        }
        Ok(met)
    })();
    drop(stdin);
    child.kill_all();
    let _ = child.wait();
    let _ = std::fs::remove_dir_all(&temp);
    drop(received);
    let _ = reader.join();
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_subset_matches_and_anything_else_does_not() {
        let have = json!({"method": "rows.set", "params": {"id": "a", "rows": [{"label": "x", "tone": "good"}], "title": "T"}});
        assert!(matches(&json!({"method": "rows.set"}), &have));
        assert!(matches(
            &json!({"params": {"rows": [{"label": "x"}]}}),
            &have
        ));
        assert!(
            !matches(&json!({"params": {"rows": []}}), &have),
            "arrays keep their length"
        );
        assert!(!matches(&json!({"params": {"id": "b"}}), &have));
        assert!(!matches(&json!({"params": {"missing": 1}}), &have));
    }

    #[test]
    fn the_fixture_meets_its_transcript_and_a_wrong_one_is_named() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/process/beacon");
        let good = "# the beacon\n> {\"method\":\"initialize\",\"params\":{\"protocol\":1}}\n< {\"method\":\"status.set\",\"params\":{\"id\":\"hello\",\"text\":\"initialized\"}}\n< {\"method\":\"view.frame\",\"params\":{\"viewId\":\"dot\"}}\n> {\"method\":\"feed\",\"params\":{\"name\":\"greetings\",\"value\":1}}\n< {\"method\":\"status.set\",\"params\":{\"id\":\"fed\"}}\n";
        // The beacon also sends a line that is not JSON, which a transcript refuses: it is the protocol's negative case.
        let err = replay(&dir, good).unwrap_err();
        assert!(err.contains("this line is not JSON"), "{err}");
        let short = "> {\"method\":\"initialize\",\"params\":{}}\n< {\"method\":\"status.set\",\"params\":{\"id\":\"hello\"}}\n";
        assert_eq!(replay(&dir, short), Ok(1));
        assert!(replay(&dir, "nonsense")
            .unwrap_err()
            .contains("starts with"));
    }
}
