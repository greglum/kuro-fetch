use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::time::Duration;

#[cfg(target_os = "macos")]
use std::io::Write;
#[cfg(target_os = "macos")]
use std::process::{Command, Stdio};
#[cfg(target_os = "macos")]
use std::sync::Arc;
#[cfg(target_os = "macos")]
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(target_os = "macos")]
use std::time::Instant;

#[cfg(target_os = "macos")]
use crate::ai_process::{
    MAX_PROBE_OUTPUT_BYTES, OUTPUT_LIMIT_ERR, SHORT_POLL, drain, finish_stream, signal_group,
    stop_group, wait_finished,
};
#[cfg(target_os = "macos")]
use crate::ai_providers::enriched_path;
#[cfg(target_os = "macos")]
use crate::mcp_connect::resolve_mcp_binary;

const PROBE_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpProbeResult {
    pub ok: bool,
    pub binary_path: String,
    pub tool_count: i64,
    pub detail: String,
}

fn parse_probe_responses(stdout: &str) -> Result<i64, String> {
    let mut tool_count: Option<i64> = None;
    let mut call_ok = false;

    for line in stdout.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let msg: Value =
            serde_json::from_str(line).map_err(|e| format!("Invalid JSON-RPC output: {e}"))?;
        if let Some(err) = msg.get("error") {
            return Err(format!("MCP returned JSON-RPC error: {err}"));
        }
        match msg.get("id").and_then(Value::as_i64) {
            Some(2) => {
                let len = msg
                    .get("result")
                    .and_then(|r| r.get("tools"))
                    .and_then(Value::as_array)
                    .map(|arr| arr.len() as i64)
                    .ok_or_else(|| "Missing tools list from kuro-fetch-mcp".to_string())?;
                tool_count = Some(len);
            }
            Some(3) => {
                let is_err = msg
                    .get("result")
                    .and_then(|r| r.get("isError"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                if is_err {
                    return Err("Read-only list_activity probe failed".to_string());
                }
                call_ok = true;
            }
            _ => {}
        }
    }

    let count = tool_count.ok_or_else(|| "MCP server did not reply to tools/list".to_string())?;
    if !call_ok {
        return Err("MCP server did not reply to read-only list_activity call".to_string());
    }
    Ok(count)
}

#[cfg(target_os = "macos")]
fn probe_requests() -> String {
    let msgs = [
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": { "name": "kuro-fetch-probe", "version": "1.0" }
            }
        }),
        json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized",
            "params": {}
        }),
        json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/list",
            "params": {}
        }),
        json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "list_activity",
                "arguments": { "limit": 1 }
            }
        }),
    ];
    let mut out = msgs
        .into_iter()
        .map(|m| m.to_string())
        .collect::<Vec<_>>()
        .join("\n");
    out.push('\n');
    out
}

#[cfg(target_os = "macos")]
fn probe_binary(binary_path: String) -> McpProbeResult {
    let fail = |detail: String| McpProbeResult {
        ok: false,
        binary_path: binary_path.clone(),
        tool_count: 0,
        detail,
    };

    let Ok(dir) = tempfile::tempdir() else {
        return fail("Failed to create temp directory for MCP probe".to_string());
    };
    let db_path = dir.path().join("probe.db");

    let mut cmd = Command::new(&binary_path);
    cmd.args(["--db", db_path.to_string_lossy().as_ref()])
        .env("PATH", enriched_path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return fail(format!("Failed to spawn MCP server: {e}")),
    };
    let pid = child.id();

    let writer = child.stdin.take().map(|mut stdin| {
        let payload = probe_requests();
        std::thread::spawn(move || {
            let _ = stdin.write_all(payload.as_bytes());
        })
    });

    let overflowed = Arc::new(AtomicBool::new(false));
    let stdout = drain(
        child.stdout.take(),
        MAX_PROBE_OUTPUT_BYTES,
        Arc::clone(&overflowed),
    );
    let stderr = drain(
        child.stderr.take(),
        MAX_PROBE_OUTPUT_BYTES,
        Arc::clone(&overflowed),
    );
    let deadline = Instant::now() + PROBE_TIMEOUT;

    let status = loop {
        if overflowed.load(Ordering::SeqCst) {
            stop_group(&mut child);
            return fail(OUTPUT_LIMIT_ERR.to_string());
        }
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) if Instant::now() >= deadline => {
                stop_group(&mut child);
                return fail("MCP probe timed out after 5 seconds".to_string());
            }
            Ok(None) => std::thread::sleep(SHORT_POLL),
            Err(e) => {
                stop_group(&mut child);
                return fail(format!("Failed waiting for MCP server: {e}"));
            }
        }
    };

    while !(stdout.is_finished() && stderr.is_finished()) {
        if overflowed.load(Ordering::SeqCst) {
            signal_group(pid, "-KILL");
            let _ = wait_finished(&[&stdout, &stderr]);
            return fail(OUTPUT_LIMIT_ERR.to_string());
        }
        if Instant::now() >= deadline {
            signal_group(pid, "-KILL");
            let _ = wait_finished(&[&stdout, &stderr]);
            return fail("MCP probe timed out waiting for output".to_string());
        }
        std::thread::sleep(SHORT_POLL);
    }
    if let Some(w) = writer.filter(|w| w.is_finished()) {
        let _ = w.join();
    }

    let out = match finish_stream(stdout) {
        Ok(s) => s,
        Err(e) => return fail(e),
    };
    let err = finish_stream(stderr).unwrap_or_default();
    if !status.success() {
        let msg = if err.trim().is_empty() {
            format!(
                "MCP server exited with code {}",
                status.code().unwrap_or(-1)
            )
        } else {
            err.trim().to_string()
        };
        return fail(msg);
    }

    match parse_probe_responses(&out) {
        Ok(count) => McpProbeResult {
            ok: true,
            binary_path,
            tool_count: count,
            detail: format!("Verified {count} MCP tools on isolated temp DB"),
        },
        Err(msg) => fail(msg),
    }
}

pub fn probe_bundled_mcp_server() -> McpProbeResult {
    let _ = PROBE_TIMEOUT;
    #[cfg(target_os = "macos")]
    {
        let (binary_path, exists) = resolve_mcp_binary();
        if !exists {
            return McpProbeResult {
                ok: false,
                binary_path,
                tool_count: 0,
                detail: "Bundled kuro-fetch-mcp binary not found next to app executable"
                    .to_string(),
            };
        }
        probe_binary(binary_path)
    }
    #[cfg(not(target_os = "macos"))]
    {
        McpProbeResult {
            ok: false,
            binary_path: "kuro-fetch-mcp".to_string(),
            tool_count: 0,
            detail: "Bundled MCP probe requires macOS desktop".to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_initialize_tools_and_read_only_activity_probe() {
        let sample = concat!(
            "{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"protocolVersion\":\"2024-11-05\"}}\n",
            "{\"jsonrpc\":\"2.0\",\"id\":2,\"result\":{\"tools\":[{\"name\":\"get_week\"},{\"name\":\"list_activity\"}]}}\n",
            "{\"jsonrpc\":\"2.0\",\"id\":3,\"result\":{\"content\":[{\"type\":\"text\",\"text\":\"[]\"}]}}\n"
        );
        assert_eq!(parse_probe_responses(sample).unwrap(), 2);
        assert!(parse_probe_responses("{\"jsonrpc\":\"2.0\",\"id\":2,\"result\":{}}\n").is_err());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn missing_binary_probe_fails_cleanly_without_panicking() {
        let res = probe_binary("/nonexistent/path/kuro-fetch-mcp".to_string());
        assert!(!res.ok);
        assert_eq!(res.tool_count, 0);
        assert!(res.detail.contains("Failed to spawn"), "{res:?}");
    }
}
