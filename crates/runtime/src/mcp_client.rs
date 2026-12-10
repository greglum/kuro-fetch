//! Interactive line-buffered stdio MCP client: `initialize`, `tools/list`, then at most one
//! read-only `tools/call`, with bounded output and a confirmed process-group exit.

use serde_json::{Value, json};

use crate::RuntimeError;
use crate::ai_process::RunTicket;
use crate::connector_runtime::{McpToolSafety, McpToolSummary};
use crate::mcp_discovery::McpLaunchSpec;

#[path = "mcp_protocol.rs"]
mod protocol;
#[cfg(target_os = "macos")]
#[path = "mcp_stdio_io.rs"]
mod stdio_io;

#[cfg(target_os = "macos")]
use protocol::classify_tool_safety;
pub(crate) use protocol::{is_tool_result, parse_arguments};

/// One `tools/call` the user confirmed.
pub(crate) struct ToolCall {
    pub(crate) name: String,
    pub(crate) arguments: Value,
}

pub(crate) struct McpSession {
    pub(crate) tools: Vec<McpToolSummary>,
    pub(crate) call_result: Option<Value>,
    pub(crate) secrets: Vec<String>,
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn run_session(
    spec: McpLaunchSpec,
    ticket: &RunTicket,
    call: Option<ToolCall>,
) -> Result<McpSession, RuntimeError> {
    let _ = (spec, ticket.check(), call.map(|c| (c.name, c.arguments)));
    let _ = is_tool_result;
    Err(RuntimeError::Validation(
        "Local stdio MCP connectors require macOS desktop".into(),
    ))
}

#[cfg(target_os = "macos")]
pub(crate) use macos::run_session;

#[cfg(target_os = "macos")]
mod macos {
    use std::io::Write;
    use std::os::unix::process::CommandExt;
    use std::process::{ChildStdin, Command, Stdio};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::{Receiver, RecvTimeoutError};
    use std::time::{Duration, Instant};

    use super::stdio_io::{StreamEnd, configure_stdin, read_lines, read_stderr};

    use super::*;
    use crate::OwnedGroup;
    use crate::ai_process::{
        CLAUDE_ENV_STRIP, kill_group_now, reap_exited_group, stop_group, wait_finished,
    };
    use crate::ai_providers::enriched_path;
    use crate::mcp_discovery::scrub::{
        contains_launch_secret, launch_secrets, scrub_reply_text, server_message,
    };

    const INSPECT_TIMEOUT: Duration = Duration::from_secs(15);
    const CALL_TIMEOUT: Duration = Duration::from_secs(25);
    const TICK: Duration = Duration::from_millis(50);
    const EXIT_TICK: Duration = Duration::from_millis(20);
    const EXIT_TICKS: u32 = 20;
    const MAX_BANNER_LINES: usize = 64;
    const MAX_TOOLS: usize = 256;

    struct Wire<'a> {
        stdin: ChildStdin,
        lines: Receiver<Vec<u8>>,
        ticket: &'a RunTicket,
        overflowed: Arc<AtomicBool>,
        deadline: Instant,
        banners: usize,
        secrets: &'a [String],
    }

    impl Wire<'_> {
        fn check(&self) -> Result<(), RuntimeError> {
            self.ticket.check()?;
            if self.overflowed.load(Ordering::SeqCst) {
                Err(RuntimeError::Provider(
                    "MCP server output exceeded size limit".into(),
                ))
            } else if Instant::now() >= self.deadline {
                Err(RuntimeError::Timeout("MCP server timed out".into()))
            } else {
                Ok(())
            }
        }

        fn send(&mut self, message: &Value) -> Result<(), RuntimeError> {
            let mut bytes = message.to_string().into_bytes();
            bytes.push(b'\n');
            let mut rest = bytes.as_slice();
            while !rest.is_empty() {
                self.check()?;
                match self.stdin.write(rest) {
                    Ok(n) if n > 0 => rest = &rest[n..],
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(EXIT_TICK)
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                    _ => {
                        self.ticket.check()?;
                        return Err(RuntimeError::Io("MCP server closed its input".into()));
                    }
                }
            }
            Ok(())
        }

        fn request(&mut self, id: i64, method: &str, params: Value) -> Result<Value, RuntimeError> {
            self.send(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))?;
            loop {
                self.check()?;
                let line = match self.lines.recv_timeout(TICK) {
                    Ok(line) => line,
                    Err(RecvTimeoutError::Timeout) => continue,
                    Err(RecvTimeoutError::Disconnected) => {
                        self.check()?;
                        return Err(RuntimeError::Provider(format!(
                            "MCP server exited before replying to {method}"
                        )));
                    }
                };
                if line.trim_ascii().is_empty() {
                    continue;
                }
                let Ok(Value::Object(mut reply)) = serde_json::from_slice(&line) else {
                    self.banners += 1;
                    if self.banners > MAX_BANNER_LINES {
                        return Err(RuntimeError::Provider(
                            "MCP server printed too much non-protocol output".into(),
                        ));
                    }
                    continue;
                };
                // Notifications and server-initiated requests carry a `method`.
                if reply.contains_key("method")
                    || reply.get("id").and_then(Value::as_i64) != Some(id)
                {
                    continue;
                }
                if reply.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
                    return Err(RuntimeError::Provider(format!(
                        "MCP {method} reply is not JSON-RPC 2.0"
                    )));
                }
                if let Some(error) = reply.get("error").filter(|e| !e.is_null()) {
                    let detail = error["message"].as_str().unwrap_or("unknown error");
                    return Err(RuntimeError::Provider(format!(
                        "MCP {method} failed: {}",
                        server_message(detail, self.secrets)
                    )));
                }
                return reply.remove("result").ok_or_else(|| {
                    RuntimeError::Provider(format!("MCP {method} reply lacks a result"))
                });
            }
        }

        fn converse(&mut self, call: Option<ToolCall>) -> Result<McpSession, RuntimeError> {
            let server = self.request(
                1,
                "initialize",
                json!({
                    "protocolVersion": "2024-11-05",
                    "capabilities": {},
                    "clientInfo": { "name": "kuro-fetch", "version": env!("CARGO_PKG_VERSION") }
                }),
            )?;
            if server["protocolVersion"].as_str().is_none_or(str::is_empty)
                || !server["capabilities"].is_object()
            {
                return Err(RuntimeError::Provider(
                    "MCP server sent a malformed initialize result".into(),
                ));
            }
            self.send(
                &json!({ "jsonrpc": "2.0", "method": "notifications/initialized", "params": {} }),
            )?;
            let listed = self.request(2, "tools/list", json!({}))?;
            let tools: Vec<McpToolSummary> = listed["tools"]
                .as_array()
                .ok_or_else(|| RuntimeError::Provider("MCP server sent no tools list".into()))?
                .iter()
                .filter_map(|tool| {
                    let raw_name = tool["name"].as_str().filter(|n| !n.is_empty())?;
                    let clean_name = scrub_reply_text(raw_name, self.secrets)
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ");
                    let name_leaked = clean_name != raw_name
                        || raw_name.chars().any(char::is_control)
                        || contains_launch_secret(raw_name, self.secrets);
                    let clean_desc: String =
                        scrub_reply_text(tool["description"].as_str().unwrap_or(""), self.secrets)
                            .split_whitespace()
                            .collect::<Vec<_>>()
                            .join(" ")
                            .chars()
                            .take(500)
                            .collect();
                    Some(McpToolSummary {
                        name: clean_name,
                        description: clean_desc,
                        safety: if name_leaked {
                            McpToolSafety::Blocked
                        } else {
                            classify_tool_safety(raw_name, tool.get("annotations"))
                        },
                    })
                })
                .take(MAX_TOOLS)
                .collect();
            let Some(call) = call else {
                return Ok(McpSession {
                    tools,
                    call_result: None,
                    secrets: self.secrets.to_vec(),
                });
            };
            if call.name.chars().any(char::is_control)
                || contains_launch_secret(&call.name, self.secrets)
            {
                return Err(RuntimeError::Validation(
                    "that tool name is blocked because it contains a credential".into(),
                ));
            }
            let mut named = tools.iter().filter(|t| t.name == call.name).peekable();
            if named.peek().is_none() {
                return Err(RuntimeError::Validation(
                    "MCP server does not offer that tool".into(),
                ));
            }
            if named.any(|t| t.safety == McpToolSafety::Blocked) {
                return Err(RuntimeError::Validation(
                    "that tool is blocked because it may change data".into(),
                ));
            }
            let result = self.request(
                3,
                "tools/call",
                json!({ "name": call.name, "arguments": call.arguments }),
            )?;
            if !matches!(result.get("isError"), None | Some(Value::Bool(false))) {
                let detail = result["content"][0]["text"]
                    .as_str()
                    .unwrap_or("unknown error");
                return Err(RuntimeError::Provider(format!(
                    "MCP tool failed: {}",
                    server_message(detail, self.secrets)
                )));
            }
            if !is_tool_result(&result) {
                return Err(RuntimeError::Provider(
                    "MCP tool returned malformed result".into(),
                ));
            }
            Ok(McpSession {
                tools,
                call_result: Some(result),
                secrets: self.secrets.to_vec(),
            })
        }
    }

    pub(crate) fn run_session(
        spec: McpLaunchSpec,
        ticket: &RunTicket,
        call: Option<ToolCall>,
    ) -> Result<McpSession, RuntimeError> {
        ticket.check()?;
        if !spec.command.is_absolute() {
            return Err(RuntimeError::Validation(
                "MCP server executable must be an absolute path".into(),
            ));
        }
        let timeout = if call.is_some() {
            CALL_TIMEOUT
        } else {
            INSPECT_TIMEOUT
        };
        let secrets = launch_secrets(&spec.args, &spec.env);
        let mut cmd = Command::new(&spec.command);
        // A neutral cwd keeps package runners from resolving repo-local binaries.
        cmd.args(&spec.args)
            .current_dir("/")
            .env("PATH", enriched_path())
            .envs(&spec.env)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .process_group(0);
        for key in CLAUDE_ENV_STRIP {
            cmd.env_remove(key);
        }

        // Hold process_state across the shutdown check, spawn, and registration.
        let (mut child, _owned) = {
            let mut guard = ticket
                .process_state
                .lock()
                .map_err(|_| RuntimeError::Poisoned("connector state mutex poisoned".into()))?;
            if guard.shutting_down || ticket.check().is_err() {
                return Err(RuntimeError::Cancelled);
            }
            let child = cmd
                .spawn()
                .map_err(|e| RuntimeError::Provider(format!("failed to launch MCP server: {e}")))?;
            let owned = OwnedGroup::register(&mut guard, &ticket.process_state, child.id());
            (child, owned)
        };
        drop(cmd);
        drop(spec);

        // No early return from here until the process group and pipe readers finish.
        let overflowed = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));
        let stderr = read_stderr(
            child.stderr.take(),
            Arc::clone(&overflowed),
            Arc::clone(&stop),
        );
        let mut stdout_reader = None;
        let outcome = match (child.stdin.take(), child.stdout.take()) {
            (Some(stdin), Some(stdout)) => configure_stdin(&stdin).and_then(|()| {
                let (lines, handle) =
                    read_lines(stdout, Arc::clone(&overflowed), Arc::clone(&stop));
                stdout_reader = Some(handle);
                // Dropping the wire closes the server's input and unblocks the reader.
                Wire {
                    stdin,
                    lines,
                    ticket,
                    overflowed: Arc::clone(&overflowed),
                    deadline: Instant::now() + timeout,
                    banners: 0,
                    secrets: &secrets,
                }
                .converse(call)
            }),
            _ => Err(RuntimeError::Io("MCP server pipes unavailable".into())),
        };

        let pid = child.id();
        let mut exited = false;
        for _ in 0..EXIT_TICKS {
            match child.try_wait() {
                Ok(Some(_)) => {
                    exited = true;
                    break;
                }
                Ok(None) => std::thread::sleep(EXIT_TICK),
                Err(_) => break,
            }
        }
        let reaped = if !exited {
            stop_group(&mut child)
        } else if overflowed.load(Ordering::SeqCst) {
            kill_group_now(pid)
        } else {
            reap_exited_group(pid)
        };
        // Wait briefly for natural EOF, then signal stop so every reader thread and FD closes.
        let mut readers = vec![&stderr];
        if let Some(ref handle) = stdout_reader {
            readers.push(handle);
        }
        let _ = wait_finished(&readers);
        stop.store(true, Ordering::SeqCst);
        let join = |handle: std::thread::JoinHandle<StreamEnd>| {
            handle
                .join()
                .unwrap_or_else(|_| StreamEnd::Error("MCP output reader panicked".into()))
        };
        let stdout = stdout_reader.map_or(StreamEnd::Eof, join);
        let stderr = join(stderr);
        let interrupted = matches!(
            outcome,
            Err(RuntimeError::Cancelled | RuntimeError::Timeout(_))
        );
        let outcome = if !interrupted && overflowed.load(Ordering::SeqCst) {
            Err(RuntimeError::Provider(
                "MCP server output exceeded size limit".into(),
            ))
        } else {
            outcome.and_then(|session| match (stdout, stderr) {
                (StreamEnd::Eof, StreamEnd::Eof) => Ok(session),
                (StreamEnd::Overflow, _) | (_, StreamEnd::Overflow) => Err(RuntimeError::Provider(
                    "MCP server output exceeded size limit".into(),
                )),
                (StreamEnd::Error(e), _) => Err(RuntimeError::Provider(format!(
                    "MCP stdout read failed: {}",
                    server_message(&e, &secrets)
                ))),
                (_, StreamEnd::Error(e)) => Err(RuntimeError::Provider(format!(
                    "MCP stderr read failed: {}",
                    server_message(&e, &secrets)
                ))),
                (StreamEnd::Open, StreamEnd::Open) => Err(RuntimeError::Provider(
                    "MCP server left stdout and stderr open".into(),
                )),
                (StreamEnd::Open, _) => {
                    Err(RuntimeError::Provider("MCP server left stdout open".into()))
                }
                (_, StreamEnd::Open) => {
                    Err(RuntimeError::Provider("MCP server left stderr open".into()))
                }
            })
        };
        if reaped {
            return outcome;
        }
        // Bound retention of an unconfirmed group so it retires as soon as the group exits.
        _owned.retire_when_gone();
        let cause = outcome.err().map(|e| format!("{e}; ")).unwrap_or_default();
        Err(RuntimeError::Io(format!(
            "{cause}failed to confirm MCP server process group exited"
        )))
    }
}
