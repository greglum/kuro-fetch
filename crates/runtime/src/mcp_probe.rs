use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::time::Duration;

#[cfg(target_os = "macos")]
use std::process::Command;

#[cfg(target_os = "macos")]
use crate::ai_process::{MAX_PROBE_OUTPUT_BYTES, OUTPUT_LIMIT_ERR};
#[cfg(target_os = "macos")]
use crate::ai_process_probe::{ProbeError, TimeoutPhase, run_short_process_with_limit};
#[cfg(target_os = "macos")]
use crate::mcp_connect::resolve_mcp_binary;

const PROBE_TIMEOUT: Duration = Duration::from_secs(5);
/// Sent in `initialize` and required back from the bundled server.
const PROTOCOL_VERSION: &str = "2024-11-05";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpProbeResult {
    pub ok: bool,
    pub binary_path: String,
    pub tool_count: i64,
    pub detail: String,
}

/// All three requests need a successful reply whose result proves the step worked.
fn parse_probe_responses(stdout: &str) -> Result<i64, String> {
    let mut replies: [Option<Value>; 3] = [None, None, None];
    let mut seen_ids = HashSet::new();

    for line in stdout.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let mut msg: Value =
            serde_json::from_str(line).map_err(|e| format!("Invalid JSON-RPC output: {e}"))?;
        if msg.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
            return Err("Invalid JSON-RPC version in MCP reply".to_string());
        }
        if let Some(id_val) = msg.get("id").filter(|v| !v.is_null()) {
            let id_key = id_val.to_string();
            if !seen_ids.insert(id_key.clone()) {
                return Err(format!("Duplicate MCP reply for id {id_key}"));
            }
        }
        if let Some(err) = msg.get("error") {
            return Err(format!("MCP returned JSON-RPC error: {err}"));
        }
        let slot = match msg.get("id").and_then(Value::as_i64) {
            Some(id @ 1..=3) => id as usize - 1,
            _ => continue,
        };
        if replies[slot].is_some() {
            return Err(format!("Duplicate MCP reply for id {}", slot + 1));
        }
        let result = msg.get_mut("result").map(Value::take);
        replies[slot] =
            Some(result.ok_or_else(|| format!("MCP reply {} lacks a result", slot + 1))?);
    }

    let [init, tools, call] = replies;
    let init = init.ok_or_else(|| "MCP server did not reply to initialize".to_string())?;
    if init["protocolVersion"] != PROTOCOL_VERSION || !init["capabilities"]["tools"].is_object() {
        return Err("MCP initialize reply lacks the expected version or tools".to_string());
    }
    let tools = tools.ok_or_else(|| "MCP server did not reply to tools/list".to_string())?;
    let tools = tools["tools"]
        .as_array()
        .ok_or_else(|| "Missing tools list from kuro-fetch-mcp".to_string())?;
    if !tools.iter().any(|t| t["name"] == "list_activity") {
        return Err("kuro-fetch-mcp does not advertise list_activity".to_string());
    }
    let call =
        call.ok_or_else(|| "MCP server did not reply to read-only list_activity call".to_string())?;
    if !matches!(call.get("isError"), None | Some(Value::Bool(false)))
        || !call["content"].is_array()
    {
        return Err("Read-only list_activity probe failed".to_string());
    }
    Ok(tools.len() as i64)
}

#[cfg(target_os = "macos")]
fn probe_requests() -> String {
    let msgs = [
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": PROTOCOL_VERSION,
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
    cmd.arg("--db").arg(&db_path).env("KURO_FETCH_DB", &db_path);

    let result = run_short_process_with_limit(
        cmd,
        Some(probe_requests()),
        PROBE_TIMEOUT,
        MAX_PROBE_OUTPUT_BYTES,
    );
    let (code, out, err) = match result {
        Ok(output) => output,
        Err(e) => {
            return fail(match e {
                ProbeError::Spawn(e) => format!("Failed to spawn MCP server: {e}"),
                ProbeError::Wait(e) => format!("Failed waiting for MCP server: {e}"),
                ProbeError::Timeout {
                    phase: TimeoutPhase::Exit,
                } => "MCP probe timed out after 5 seconds".to_string(),
                ProbeError::Timeout {
                    phase: TimeoutPhase::Output,
                } => "MCP probe timed out waiting for output".to_string(),
                ProbeError::OutputLimit => OUTPUT_LIMIT_ERR.to_string(),
                ProbeError::Stream(e) => e,
            });
        }
    };
    if code != 0 {
        let msg = if err.trim().is_empty() {
            format!("MCP server exited with code {code}")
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

    const INIT: &str = r#"{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2024-11-05","capabilities":{"tools":{}},"serverInfo":{"name":"kuro-fetch-mcp","version":"0.1.0"}}}"#;
    const TOOLS: &str = r#"{"jsonrpc":"2.0","id":2,"result":{"tools":[{"name":"get_week"},{"name":"list_activity"}]}}"#;
    const CALL: &str = r#"{"jsonrpc":"2.0","id":3,"result":{"content":[{"type":"text","text":"[]"}],"isError":false}}"#;

    #[test]
    fn parses_initialize_tools_and_read_only_activity_probe() {
        let good = [INIT, TOOLS, CALL];
        assert_eq!(parse_probe_responses(&good.join("\n")), Ok(2));

        let call_without_is_error =
            r#"{"jsonrpc":"2.0","id":3,"result":{"content":[{"type":"text","text":"[]"}]}}"#;
        assert_eq!(
            parse_probe_responses(&[INIT, TOOLS, call_without_is_error].join("\n")),
            Ok(2)
        );

        let corruptions = [
            (0, "2024-11-05", "1999-01-01"),
            (0, r#"{"tools":{}}"#, "{}"),
            (0, r#""result""#, r#""other""#),
            (0, r#""jsonrpc":"2.0","#, ""),
            (0, r#""jsonrpc":"2.0""#, r#""jsonrpc":"1.0""#),
            (1, "list_activity", "list_other"),
            (1, r#""tools":["#, r#""other":["#),
            (1, r#""result""#, r#""error""#),
            (2, r#""content""#, r#""other""#),
            (2, r#""isError":false"#, r#""isError":true"#),
            (2, r#""isError":false"#, r#""isError":"true""#),
            (2, r#""isError":false"#, r#""isError":1"#),
            (2, r#""isError":false"#, r#""isError":null"#),
            (2, r#""result""#, r#""other""#),
        ];
        for (index, from, to) in corruptions {
            let mut lines = good.map(str::to_string);
            lines[index] = lines[index].replace(from, to);
            assert_ne!(lines[index], good[index]);
            assert!(
                parse_probe_responses(&lines.join("\n")).is_err(),
                "{from} -> {to}"
            );
        }
        let extra_id4 = r#"{"jsonrpc":"2.0","id":4,"result":{}}"#;
        for dup in [INIT, CALL, extra_id4] {
            let mut lines = good.to_vec();
            lines.push(dup);
            if dup == extra_id4 {
                lines.push(dup);
            }
            assert!(parse_probe_responses(&lines.join("\n")).is_err());
        }
        for missing in 0..good.len() {
            let mut lines = good.to_vec();
            lines.remove(missing);
            assert!(parse_probe_responses(&lines.join("\n")).is_err());
        }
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
