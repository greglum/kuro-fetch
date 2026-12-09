use kuro_fetch_core::settings::DEFAULT_OLLAMA_URL;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use tauri::State;

use crate::AppState;
use crate::commands::run_store;
use crate::ollama_http::ollama_http_json;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiProviderStatus {
    pub id: String,
    pub label: String,
    pub kind: String,
    pub installed: bool,
    pub logged_in: bool,
    pub ready: bool,
    pub version: Option<String>,
    pub detail: String,
    pub models: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpClientCommand {
    pub id: String,
    pub label: String,
    pub command: String,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptRecipe {
    pub id: String,
    pub title: String,
    pub prompt: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpConnectInfo {
    pub mcp_bin_path: String,
    pub mcp_bin_exists: bool,
    pub translocated: bool,
    pub db_path: String,
    pub custom_db_env: bool,
    pub clients: Vec<McpClientCommand>,
    pub desktop_config_json: String,
    pub prompt_recipes: Vec<PromptRecipe>,
}

pub(crate) fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

pub(crate) fn enriched_path() -> String {
    let mut parts: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|raw| std::env::split_paths(&raw).collect())
        .unwrap_or_default();
    if let Some(home) = home_dir() {
        parts.push(home.join(".local/bin"));
        parts.push(home.join(".cargo/bin"));
    }
    parts.push(PathBuf::from("/opt/homebrew/bin"));
    parts.push(PathBuf::from("/usr/local/bin"));
    std::env::join_paths(parts)
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default()
}

pub(crate) fn resolve_binary(name: &str) -> Option<PathBuf> {
    for dir in std::env::split_paths(&enriched_path()) {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn resolve_mcp_binary() -> (String, bool) {
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let sibling = dir.join("kuro-fetch-mcp");
        if sibling.is_file() {
            return (sibling.to_string_lossy().to_string(), true);
        }
    }
    if let Some(found) = resolve_binary("kuro-fetch-mcp") {
        return (found.to_string_lossy().to_string(), true);
    }
    ("kuro-fetch-mcp".to_string(), false)
}

pub(crate) fn shell_quote(raw: &str) -> String {
    if !raw.is_empty()
        && raw
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '-' | '_' | '.' | ':'))
    {
        return raw.to_string();
    }
    format!("'{}'", raw.replace('\'', "'\\''"))
}

pub(crate) fn run_short_cmd(
    bin: &Path,
    args: &[&str],
    strip_claude: bool,
) -> Result<(i32, String), String> {
    let mut cmd = Command::new(bin);
    cmd.args(args)
        .env("PATH", enriched_path())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if strip_claude {
        for key in [
            "CLAUDECODE",
            "CLAUDE_CODE_SESSION_ID",
            "CLAUDE_CODE_MESSAGING_SOCKET",
            "CLAUDE_CODE_ENTRYPOINT",
        ] {
            cmd.env_remove(key);
        }
    }
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    let deadline = Instant::now() + Duration::from_secs(5);
    let status = loop {
        match child.try_wait().map_err(|e| e.to_string())? {
            Some(status) => break status,
            None if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("timed out checking CLI status".to_string());
            }
            None => std::thread::sleep(Duration::from_millis(25)),
        }
    };
    let mut out = String::new();
    if let Some(mut stdout) = child.stdout.take() {
        let _ = stdout.read_to_string(&mut out);
    }
    let mut err = String::new();
    if let Some(mut stderr) = child.stderr.take() {
        let _ = stderr.read_to_string(&mut err);
    }
    let combined = if out.trim().is_empty() { err } else { out };
    Ok((status.code().unwrap_or(-1), combined.trim().to_string()))
}

fn check_claude() -> AiProviderStatus {
    let Some(bin) = resolve_binary("claude") else {
        return AiProviderStatus {
            id: "claude".into(),
            label: "Claude Code".into(),
            kind: "cli".into(),
            installed: false,
            logged_in: false,
            ready: false,
            version: None,
            detail: "Install Claude Code (`claude`) to use CLI or MCP".into(),
            models: vec![],
        };
    };
    let version = run_short_cmd(&bin, &["--version"], true)
        .ok()
        .map(|(_, out)| out.lines().next().unwrap_or("").trim().to_string())
        .filter(|s| !s.is_empty());
    let auth = run_short_cmd(&bin, &["auth", "status", "--json"], true);
    let (logged_in, detail) = match auth {
        Ok((0, json_str)) => {
            let parsed = serde_json::from_str::<Value>(&json_str).ok();
            let logged = parsed
                .as_ref()
                .and_then(|v| v.get("loggedIn"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let method = parsed
                .as_ref()
                .and_then(|v| v.get("authMethod"))
                .and_then(Value::as_str)
                .unwrap_or("CLI login");
            if logged {
                (true, format!("Signed in via {method}"))
            } else {
                (false, "Run `claude auth login` in terminal".into())
            }
        }
        _ => (false, "Run `claude auth login` to authenticate".into()),
    };
    AiProviderStatus {
        id: "claude".into(),
        label: "Claude Code".into(),
        kind: "cli".into(),
        installed: true,
        logged_in,
        ready: logged_in,
        version,
        detail,
        models: vec![],
    }
}

fn check_codex() -> AiProviderStatus {
    let Some(bin) = resolve_binary("codex") else {
        return AiProviderStatus {
            id: "codex".into(),
            label: "Codex".into(),
            kind: "cli".into(),
            installed: false,
            logged_in: false,
            ready: false,
            version: None,
            detail: "Install Codex CLI (`codex`)".into(),
            models: vec![],
        };
    };
    let version = run_short_cmd(&bin, &["--version"], false)
        .ok()
        .map(|(_, out)| out.lines().next().unwrap_or("").trim().to_string())
        .filter(|s| !s.is_empty());
    let (logged_in, detail) = match run_short_cmd(&bin, &["login", "status"], false) {
        Ok((0, msg)) => (
            true,
            if msg.is_empty() {
                "Logged in".into()
            } else {
                msg
            },
        ),
        _ => (false, "Run `codex login` in terminal".into()),
    };
    AiProviderStatus {
        id: "codex".into(),
        label: "Codex".into(),
        kind: "cli".into(),
        installed: true,
        logged_in,
        ready: logged_in,
        version,
        detail,
        models: vec![],
    }
}

fn check_simple_cli(id: &str, label: &str, bin_name: &str, hint: &str) -> AiProviderStatus {
    let Some(bin) = resolve_binary(bin_name) else {
        return AiProviderStatus {
            id: id.into(),
            label: label.into(),
            kind: "cli".into(),
            installed: false,
            logged_in: false,
            ready: false,
            version: None,
            detail: format!("Install `{bin_name}` CLI"),
            models: vec![],
        };
    };
    let version = run_short_cmd(&bin, &["--version"], false)
        .ok()
        .map(|(_, out)| out.lines().next().unwrap_or("").trim().to_string())
        .filter(|s| !s.is_empty());
    AiProviderStatus {
        id: id.into(),
        label: label.into(),
        kind: "cli".into(),
        installed: true,
        logged_in: true,
        ready: true,
        version,
        detail: hint.into(),
        models: vec![],
    }
}

fn check_ollama(url: &str) -> AiProviderStatus {
    match ollama_http_json(url, "/api/tags", None, Duration::from_secs(2)) {
        Ok(val) => {
            let models: Vec<String> = val
                .get("models")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|m| m.get("name").and_then(Value::as_str))
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default();
            let ready = !models.is_empty();
            let detail = if ready {
                format!("{} local model(s) ready", models.len())
            } else {
                "Running cleanly, pull a model with `ollama pull`".into()
            };
            AiProviderStatus {
                id: "ollama".into(),
                label: "Local Ollama".into(),
                kind: "local".into(),
                installed: true,
                logged_in: true,
                ready,
                version: None,
                detail,
                models,
            }
        }
        Err(_) => AiProviderStatus {
            id: "ollama".into(),
            label: "Local Ollama".into(),
            kind: "local".into(),
            installed: false,
            logged_in: false,
            ready: false,
            version: None,
            detail: format!("Not listening at {url}"),
            models: vec![],
        },
    }
}

#[tauri::command]
pub async fn detect_ai_providers(
    state: State<'_, AppState>,
    ollama_url: Option<String>,
) -> Result<Vec<AiProviderStatus>, String> {
    let saved_url = run_store(&state, |s| s.read_settings())
        .await?
        .ai_ollama_url;
    let url = ollama_url
        .filter(|s| !s.trim().is_empty())
        .or(saved_url)
        .unwrap_or_else(|| DEFAULT_OLLAMA_URL.to_string());
    tauri::async_runtime::spawn_blocking(move || {
        Ok(vec![
            check_claude(),
            check_codex(),
            check_simple_cli(
                "agy",
                "Antigravity",
                "agy",
                "CLI installed (uses native agy login)",
            ),
            check_simple_cli(
                "grok",
                "Grok Build",
                "grok",
                "CLI installed (uses native grok login)",
            ),
            check_ollama(&url),
        ])
    })
    .await
    .map_err(|e| format!("worker join error: {e}"))?
}

pub fn build_mcp_connect_info(db_path: &Path) -> McpConnectInfo {
    let (mcp_bin_path, mcp_bin_exists) = resolve_mcp_binary();
    let translocated = mcp_bin_path.contains("/AppTranslocation/");
    let custom_db_env = std::env::var_os("KURO_FETCH_DB").is_some();
    let db_str = db_path.to_string_lossy().to_string();
    let q_bin = shell_quote(&mcp_bin_path);
    let q_db = shell_quote(&db_str);
    let extra_db_flag = if custom_db_env {
        format!(" --db {q_db}")
    } else {
        String::new()
    };

    let clients = vec![
        McpClientCommand {
            id: "claude".into(),
            label: "Claude Code".into(),
            command: format!("claude mcp add --scope user kuro-fetch -- {q_bin}{extra_db_flag}"),
            note: "Uses --scope user so external sessions work in any folder.".into(),
        },
        McpClientCommand {
            id: "codex".into(),
            label: "Codex".into(),
            command: format!("codex mcp add kuro-fetch -- {q_bin}{extra_db_flag}"),
            note: "Registers kuro-fetch cleanly in ~/.codex/config.toml.".into(),
        },
        McpClientCommand {
            id: "agy".into(),
            label: "Antigravity".into(),
            command: format!("agy mcp add kuro-fetch -- {q_bin}{extra_db_flag}"),
            note: "Adds kuro-fetch as a stdio MCP tool server for `agy`.".into(),
        },
        McpClientCommand {
            id: "grok".into(),
            label: "Grok Build".into(),
            command: format!("grok mcp add kuro-fetch -- {q_bin}{extra_db_flag}"),
            note: "Adds kuro-fetch to `~/.grok` / Cursor MCP config.".into(),
        },
    ];

    let args: Vec<String> = if custom_db_env {
        vec!["--db".into(), db_str.clone()]
    } else {
        vec![]
    };
    let desktop_config_json = serde_json::to_string_pretty(&json!({
        "mcpServers": {
            "kuro-fetch": {
                "command": mcp_bin_path,
                "args": args
            }
        }
    }))
    .unwrap_or_default();

    let prompt_recipes = vec![
        PromptRecipe {
            id: "rebalance".into(),
            title: "Plan this week around meetings".into(),
            prompt: "Inspect my current week via `get_week`, respect every fixed `event`, check daily hours capacity, and rebalance overloaded days or carry-ins across Monday through Friday.".into(),
        },
        PromptRecipe {
            id: "triage".into(),
            title: "Triage stale & carried tasks".into(),
            prompt: "Call `get_stale_items` and `list_icebox`. Suggest which carried tasks to schedule into open capacity, which to move back to backlog, and apply the confirmed plan.".into(),
        },
        PromptRecipe {
            id: "close-day".into(),
            title: "End-of-day close & digest".into(),
            prompt: "Preview `close_day` for today, show me unfinished tasks to carry forward, and summarize shipped work with `mine_week_digest`.".into(),
        },
    ];

    McpConnectInfo {
        mcp_bin_path,
        mcp_bin_exists,
        translocated,
        db_path: db_str,
        custom_db_env,
        clients,
        desktop_config_json,
        prompt_recipes,
    }
}

#[tauri::command]
pub fn get_mcp_connect_info(state: State<'_, AppState>) -> McpConnectInfo {
    build_mcp_connect_info(&state.db_path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mcp_connect_commands_include_required_cli_flags() {
        let info = build_mcp_connect_info(Path::new("/tmp/test-kuro.db"));
        let by_id = |id: &str| {
            info.clients
                .iter()
                .find(|c| c.id == id)
                .map(|c| c.command.clone())
                .unwrap()
        };
        assert!(by_id("claude").starts_with("claude mcp add --scope user kuro-fetch -- "));
        assert!(by_id("codex").starts_with("codex mcp add kuro-fetch -- "));
        assert!(by_id("agy").starts_with("agy mcp add kuro-fetch -- "));
        assert!(by_id("grok").starts_with("grok mcp add kuro-fetch -- "));
    }
}
