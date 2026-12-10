use kuro_fetch_core::{
    ApplyPlanBatchResult, SaveWorkbackPlanInput, SavedWorkbackPlan, SavedWorkbackStep,
    SchedulePlanResult, ScheduledTask, WorkbackPlan, WorkbackTaskInput,
};
use kuro_fetch_runtime::{
    AiProviderStatus, McpClientCommand, McpConnectInfo, McpProbeResult, PlanProposalView,
    PromptRecipe, ProposalMutationView,
};

use crate::types_core::FfiDayKey;

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiWorkbackTaskInput {
    pub id: String,
    pub name: String,
    pub estimate_hours: i64,
    pub depends_on: Vec<String>,
}

impl From<FfiWorkbackTaskInput> for WorkbackTaskInput {
    fn from(t: FfiWorkbackTaskInput) -> Self {
        Self {
            id: t.id,
            name: t.name,
            estimate_hours: t.estimate_hours,
            depends_on: t.depends_on,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiScheduledTask {
    pub id: String,
    pub name: String,
    pub start_date: String,
    pub end_date: String,
    pub estimate_hours: i64,
    pub working_days_used: i64,
    pub late: bool,
    pub depends_on: Vec<String>,
}

impl From<ScheduledTask> for FfiScheduledTask {
    fn from(t: ScheduledTask) -> Self {
        Self {
            id: t.id,
            name: t.name,
            start_date: t.start_date,
            end_date: t.end_date,
            estimate_hours: t.estimate_hours,
            working_days_used: t.working_days_used,
            late: t.late,
            depends_on: t.depends_on,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiWorkbackPlan {
    pub anchor_date: String,
    pub mode: String,
    pub finish_date: String,
    pub tasks: Vec<FfiScheduledTask>,
    pub late_tasks: Vec<String>,
}

impl From<WorkbackPlan> for FfiWorkbackPlan {
    fn from(p: WorkbackPlan) -> Self {
        Self {
            anchor_date: p.anchor_date,
            mode: p.mode,
            finish_date: p.finish_date,
            tasks: p.tasks.into_iter().map(Into::into).collect(),
            late_tasks: p.late_tasks,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiSavedWorkbackStep {
    pub id: String,
    pub step_key: String,
    pub name: String,
    pub estimate_hours: i64,
    pub depends_on: Vec<String>,
    pub linked_block_id: Option<String>,
    pub linked_week_start: Option<String>,
    pub linked_day_key: Option<FfiDayKey>,
    pub linked_done: bool,
}

impl From<SavedWorkbackStep> for FfiSavedWorkbackStep {
    fn from(s: SavedWorkbackStep) -> Self {
        Self {
            id: s.id,
            step_key: s.step_key,
            name: s.name,
            estimate_hours: s.estimate_hours,
            depends_on: s.depends_on,
            linked_block_id: s.linked_block_id,
            linked_week_start: s.linked_week_start,
            linked_day_key: s.linked_day_key.map(Into::into),
            linked_done: s.linked_done,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiSavedWorkbackPlan {
    pub id: String,
    pub name: String,
    pub anchor_date: String,
    pub mode: String,
    pub updated_at: String,
    pub holiday_dates: Vec<String>,
    pub steps: Vec<FfiSavedWorkbackStep>,
}

impl From<SavedWorkbackPlan> for FfiSavedWorkbackPlan {
    fn from(p: SavedWorkbackPlan) -> Self {
        Self {
            id: p.id,
            name: p.name,
            anchor_date: p.anchor_date,
            mode: p.mode,
            updated_at: p.updated_at,
            holiday_dates: p.holiday_dates,
            steps: p.steps.into_iter().map(Into::into).collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiSaveWorkbackPlanInput {
    pub id: Option<String>,
    pub name: String,
    pub anchor_date: String,
    pub mode: String,
    pub holiday_dates: Vec<String>,
    pub steps: Vec<FfiWorkbackTaskInput>,
    pub expected_updated_at: Option<String>,
}

impl From<FfiSaveWorkbackPlanInput> for SaveWorkbackPlanInput {
    fn from(p: FfiSaveWorkbackPlanInput) -> Self {
        Self {
            id: p.id,
            name: p.name,
            anchor_date: p.anchor_date,
            mode: p.mode,
            holiday_dates: p.holiday_dates,
            steps: p.steps.into_iter().map(Into::into).collect(),
            expected_updated_at: p.expected_updated_at,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiSchedulePlanResult {
    pub plan: FfiSavedWorkbackPlan,
    pub computed: FfiWorkbackPlan,
    pub created_block_ids: Vec<String>,
    pub skipped_already_scheduled: i64,
}

impl From<SchedulePlanResult> for FfiSchedulePlanResult {
    fn from(r: SchedulePlanResult) -> Self {
        Self {
            plan: r.plan.into(),
            computed: r.computed.into(),
            created_block_ids: r.created_block_ids,
            skipped_already_scheduled: r.skipped_already_scheduled,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiProposalMutationView {
    pub op: String,
    pub block_id: Option<String>,
    pub target_day: Option<FfiDayKey>,
    pub text_md: Option<String>,
    pub minutes: Option<i64>,
    pub goal_id: Option<String>,
    pub expected_updated_at: Option<String>,
    pub reason: String,
    pub block_text: Option<String>,
    pub current_day: Option<String>,
    pub goal_name: Option<String>,
}

impl From<ProposalMutationView> for FfiProposalMutationView {
    fn from(m: ProposalMutationView) -> Self {
        Self {
            op: m.op,
            block_id: m.block_id,
            target_day: m.target_day.map(Into::into),
            text_md: m.text_md,
            minutes: m.minutes,
            goal_id: m.goal_id,
            expected_updated_at: m.expected_updated_at,
            reason: m.reason,
            block_text: m.block_text,
            current_day: m.current_day,
            goal_name: m.goal_name,
        }
    }
}

impl From<FfiProposalMutationView> for ProposalMutationView {
    fn from(m: FfiProposalMutationView) -> Self {
        Self {
            op: m.op,
            block_id: m.block_id,
            target_day: m.target_day.map(Into::into),
            text_md: m.text_md,
            minutes: m.minutes,
            goal_id: m.goal_id,
            expected_updated_at: m.expected_updated_at,
            reason: m.reason,
            block_text: m.block_text,
            current_day: m.current_day,
            goal_name: m.goal_name,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiPlanProposalView {
    pub provider: String,
    pub model: Option<String>,
    pub summary: String,
    pub base_data_version: i64,
    pub stale_warning: bool,
    pub dropped_count: i64,
    pub mutations: Vec<FfiProposalMutationView>,
}

impl From<PlanProposalView> for FfiPlanProposalView {
    fn from(p: PlanProposalView) -> Self {
        Self {
            provider: p.provider,
            model: p.model,
            summary: p.summary,
            base_data_version: p.base_data_version,
            stale_warning: p.stale_warning,
            dropped_count: p.dropped_count,
            mutations: p.mutations.into_iter().map(Into::into).collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiApplyPlanBatchResult {
    pub applied: i64,
    pub skipped: i64,
    pub skipped_reasons: Vec<String>,
    pub undo_label: String,
}

impl From<ApplyPlanBatchResult> for FfiApplyPlanBatchResult {
    fn from(r: ApplyPlanBatchResult) -> Self {
        Self {
            applied: r.applied,
            skipped: r.skipped,
            skipped_reasons: r.skipped_reasons,
            undo_label: r.undo_label,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiAiProviderStatus {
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

impl From<AiProviderStatus> for FfiAiProviderStatus {
    fn from(s: AiProviderStatus) -> Self {
        Self {
            id: s.id,
            label: s.label,
            kind: s.kind,
            installed: s.installed,
            logged_in: s.logged_in,
            ready: s.ready,
            version: s.version,
            detail: s.detail,
            models: s.models,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiMcpClientCommand {
    pub id: String,
    pub label: String,
    pub command: String,
    pub note: String,
}

impl From<McpClientCommand> for FfiMcpClientCommand {
    fn from(c: McpClientCommand) -> Self {
        Self {
            id: c.id,
            label: c.label,
            command: c.command,
            note: c.note,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiPromptRecipe {
    pub id: String,
    pub title: String,
    pub prompt: String,
}

impl From<PromptRecipe> for FfiPromptRecipe {
    fn from(r: PromptRecipe) -> Self {
        Self {
            id: r.id,
            title: r.title,
            prompt: r.prompt,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiMcpConnectInfo {
    pub mcp_bin_path: String,
    pub mcp_bin_exists: bool,
    pub translocated: bool,
    pub db_path: String,
    pub custom_db_env: bool,
    pub clients: Vec<FfiMcpClientCommand>,
    pub desktop_config_json: String,
    pub prompt_recipes: Vec<FfiPromptRecipe>,
}

impl From<McpConnectInfo> for FfiMcpConnectInfo {
    fn from(i: McpConnectInfo) -> Self {
        Self {
            mcp_bin_path: i.mcp_bin_path,
            mcp_bin_exists: i.mcp_bin_exists,
            translocated: i.translocated,
            db_path: i.db_path,
            custom_db_env: i.custom_db_env,
            clients: i.clients.into_iter().map(Into::into).collect(),
            desktop_config_json: i.desktop_config_json,
            prompt_recipes: i.prompt_recipes.into_iter().map(Into::into).collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiMcpProbeResult {
    pub ok: bool,
    pub binary_path: String,
    pub tool_count: i64,
    pub detail: String,
}

impl From<McpProbeResult> for FfiMcpProbeResult {
    fn from(r: McpProbeResult) -> Self {
        Self {
            ok: r.ok,
            binary_path: r.binary_path,
            tool_count: r.tool_count,
            detail: r.detail,
        }
    }
}
