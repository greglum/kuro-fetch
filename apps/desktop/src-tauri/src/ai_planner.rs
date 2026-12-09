use kuro_fetch_core::{
    ApplyPlanBatchResult, PlanMutation, PlannerContext, settings::DEFAULT_OLLAMA_URL,
};
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager, State};

use crate::AppState;
use crate::ai_prompt::{build_planner_prompt, parse_provider_output, plan_response_schema};
use crate::ai_providers::{enriched_path, resolve_binary};
use crate::ai_validate::{PlanProposalView, ProposalMutationView, validate_proposal};
use crate::commands::run_store;
use crate::ollama_http::ollama_http_json;

const CLI_TIMEOUT: Duration = Duration::from_secs(90);

pub(crate) fn terminate_pid(pid: u32) {
    let pid_str = pid.to_string();
    let _ = Command::new("/usr/bin/pkill")
        .args(["-TERM", "-P", &pid_str])
        .status();
    let _ = Command::new("/bin/kill").args(["-TERM", &pid_str]).status();
}

pub fn kill_active_child(app: &AppHandle) {
    let state = app.state::<AppState>();
    state.ai_cancelled.store(true, Ordering::SeqCst);
    if let Ok(mut guard) = state.ai_active_pid.lock()
        && let Some(pid) = guard.take()
    {
        terminate_pid(pid);
    }
}

fn run_cli(
    mut cmd: Command,
    stdin_payload: Option<&str>,
    pid_slot: &Arc<Mutex<Option<u32>>>,
    cancelled: &Arc<AtomicBool>,
) -> Result<(i32, String, String), String> {
    cmd.env("PATH", enriched_path())
        .stdin(if stdin_payload.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("failed to launch provider CLI: {e}"))?;
    let pid = child.id();
    if let Ok(mut guard) = pid_slot.lock() {
        *guard = Some(pid);
    }

    if let Some(payload) = stdin_payload
        && let Some(mut stdin) = child.stdin.take()
    {
        let owned = payload.to_string();
        std::thread::spawn(move || {
            let _ = stdin.write_all(owned.as_bytes());
        });
    }

    let stdout_handle = child.stdout.take().map(|mut pipe| {
        std::thread::spawn(move || {
            let mut s = String::new();
            let _ = pipe.read_to_string(&mut s);
            s
        })
    });
    let stderr_handle = child.stderr.take().map(|mut pipe| {
        std::thread::spawn(move || {
            let mut s = String::new();
            let _ = pipe.read_to_string(&mut s);
            s
        })
    });

    let deadline = Instant::now() + CLI_TIMEOUT;
    let mut exit_err: Option<String> = None;
    let code = loop {
        if cancelled.load(Ordering::SeqCst) {
            terminate_pid(pid);
            let _ = child.wait();
            exit_err = Some("Cancelled AI plan request".to_string());
            break -1;
        }
        match child.try_wait().map_err(|e| e.to_string())? {
            Some(status) => break status.code().unwrap_or(-1),
            None if Instant::now() >= deadline => {
                terminate_pid(pid);
                let _ = child.wait();
                exit_err = Some("Provider CLI timed out after 90 seconds".to_string());
                break -1;
            }
            None => std::thread::sleep(Duration::from_millis(50)),
        }
    };

    if let Ok(mut guard) = pid_slot.lock()
        && *guard == Some(pid)
    {
        *guard = None;
    }

    let stdout = stdout_handle
        .and_then(|h| h.join().ok())
        .unwrap_or_default();
    let stderr = stderr_handle
        .and_then(|h| h.join().ok())
        .unwrap_or_default();

    if let Some(err) = exit_err {
        return Err(err);
    }
    Ok((code, stdout, stderr))
}

fn invoke_provider(
    provider: &str,
    model: Option<&str>,
    ollama_url: &str,
    prompt: &str,
    pid_slot: &Arc<Mutex<Option<u32>>>,
    cancelled: &Arc<AtomicBool>,
) -> Result<(String, Option<String>), String> {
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
            if let Some(m) = model.filter(|s| !s.trim().is_empty()) {
                cmd.args(["--model", m.trim()]);
            }
            for key in [
                "CLAUDECODE",
                "CLAUDE_CODE_SESSION_ID",
                "CLAUDE_CODE_MESSAGING_SOCKET",
                "CLAUDE_CODE_ENTRYPOINT",
            ] {
                cmd.env_remove(key);
            }
            let (code, stdout, stderr) = run_cli(cmd, Some(prompt), pid_slot, cancelled)?;
            if code != 0 {
                let msg = if stderr.trim().is_empty() {
                    stdout.trim()
                } else {
                    stderr.trim()
                };
                return Err(format!("Claude exited {code}: {msg}"));
            }
            Ok((stdout, None))
        }
        "codex" => {
            let bin = resolve_binary("codex").ok_or("Codex CLI (`codex`) not found")?;
            let schema_path = cwd.join("schema.json");
            let out_path = cwd.join("out.json");
            std::fs::write(&schema_path, &schema_str).map_err(|e| e.to_string())?;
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
            if let Some(m) = model.filter(|s| !s.trim().is_empty()) {
                cmd.args(["--model", m.trim()]);
            }
            cmd.arg("-");
            let (code, stdout, stderr) = run_cli(cmd, Some(prompt), pid_slot, cancelled)?;
            if code != 0 {
                let msg = if stderr.trim().is_empty() {
                    stdout.trim()
                } else {
                    stderr.trim()
                };
                return Err(format!("Codex exited {code}: {msg}"));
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
                    "toolPermission": "default"
                }))
                .unwrap_or_default(),
            )
            .map_err(|e| e.to_string())?;
            let mut cmd = Command::new(bin);
            cmd.current_dir(cwd).args([
                "-p",
                prompt,
                "--mode",
                "plan",
                "--disable-slash-commands",
                "--output-format",
                "json",
                "--json-schema",
                &schema_path.to_string_lossy(),
                "--settings",
                &settings_path.to_string_lossy(),
                "--print-timeout",
                "90s",
            ]);
            if let Some(m) = model.filter(|s| !s.trim().is_empty()) {
                cmd.args(["--model", m.trim()]);
            }
            let (code, stdout, stderr) = run_cli(cmd, None, pid_slot, cancelled)?;
            if code != 0 {
                let msg = if stderr.trim().is_empty() {
                    stdout.trim()
                } else {
                    stderr.trim()
                };
                return Err(format!("Antigravity exited {code}: {msg}"));
            }
            Ok((stdout, None))
        }
        "grok" => {
            let bin = resolve_binary("grok").ok_or("Grok Build CLI (`grok`) not found")?;
            let prompt_path = cwd.join("prompt.txt");
            std::fs::write(&prompt_path, prompt).map_err(|e| e.to_string())?;
            let mut cmd = Command::new(bin);
            cmd.current_dir(cwd).args([
                "--no-auto-update",
                "--output-format",
                "json",
                "--json-schema",
                &schema_str,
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
            if let Some(m) = model.filter(|s| !s.trim().is_empty()) {
                cmd.args(["--model", m.trim()]);
            }
            let (code, stdout, stderr) = run_cli(cmd, None, pid_slot, cancelled)?;
            if code != 0 {
                let msg = if stderr.trim().is_empty() {
                    stdout.trim()
                } else {
                    stderr.trim()
                };
                return Err(format!("Grok Build exited {code}: {msg}"));
            }
            Ok((stdout, None))
        }
        "ollama" => {
            let chosen_model = match model.map(str::trim).filter(|s| !s.is_empty()) {
                Some(m) => m.to_string(),
                None => {
                    let tags =
                        ollama_http_json(ollama_url, "/api/tags", None, Duration::from_secs(3))?;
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
            let resp = ollama_http_json(ollama_url, "/api/chat", Some(&req_body), CLI_TIMEOUT)?;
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
    let clean_provider = provider.trim().to_ascii_lowercase();
    let (ctx, settings): (PlannerContext, _) = run_store(&state, move |s| {
        let ctx = s.build_planner_context(&week_start)?;
        let settings = s.read_settings()?;
        Ok::<_, kuro_fetch_core::CoreError>((ctx, settings))
    })
    .await?;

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

    if let Ok(mut guard) = state.ai_active_pid.lock()
        && let Some(prev_pid) = guard.take()
    {
        terminate_pid(prev_pid);
    }
    state.ai_cancelled.store(false, Ordering::SeqCst);
    let pid_slot = Arc::clone(&state.ai_active_pid);
    let cancelled = Arc::clone(&state.ai_cancelled);
    let provider_bg = clean_provider.clone();
    let model_bg = chosen_model.clone();

    let (stdout, out_file_text) = tauri::async_runtime::spawn_blocking(move || {
        invoke_provider(
            &provider_bg,
            model_bg.as_deref(),
            &ollama_url,
            &prompt,
            &pid_slot,
            &cancelled,
        )
    })
    .await
    .map_err(|e| format!("worker join error: {e}"))??;

    let raw = parse_provider_output(&clean_provider, &stdout, out_file_text.as_deref())?;
    let current_version = run_store(&state, |s| s.data_version()).await?;
    Ok(validate_proposal(
        &ctx,
        raw,
        current_version,
        &clean_provider,
        chosen_model,
    ))
}

#[tauri::command]
pub fn cancel_ai_plan(state: State<'_, AppState>) {
    state.ai_cancelled.store(true, Ordering::SeqCst);
    if let Ok(mut guard) = state.ai_active_pid.lock()
        && let Some(pid) = guard.take()
    {
        terminate_pid(pid);
    }
}

#[tauri::command]
pub async fn apply_ai_plan(
    state: State<'_, AppState>,
    week_start: String,
    provider: String,
    label: String,
    mutations: Vec<ProposalMutationView>,
) -> Result<ApplyPlanBatchResult, String> {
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
