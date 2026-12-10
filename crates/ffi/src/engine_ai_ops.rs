use kuro_fetch_runtime::{KuroRuntime, ProposalMutationView};

use crate::types_core::KuroFfiError;
use crate::types_features::FfiActivityEntry;
use crate::types_plan::{
    FfiAiProviderStatus, FfiApplyPlanBatchResult, FfiMcpConnectInfo, FfiMcpProbeResult,
    FfiPlanProposalView, FfiProposalMutationView,
};

pub(crate) fn list_activity(
    rt: &KuroRuntime,
    limit: i64,
) -> Result<Vec<FfiActivityEntry>, KuroFfiError> {
    rt.with_store(|s| s.list_activity(limit.clamp(1, 100)))
        .map(|v| v.into_iter().map(Into::into).collect())
        .map_err(Into::into)
}

pub(crate) fn list_activity_filtered(
    rt: &KuroRuntime,
    limit: i64,
    actor_filter: Option<String>,
    since_seq: Option<i64>,
) -> Result<Vec<FfiActivityEntry>, KuroFfiError> {
    rt.with_store(|s| {
        s.list_activity_filtered(limit.clamp(1, 100), actor_filter.as_deref(), since_seq)
    })
    .map(|v| v.into_iter().map(Into::into).collect())
    .map_err(Into::into)
}

pub(crate) fn undo_activity_entry(rt: &KuroRuntime, seq: i64) -> Result<String, KuroFfiError> {
    rt.with_store_mut(|s| s.undo_activity_entry(seq))
        .map_err(Into::into)
}

pub(crate) fn detect_ai_providers(
    rt: &KuroRuntime,
    ollama_url: Option<String>,
) -> Result<Vec<FfiAiProviderStatus>, KuroFfiError> {
    rt.detect_ai_providers(ollama_url)
        .map(|v| v.into_iter().map(Into::into).collect())
        .map_err(Into::into)
}

pub(crate) fn get_mcp_connect_info(rt: &KuroRuntime) -> FfiMcpConnectInfo {
    rt.get_mcp_connect_info().into()
}

pub(crate) fn probe_mcp_server(rt: &KuroRuntime) -> FfiMcpProbeResult {
    rt.probe_mcp_server().into()
}

pub(crate) fn run_ai_plan(
    rt: &KuroRuntime,
    ticket_seq: u64,
    week_start: String,
    provider: String,
    model: Option<String>,
    preset: String,
    user_prompt: String,
) -> Result<FfiPlanProposalView, KuroFfiError> {
    rt.run_ai_plan_with_ticket(ticket_seq, week_start, provider, model, preset, user_prompt)
        .map(Into::into)
        .map_err(Into::into)
}

pub(crate) fn apply_ai_plan(
    rt: &KuroRuntime,
    week_start: String,
    provider: String,
    label: String,
    mutations: Vec<FfiProposalMutationView>,
) -> Result<FfiApplyPlanBatchResult, KuroFfiError> {
    let runtime_mutations: Vec<ProposalMutationView> =
        mutations.into_iter().map(Into::into).collect();
    rt.apply_ai_plan(week_start, provider, label, runtime_mutations)
        .map(Into::into)
        .map_err(Into::into)
}
