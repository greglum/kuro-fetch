use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[cfg(target_os = "macos")]
use std::io::{Read, Write};
#[cfg(target_os = "macos")]
use std::process::{Child, Command, Stdio};
#[cfg(target_os = "macos")]
use std::thread::JoinHandle;
#[cfg(target_os = "macos")]
use std::time::Instant;

use crate::RuntimeError;
#[cfg(target_os = "macos")]
use crate::ai_providers::enriched_path;

pub const CLI_TIMEOUT: Duration = Duration::from_secs(90);
pub const CANCELLED: &str = "Cancelled AI plan request";

/// Session variables that would make a spawned `claude` think it is nested in another session.
pub const CLAUDE_ENV_STRIP: [&str; 4] = [
    "CLAUDECODE",
    "CLAUDE_CODE_SESSION_ID",
    "CLAUDE_CODE_MESSAGING_SOCKET",
    "CLAUDE_CODE_ENTRYPOINT",
];

#[cfg(target_os = "macos")]
const POLL: Duration = Duration::from_millis(50);
#[cfg(target_os = "macos")]
pub(crate) const SHORT_POLL: Duration = Duration::from_millis(20);
#[cfg(target_os = "macos")]
/// 40 polls x 50ms: how long a process group gets between SIGTERM and SIGKILL.
const GRACE_POLLS: u32 = 40;
#[cfg(target_os = "macos")]
/// Shorter grace when shutting down the whole app.
const SHUTDOWN_POLLS: u32 = 16;
#[cfg(target_os = "macos")]
const MAX_CLI_OUTPUT_BYTES: usize = 4 * 1024 * 1024;
#[cfg(target_os = "macos")]
pub(crate) const MAX_PROBE_OUTPUT_BYTES: usize = 256 * 1024;
#[cfg(target_os = "macos")]
pub(crate) const OUTPUT_LIMIT_ERR: &str = "Provider CLI output exceeded size limit";

#[derive(Default)]
pub struct AiProcessState {
    pub active_pid: Option<u32>,
    pub shutting_down: bool,
}

/// One plan run. It is cancelled on shutdown or as soon as `run_seq` moves past `seq`.
pub struct RunTicket {
    pub process_state: Arc<Mutex<AiProcessState>>,
    pub run_seq: Arc<AtomicU64>,
    pub shutting_down: Arc<AtomicBool>,
    pub seq: u64,
}

impl RunTicket {
    pub fn check(&self) -> Result<(), RuntimeError> {
        if self.shutting_down.load(Ordering::SeqCst)
            || self.run_seq.load(Ordering::SeqCst) != self.seq
        {
            Err(RuntimeError::Cancelled)
        } else {
            Ok(())
        }
    }
}

#[cfg(target_os = "macos")]
pub(crate) fn signal_group(pid: u32, signal: &str) {
    let _ = Command::new("/bin/kill")
        .args([signal, "--", &format!("-{pid}")])
        .stderr(Stdio::null())
        .status();
}

#[cfg(target_os = "macos")]
fn group_alive(pid: u32) -> bool {
    Command::new("/bin/kill")
        .args(["-0", "--", &format!("-{pid}")])
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

pub fn terminate_active_pid(process_state: &Arc<Mutex<AiProcessState>>) {
    #[cfg(target_os = "macos")]
    if let Ok(guard) = process_state.lock()
        && let Some(pid) = guard.active_pid
    {
        signal_group(pid, "-TERM");
    }
    #[cfg(not(target_os = "macos"))]
    let _ = process_state;
}

pub fn shutdown_active_pid(
    process_state: &Arc<Mutex<AiProcessState>>,
    shutting_down: &Arc<AtomicBool>,
) {
    shutting_down.store(true, Ordering::SeqCst);
    #[cfg(target_os = "macos")]
    {
        let pid = process_state.lock().ok().and_then(|mut g| {
            g.shutting_down = true;
            g.active_pid.take()
        });
        if let Some(pid) = pid {
            signal_group(pid, "-TERM");
            for _ in 0..SHUTDOWN_POLLS {
                if !group_alive(pid) {
                    break;
                }
                std::thread::sleep(POLL);
            }
            signal_group(pid, "-KILL");
        }
    }
    #[cfg(not(target_os = "macos"))]
    if let Ok(mut g) = process_state.lock() {
        g.shutting_down = true;
    }
}

#[cfg(target_os = "macos")]
/// SIGTERM the group, wait out the grace period, then SIGKILL whatever is left. The SIGKILL is
/// sent even when the leader exits in time, because its children may have ignored SIGTERM.
pub(crate) fn stop_group(child: &mut Child) {
    let pid = child.id();
    signal_group(pid, "-TERM");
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

#[cfg(target_os = "macos")]
pub fn add_model(cmd: &mut Command, model: Option<&str>) {
    if let Some(m) = model.map(str::trim).filter(|s| !s.is_empty()) {
        cmd.args(["--model", m]);
    }
}

#[cfg(target_os = "macos")]
pub fn cli_err(label: &str, code: i32, stdout: &str, stderr: &str) -> RuntimeError {
    let msg = if stderr.trim().is_empty() {
        stdout.trim()
    } else {
        stderr.trim()
    };
    RuntimeError::Provider(format!("{label} exited {code}: {msg}"))
}

#[cfg(target_os = "macos")]
pub(crate) fn drain(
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

#[cfg(target_os = "macos")]
pub(crate) fn wait_finished<T>(readers: &[&JoinHandle<T>]) -> bool {
    for _ in 0..GRACE_POLLS {
        if readers.iter().all(|r| r.is_finished()) {
            return true;
        }
        std::thread::sleep(POLL);
    }
    false
}

#[cfg(target_os = "macos")]
pub(crate) fn finish_stream(handle: JoinHandle<Result<String, String>>) -> Result<String, String> {
    handle
        .join()
        .map_err(|_| "CLI output reader panicked".to_string())?
}

#[cfg(target_os = "macos")]
pub fn run_cli(
    mut cmd: Command,
    stdin_payload: Option<&str>,
    ticket: &RunTicket,
) -> Result<(i32, String, String), RuntimeError> {
    ticket.check()?;
    cmd.env("PATH", enriched_path())
        .stdin(if stdin_payload.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }

    // Hold process_state across shutdown check, spawn, and PID registration so shutdown never misses a child.
    let mut child = {
        let mut guard = ticket
            .process_state
            .lock()
            .map_err(|_| RuntimeError::Poisoned("AI process state mutex poisoned".into()))?;
        if guard.shutting_down || ticket.check().is_err() {
            return Err(RuntimeError::Cancelled);
        }
        let child = cmd
            .spawn()
            .map_err(|e| RuntimeError::Provider(format!("failed to launch provider CLI: {e}")))?;
        guard.active_pid = Some(child.id());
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
            break Err(RuntimeError::Provider(OUTPUT_LIMIT_ERR.to_string()));
        }
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status.code().unwrap_or(-1)),
            Ok(None) if Instant::now() >= deadline => {
                break Err(RuntimeError::Timeout(
                    "Provider CLI timed out after 90 seconds".to_string(),
                ));
            }
            Ok(None) => std::thread::sleep(POLL),
            Err(e) => break Err(RuntimeError::Io(e.to_string())),
        }
    };
    if outcome.is_err() {
        stop_group(&mut child);
    }

    // A cancelled worker can outlive the start of the next run, so only clear our own pid.
    if let Ok(mut guard) = ticket.process_state.lock()
        && guard.active_pid == Some(pid)
    {
        guard.active_pid = None;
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
    for _ in 0..GRACE_POLLS {
        if stdout.is_finished() && stderr.is_finished() {
            break;
        }
        if let Err(e) = ticket.check() {
            signal_group(pid, "-KILL");
            let _ = wait_finished(&[&stdout, &stderr]);
            return Err(e);
        }
        if overflowed.load(Ordering::SeqCst) {
            signal_group(pid, "-KILL");
            let _ = wait_finished(&[&stdout, &stderr]);
            return Err(RuntimeError::Provider(OUTPUT_LIMIT_ERR.to_string()));
        }
        if Instant::now() >= deadline {
            signal_group(pid, "-KILL");
            let _ = wait_finished(&[&stdout, &stderr]);
            return Err(RuntimeError::Timeout(
                "Provider CLI timed out after 90 seconds".to_string(),
            ));
        }
        std::thread::sleep(POLL);
    }
    if !(stdout.is_finished() && stderr.is_finished()) {
        signal_group(pid, "-KILL");
        if !wait_finished(&[&stdout, &stderr]) {
            return Err(RuntimeError::Provider(
                "Provider CLI exited but left its output open".to_string(),
            ));
        }
    }
    // Unread stdin never fails a finished run; a still-blocked writer ends on EPIPE by itself.
    if let Some(w) = writer.filter(|w| w.is_finished()) {
        let _ = w.join();
    }
    let out = finish_stream(stdout).map_err(RuntimeError::Provider)?;
    let err = finish_stream(stderr).map_err(RuntimeError::Provider)?;
    Ok((code, out, err))
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    #[test]
    fn cancel_kills_a_process_group_that_ignores_sigterm() {
        let ticket = RunTicket {
            process_state: Arc::new(Mutex::new(AiProcessState::default())),
            run_seq: Arc::new(AtomicU64::new(1)),
            shutting_down: Arc::new(AtomicBool::new(false)),
            seq: 1,
        };
        let (state, seq) = (
            Arc::clone(&ticket.process_state),
            Arc::clone(&ticket.run_seq),
        );
        let canceller = std::thread::spawn(move || {
            let pid = loop {
                if let Some(pid) = state.lock().unwrap().active_pid {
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
        assert!(matches!(
            run_cli(cmd, None, &ticket),
            Err(RuntimeError::Cancelled)
        ));
        assert!(started.elapsed() < Duration::from_secs(10));
        assert_eq!(ticket.process_state.lock().unwrap().active_pid, None);

        let (pid, was_alive) = canceller.join().unwrap();
        assert!(was_alive, "process group was never signalable");
        let gone = (0..GRACE_POLLS).any(|_| {
            std::thread::sleep(POLL);
            !group_alive(pid)
        });
        assert!(gone, "descendants survived cancellation");
    }
}
