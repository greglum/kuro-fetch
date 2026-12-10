mod schemas;
mod schemas_extra;
mod tools;
mod tools_extra;

use kuro_fetch_core::{Store, resolve_default_db_path};
use serde_json::{Value, json};
use std::io::{self, BufRead, Write};
use std::path::PathBuf;

struct CliArgs {
    db_path: PathBuf,
    actor_override: Option<String>,
}

fn parse_cli_args() -> Result<CliArgs, kuro_fetch_core::CoreError> {
    parse_cli_args_from(std::env::args().skip(1))
}

fn parse_cli_args_from<I: IntoIterator<Item = String>>(
    iter: I,
) -> Result<CliArgs, kuro_fetch_core::CoreError> {
    let mut db_path = None;
    let mut actor_override = None;
    let mut args = iter.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--db" => {
                let path = args.next().filter(|p| {
                    let t = p.trim();
                    !t.is_empty() && !t.starts_with("--")
                });
                let Some(path) = path else {
                    return Err(kuro_fetch_core::CoreError::Validation(
                        "missing value for --db".to_string(),
                    ));
                };
                db_path = Some(PathBuf::from(path));
            }
            "--actor" => {
                let raw = args.next().filter(|r| {
                    let t = r.trim();
                    !t.is_empty() && !t.starts_with('-')
                });
                let Some(raw) = raw else {
                    return Err(kuro_fetch_core::CoreError::Validation(
                        "missing value for --actor".to_string(),
                    ));
                };
                actor_override = Some(raw.trim().chars().take(48).collect());
            }
            _ => {}
        }
    }
    let db_path = match db_path {
        Some(path) => path,
        None => resolve_default_db_path()?,
    };
    Ok(CliArgs {
        db_path,
        actor_override,
    })
}

fn sanitize_client_slug(raw: &str) -> Option<String> {
    let mut slug = String::new();
    let mut prev_dash = true;
    for ch in raw.trim().chars() {
        if slug.len() >= 32 {
            break;
        }
        if ch.is_ascii_alphanumeric() || ch == '_' {
            slug.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash {
            slug.push('-');
            prev_dash = true;
        }
    }
    while slug.ends_with('-') {
        slug.pop();
    }
    if slug.is_empty() { None } else { Some(slug) }
}

fn handle_request(store: &mut Store, req: &Value, actor_override: bool) -> Option<Value> {
    let id = req.get("id").cloned();
    let method = req.get("method").and_then(Value::as_str).unwrap_or("");

    // JSON-RPC notifications omit `id` and expect no response.
    let id = id?;

    let result = match method {
        "initialize" => {
            if !actor_override
                && let Some(name) = req
                    .get("params")
                    .and_then(|p| p.get("clientInfo"))
                    .and_then(|c| c.get("name"))
                    .and_then(Value::as_str)
                && let Some(slug) = sanitize_client_slug(name)
            {
                store.set_actor(&format!("mcp:{slug}"));
            }
            Ok(json!({
                "protocolVersion": "2024-11-05",
                "capabilities": { "tools": {} },
                "serverInfo": {
                    "name": "kuro-fetch-mcp",
                    "version": env!("CARGO_PKG_VERSION")
                }
            }))
        }
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": tools::tool_definitions() })),
        "tools/call" => {
            let params = req.get("params").unwrap_or(&Value::Null);
            let name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let args = params.get("arguments").unwrap_or(&Value::Null);
            match tools::call_tool(store, name, args) {
                Ok(payload) => Ok(json!({
                    "content": [{ "type": "text", "text": serde_json::to_string_pretty(&payload).unwrap_or_default() }],
                    "isError": false
                })),
                Err(msg) => Ok(json!({
                    "content": [{ "type": "text", "text": msg }],
                    "isError": true
                })),
            }
        }
        other => Err((-32601, format!("method not found: {other}"))),
    };

    Some(match result {
        Ok(res) => json!({ "jsonrpc": "2.0", "id": id, "result": res }),
        Err((code, message)) => json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": code, "message": message }
        }),
    })
}

fn main() {
    let cli = match parse_cli_args() {
        Ok(args) => args,
        Err(e) => {
            eprintln!("kuro-fetch-mcp: failed to prepare database: {e}");
            std::process::exit(1);
        }
    };
    let mut store = match Store::open(&cli.db_path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!(
                "kuro-fetch-mcp: failed to open {}: {e}",
                cli.db_path.display()
            );
            std::process::exit(1);
        }
    };

    let actor_override = cli.actor_override.is_some();
    store.set_actor(cli.actor_override.as_deref().unwrap_or("mcp"));

    let stdin = io::stdin();
    let mut stdout = io::stdout().lock();
    for line in stdin.lock().lines() {
        let Ok(raw) = line else { break };
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let response = match serde_json::from_str::<Value>(trimmed) {
            Ok(req) => handle_request(&mut store, &req, actor_override),
            Err(e) => Some(json!({
                "jsonrpc": "2.0",
                "id": Value::Null,
                "error": { "code": -32700, "message": format!("parse error: {e}") }
            })),
        };
        if let Some(resp) = response
            && (writeln!(stdout, "{resp}").is_err() || stdout.flush().is_err())
        {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn mcp_roundtrip_adds_and_searches_blocks_on_shared_db() {
        let dir = tempdir().expect("tempdir");
        let db = dir.path().join("kuro-fetch.db");
        let mut store = Store::open(&db).expect("open");

        let init = handle_request(
            &mut store,
            &json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"clientInfo": {"name": "Claude Code"}}}),
            false,
        )
        .expect("init response");
        assert_eq!(init["result"]["serverInfo"]["name"], "kuro-fetch-mcp");

        let add = handle_request(
            &mut store,
            &json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/call",
                "params": {
                    "name": "add_block",
                    "arguments": { "weekStart": "2026-12-07", "day": "mon", "text": "Verify MCP bridge 1h30" }
                }
            }),
            false,
        )
        .expect("add response");
        assert_eq!(add["result"]["isError"], false);

        let activity = store.list_activity(5).expect("activity");
        assert_eq!(activity[0].actor, "mcp:claude-code");

        let search = handle_request(
            &mut store,
            &json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": {
                    "name": "search_blocks",
                    "arguments": { "query": "bridge" }
                }
            }),
            false,
        )
        .expect("search response");
        let text = search["result"]["content"][0]["text"]
            .as_str()
            .unwrap_or("");
        assert!(text.contains("Verify MCP bridge"));
    }

    #[test]
    fn explicit_actor_override_beats_initialize_client_info() {
        let mut store = Store::open_in_memory().expect("open");
        store.set_actor("mcp:codex");
        handle_request(
            &mut store,
            &json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"clientInfo": {"name": "Claude Code"}}}),
            true,
        )
        .expect("init");
        handle_request(
            &mut store,
            &json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/call",
                "params": {
                    "name": "add_block",
                    "arguments": { "weekStart": "2026-12-07", "day": "tue", "text": "Override actor check" }
                }
            }),
            true,
        )
        .expect("add");
        let activity = store.list_activity(5).expect("activity");
        assert_eq!(activity[0].actor, "mcp:codex");
    }

    #[test]
    fn cli_args_reject_missing_db_and_actor_values() {
        let missing_actor =
            parse_cli_args_from(["--actor", "--db", "/tmp/isolated.db"].map(str::to_string));
        assert!(missing_actor.is_err());

        assert!(parse_cli_args_from(["--db".to_string()]).is_err());
        assert!(parse_cli_args_from(["--actor".to_string()]).is_err());

        let valid = parse_cli_args_from(
            ["--actor", "mcp:codex", "--db", "/tmp/isolated.db"].map(str::to_string),
        )
        .expect("valid cli args");
        assert_eq!(valid.db_path, PathBuf::from("/tmp/isolated.db"));
        assert_eq!(valid.actor_override.as_deref(), Some("mcp:codex"));
    }
}
