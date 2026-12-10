//! Read-only discovery of stdio MCP servers from fixed user-home CLI configs. Repo-local and
//! cwd configs are never read, and env or secret argument values never leave this module.

use kuro_fetch_core::validate_connector_id;
use kuro_fetch_core::week_math::stable_id;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::RuntimeError;
use crate::ai_providers::{enriched_path, home_dir};

#[path = "mcp_discovery_fs.rs"]
mod config_fs;
#[path = "mcp_scrub.rs"]
pub(crate) mod scrub;
#[path = "mcp_discovery_sources.rs"]
mod sources;

use scrub::{
    display_secrets, identity_args, identity_env, is_secret_name, safe_args, scrub_display_text,
};

const SELF_BINARIES: [&str; 2] = ["kuro-fetch-mcp", "weekmark-mcp"];
const SELF_NAMES: [&str; 2] = ["kuro-fetch", "weekmark"];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveredMcpServer {
    /// Persisted dedup key for imported items: app, server name, and configured command only,
    /// so rotating a key or editing an argument does not re-import everything.
    pub connector_id: String,
    /// Hash of the full launch (masked arguments and environment). Never persisted; inspect and
    /// pull pass it back so a config edited after discovery is refused.
    pub config_fingerprint: String,
    pub server_name: String,
    pub source_client: String,
    pub command_display: String,
    pub env_key_names: Vec<String>,
    pub has_secret_env: bool,
}

/// Ephemeral launch data. It holds secrets, so it is not `Serialize` and `Debug` redacts them.
pub(crate) struct McpLaunchSpec {
    pub(crate) command: PathBuf,
    pub(crate) args: Vec<String>,
    pub(crate) env: BTreeMap<String, String>,
}

impl std::fmt::Debug for McpLaunchSpec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let cmd_name = self
            .command
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("");
        f.debug_struct("McpLaunchSpec")
            .field("command", &cmd_name)
            .field("args", &format_args!("{} redacted", self.args.len()))
            .field("env_keys", &self.env.keys().collect::<Vec<_>>())
            .finish()
    }
}

fn basename(raw: &str) -> &str {
    raw.trim_end_matches('/').rsplit('/').next().unwrap_or(raw)
}

fn is_self_reference(name: &str, command: &str, args: &[String]) -> bool {
    // Wrappers quote or punctuate the path they run, as in `cmd="/x/kuro-fetch-mcp";`.
    let norm = |raw: &str| {
        raw.trim_matches([' ', '"', '\'', '`', ';', ',', '(', ')'])
            .to_ascii_lowercase()
            .replace('_', "-")
    };
    let is_own = |raw: &str| {
        let token = norm(raw);
        SELF_NAMES.contains(&token.as_str()) || SELF_BINARIES.contains(&token.as_str())
    };
    is_own(name)
        || is_own(basename(command))
        || args
            .iter()
            .flat_map(|a| {
                a.split(|c: char| {
                    c.is_whitespace()
                        || matches!(c, '=' | '<' | '>' | '|' | '&' | ';' | '"' | '\'' | '`')
                })
            })
            .any(|part| {
                // A directory merely named `kuro-fetch` is data for another server, not this app.
                let token = norm(part);
                let last = basename(&token).split('@').next().unwrap_or("");
                SELF_BINARIES.contains(&last) || SELF_NAMES.contains(&token.as_str())
            })
}

fn string_of(value: &Value) -> Option<String> {
    match value {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

fn is_executable_file(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

fn resolve_executable(raw: &str, home: &Path, env: &BTreeMap<String, String>) -> Option<PathBuf> {
    if let Some(rest) = raw.strip_prefix("~/") {
        let candidate = home.join(rest);
        return is_executable_file(&candidate)
            .then(|| std::fs::canonicalize(&candidate).ok())
            .flatten();
    }
    let path = Path::new(raw);
    if path.is_absolute() {
        return is_executable_file(path)
            .then(|| std::fs::canonicalize(path).ok())
            .flatten();
    }
    if raw.contains('/') {
        return None;
    }
    let configured_dirs = env.get("PATH").into_iter().flat_map(|p| p.split(':'));
    let fallback_dirs = enriched_path().split(':');
    for dir in configured_dirs
        .chain(fallback_dirs)
        .filter(|d| !d.is_empty() && Path::new(d).is_absolute())
    {
        let candidate = Path::new(dir).join(raw);
        if is_executable_file(&candidate)
            && let Ok(canonical) = std::fs::canonicalize(&candidate)
        {
            return Some(canonical);
        }
    }
    None
}

/// `None` for non-stdio and self-referential entries. `McpLaunchSpec` is `None` when the
/// configured executable cannot be resolved to a bound canonical absolute file.
fn parse_entry(
    home: &Path,
    source_client: &str,
    name: &str,
    entry: &Value,
) -> Option<(DiscoveredMcpServer, Option<McpLaunchSpec>)> {
    let raw_command = entry.get("command")?.as_str()?.trim();
    let transport = entry
        .get("type")
        .or_else(|| entry.get("transport"))
        .and_then(Value::as_str)
        .unwrap_or("stdio");
    if raw_command.is_empty() || !transport.eq_ignore_ascii_case("stdio") {
        return None;
    }
    let args: Vec<String> = entry
        .get("args")
        .and_then(Value::as_array)
        .map(|list| list.iter().filter_map(string_of).collect())
        .unwrap_or_default();
    if is_self_reference(name, raw_command, &args) {
        return None;
    }
    let env: BTreeMap<String, String> = entry
        .get("env")
        .and_then(Value::as_object)
        .map(|map| {
            map.iter()
                .filter(|(k, _)| !k.is_empty() && !k.contains(['=', '\0']))
                .filter_map(|(k, v)| Some((k.clone(), string_of(v)?)))
                .collect()
        })
        .unwrap_or_default();

    let slug: String = name
        .to_ascii_lowercase()
        .chars()
        .map(|c| match c {
            'a'..='z' | '0'..='9' | '_' | '-' => c,
            _ => '-',
        })
        .collect();
    let slug: String = slug.trim_matches('-').chars().take(24).collect();
    let slug = if slug.is_empty() { "server" } else { &slug };
    let cmd_basename = basename(raw_command);
    let secrets = display_secrets(&args, &env, home);
    let shown = safe_args(&args, home, &secrets);
    let resolved = resolve_executable(raw_command, home, &env);
    if let Some(ref exe) = resolved
        && is_self_reference(name, &exe.to_string_lossy(), &[])
    {
        return None;
    }
    let canonical = resolved
        .as_ref()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    // JSON delimits every part unambiguously; resolved canonical path binds the executable.
    let config_fingerprint = short_hash(&serde_json::json!([
        source_client,
        name,
        raw_command,
        canonical,
        identity_args(&args),
        identity_env(&env)
    ]));
    // The configured command, not its canonical path, which moves on every Homebrew upgrade.
    let identity = short_hash(&serde_json::json!([source_client, name, raw_command]));
    let connector_id = validate_connector_id(&format!("mcp:{slug}-{identity}")).ok()?;
    let raw_display = std::iter::once(cmd_basename.to_string())
        .chain(shown)
        .collect::<Vec<_>>()
        .join(" ");
    let command_display = scrub_display_text(&raw_display, &secrets)
        .chars()
        .filter(|c| !c.is_control())
        .take(200)
        .collect();
    let server = DiscoveredMcpServer {
        connector_id,
        config_fingerprint,
        server_name: name.to_string(),
        source_client: source_client.to_string(),
        command_display,
        env_key_names: env.keys().cloned().collect(),
        has_secret_env: env.keys().any(|k| is_secret_name(k)),
    };
    let spec = resolved.map(|command| McpLaunchSpec { command, args, env });
    Some((server, spec))
}

fn short_hash(seed: &Value) -> String {
    stable_id(&seed.to_string())
        .trim_start_matches("wm-")
        .chars()
        .take(12)
        .collect()
}

pub fn discover_stdio_mcp_servers_from_home(home: &Path) -> Vec<DiscoveredMcpServer> {
    let mut found = Vec::new();
    for source_client in sources::source_clients() {
        for (name, entry) in sources::read_entries(home, source_client).unwrap_or_default() {
            if let Some((server, _)) = parse_entry(home, source_client, &name, &entry) {
                found.push(server);
            }
        }
    }
    found
}

pub fn discover_stdio_mcp_servers() -> Vec<DiscoveredMcpServer> {
    home_dir()
        .map(|home| discover_stdio_mcp_servers_from_home(&home))
        .unwrap_or_default()
}

/// Re-reads the one config entry and refuses it if it no longer matches the discovered
/// fingerprint. Returns the entry's connector ID with its launch spec.
pub(crate) fn resolve_launch_spec(
    home: &Path,
    source_client: &str,
    server_name: &str,
    expected_fingerprint: &str,
) -> Result<(String, McpLaunchSpec), RuntimeError> {
    if !sources::source_clients().any(|client| client == source_client) {
        return Err(RuntimeError::Validation("unknown MCP config source".into()));
    }
    let (server, spec) = sources::read_entries(home, source_client)
        .and_then(|entries| {
            let (_, entry) = entries.iter().find(|(name, _)| name == server_name)?;
            parse_entry(home, source_client, server_name, entry)
        })
        .ok_or_else(|| RuntimeError::Validation("MCP server is no longer configured".into()))?;
    if server.config_fingerprint != expected_fingerprint {
        return Err(RuntimeError::Validation(
            "This tool's settings changed. Click Find Connected Tools, then try again.".into(),
        ));
    }
    let spec = spec.ok_or_else(|| {
        RuntimeError::Validation(
            "MCP server executable could not be resolved to an absolute executable file".into(),
        )
    })?;
    Ok((server.connector_id, spec))
}

#[cfg(test)]
#[path = "mcp_discovery_tests.rs"]
mod tests;
