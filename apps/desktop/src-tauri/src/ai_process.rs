use std::io::{Read, Write};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};

use crate::AppState;
use crate::ai_providers::enriched_path;

pub(crate) const CLI_TIMEOUT: Duration = Duration::from_secs(90);
pub(crate) const CANCELLED: &str = "Cancelled AI plan request";

/// Session variables that would make a spawned `claude` think it is nested in another session.
pub(crate) const CLAUDE_ENV_STRIP: [&str; 4] = [
    "CLAUDECODE",
    "CLAUDE_CODE_SESSION_ID",
    "CLAUDE_CODE_MESSAGING_SOCKET",
    "CLAUDE_CODE_ENTRYPOINT",
];

const POLL: Duration = Duration::from_millis(50);
const SHORT_POLL: Duration = Duration::from_millis(20);
/// 40 polls x 50ms: how long a process group gets between SIGTERM and SIGKILL.
const GRACE_POLLS: u32 = 40;
const MAX_CLI_OUTPUT_BYTES: usize = 4 * 1024 * 1024;
const MAX_PROBE_OUTPUT_BYTES: usize = 256 * 1024;
const OUTPUT_LIMIT_ERR: &str = "Provider CLI output exceeded size limit";

/// One plan run. It is cancelled as soon as `run_seq` moves past `seq`.
pub(crate) struct RunTicket {
    pub pid_slot: Arc<Mutex<Option<u32>>>,
    pub run_seq: Arc<AtomicU64>,
    pub seq: u64,
}

impl RunTicket {
    pub(crate) fn check(&self) -> Result<(), String> {
        if self.run_seq.load(Ordering::SeqCst) == self.seq {
            Ok(())
        } else {
            Err(CANCELLED.to_string())
        }
    }
}

fn signal_group(pid: u32, signal: &str) {
    let _ = Command::new("/bin/kill")
        .args([signal, "--", &format!("-{pid}")])
        .stderr(Stdio::null())
        .status();
}

/// SIGTERM the whole process group led by `pid` (`run_cli` makes every child a group leader).
pub(crate) fn terminate_pid(pid: u32) {
    signal_group(pid, "-TERM");
}

pub(crate) fn kill_active_child(app: &AppHandle) {
    let state = app.state::<AppState>();
    state.ai_run_seq.fetch_add(1, Ordering::SeqCst);
    if let Ok(mut guard) = state.ai_active_pid.lock()
        && let Some(pid) = guard.take()
    {
        terminate_pid(pid);
    }
}

/// SIGTERM the group, wait out the grace period, then SIGKILL whatever is left. The SIGKILL is
/// sent even when the leader exits in time, because its children may have ignored SIGTERM.
fn stop_group(child: &mut Child) {
    let pid = child.id();
    terminate_pid(pid);
    for _ in 0..GRACE_POLLS {
        if !matches!(child.try_wait(), Ok(None)) {
            break;
        }
        std::thread::sleep(POLL);
    }
    signal_group(pid, "-KILL");
    let _ = child.kill();
    let _ = child.wait();
}

pub(crate) fn add_model(cmd: &mut Command, model: Option<&str>) {
    if let Some(m) = model.map(str::trim).filter(|s| !s.is_empty()) {
        cmd.args(["--model", m]);
    }
}

pub(crate) fn cli_err(label: &str, code: i32, stdout: &str, stderr: &str) -> String {
    let msg = if stderr.trim().is_empty() {
        stdout.trim()
    } else {
        stderr.trim()
    };
    format!("{label} exited {code}: {msg}")
}

fn drain(
    pipe: Option<impl Read + Send + 'static>,
    max_bytes: usize,
    overflowed: Arc<AtomicBool>,
) -> JoinHandle<Result<String, String>> {
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        let Some(mut pipe) = pipe else {
            return Ok(String::new());
        };
        let mut chunk = [0_u8; 8192];
        loop {
            match pipe.read(&mut chunk) {
                Ok(0) => return Ok(String::from_utf8_lossy(&buf).into_owned()),
                Ok(n) => {
                    if buf.len().saturating_add(n) > max_bytes {
                        overflowed.store(true, Ordering::SeqCst);
                        return Err(OUTPUT_LIMIT_ERR.to_string());
                    }
                    buf.extend_from_slice(&chunk[..n]);
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e.to_string()),
            }
        }
    })
}

fn wait_finished<T>(readers: &[&JoinHandle<T>]) -> bool {
    for _ in 0..GRACE_POLLS {
        if readers.iter().all(|r| r.is_finished()) {
            return true;
        }
        std::thread::sleep(POLL);
    }
    false
}

fn finish_stream(handle: JoinHandle<Result<String, String>>) -> Result<String, String> {
    handle
        .join()
        .map_err(|_| "CLI output reader panicked".to_string())?
}

pub(crate) fn run_cli(
    mut cmd: Command,
    stdin_payload: Option<&str>,
    ticket: &RunTicket,
) -> Result<(i32, String, String), String> {
    let mut child = {
        let mut pid_guard = ticket
            .pid_slot
            .lock()
            .map_err(|_| "PID lock poisoned".to_string())?;
        ticket.check()?;
        cmd.env("PATH", enriched_path())
            .stdin(if stdin_payload.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            cmd.process_group(0);
        }

        let child = cmd
            .spawn()
            .map_err(|e| format!("failed to launch provider CLI: {e}"))?;
        *pid_guard = Some(child.id());
        child
    };
    let pid = child.id();

    // The writer ends on its own once the child closes stdin (EPIPE), so it is joined, not leaked.
    let writer = stdin_payload
        .zip(child.stdin.take())
        .map(|(payload, mut stdin)| {
            let owned = payload.to_string();
            std::thread::spawn(move || {
                let _ = stdin.write_all(owned.as_bytes());
                String::new()
            })
        });
    let overflowed = Arc::new(AtomicBool::new(false));
    let stdout = drain(
        child.stdout.take(),
        MAX_CLI_OUTPUT_BYTES,
        Arc::clone(&overflowed),
    );
    let stderr = drain(
        child.stderr.take(),
        MAX_CLI_OUTPUT_BYTES,
        Arc::clone(&overflowed),
    );

    let deadline = Instant::now() + CLI_TIMEOUT;
    let outcome = loop {
        if let Err(e) = ticket.check() {
            break Err(e);
        }
        if overflowed.load(Ordering::SeqCst) {
            break Err(OUTPUT_LIMIT_ERR.to_string());
        }
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status.code().unwrap_or(-1)),
            Ok(None) if Instant::now() >= deadline => {
                break Err("Provider CLI timed out after 90 seconds".to_string());
            }
            Ok(None) => std::thread::sleep(POLL),
            Err(e) => break Err(e.to_string()),
        }
    };
    if outcome.is_err() {
        stop_group(&mut child);
    }

    // A cancelled worker can outlive the start of the next run, so only clear our own pid.
    if let Ok(mut guard) = ticket.pid_slot.lock()
        && *guard == Some(pid)
    {
        *guard = None;
    }

    // On error, skip the output readers: a detached descendant may still hold a pipe. The stdin
    // writer gets EPIPE once the group is dead, so it is joined when it finishes within the grace.
    let code = match outcome {
        Ok(code) => code,
        Err(e) => {
            if let Some(w) = writer.filter(|w| wait_finished(&[w])) {
                let _ = w.join();
            }
            return Err(e);
        }
    };
    while !(stdout.is_finished() && stderr.is_finished()) {
        if let Err(e) = ticket.check() {
            signal_group(pid, "-KILL");
            let _ = wait_finished(&[&stdout, &stderr]);
            return Err(e);
        }
        if overflowed.load(Ordering::SeqCst) {
            signal_group(pid, "-KILL");
            let _ = wait_finished(&[&stdout, &stderr]);
            return Err(OUTPUT_LIMIT_ERR.to_string());
        }
        if Instant::now() >= deadline {
            signal_group(pid, "-KILL");
            let _ = wait_finished(&[&stdout, &stderr]);
            return Err("Provider CLI timed out after 90 seconds".to_string());
        }
        std::thread::sleep(POLL);
    }
    // Unread stdin never fails a finished run; a still-blocked writer ends on EPIPE by itself.
    if let Some(w) = writer.filter(|w| w.is_finished()) {
        let _ = w.join();
    }
    let out = finish_stream(stdout)?;
    let err = finish_stream(stderr)?;
    Ok((code, out, err))
}

/// Run a short probe command with a single deadline covering both exit and pipe EOF.
pub(crate) fn run_short_process(
    cmd: Command,
    timeout: Duration,
) -> Result<(i32, String, String), String> {
    run_short_process_with_limit(cmd, timeout, MAX_PROBE_OUTPUT_BYTES)
}

fn run_short_process_with_limit(
    mut cmd: Command,
    timeout: Duration,
    max_bytes: usize,
) -> Result<(i32, String, String), String> {
    cmd.env("PATH", enriched_path())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }

    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    let pid = child.id();
    let overflowed = Arc::new(AtomicBool::new(false));
    let stdout = drain(child.stdout.take(), max_bytes, Arc::clone(&overflowed));
    let stderr = drain(child.stderr.take(), max_bytes, Arc::clone(&overflowed));
    let deadline = Instant::now() + timeout;

    let status = loop {
        if overflowed.load(Ordering::SeqCst) {
            stop_group(&mut child);
            return Err(OUTPUT_LIMIT_ERR.to_string());
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() >= deadline => {
                stop_group(&mut child);
                return Err("timed out checking CLI status".to_string());
            }
            Ok(None) => std::thread::sleep(SHORT_POLL),
            Err(e) => {
                stop_group(&mut child);
                return Err(e.to_string());
            }
        }
    };

    while !(stdout.is_finished() && stderr.is_finished()) {
        if overflowed.load(Ordering::SeqCst) {
            signal_group(pid, "-KILL");
            let _ = wait_finished(&[&stdout, &stderr]);
            return Err(OUTPUT_LIMIT_ERR.to_string());
        }
        if Instant::now() >= deadline {
            signal_group(pid, "-KILL");
            let _ = wait_finished(&[&stdout, &stderr]);
            return Err("timed out checking CLI status".to_string());
        }
        std::thread::sleep(SHORT_POLL);
    }

    let out = finish_stream(stdout)?;
    let err = finish_stream(stderr)?;
    Ok((status.code().unwrap_or(-1), out, err))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn group_alive(pid: u32) -> bool {
        Command::new("/bin/kill")
            .args(["-0", "--", &format!("-{pid}")])
            .stderr(Stdio::null())
            .status()
            .unwrap()
            .success()
    }

    #[test]
    fn cancel_kills_a_process_group_that_ignores_sigterm() {
        let ticket = RunTicket {
            pid_slot: Arc::new(Mutex::new(None)),
            run_seq: Arc::new(AtomicU64::new(1)),
            seq: 1,
        };
        let (slot, seq) = (Arc::clone(&ticket.pid_slot), Arc::clone(&ticket.run_seq));
        let canceller = std::thread::spawn(move || {
            let pid = loop {
                if let Some(pid) = *slot.lock().unwrap() {
                    break pid;
                }
                std::thread::sleep(Duration::from_millis(5));
            };
            // Let the shell install its trap and fork before cancelling.
            std::thread::sleep(Duration::from_millis(300));
            // Read before cancelling: proves the probe, and so the kill syntax, reaches the group.
            let was_alive = group_alive(pid);
            seq.fetch_add(1, Ordering::SeqCst);
            (pid, was_alive)
        });

        let mut cmd = Command::new("/bin/sh");
        cmd.args(["-c", "trap '' TERM; sleep 30 & sleep 30"]);
        let started = Instant::now();
        assert_eq!(run_cli(cmd, None, &ticket), Err(CANCELLED.to_string()));
        assert!(started.elapsed() < Duration::from_secs(10));
        assert_eq!(*ticket.pid_slot.lock().unwrap(), None);

        let (pid, was_alive) = canceller.join().unwrap();
        assert!(was_alive, "process group was never signalable");
        let gone = (0..GRACE_POLLS).any(|_| {
            std::thread::sleep(POLL);
            !group_alive(pid)
        });
        assert!(gone, "descendants survived cancellation");
    }

    #[test]
    fn short_probe_times_out_when_descendant_keeps_stdout_open() {
        let mut cmd = Command::new("/bin/sh");
        cmd.args(["-c", "sleep 30 & echo ok"]);
        let started = Instant::now();
        let err = run_short_process(cmd, Duration::from_millis(300)).unwrap_err();
        assert_eq!(err, "timed out checking CLI status");
        assert!(started.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn output_overflow_kills_process_group_without_waiting_for_timeout() {
        let mut cmd = Command::new("/bin/sh");
        cmd.args([
            "-c",
            "dd if=/dev/zero bs=1024 count=64 2>/dev/null; sleep 30",
        ]);
        let started = Instant::now();
        let err = run_short_process_with_limit(cmd, Duration::from_secs(10), 4096).unwrap_err();
        assert_eq!(err, OUTPUT_LIMIT_ERR);
        assert!(started.elapsed() < Duration::from_secs(3));
    }
}
