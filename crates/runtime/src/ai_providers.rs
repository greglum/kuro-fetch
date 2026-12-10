use kuro_fetch_core::settings::DEFAULT_OLLAMA_URL;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

use crate::RuntimeError;
#[cfg(target_os = "macos")]
use crate::ai_process::CLAUDE_ENV_STRIP;
#[cfg(target_os = "macos")]
use crate::ai_process_probe::run_short_process;
use crate::ollama_http::ollama_http_json;
#[cfg(target_os = "macos")]
use std::process::Command;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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

pub(crate) fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

/// The GUI app inherits launchd's minimal `PATH`, so add the usual CLI install locations.
pub fn enriched_path() -> &'static str {
    static PATH: OnceLock<String> = OnceLock::new();
    PATH.get_or_init(|| {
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
    })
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
        (meta.permissions().mode() & 0o111) != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

fn resolve_binary_in_path(name: &str, search_path: &OsStr) -> Option<PathBuf> {
    if name.is_empty() || name.contains(['/', '\\', '\0']) {
        return None;
    }
    let mut comps = Path::new(name).components();
    if !matches!(comps.next(), Some(Component::Normal(_))) || comps.next().is_some() {
        return None;
    }
    std::env::split_paths(search_path)
        .map(|dir| dir.join(name))
        .find(|candidate| is_executable_file(candidate))
}

pub fn resolve_binary(name: &str) -> Option<PathBuf> {
    resolve_binary_in_path(name, OsStr::new(enriched_path()))
}

fn missing(id: &str, label: &str, kind: &str, detail: &str) -> AiProviderStatus {
    AiProviderStatus {
        id: id.into(),
        label: label.into(),
        kind: kind.into(),
        installed: false,
        logged_in: false,
        ready: false,
        version: None,
        detail: detail.into(),
        models: vec![],
    }
}

#[cfg(target_os = "macos")]
fn run_short_cmd(bin: &Path, args: &[&str], strip_claude: bool) -> Result<(i32, String), String> {
    let mut cmd = Command::new(bin);
    cmd.args(args);
    if strip_claude {
        for key in CLAUDE_ENV_STRIP {
            cmd.env_remove(key);
        }
    }
    let (code, out, err) = run_short_process(cmd, Duration::from_secs(5))?;
    let combined = if out.trim().is_empty() { err } else { out };
    Ok((code, combined.trim().to_string()))
}

#[cfg(target_os = "macos")]
fn cli_version(bin: &Path, strip_claude: bool) -> Option<String> {
    run_short_cmd(bin, &["--version"], strip_claude)
        .ok()
        .filter(|(code, _)| *code == 0)
        .map(|(_, out)| out.lines().next().unwrap_or("").trim().to_string())
        .filter(|s| !s.is_empty())
}

#[cfg(target_os = "macos")]
fn cli_status(
    id: &str,
    label: &str,
    version: Option<String>,
    logged_in: bool,
    ready: bool,
    detail: impl Into<String>,
) -> AiProviderStatus {
    AiProviderStatus {
        id: id.into(),
        label: label.into(),
        kind: "cli".into(),
        installed: true,
        logged_in,
        ready,
        version,
        detail: detail.into(),
        models: vec![],
    }
}

#[cfg(target_os = "macos")]
fn check_claude() -> AiProviderStatus {
    let Some(bin) = resolve_binary("claude") else {
        return missing(
            "claude",
            "Claude Code",
            "cli",
            "Install Claude Code (`claude`) to use CLI or MCP",
        );
    };
    let version = cli_version(&bin, true);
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
        Ok(_) => (false, "Run `claude auth login` to authenticate".into()),
        Err(err) => (false, format!("Could not check Claude auth: {err}")),
    };
    cli_status(
        "claude",
        "Claude Code",
        version,
        logged_in,
        logged_in,
        detail,
    )
}

#[cfg(target_os = "macos")]
fn check_codex() -> AiProviderStatus {
    let Some(bin) = resolve_binary("codex") else {
        return missing("codex", "Codex", "cli", "Install Codex CLI (`codex`)");
    };
    let version = cli_version(&bin, false);
    let (logged_in, detail) = match run_short_cmd(&bin, &["login", "status"], false) {
        Ok((0, msg)) => (
            true,
            if msg.is_empty() {
                "Logged in".into()
            } else {
                msg
            },
        ),
        Ok(_) => (false, "Run `codex login` in terminal".into()),
        Err(err) => (false, format!("Could not check Codex login: {err}")),
    };
    cli_status("codex", "Codex", version, logged_in, logged_in, detail)
}

#[cfg(target_os = "macos")]
fn check_simple_cli(id: &str, label: &str, bin_name: &str, hint: &str) -> AiProviderStatus {
    let Some(bin) = resolve_binary(bin_name) else {
        return missing(id, label, "cli", &format!("Install `{bin_name}` CLI"));
    };
    let version = cli_version(&bin, false);
    cli_status(id, label, version, false, false, hint)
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
        Err(RuntimeError::Validation(msg)) => missing("ollama", "Local Ollama", "local", &msg),
        Err(RuntimeError::Timeout(_)) => missing(
            "ollama",
            "Local Ollama",
            "local",
            &format!("Timed out connecting to Ollama at {url}"),
        ),
        Err(err) => missing(
            "ollama",
            "Local Ollama",
            "local",
            &format!("Not listening at {url}: {err}"),
        ),
    }
}

pub fn detect_ai_providers_with_saved(
    saved_url: Option<String>,
    ollama_url: Option<String>,
) -> Result<Vec<AiProviderStatus>, RuntimeError> {
    let url = ollama_url
        .filter(|s| !s.trim().is_empty())
        .or(saved_url)
        .unwrap_or_else(|| DEFAULT_OLLAMA_URL.to_string());

    #[cfg(target_os = "macos")]
    {
        std::thread::scope(|scope| {
            let probes = [
                scope.spawn(check_claude),
                scope.spawn(check_codex),
                scope.spawn(|| {
                    check_simple_cli(
                        "agy",
                        "Antigravity",
                        "agy",
                        "CLI found (uses native agy login; auth not checked)",
                    )
                }),
                scope.spawn(|| {
                    check_simple_cli(
                        "grok",
                        "Grok Build",
                        "grok",
                        "CLI found (uses native grok login; auth not checked)",
                    )
                }),
                scope.spawn(|| check_ollama(&url)),
            ];
            // Joining in spawn order keeps the list order fixed for the UI.
            probes
                .into_iter()
                .map(|p| {
                    p.join()
                        .map_err(|_| RuntimeError::Provider("provider probe panicked".to_string()))
                })
                .collect()
        })
    }

    #[cfg(not(target_os = "macos"))]
    {
        let cli_note = "CLI runners require macOS desktop";
        Ok(vec![
            missing("claude", "Claude Code", "cli", cli_note),
            missing("codex", "Codex", "cli", cli_note),
            missing("agy", "Antigravity", "cli", cli_note),
            missing("grok", "Grok Build", "cli", cli_note),
            check_ollama(&url),
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_probes_reject_traversal_nonzero_version_and_preserve_url_error() {
        assert_eq!(resolve_binary("../bin/sh"), None);
        assert_eq!(resolve_binary("nested/sh"), None);
        #[cfg(target_os = "macos")]
        assert_eq!(cli_version(Path::new("/usr/bin/sed"), false), None);
        let status = check_ollama("http://evil.com:11434");
        assert!(
            status.detail.contains("loopback"),
            "expected loopback validation detail, got: {}",
            status.detail
        );
    }

    #[cfg(unix)]
    #[test]
    fn resolve_binary_in_path_skips_non_executable_files() {
        use std::os::unix::fs::PermissionsExt;
        let dir1 = tempfile::tempdir().unwrap();
        let dir2 = tempfile::tempdir().unwrap();
        let non_exec = dir1.path().join("fake-cli");
        std::fs::write(&non_exec, "#!/bin/sh\necho one\n").unwrap();
        std::fs::set_permissions(&non_exec, std::fs::Permissions::from_mode(0o644)).unwrap();

        let exec_bin = dir2.path().join("fake-cli");
        std::fs::write(&exec_bin, "#!/bin/sh\necho two\n").unwrap();
        std::fs::set_permissions(&exec_bin, std::fs::Permissions::from_mode(0o755)).unwrap();

        let search = std::env::join_paths([dir1.path(), dir2.path()]).unwrap();
        assert_eq!(resolve_binary_in_path("fake-cli", &search), Some(exec_bin));
    }
}
