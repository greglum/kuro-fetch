use std::path::{Path, PathBuf};

#[cfg(target_os = "macos")]
use serde_json::{Value, json};
#[cfg(target_os = "macos")]
use std::io::Read;
#[cfg(target_os = "macos")]
use std::process::Command;

use crate::RuntimeError;
use crate::ai_process::RunTicket;
#[cfg(target_os = "macos")]
use crate::ai_process::{
    CLAUDE_ENV_STRIP, MAX_CLI_OUTPUT_BYTES, OUTPUT_LIMIT_ERR, add_model, cli_err, run_cli,
};
#[cfg(target_os = "macos")]
use crate::ai_providers::{home_dir, resolve_binary};

const GROK_DISALLOWED_TOOLS: &str = "run_terminal_cmd,bash,read_file,read,grep,list_dir,glob,search_replace,edit,write,apply_patch,todo_write,web_search,web_fetch";

fn codex_permissions_config(cwd: &Path, bin: &Path) -> String {
    let mut read_dirs: Vec<PathBuf> = vec![cwd.to_path_buf()];
    let mut push_dir = |dir: &Path| {
        let p = dir.to_path_buf();
        if !read_dirs.contains(&p) {
            read_dirs.push(p);
        }
    };
    if let Some(parent) = bin.parent() {
        push_dir(parent);
    }
    if let Ok(real_bin) = std::fs::canonicalize(bin)
        && let Some(parent) = real_bin.parent()
    {
        push_dir(parent);
    }
    let mut entries = vec![r#"":minimal"="read""#.to_string()];
    for dir in read_dirs {
        let quoted =
            serde_json::to_string(dir.to_string_lossy().as_ref()).unwrap_or_else(|_| "\"\"".into());
        entries.push(format!("{quoted}=\"read\""));
    }
    format!(
        "permissions.planner_locked={{filesystem={{{}}},network={{enabled=false}}}}",
        entries.join(",")
    )
}

/// Codex writes its last message to a file, which gets the same size limit as the CLI streams.
/// `None` (absent, unreadable or not UTF-8) leaves the caller on stdout.
#[cfg(target_os = "macos")]
fn read_last_message(path: &Path, max_bytes: usize) -> Result<Option<String>, RuntimeError> {
    let Ok(file) = std::fs::File::open(path) else {
        return Ok(None);
    };
    let mut buf = Vec::new();
    if file
        .take(max_bytes as u64 + 1)
        .read_to_end(&mut buf)
        .is_err()
    {
        return Ok(None);
    }
    if buf.len() > max_bytes {
        return Err(RuntimeError::Provider(OUTPUT_LIMIT_ERR.to_string()));
    }
    Ok(String::from_utf8(buf).ok())
}

#[cfg(target_os = "macos")]
fn agy_deny_rules() -> Vec<String> {
    let mut rules: Vec<String> = [
        "mcp(*)",
        "mcp(*/*)",
        "mcp(kuro-fetch/*)",
        "command(*)",
        "write_file(*)",
        "read_url(*)",
    ]
    .into_iter()
    .map(str::to_string)
    .collect();
    if let Some(cfg_path) = home_dir().map(|h| h.join(".gemini/config/mcp_config.json"))
        && let Ok(raw) = std::fs::read_to_string(cfg_path)
        && let Ok(val) = serde_json::from_str::<Value>(&raw)
        && let Some(servers) = val.get("mcpServers").and_then(Value::as_object)
    {
        for name in servers.keys() {
            if !name.trim().is_empty() && !name.contains(['*', '(', ')']) {
                rules.push(format!("mcp({name}/*)"));
            }
        }
    }
    rules
}

#[cfg(target_os = "macos")]
pub(crate) fn invoke_cli_provider(
    provider: &str,
    model: Option<&str>,
    prompt: &str,
    schema_str: &str,
    ticket: &RunTicket,
) -> Result<(String, Option<String>), RuntimeError> {
    let tmp = tempfile::tempdir()
        .map_err(|e| RuntimeError::Io(format!("failed to create temp sandbox dir: {e}")))?;
    let cwd = tmp.path();

    match provider {
        "claude" => {
            let bin = resolve_binary("claude").ok_or_else(|| {
                RuntimeError::Provider("Claude Code CLI (`claude`) not found".into())
            })?;
            let mut cmd = Command::new(bin);
            cmd.current_dir(cwd).args([
                "-p",
                "--output-format",
                "json",
                "--json-schema",
                schema_str,
                "--tools",
                "",
                "--disable-slash-commands",
                "--no-session-persistence",
                "--permission-mode",
                "dontAsk",
                "--settings",
                r#"{"disableAllHooks":true}"#,
            ]);
            if !Path::new("/Library/Application Support/ClaudeCode/managed-mcp.json").exists() {
                cmd.arg("--strict-mcp-config");
            }
            add_model(&mut cmd, model);
            for key in CLAUDE_ENV_STRIP {
                cmd.env_remove(key);
            }
            let (code, stdout, stderr) = run_cli(cmd, Some(prompt), ticket)?;
            if code != 0 {
                return Err(cli_err("Claude", code, &stdout, &stderr));
            }
            Ok((stdout, None))
        }
        "codex" => {
            let bin = resolve_binary("codex")
                .ok_or_else(|| RuntimeError::Provider("Codex CLI (`codex`) not found".into()))?;
            let cwd_real = std::fs::canonicalize(cwd).unwrap_or_else(|_| cwd.to_path_buf());
            let schema_path = cwd_real.join("schema.json");
            let out_path = cwd_real.join("out.json");
            std::fs::write(&schema_path, schema_str)
                .map_err(|e| RuntimeError::Io(e.to_string()))?;
            let perms_cfg = codex_permissions_config(&cwd_real, &bin);
            let schema_arg = schema_path.to_string_lossy().into_owned();
            let out_arg = out_path.to_string_lossy().into_owned();
            let mut cmd = Command::new(&bin);
            cmd.current_dir(&cwd_real).args([
                "exec",
                "--ephemeral",
                "--skip-git-repo-check",
                "--ignore-user-config",
                "--ignore-rules",
                "--config",
                r#"default_permissions="planner_locked""#,
                "--config",
                &perms_cfg,
                "--config",
                "features.shell_tool=false",
                "--config",
                "features.unified_exec=false",
                "--config",
                "features.view_image=false",
                "--config",
                "features.apps=false",
                "--config",
                "features.browser_use=false",
                "--config",
                "features.computer_use=false",
                "--config",
                "features.hooks=false",
                "--config",
                r#"web_search="disabled""#,
                "--output-schema",
                &schema_arg,
                "--output-last-message",
                &out_arg,
            ]);
            add_model(&mut cmd, model);
            cmd.arg("-");
            let (code, stdout, stderr) = run_cli(cmd, Some(prompt), ticket)?;
            if code != 0 {
                return Err(cli_err("Codex", code, &stdout, &stderr));
            }
            let out_text = read_last_message(&out_path, MAX_CLI_OUTPUT_BYTES)?;
            Ok((stdout, out_text))
        }
        "agy" => {
            let bin = resolve_binary("agy").ok_or_else(|| {
                RuntimeError::Provider("Antigravity CLI (`agy`) not found".into())
            })?;
            let schema_path = cwd.join("schema.json");
            let settings_path = cwd.join("settings.json");
            std::fs::write(&schema_path, schema_str)
                .map_err(|e| RuntimeError::Io(e.to_string()))?;
            std::fs::write(
                &settings_path,
                serde_json::to_string(&json!({
                    "enableTerminalSandbox": true,
                    "trustedWorkspaces": [],
                    "toolPermission": "request-review",
                    "permissions": { "deny": agy_deny_rules() }
                }))
                .unwrap_or_default(),
            )
            .map_err(|e| RuntimeError::Io(e.to_string()))?;
            let ndjson = format!(
                "{}\n",
                json!({ "event": "user", "message": { "content": prompt } })
            );
            let mut cmd = Command::new(bin);
            cmd.current_dir(cwd).args([
                "--input-format",
                "stream-json",
                "--output-format",
                "stream-json",
                "-p",
                "",
                "--mode",
                "plan",
                "--sandbox",
                "--disable-slash-commands",
                "--json-schema",
                &schema_path.to_string_lossy(),
                "--settings",
                &settings_path.to_string_lossy(),
                "--print-timeout",
                "90s",
            ]);
            add_model(&mut cmd, model);
            let (code, stdout, stderr) = run_cli(cmd, Some(&ndjson), ticket)?;
            if code != 0 {
                return Err(cli_err("Antigravity", code, &stdout, &stderr));
            }
            Ok((stdout, None))
        }
        "grok" => {
            let bin = resolve_binary("grok").ok_or_else(|| {
                RuntimeError::Provider("Grok Build CLI (`grok`) not found".into())
            })?;
            let cwd_real = std::fs::canonicalize(cwd).unwrap_or_else(|_| cwd.to_path_buf());
            let prompt_path = cwd_real.join("prompt.txt");
            std::fs::write(&prompt_path, prompt).map_err(|e| RuntimeError::Io(e.to_string()))?;
            let cwd_arg = cwd_real.to_string_lossy().into_owned();
            let prompt_arg = prompt_path.to_string_lossy().into_owned();
            let mut cmd = Command::new(bin);
            cmd.current_dir(&cwd_real).args([
                "--no-auto-update",
                "--output-format",
                "json",
                "--json-schema",
                schema_str,
                "--cwd",
                &cwd_arg,
                "--sandbox",
                "workspace",
                "--disallowed-tools",
                GROK_DISALLOWED_TOOLS,
                "--disable-web-search",
                "--no-subagents",
                "--no-memory",
                "--no-plan",
                "--max-turns",
                "1",
                "--permission-mode",
                "dontAsk",
                "--deny",
                "*",
                "--deny",
                "mcp:*",
                "--prompt-file",
                &prompt_arg,
            ]);
            add_model(&mut cmd, model);
            let (code, stdout, stderr) = run_cli(cmd, None, ticket)?;
            if code != 0 {
                return Err(cli_err("Grok Build", code, &stdout, &stderr));
            }
            Ok((stdout, None))
        }
        other => Err(RuntimeError::Validation(format!(
            "unsupported provider '{other}'"
        ))),
    }
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn invoke_cli_provider(
    provider: &str,
    _model: Option<&str>,
    _prompt: &str,
    _schema_str: &str,
    _ticket: &RunTicket,
) -> Result<(String, Option<String>), RuntimeError> {
    let _ = (GROK_DISALLOWED_TOOLS, codex_permissions_config);
    if matches!(provider, "claude" | "codex" | "agy" | "grok") {
        Err(RuntimeError::Provider(format!(
            "CLI provider '{provider}' is only available on macOS"
        )))
    } else {
        Err(RuntimeError::Validation(format!(
            "unsupported provider '{provider}'"
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codex_permissions_lock_reads_to_minimal_and_temp_dir() {
        let cfg = codex_permissions_config(
            Path::new("/private/tmp/kuro-sand"),
            Path::new("/usr/bin/codex"),
        );
        assert!(cfg.contains(r#"":minimal"="read""#), "{cfg}");
        assert!(cfg.contains(r#""/private/tmp/kuro-sand"="read""#), "{cfg}");
        assert!(cfg.contains(r#""/usr/bin"="read""#), "{cfg}");
        assert!(cfg.ends_with("network={enabled=false}}"), "{cfg}");
        for tool in [
            "run_terminal_cmd",
            "read_file",
            "grep",
            "list_dir",
            "search_replace",
        ] {
            assert!(
                GROK_DISALLOWED_TOOLS.split(',').any(|t| t == tool),
                "missing {tool}"
            );
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn last_message_file_is_bounded_and_optional() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("out.json");
        assert_eq!(read_last_message(&path, 5).unwrap(), None);
        std::fs::write(&path, "h\u{e9}ll").unwrap();
        assert_eq!(
            read_last_message(&path, 5).unwrap().as_deref(),
            Some("h\u{e9}ll")
        );
        std::fs::write(&path, "h\u{e9}llo").unwrap();
        let err = read_last_message(&path, 5).unwrap_err();
        assert_eq!(err.to_string(), OUTPUT_LIMIT_ERR);
    }
}
