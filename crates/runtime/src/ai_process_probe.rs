use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::ai_process::{
    MAX_PROBE_OUTPUT_BYTES, OUTPUT_LIMIT_ERR, SHORT_POLL, drain, finish_stream, signal_group,
    stop_group, wait_finished,
};
use crate::ai_providers::enriched_path;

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
    let _ = <std::process::ChildStdout as Read>::bytes;
    Ok((status.code().unwrap_or(-1), out, err))
}

#[cfg(test)]
mod tests {
    use super::*;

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
