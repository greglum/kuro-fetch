//! Nonblocking, `poll`-driven pipe readers and stdin configuration for macOS stdio MCP sessions.

use std::io::Read;
use std::os::fd::{AsRawFd, RawFd};
use std::process::{ChildStderr, ChildStdin, ChildStdout};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, sync_channel};
use std::thread::JoinHandle;

use crate::RuntimeError;

pub(super) const MAX_LINE_BYTES: usize = 512 * 1024;
const MAX_STDOUT_BYTES: usize = 2 * 1024 * 1024;
const MAX_STDERR_BYTES: usize = 256 * 1024;
const POLL_MS: i32 = 50;

pub(super) enum StreamEnd {
    Eof,
    Open,
    Overflow,
    Error(String),
}

fn set_nonblocking(fd: RawFd) -> bool {
    // SAFETY: `fd` is an open pipe descriptor owned by the caller's `Child*` handle.
    unsafe {
        let flags = libc::fcntl(fd, libc::F_GETFL);
        flags >= 0 && libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) >= 0
    }
}

/// Nonblocking so a server that stops reading cannot outlast the deadline, and no `SIGPIPE`,
/// which would kill a host process that does not ignore it.
pub(super) fn configure_stdin(stdin: &ChildStdin) -> Result<(), RuntimeError> {
    let fd = stdin.as_raw_fd();
    // SAFETY: `fd` is open and owned by `stdin`; these calls only change its flags.
    let ok = set_nonblocking(fd) && unsafe { libc::fcntl(fd, libc::F_SETNOSIGPIPE, 1) >= 0 };
    ok.then_some(())
        .ok_or_else(|| RuntimeError::Io("failed to configure MCP server input".into()))
}

fn poll_read(fd: RawFd, stop: &AtomicBool) -> Result<bool, std::io::Error> {
    let mut pfd = libc::pollfd {
        fd,
        events: libc::POLLIN,
        revents: 0,
    };
    loop {
        if stop.load(Ordering::SeqCst) {
            return Ok(false);
        }
        // SAFETY: `pfd` points to a valid stack `pollfd` for an open descriptor for this call.
        let rc = unsafe { libc::poll(&mut pfd, 1, POLL_MS) };
        if rc > 0 {
            return Ok(true);
        }
        if rc == 0 {
            if stop.load(Ordering::SeqCst) {
                return Ok(false);
            }
            continue;
        }
        let err = std::io::Error::last_os_error();
        if err.kind() != std::io::ErrorKind::Interrupted {
            return Err(err);
        }
    }
}

fn drain_pipe<R: Read + AsRawFd>(
    mut pipe: R,
    label: &str,
    max_bytes: usize,
    overflowed: &AtomicBool,
    stop: &AtomicBool,
    mut on_chunk: impl FnMut(&[u8]) -> Result<(), StreamEnd>,
) -> StreamEnd {
    let fd = pipe.as_raw_fd();
    if !set_nonblocking(fd) {
        return StreamEnd::Error(format!("failed to configure MCP {label} pipe"));
    }
    let (mut total, mut buf) = (0_usize, [0_u8; 8192]);
    loop {
        match pipe.read(&mut buf) {
            Ok(0) => return StreamEnd::Eof,
            Ok(n) => {
                total = total.saturating_add(n);
                if total > max_bytes {
                    overflowed.store(true, Ordering::SeqCst);
                    return StreamEnd::Overflow;
                }
                if let Err(end) = on_chunk(&buf[..n]) {
                    return end;
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => match poll_read(fd, stop) {
                Ok(true) => {}
                Ok(false) => return StreamEnd::Open,
                Err(err) => return StreamEnd::Error(err.to_string()),
            },
            Err(e) => return StreamEnd::Error(e.to_string()),
        }
    }
}

fn push_slice(
    pending: &mut Vec<u8>,
    slice: &[u8],
    overflowed: &AtomicBool,
) -> Result<(), StreamEnd> {
    if pending.len() + slice.len() > MAX_LINE_BYTES {
        overflowed.store(true, Ordering::SeqCst);
        return Err(StreamEnd::Overflow);
    }
    pending.extend_from_slice(slice);
    Ok(())
}

pub(super) fn read_lines(
    stdout: ChildStdout,
    overflowed: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
) -> (Receiver<Vec<u8>>, JoinHandle<StreamEnd>) {
    let (tx, rx) = sync_channel(64);
    let handle = std::thread::spawn(move || {
        let mut pending = Vec::new();
        let end = drain_pipe(
            stdout,
            "stdout",
            MAX_STDOUT_BYTES,
            &overflowed,
            &stop,
            |mut slice| {
                while let Some(pos) = slice.iter().position(|&b| b == b'\n') {
                    push_slice(&mut pending, &slice[..=pos], &overflowed)?;
                    let _ = tx.send(std::mem::take(&mut pending));
                    slice = &slice[pos + 1..];
                }
                push_slice(&mut pending, slice, &overflowed)
            },
        );
        if matches!(end, StreamEnd::Eof) && !pending.is_empty() {
            let _ = tx.send(pending);
        }
        end
    });
    (rx, handle)
}

pub(super) fn read_stderr(
    stderr: Option<ChildStderr>,
    overflowed: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
) -> JoinHandle<StreamEnd> {
    std::thread::spawn(move || match stderr {
        Some(pipe) => drain_pipe(pipe, "stderr", MAX_STDERR_BYTES, &overflowed, &stop, |_| {
            Ok(())
        }),
        None => StreamEnd::Eof,
    })
}
