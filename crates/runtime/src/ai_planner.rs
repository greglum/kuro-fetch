use kuro_fetch_core::{
    ApplyPlanBatchResult, ExternalContextSnippet, PlanMutation, PlannerContext,
    settings::DEFAULT_OLLAMA_URL,
};
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;

use crate::ai_planner_cli::invoke_cli_provider;
use crate::ai_process::{CLI_TIMEOUT, RunTicket};
use crate::ai_prompt::{
    build_planner_prompt_with_external, parse_provider_output, plan_response_schema,
};
use crate::ai_validate::{
    PlanProposalView, ProposalMutationView, context_stamps, validate_proposal,
};
use crate::ollama_http::ollama_http_json_cancellable;
use crate::{KuroRuntime, RuntimeError};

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
    run_ai_plan_with_context(
        runtime,
        ticket_seq,
        week_start,
        provider,
        model,
        preset,
        user_prompt,
        &[],
    )
}

#[allow(clippy::too_many_arguments)]
pub fn run_ai_plan_with_context(
    runtime: &KuroRuntime,
    ticket_seq: u64,
    week_start: String,
    provider: String,
    model: Option<String>,
    preset: String,
    user_prompt: String,
    external_context: &[ExternalContextSnippet],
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
    let prompt = build_planner_prompt_with_external(&ctx, &preset, &user_prompt, external_context);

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
