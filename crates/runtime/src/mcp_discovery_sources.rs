//! Where each supported app keeps its MCP server list under the user home, and how to read it.

use serde_json::{Map, Value};
use std::path::Path;

use super::config_fs::read_confined;

#[derive(Clone, Copy)]
enum Format {
    /// Top-level `mcpServers` object.
    Json,
    /// `~/.claude.json`: user scope plus per-project `projects.<path>.mcpServers`.
    ClaudeCode,
    /// `~/.codex/config.toml`: `[mcp_servers.<name>]` tables.
    CodexToml,
}

const SOURCES: [(&str, &str, Format); 6] = [
    ("claude-code", ".claude.json", Format::ClaudeCode),
    (
        "antigravity",
        ".gemini/config/mcp_config.json",
        Format::Json,
    ),
    ("cursor", ".cursor/mcp.json", Format::Json),
    (
        "claude-desktop",
        "Library/Application Support/Claude/claude_desktop_config.json",
        Format::Json,
    ),
    ("gemini", ".gemini/settings.json", Format::Json),
    ("codex", ".codex/config.toml", Format::CodexToml),
];

/// `~/.claude.json` also holds per-project history, so it can reach several megabytes.
const MAX_CONFIG_BYTES: u64 = 32 * 1024 * 1024;

pub(super) fn source_clients() -> impl Iterator<Item = &'static str> {
    SOURCES.iter().map(|(client, _, _)| *client)
}

fn take_object(value: Option<&mut Value>) -> Map<String, Value> {
    match value.map(Value::take) {
        Some(Value::Object(map)) => map,
        _ => Map::new(),
    }
}

/// Server entries for one app, one per name in a stable order. For Claude Code the user scope
/// wins over project scopes, which are read in path order.
pub(super) fn read_entries(home: &Path, source_client: &str) -> Option<Vec<(String, Value)>> {
    let (_, relative, format) = SOURCES
        .iter()
        .find(|(client, _, _)| *client == source_client)?;
    let bytes = read_confined(home, relative, MAX_CONFIG_BYTES)?;
    let mut root: Value = match format {
        Format::CodexToml => {
            let text = std::str::from_utf8(&bytes).ok()?;
            let table: toml::Table = toml::from_str(text).ok()?;
            serde_json::to_value(table).ok()?
        }
        Format::Json | Format::ClaudeCode => serde_json::from_slice(&bytes).ok()?,
    };
    let key = match format {
        Format::CodexToml => "mcp_servers",
        Format::Json | Format::ClaudeCode => "mcpServers",
    };
    let mut scopes = vec![take_object(root.get_mut(key))];
    if matches!(format, Format::ClaudeCode)
        && let Some(Value::Object(projects)) = root.get_mut("projects")
    {
        scopes.extend(
            projects
                .values_mut()
                .map(|project| take_object(project.get_mut("mcpServers"))),
        );
    }
    let mut seen = std::collections::HashSet::new();
    Some(
        scopes
            .into_iter()
            .flatten()
            .filter(|(name, _)| seen.insert(name.clone()))
            .collect(),
    )
}
