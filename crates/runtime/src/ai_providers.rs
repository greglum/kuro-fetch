use kuro_fetch_core::settings::DEFAULT_OLLAMA_URL;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::Duration;

#[cfg(target_os = "macos")]
use std::io::Read;
#[cfg(target_os = "macos")]
use std::path::Path;
#[cfg(target_os = "macos")]
use std::process::{Command, Stdio};
#[cfg(target_os = "macos")]
use std::time::Instant;

use crate::RuntimeError;
#[cfg(target_os = "macos")]
use crate::ai_process::CLAUDE_ENV_STRIP;
use crate::ollama_http::ollama_http_json;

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

pub fn resolve_binary(name: &str) -> Option<PathBuf> {
    for dir in std::env::split_paths(enriched_path()) {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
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
    cmd.args(args)
        .env("PATH", enriched_path())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if strip_claude {
        for key in CLAUDE_ENV_STRIP {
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

#[cfg(target_os = "macos")]
fn cli_version(bin: &Path, strip_claude: bool) -> Option<String> {
    run_short_cmd(bin, &["--version"], strip_claude)
        .ok()
        .map(|(_, out)| out.lines().next().unwrap_or("").trim().to_string())
        .filter(|s| !s.is_empty())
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

#[cfg(target_os = "macos")]
fn check_simple_cli(id: &str, label: &str, bin_name: &str, hint: &str) -> AiProviderStatus {
    let Some(bin) = resolve_binary(bin_name) else {
        return missing(id, label, "cli", &format!("Install `{bin_name}` CLI"));
    };
    let version = cli_version(&bin, false);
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
        Err(_) => missing(
            "ollama",
            "Local Ollama",
            "local",
            &format!("Not listening at {url}"),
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
                        "CLI installed (uses native agy login)",
                    )
                }),
                scope.spawn(|| {
                    check_simple_cli(
                        "grok",
                        "Grok Build",
                        "grok",
                        "CLI installed (uses native grok login)",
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
