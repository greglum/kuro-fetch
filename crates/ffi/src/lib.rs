mod engine_ai_ops;
mod engine_ops;
pub mod types_core;
pub mod types_features;
pub mod types_plan;

uniffi::setup_scaffolding!();

use kuro_fetch_runtime::KuroRuntime;
use std::collections::HashMap;
use std::path::Path;

pub use types_core::*;
pub use types_features::*;
pub use types_plan::*;

#[uniffi::export]
pub fn resolve_default_db_path() -> Result<String, KuroFfiError> {
    let path = kuro_fetch_core::resolve_default_db_path()?;
    Ok(path.to_string_lossy().to_string())
}

#[uniffi::export]
pub fn current_week_start() -> String {
    kuro_fetch_core::current_week_start()
}

#[uniffi::export]
pub fn next_week_start(week_start: String) -> Result<String, KuroFfiError> {
    kuro_fetch_core::next_week_start(&week_start).map_err(Into::into)
}

#[uniffi::export]
pub fn prev_week_start(week_start: String) -> Result<String, KuroFfiError> {
    kuro_fetch_core::prev_week_start(&week_start).map_err(Into::into)
}

#[uniffi::export]
pub fn shift_week_start(week_start: String, delta_weeks: i64) -> Result<String, KuroFfiError> {
    kuro_fetch_core::shift_week_start(&week_start, delta_weeks).map_err(Into::into)
}

#[uniffi::export]
pub fn normalize_week_start(raw: String) -> Result<String, KuroFfiError> {
    kuro_fetch_core::normalize_week_start(&raw).map_err(Into::into)
}

#[uniffi::export]
pub fn validate_external_url(url: String) -> Result<String, KuroFfiError> {
    KuroRuntime::validate_external_url(&url).map_err(Into::into)
}

#[uniffi::export]
pub fn default_capture_shortcut() -> String {
    engine_ops::default_capture_shortcut()
}

#[uniffi::export]
pub fn default_ollama_url() -> String {
    engine_ops::default_ollama_url()
}

#[uniffi::export]
pub fn day_key_as_str(day: FfiDayKey) -> String {
    engine_ops::day_key_as_str(day)
}

#[derive(uniffi::Object)]
pub struct KuroEngine {
    runtime: KuroRuntime,
}

#[uniffi::export]
impl KuroEngine {
    #[uniffi::constructor]
    pub fn open(db_path: String) -> Result<Self, KuroFfiError> {
        Ok(Self {
            runtime: KuroRuntime::open(Path::new(&db_path))?,
        })
    }

    #[uniffi::constructor]
    pub fn open_default() -> Result<Self, KuroFfiError> {
        Ok(Self {
            runtime: KuroRuntime::open_default()?,
        })
    }

    #[uniffi::constructor]
    pub fn open_in_memory() -> Result<Self, KuroFfiError> {
        Ok(Self {
            runtime: KuroRuntime::open_in_memory()?,
        })
    }

    pub fn db_path(&self) -> String {
        self.runtime.db_path().to_string_lossy().to_string()
    }

    pub fn backup_dir(&self) -> String {
        self.runtime.backup_dir().to_string_lossy().to_string()
    }

    pub fn get_data_version(&self) -> Result<i64, KuroFfiError> {
        engine_ops::get_data_version(&self.runtime)
    }

    pub fn read_settings(&self) -> Result<FfiSettings, KuroFfiError> {
        engine_ops::read_settings(&self.runtime)
    }

    pub fn get_week(&self, week_start: String) -> Result<FfiWeekView, KuroFfiError> {
        engine_ops::get_week(&self.runtime, week_start)
    }

    pub fn set_intention(
        &self,
        week_start: String,
        intention: String,
    ) -> Result<String, KuroFfiError> {
        engine_ops::set_intention(&self.runtime, week_start, intention)
    }

    pub fn add_block(&self, input: FfiAddBlockInput) -> Result<FfiBlock, KuroFfiError> {
        engine_ops::add_block(&self.runtime, input)
    }

    pub fn update_block_text(
        &self,
        block_id: String,
        text_md: String,
    ) -> Result<FfiBlock, KuroFfiError> {
        engine_ops::update_block_text(&self.runtime, block_id, text_md)
    }

    pub fn toggle_todo(&self, block_id: String) -> Result<FfiBlock, KuroFfiError> {
        engine_ops::toggle_todo(&self.runtime, block_id)
    }

    pub fn move_block(
        &self,
        block_id: String,
        target_day: FfiDayKey,
        before_block_id: Option<String>,
    ) -> Result<FfiBlock, KuroFfiError> {
        engine_ops::move_block(&self.runtime, block_id, target_day, before_block_id)
    }

    pub fn set_block_goal(
        &self,
        block_id: String,
        goal_id: Option<String>,
    ) -> Result<FfiBlock, KuroFfiError> {
        engine_ops::set_block_goal(&self.runtime, block_id, goal_id)
    }

    pub fn set_block_minutes(
        &self,
        block_id: String,
        minutes: Option<i64>,
    ) -> Result<FfiBlock, KuroFfiError> {
        engine_ops::set_block_minutes(&self.runtime, block_id, minutes)
    }

    pub fn delete_block(&self, block_id: String) -> Result<(), KuroFfiError> {
        engine_ops::delete_block(&self.runtime, block_id)
    }

    pub fn create_goal(&self, name: String, hue: i64) -> Result<FfiGoal, KuroFfiError> {
        engine_ops::create_goal(&self.runtime, name, hue)
    }

    pub fn archive_goal(&self, goal_id: String) -> Result<(), KuroFfiError> {
        engine_ops::archive_goal(&self.runtime, goal_id)
    }

    pub fn update_settings(
        &self,
        input: FfiUpdateSettingsInput,
    ) -> Result<FfiSettings, KuroFfiError> {
        engine_ops::update_settings(&self.runtime, input)
    }

    pub fn trigger_rollover(
        &self,
        target_week_start: String,
    ) -> Result<FfiRolloverSummary, KuroFfiError> {
        engine_ops::trigger_rollover(&self.runtime, target_week_start)
    }

    pub fn search_blocks(
        &self,
        query: String,
        limit: i64,
    ) -> Result<Vec<FfiSearchHit>, KuroFfiError> {
        engine_ops::search_blocks(&self.runtime, query, limit)
    }

    pub fn import_calendar_events(
        &self,
        week_start: String,
        events: Vec<FfiCalendarEventInput>,
        reconcile_source_prefix: Option<String>,
    ) -> Result<FfiCalendarImportSummary, KuroFfiError> {
        engine_ops::import_calendar_events(
            &self.runtime,
            week_start,
            events,
            reconcile_source_prefix,
        )
    }

    pub fn import_ics_file(
        &self,
        week_start: String,
        file_path: String,
    ) -> Result<FfiCalendarImportSummary, KuroFfiError> {
        engine_ops::import_ics_file(&self.runtime, week_start, file_path)
    }

    pub fn export_week_markdown(
        &self,
        week_start: String,
        target_path: String,
    ) -> Result<FfiExportResult, KuroFfiError> {
        engine_ops::export_week_markdown(&self.runtime, week_start, target_path)
    }

    pub fn undo_last(&self) -> Result<Option<String>, KuroFfiError> {
        engine_ops::undo_last(&self.runtime)
    }

    pub fn redo_last(&self) -> Result<Option<String>, KuroFfiError> {
        engine_ops::redo_last(&self.runtime)
    }

    pub fn get_undo_status(&self) -> Result<FfiUndoStatus, KuroFfiError> {
        engine_ops::get_undo_status(&self.runtime)
    }

    pub fn list_routines(&self) -> Result<Vec<FfiRoutine>, KuroFfiError> {
        engine_ops::list_routines(&self.runtime)
    }

    pub fn add_routine(&self, input: FfiAddRoutineInput) -> Result<FfiRoutine, KuroFfiError> {
        engine_ops::add_routine(&self.runtime, input)
    }

    pub fn delete_routine(&self, routine_id: String) -> Result<(), KuroFfiError> {
        engine_ops::delete_routine(&self.runtime, routine_id)
    }

    pub fn seed_week_routines(&self, week_start: String) -> Result<i64, KuroFfiError> {
        engine_ops::seed_week_routines(&self.runtime, week_start)
    }

    pub fn list_icebox(&self) -> Result<Vec<FfiBlock>, KuroFfiError> {
        engine_ops::list_icebox(&self.runtime)
    }

    pub fn add_icebox_item(
        &self,
        text_md: String,
        minutes: Option<i64>,
        goal_id: Option<String>,
    ) -> Result<FfiBlock, KuroFfiError> {
        engine_ops::add_icebox_item(&self.runtime, text_md, minutes, goal_id)
    }

    pub fn move_block_to_week(
        &self,
        block_id: String,
        target_week_start: String,
        target_day: FfiDayKey,
    ) -> Result<FfiBlock, KuroFfiError> {
        engine_ops::move_block_to_week(&self.runtime, block_id, target_week_start, target_day)
    }

    pub fn list_archived_weeks(
        &self,
        current_week_start: String,
    ) -> Result<Vec<FfiArchiveWeekSummary>, KuroFfiError> {
        engine_ops::list_archived_weeks(&self.runtime, current_week_start)
    }

    pub fn goal_balance(&self, week_start: String) -> Result<Vec<FfiGoalBalanceRow>, KuroFfiError> {
        engine_ops::goal_balance(&self.runtime, week_start)
    }

    pub fn get_stale_items(&self, min_carries: i64) -> Result<Vec<FfiStaleItem>, KuroFfiError> {
        engine_ops::get_stale_items(&self.runtime, min_carries)
    }

    pub fn close_day(
        &self,
        week_start: String,
        from_day: FfiDayKey,
        to_day: FfiDayKey,
        block_ids: Option<Vec<String>>,
    ) -> Result<FfiCloseDayPlan, KuroFfiError> {
        engine_ops::close_day(&self.runtime, week_start, from_day, to_day, block_ids)
    }

    pub fn mine_week_digest(&self, week_start: String) -> Result<String, KuroFfiError> {
        engine_ops::mine_week_digest(&self.runtime, week_start)
    }

    pub fn plan_workback(
        &self,
        plan_id: Option<String>,
        tasks: Vec<FfiWorkbackTaskInput>,
        anchor_date: String,
        mode: String,
        holiday_dates: Vec<String>,
        extra_booked_minutes: Option<HashMap<String, i64>>,
    ) -> Result<FfiWorkbackPlan, KuroFfiError> {
        engine_ops::plan_workback(
            &self.runtime,
            plan_id,
            tasks,
            anchor_date,
            mode,
            holiday_dates,
            extra_booked_minutes,
        )
    }

    pub fn list_workback_plans(&self) -> Result<Vec<FfiSavedWorkbackPlan>, KuroFfiError> {
        engine_ops::list_workback_plans(&self.runtime)
    }

    pub fn save_workback_plan(
        &self,
        input: FfiSaveWorkbackPlanInput,
    ) -> Result<FfiSavedWorkbackPlan, KuroFfiError> {
        engine_ops::save_workback_plan(&self.runtime, input)
    }

    pub fn delete_workback_plan(&self, plan_id: String) -> Result<(), KuroFfiError> {
        engine_ops::delete_workback_plan(&self.runtime, plan_id)
    }

    pub fn schedule_workback_plan(
        &self,
        plan_id: String,
    ) -> Result<FfiSchedulePlanResult, KuroFfiError> {
        engine_ops::schedule_workback_plan(&self.runtime, plan_id)
    }

    pub fn list_activity(&self, limit: i64) -> Result<Vec<FfiActivityEntry>, KuroFfiError> {
        engine_ai_ops::list_activity(&self.runtime, limit)
    }

    pub fn list_activity_filtered(
        &self,
        limit: i64,
        actor_filter: Option<String>,
        since_seq: Option<i64>,
    ) -> Result<Vec<FfiActivityEntry>, KuroFfiError> {
        engine_ai_ops::list_activity_filtered(&self.runtime, limit, actor_filter, since_seq)
    }

    pub fn undo_activity_entry(&self, seq: i64) -> Result<String, KuroFfiError> {
        engine_ai_ops::undo_activity_entry(&self.runtime, seq)
    }

    pub fn preview_quick_capture(
        &self,
        raw: String,
        reference_week_start: String,
        default_day: FfiDayKey,
    ) -> Result<FfiParsedCapture, KuroFfiError> {
        engine_ops::preview_quick_capture(&self.runtime, raw, reference_week_start, default_day)
    }

    pub fn quick_capture(
        &self,
        raw: String,
        reference_week_start: String,
        default_day: FfiDayKey,
    ) -> Result<FfiBlock, KuroFfiError> {
        engine_ops::quick_capture(&self.runtime, raw, reference_week_start, default_day)
    }

    pub fn create_backup(&self, keep_days: u32) -> Result<FfiBackupInfo, KuroFfiError> {
        engine_ops::create_backup(&self.runtime, keep_days)
    }

    pub fn export_json_snapshot(&self) -> Result<String, KuroFfiError> {
        engine_ops::export_json_snapshot(&self.runtime)
    }

    pub fn export_json_snapshot_to(
        &self,
        target_path: String,
    ) -> Result<FfiBackupInfo, KuroFfiError> {
        engine_ops::export_json_snapshot_to(&self.runtime, target_path)
    }

    pub fn detect_ai_providers(
        &self,
        ollama_url: Option<String>,
    ) -> Result<Vec<FfiAiProviderStatus>, KuroFfiError> {
        engine_ai_ops::detect_ai_providers(&self.runtime, ollama_url)
    }

    pub fn get_mcp_connect_info(&self) -> FfiMcpConnectInfo {
        engine_ai_ops::get_mcp_connect_info(&self.runtime)
    }

    pub fn probe_mcp_server(&self) -> FfiMcpProbeResult {
        engine_ai_ops::probe_mcp_server(&self.runtime)
    }

    pub fn reserve_ai_run(&self) -> Result<u64, KuroFfiError> {
        self.runtime.reserve_ai_run().map_err(Into::into)
    }

    pub fn run_ai_plan(
        &self,
        ticket_seq: u64,
        week_start: String,
        provider: String,
        model: Option<String>,
        preset: String,
        user_prompt: String,
    ) -> Result<FfiPlanProposalView, KuroFfiError> {
        engine_ai_ops::run_ai_plan(
            &self.runtime,
            ticket_seq,
            week_start,
            provider,
            model,
            preset,
            user_prompt,
        )
    }

    pub fn cancel_ai_plan(&self) {
        self.runtime.cancel_ai_plan();
    }

    pub fn shutdown_ai(&self) {
        self.runtime.shutdown_ai();
    }

    pub fn apply_ai_plan(
        &self,
        week_start: String,
        provider: String,
        label: String,
        mutations: Vec<FfiProposalMutationView>,
    ) -> Result<FfiApplyPlanBatchResult, KuroFfiError> {
        engine_ai_ops::apply_ai_plan(&self.runtime, week_start, provider, label, mutations)
    }
}
