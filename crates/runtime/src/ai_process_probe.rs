use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::ai_process::{
    MAX_PROBE_OUTPUT_BYTES, OUTPUT_LIMIT_ERR, SHORT_POLL, drain, finish_stream, kill_group_now,
    reap_exited_group, stop_group, wait_finished,
};
use crate::ai_providers::enriched_path;

/// Which wait hit the deadline: the process exit, or pipe EOF after it exited.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum TimeoutPhase {
    Exit,
    Output,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum ProbeError {
    Spawn(String),
    Wait(String),
    Timeout { phase: TimeoutPhase },
    OutputLimit,
    Stream(String),
}

/// Exit code, stdout and stderr.
pub(crate) type ProbeOutput = (i32, String, String);

/// Run a short probe command with a single deadline covering both exit and pipe EOF.
pub(crate) fn run_short_process(
    cmd: Command,
    timeout: Duration,
) -> Result<(i32, String, String), String> {
    run_short_process_with_limit(cmd, None, timeout, MAX_PROBE_OUTPUT_BYTES).map_err(|e| match e {
        ProbeError::Spawn(msg) | ProbeError::Wait(msg) | ProbeError::Stream(msg) => msg,
        ProbeError::Timeout { .. } => "timed out checking CLI status".to_string(),
        ProbeError::OutputLimit => OUTPUT_LIMIT_ERR.to_string(),
    })
}

/// Join both finished readers. The overflow flag is rechecked after the joins, because a reader
/// can trip it after the caller's last look.
fn collect_streams(
    stdout: JoinHandle<Result<String, String>>,
    stderr: JoinHandle<Result<String, String>>,
    overflowed: &AtomicBool,
) -> Result<(String, String), ProbeError> {
    let out = finish_stream(stdout);
    let err = finish_stream(stderr);
    if overflowed.load(Ordering::SeqCst) {
        return Err(ProbeError::OutputLimit);
    }
    Ok((
        out.map_err(ProbeError::Stream)?,
        err.map_err(ProbeError::Stream)?,
    ))
}

fn with_unconfirmed_cleanup(err: ProbeError, reaped: bool) -> ProbeError {
    if reaped {
        return err;
    }
    let reason = match err {
        ProbeError::Wait(msg) | ProbeError::Spawn(msg) | ProbeError::Stream(msg) => msg,
        ProbeError::Timeout {
            phase: TimeoutPhase::Exit,
        } => "probe timed out waiting for exit".to_string(),
        ProbeError::Timeout {
            phase: TimeoutPhase::Output,
        } => "probe timed out waiting for output".to_string(),
        ProbeError::OutputLimit => OUTPUT_LIMIT_ERR.to_string(),
    };
    ProbeError::Wait(format!(
        "{reason}; failed to confirm probe process group exited"
    ))
}

pub(crate) fn run_short_process_with_limit(
    mut cmd: Command,
    stdin_payload: Option<String>,
    timeout: Duration,
    max_bytes: usize,
) -> Result<ProbeOutput, ProbeError> {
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

    let mut child = cmd.spawn().map_err(|e| ProbeError::Spawn(e.to_string()))?;
    let pid = child.id();
    let writer = stdin_payload
        .zip(child.stdin.take())
        .map(|(payload, mut stdin)| {
            std::thread::spawn(move || {
                let _ = stdin.write_all(payload.as_bytes());
            })
        });
    let overflowed = Arc::new(AtomicBool::new(false));
    let stdout = drain(child.stdout.take(), max_bytes, Arc::clone(&overflowed));
    let stderr = drain(child.stderr.take(), max_bytes, Arc::clone(&overflowed));
    let deadline = Instant::now() + timeout;

    let status = loop {
        if overflowed.load(Ordering::SeqCst) {
            let reaped = stop_group(&mut child);
            return Err(with_unconfirmed_cleanup(ProbeError::OutputLimit, reaped));
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() >= deadline => {
                let reaped = stop_group(&mut child);
                return Err(with_unconfirmed_cleanup(
                    ProbeError::Timeout {
                        phase: TimeoutPhase::Exit,
                    },
                    reaped,
                ));
            }
            Ok(None) => std::thread::sleep(SHORT_POLL),
            Err(e) => {
                let reaped = stop_group(&mut child);
                return Err(with_unconfirmed_cleanup(
                    ProbeError::Wait(e.to_string()),
                    reaped,
                ));
            }
        }
    };

    while !(stdout.is_finished() && stderr.is_finished()) {
        if overflowed.load(Ordering::SeqCst) {
            let reaped = kill_group_now(pid);
            let _ = wait_finished(&[&stdout, &stderr]);
            return Err(with_unconfirmed_cleanup(ProbeError::OutputLimit, reaped));
        }
        if Instant::now() >= deadline {
            let reaped = kill_group_now(pid);
            let _ = wait_finished(&[&stdout, &stderr]);
            return Err(with_unconfirmed_cleanup(
                ProbeError::Timeout {
                    phase: TimeoutPhase::Output,
                },
                reaped,
            ));
        }
        std::thread::sleep(SHORT_POLL);
    }
    let reaped = if overflowed.load(Ordering::SeqCst) {
        kill_group_now(pid)
    } else {
        reap_exited_group(pid)
    };
    if !reaped {
        return Err(ProbeError::Wait(
            "Failed to confirm probe process group exited".to_string(),
        ));
    }
    if let Some(w) = writer.filter(|w| w.is_finished()) {
        let _ = w.join();
    }

    let (out, err) = collect_streams(stdout, stderr, &overflowed)?;
    Ok((status.code().unwrap_or(-1), out, err))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai_process::group_alive;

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
    fn finished_readers_still_report_a_stderr_overflow() {
        let overflowed = Arc::new(AtomicBool::new(false));
        let pipe = |text: &str| Some(std::io::Cursor::new(text.as_bytes().to_vec()));
        let stdout = drain(pipe("ok"), 4, Arc::clone(&overflowed));
        let stderr = drain(pipe("too long"), 4, Arc::clone(&overflowed));
        assert!(wait_finished(&[&stdout, &stderr]));
        assert_eq!(
            collect_streams(stdout, stderr, &overflowed),
            Err(ProbeError::OutputLimit)
        );
    }

    #[test]
    fn output_overflow_kills_process_group_without_waiting_for_timeout() {
        let mut cmd = Command::new("/bin/sh");
        cmd.args([
            "-c",
            "dd if=/dev/zero bs=1024 count=64 2>/dev/null; sleep 30",
        ]);
        let started = Instant::now();
        let err =
            run_short_process_with_limit(cmd, None, Duration::from_secs(10), 4096).unwrap_err();
        assert_eq!(err, ProbeError::OutputLimit);
        assert!(started.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn short_probe_kills_descendant_that_closed_stdio_on_normal_exit_and_post_join_overflow() {
        let dir = tempfile::tempdir().unwrap();
        let norm_marker = dir.path().join("norm");
        let mut norm_cmd = Command::new("/bin/sh");
        norm_cmd.args([
            "-c",
            r#"trap "" TERM; sleep 30 </dev/null >/dev/null 2>&1 & echo $$ > "$1.tmp"; mv "$1.tmp" "$1"; echo ok"#,
        ]);
        norm_cmd.arg("sh").arg(&norm_marker);
        let (code, out, _) =
            run_short_process_with_limit(norm_cmd, None, Duration::from_secs(5), 4096).unwrap();
        assert_eq!(code, 0);
        assert_eq!(out.trim(), "ok");
        let norm_pid: u32 = std::fs::read_to_string(&norm_marker)
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        assert!(
            !group_alive(norm_pid),
            "descendant survived normal probe exit"
        );

        let ovf_marker = dir.path().join("ovf");
        let mut ovf_cmd = Command::new("/bin/sh");
        ovf_cmd.args([
            "-c",
            r#"trap "" TERM; sleep 30 </dev/null >/dev/null 2>&1 & echo $$ > "$1.tmp"; mv "$1.tmp" "$1"; printf '0123456789ABCDEF'"#,
        ]);
        ovf_cmd.arg("sh").arg(&ovf_marker);
        let err =
            run_short_process_with_limit(ovf_cmd, None, Duration::from_secs(5), 4).unwrap_err();
        assert_eq!(err, ProbeError::OutputLimit);
        let ovf_pid: u32 = std::fs::read_to_string(&ovf_marker)
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        assert!(!group_alive(ovf_pid), "descendant survived probe overflow");
    }

    #[test]
    fn unconfirmed_cleanup_reports_probe_wait_error() {
        assert_eq!(
            with_unconfirmed_cleanup(ProbeError::OutputLimit, true),
            ProbeError::OutputLimit
        );
        match with_unconfirmed_cleanup(ProbeError::OutputLimit, false) {
            ProbeError::Wait(msg) => {
                assert!(msg.contains(OUTPUT_LIMIT_ERR), "{msg}");
                assert!(
                    msg.contains("failed to confirm probe process group exited"),
                    "{msg}"
                );
            }
            other => panic!("expected ProbeError::Wait, got {other:?}"),
        }
        for phase in [TimeoutPhase::Exit, TimeoutPhase::Output] {
            match with_unconfirmed_cleanup(ProbeError::Timeout { phase }, false) {
                ProbeError::Wait(msg) => assert!(
                    msg.contains("failed to confirm probe process group exited"),
                    "{msg}"
                ),
                other => panic!("expected ProbeError::Wait, got {other:?}"),
            }
        }
    }
}
