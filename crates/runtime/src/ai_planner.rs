use kuro_fetch_core::{
    ApplyPlanBatchResult, PlanMutation, PlannerContext, settings::DEFAULT_OLLAMA_URL,
};
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;

#[cfg(target_os = "macos")]
use std::path::Path;
#[cfg(target_os = "macos")]
use std::process::Command;

#[cfg(target_os = "macos")]
use crate::ai_process::{CLAUDE_ENV_STRIP, add_model, cli_err, run_cli};
use crate::ai_process::{CLI_TIMEOUT, RunTicket};
use crate::ai_prompt::{build_planner_prompt, parse_provider_output, plan_response_schema};
#[cfg(target_os = "macos")]
use crate::ai_providers::{home_dir, resolve_binary};
use crate::ai_validate::{
    PlanProposalView, ProposalMutationView, context_stamps, validate_proposal,
};
use crate::ollama_http::ollama_http_json_cancellable;
use crate::{KuroRuntime, RuntimeError};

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
fn invoke_cli_provider(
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
            let schema_path = cwd.join("schema.json");
            let out_path = cwd.join("out.json");
            std::fs::write(&schema_path, schema_str)
                .map_err(|e| RuntimeError::Io(e.to_string()))?;
            let mut cmd = Command::new(bin);
            cmd.current_dir(cwd).args([
                "exec",
                "--ephemeral",
                "--skip-git-repo-check",
                "--ignore-user-config",
                "-s",
                "read-only",
                "--config",
                "features.codex_hooks=false",
                "--config",
                "features.hooks=false",
                "--output-schema",
                &schema_path.to_string_lossy(),
                "--output-last-message",
                &out_path.to_string_lossy(),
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
            let prompt_path = cwd.join("prompt.txt");
            std::fs::write(&prompt_path, prompt).map_err(|e| RuntimeError::Io(e.to_string()))?;
            let mut cmd = Command::new(bin);
            cmd.current_dir(cwd).args([
                "--no-auto-update",
                "--output-format",
                "json",
                "--json-schema",
                schema_str,
                "--tools",
                "",
                "--disable-web-search",
                "--no-subagents",
                "--no-memory",
                "--no-plan",
                "--permission-mode",
                "dontAsk",
                "--deny",
                "mcp:*",
                "--prompt-file",
                &prompt_path.to_string_lossy(),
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
fn invoke_cli_provider(
    provider: &str,
    _model: Option<&str>,
    _prompt: &str,
    _schema_str: &str,
    _ticket: &RunTicket,
) -> Result<(String, Option<String>), RuntimeError> {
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

fn invoke_provider(
    provider: &str,
    model: Option<&str>,
    ollama_url: &str,
    prompt: &str,
    ticket: &RunTicket,
) -> Result<(String, Option<String>), RuntimeError> {
    ticket.check()?;
    let schema_val = plan_response_schema();
    if provider == "ollama" {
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
                    .ok_or_else(|| {
                        RuntimeError::Provider(
                            "No local Ollama models installed (`ollama pull ...`)".into(),
                        )
                    })?
            }
        };
        let req_body = serde_json::to_string(&json!({
            "model": chosen_model,
            "stream": false,
            "format": schema_val,
            "messages": [{ "role": "user", "content": prompt }]
        }))
        .map_err(|e| RuntimeError::Validation(e.to_string()))?;
        let resp = ollama_http_json_cancellable(
            ollama_url,
            "/api/chat",
            Some(&req_body),
            CLI_TIMEOUT,
            cancelled,
        )?;
        return Ok((serde_json::to_string(&resp).unwrap_or_default(), None));
    }
    let schema_str =
        serde_json::to_string(&schema_val).map_err(|e| RuntimeError::Validation(e.to_string()))?;
    invoke_cli_provider(provider, model, prompt, &schema_str, ticket)
}

pub fn run_ai_plan_with_ticket(
    runtime: &KuroRuntime,
    ticket_seq: u64,
    week_start: String,
    provider: String,
    model: Option<String>,
    preset: String,
    user_prompt: String,
) -> Result<PlanProposalView, RuntimeError> {
    let ticket = Arc::new(RunTicket {
        process_state: Arc::clone(&runtime.ai_process_state),
        run_seq: Arc::clone(&runtime.ai_run_seq),
        shutting_down: Arc::clone(&runtime.ai_shutting_down),
        seq: ticket_seq,
    });
    ticket.check()?;

    let clean_provider = provider.trim().to_ascii_lowercase();
    let (ctx, settings): (PlannerContext, _) = runtime.with_store_mut(|s| {
        let ctx = s.build_planner_context(&week_start)?;
        let settings = s.read_settings()?;
        Ok((ctx, settings))
    })?;

    ticket.check()?;

    let chosen_model = model
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| {
            if settings.ai_provider.as_deref() == Some(clean_provider.as_str()) {
                settings.ai_model.clone()
            } else {
                None
            }
        });
    let ollama_url = settings
        .ai_ollama_url
        .unwrap_or_else(|| DEFAULT_OLLAMA_URL.to_string());
    let prompt = build_planner_prompt(&ctx, &preset, &user_prompt);

    let (stdout, out_file_text) = invoke_provider(
        &clean_provider,
        chosen_model.as_deref(),
        &ollama_url,
        &prompt,
        &ticket,
    )?;

    ticket.check()?;

    let raw = parse_provider_output(&clean_provider, &stdout, out_file_text.as_deref())
        .map_err(RuntimeError::Provider)?;
    let week_check = ctx.week_start.clone();
    let (current_version, current_ctx) = runtime
        .with_store_mut(|s| Ok((s.data_version()?, s.build_planner_context(&week_check)?)))?;
    // A cancel or newer run during the store read must not surface this proposal.
    ticket.check()?;
    let stale_warning =
        current_version != ctx.data_version || context_stamps(&current_ctx) != context_stamps(&ctx);
    Ok(validate_proposal(
        &ctx,
        raw,
        stale_warning,
        &clean_provider,
        chosen_model,
    ))
}

pub fn apply_ai_plan_sync(
    runtime: &KuroRuntime,
    week_start: String,
    provider: String,
    label: String,
    mutations: Vec<ProposalMutationView>,
) -> Result<ApplyPlanBatchResult, RuntimeError> {
    if let Some(m) = mutations.iter().find(|m| {
        m.op != "add"
            && m.expected_updated_at
                .as_deref()
                .is_none_or(|s| s.trim().is_empty())
    }) {
        return Err(RuntimeError::Validation(format!(
            "{} requires expectedUpdatedAt",
            m.op
        )));
    }
    let clean_provider = provider.trim().to_ascii_lowercase();
    let actor = if clean_provider.is_empty() {
        "ai".to_string()
    } else {
        format!("ai:{clean_provider}")
    };
    let core_mutations: Vec<PlanMutation> = mutations.into_iter().map(Into::into).collect();
    runtime.with_store_mut(|s| s.apply_plan_batch(&week_start, &label, &actor, &core_mutations))
}
