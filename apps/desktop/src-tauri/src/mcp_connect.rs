use serde::Serialize;
use serde_json::json;
use std::path::{Component, Path, PathBuf};
use tauri::State;

use crate::AppState;
use crate::ai_providers::resolve_binary;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct McpClientCommand {
    pub id: String,
    pub label: String,
    pub command: String,
    pub note: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptRecipe {
    pub id: String,
    pub title: String,
    pub prompt: String,
}

#[derive(Debug, Clone, Serialize)]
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

fn shell_quote(raw: &str) -> String {
    if !raw.is_empty()
        && raw
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '-' | '_' | '.' | ':'))
    {
        return raw.to_string();
    }
    format!("'{}'", raw.replace('\'', "'\\''"))
}

fn resolve_abs_db_path(db_path: &Path) -> PathBuf {
    let joined = if db_path.is_absolute() {
        db_path.to_path_buf()
    } else if let Ok(cwd) = std::env::current_dir() {
        cwd.join(db_path)
    } else {
        db_path.to_path_buf()
    };
    let mut out = PathBuf::new();
    for comp in joined.components() {
        if !matches!(comp, Component::CurDir) {
            out.push(comp);
        }
    }
    out
}

pub fn build_mcp_connect_info(db_path: &Path) -> McpConnectInfo {
    let (mcp_bin_path, mcp_bin_exists) = resolve_mcp_binary();
    let translocated = mcp_bin_path.contains("/AppTranslocation/");
    let custom_db_env = std::env::var_os("KURO_FETCH_DB").is_some();
    let abs_db = resolve_abs_db_path(db_path);
    let db_str = abs_db.to_string_lossy().to_string();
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

    #[test]
    fn relative_db_paths_resolve_to_absolute_paths() {
        let abs = resolve_abs_db_path(Path::new("./data/kuro.db"));
        assert!(abs.is_absolute(), "expected absolute path, got {abs:?}");
        assert!(abs.ends_with("data/kuro.db"), "{abs:?}");
        assert_eq!(
            resolve_abs_db_path(Path::new("/tmp/test-kuro.db")),
            PathBuf::from("/tmp/test-kuro.db")
        );
    }
}
