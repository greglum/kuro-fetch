use kuro_fetch_core::{
    ApplyPlanBatchResult, PlanMutation, PlannerContext, settings::DEFAULT_OLLAMA_URL,
};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;
use tauri::State;

use crate::AppState;
use crate::ai_process::{CLAUDE_ENV_STRIP, CLI_TIMEOUT, RunTicket, add_model, cli_err, run_cli};
use crate::ai_prompt::{build_planner_prompt, parse_provider_output, plan_response_schema};
use crate::ai_providers::{home_dir, resolve_binary};
use crate::ai_validate::{
    PlanProposalView, ProposalMutationView, context_stamps, validate_proposal,
};
use crate::commands::run_store;
use crate::ollama_http::ollama_http_json_cancellable;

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

fn invoke_provider(
    provider: &str,
    model: Option<&str>,
    ollama_url: &str,
    prompt: &str,
    ticket: &RunTicket,
) -> Result<(String, Option<String>), String> {
    ticket.check()?;
    let schema_val = plan_response_schema();
    let schema_str = serde_json::to_string(&schema_val).map_err(|e| e.to_string())?;
    let tmp = tempfile::tempdir().map_err(|e| format!("failed to create temp sandbox dir: {e}"))?;
    let cwd = tmp.path();

    match provider {
        "claude" => {
            let bin = resolve_binary("claude").ok_or("Claude Code CLI (`claude`) not found")?;
            let mut cmd = Command::new(bin);
            cmd.current_dir(cwd).args([
                "-p",
                "--output-format",
                "json",
                "--json-schema",
                &schema_str,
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
            let bin = resolve_binary("codex").ok_or("Codex CLI (`codex`) not found")?;
            let cwd_real = std::fs::canonicalize(cwd).unwrap_or_else(|_| cwd.to_path_buf());
            let schema_path = cwd_real.join("schema.json");
            let out_path = cwd_real.join("out.json");
            std::fs::write(&schema_path, &schema_str).map_err(|e| e.to_string())?;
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
            let out_text = std::fs::read_to_string(&out_path).ok();
            Ok((stdout, out_text))
        }
        "agy" => {
            let bin = resolve_binary("agy").ok_or("Antigravity CLI (`agy`) not found")?;
            let schema_path = cwd.join("schema.json");
            let settings_path = cwd.join("settings.json");
            std::fs::write(&schema_path, &schema_str).map_err(|e| e.to_string())?;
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
            .map_err(|e| e.to_string())?;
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
            let bin = resolve_binary("grok").ok_or("Grok Build CLI (`grok`) not found")?;
            let cwd_real = std::fs::canonicalize(cwd).unwrap_or_else(|_| cwd.to_path_buf());
            let prompt_path = cwd_real.join("prompt.txt");
            std::fs::write(&prompt_path, prompt).map_err(|e| e.to_string())?;
            let cwd_arg = cwd_real.to_string_lossy().into_owned();
            let prompt_arg = prompt_path.to_string_lossy().into_owned();
            let mut cmd = Command::new(bin);
            cmd.current_dir(&cwd_real).args([
                "--no-auto-update",
                "--output-format",
                "json",
                "--json-schema",
                &schema_str,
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
        "ollama" => {
            let cancelled = || ticket.check().is_err();
            let chosen_model = match model.map(str::trim).filter(|s| !s.is_empty()) {
                Some(m) => m.to_string(),
                None => {
                    let tags = ollama_http_json_cancellable(
                        ollama_url,
                        "/api/tags",
                        None,
                        Duration::from_secs(3),
                        cancelled,
                    )?;
                    tags.get("models")
                        .and_then(Value::as_array)
                        .and_then(|arr| arr.first())
                        .and_then(|m| m.get("name"))
                        .and_then(Value::as_str)
                        .map(str::to_string)
                        .ok_or("No local Ollama models installed (`ollama pull ...`)")?
                }
            };
            let req_body = serde_json::to_string(&json!({
                "model": chosen_model,
                "stream": false,
                "format": schema_val,
                "messages": [{ "role": "user", "content": prompt }]
            }))
            .map_err(|e| e.to_string())?;
            let resp = ollama_http_json_cancellable(
                ollama_url,
                "/api/chat",
                Some(&req_body),
                CLI_TIMEOUT,
                cancelled,
            )?;
            Ok((serde_json::to_string(&resp).unwrap_or_default(), None))
        }
        other => Err(format!("unsupported provider '{other}'")),
    }
}

#[tauri::command]
pub async fn run_ai_plan(
    state: State<'_, AppState>,
    week_start: String,
    provider: String,
    model: Option<String>,
    preset: String,
    user_prompt: String,
) -> Result<PlanProposalView, String> {
    // Bumping the sequence also cancels any previous run; its worker stops its own process group.
    let ticket = Arc::new(RunTicket {
        pid_slot: Arc::clone(&state.ai_active_pid),
        run_seq: Arc::clone(&state.ai_run_seq),
        seq: state.ai_run_seq.fetch_add(1, Ordering::SeqCst) + 1,
    });

    let clean_provider = provider.trim().to_ascii_lowercase();
    let (ctx, settings): (PlannerContext, _) = run_store(&state, move |s| {
        let ctx = s.build_planner_context(&week_start)?;
        let settings = s.read_settings()?;
        Ok::<_, kuro_fetch_core::CoreError>((ctx, settings))
    })
    .await?;

    ticket.check()?;

    let chosen_model = match model {
        Some(raw) => {
            let trimmed = raw.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_string())
        }
        None => {
            if settings.ai_provider.as_deref() == Some(clean_provider.as_str()) {
                settings.ai_model.clone()
            } else {
                None
            }
        }
    };
    let ollama_url = settings
        .ai_ollama_url
        .unwrap_or_else(|| DEFAULT_OLLAMA_URL.to_string());
    let prompt = build_planner_prompt(&ctx, &preset, &user_prompt);

    let ticket_bg = Arc::clone(&ticket);
    let provider_bg = clean_provider.clone();
    let model_bg = chosen_model.clone();

    let (stdout, out_file_text) = tauri::async_runtime::spawn_blocking(move || {
        invoke_provider(
            &provider_bg,
            model_bg.as_deref(),
            &ollama_url,
            &prompt,
            &ticket_bg,
        )
    })
    .await
    .map_err(|e| format!("worker join error: {e}"))??;

    ticket.check()?;

    let raw = parse_provider_output(&clean_provider, &stdout, out_file_text.as_deref())?;
    let week_check = ctx.week_start.clone();
    let (current_version, current_ctx) = run_store(&state, move |s| {
        Ok::<_, kuro_fetch_core::CoreError>((
            s.data_version()?,
            s.build_planner_context(&week_check)?,
        ))
    })
    .await?;
    // A cancel or newer run during the store read must not surface this proposal.
    ticket.check()?;
    let stale_warning = current_version != ctx.data_version
        || current_ctx.week.intention != ctx.week.intention
        || current_ctx.week.settings.day_hours != ctx.week.settings.day_hours
        || context_stamps(&current_ctx) != context_stamps(&ctx);
    Ok(validate_proposal(
        &ctx,
        raw,
        stale_warning,
        &clean_provider,
        chosen_model,
    ))
}

#[tauri::command]
pub fn cancel_ai_plan(state: State<'_, AppState>) {
    // The worker polls this and stops its own process group, so the UI thread never blocks here.
    state.ai_run_seq.fetch_add(1, Ordering::SeqCst);
}

#[tauri::command]
pub async fn apply_ai_plan(
    state: State<'_, AppState>,
    week_start: String,
    provider: String,
    label: String,
    mutations: Vec<ProposalMutationView>,
) -> Result<ApplyPlanBatchResult, String> {
    if let Some(m) = mutations.iter().find(|m| {
        m.op != "add"
            && m.expected_updated_at
                .as_deref()
                .is_none_or(|s| s.trim().is_empty())
    }) {
        return Err(format!("{} requires expectedUpdatedAt", m.op));
    }
    let clean_provider = provider.trim().to_ascii_lowercase();
    let actor = if clean_provider.is_empty() {
        "ai".to_string()
    } else {
        format!("ai:{clean_provider}")
    };
    let core_mutations: Vec<PlanMutation> = mutations.into_iter().map(Into::into).collect();
    run_store(&state, move |s| {
        s.apply_plan_batch(&week_start, &label, &actor, &core_mutations)
    })
    .await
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
}
