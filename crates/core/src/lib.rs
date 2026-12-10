pub mod backup;
pub mod backup_restore;
pub mod bulk;
pub mod calendar;
pub mod calendar_prep;
pub mod capture;
pub mod export;
mod export_fs;
mod external_links;
pub mod goals;
mod icebox;
pub mod ics;
pub mod model;
#[cfg(unix)]
mod obsidian_fs;
mod obsidian_pull;
pub mod ops;
mod plan_batch;
pub mod reflection;
pub mod review;
pub mod rollover;
pub mod routines;
pub mod schema;
pub mod settings;
mod snapshot_restore;
pub mod undo;
mod undo_entity;
mod undo_snapshot;
pub mod week_math;
pub mod workback;
mod workback_read;
mod workback_schedule;
mod workback_store;

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;

pub use bulk::{BulkBlockAction, BulkBlockResult};
pub use calendar_prep::{PrepMeetingItem, PrepMeetingsPlan};
pub use capture::ParsedCapture;
pub use external_links::{
    ExternalImportItem, sanitize_external_url, validate_connector_actor, validate_connector_id,
};
pub use model::{
    AddBlockInput, AddRoutineInput, ArchiveWeekSummary, BackupEntry, BackupInfo, Block, BlockKind,
    CalendarEventInput, CalendarImportSummary, CloseDayPlan, CoreError, DayBucket, DayKey,
    ExportResult, Goal, GoalBalanceRow, PlaceBlockInput, RolloverSummary, Routine, ScheduledTask,
    SearchHit, Settings, StaleItem, UndoStatus, UpdateRoutineInput, UpdateSettingsInput, WeekView,
    WorkbackPlan, WorkbackTaskInput,
};
pub use obsidian_pull::{OBSIDIAN_NOTE_SCAN_LIMIT, ObsidianScanResult, ObsidianTaskCandidate};
pub use plan_batch::{ApplyPlanBatchResult, PlanMutation, PlannerContext};
pub use schema::{default_db_path, resolve_default_db_path};
pub use undo::ActivityEntry;
pub use week_math::{
    current_week_start, next_week_start, normalize_week_start, prev_week_start, shift_week_start,
};
pub use workback_schedule::SchedulePlanResult;
pub use workback_store::{SaveWorkbackPlanInput, SavedWorkbackPlan, SavedWorkbackStep};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalImportResult {
    pub added: i64,
    pub updated: i64,
    pub revived: i64,
    pub skipped_existing: i64,
    pub skipped_tombstoned: i64,
    pub created_block_ids: Vec<String>,
    pub undo_label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalContextSnippet {
    pub source_label: String,
    pub title: String,
    pub body: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalLink {
    pub id: String,
    pub block_id: String,
    pub connector_id: String,
    pub source_kind: String,
    pub source_label: String,
    pub external_id: String,
    pub external_url: Option<String>,
    pub synced_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExternalLinkState {
    New,
    Active,
    UserDeleted,
    Undone,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalLinkStatus {
    pub connector_id: String,
    pub external_id: String,
    pub state: ExternalLinkState,
    pub block_id: Option<String>,
    pub week_start: Option<String>,
    pub day_key: Option<DayKey>,
    pub done: bool,
}

/// Persistent local-first SQLite handle for `kuro-fetch-core`.
///
/// Desktop holds one persistent `Store` behind a mutex so `PRAGMA data_version` observes external
/// commits made by `kuro-fetch-mcp`.
pub struct Store {
    conn: Connection,
    actor: String,
}

impl Store {
    pub fn open(path: &Path) -> Result<Self, CoreError> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
            && !path.to_string_lossy().starts_with("file:")
        {
            std::fs::create_dir_all(parent)?;
        }
        let mut conn = Connection::open(path)?;
        schema::apply_pragmas(&conn)?;
        schema::migrate(&mut conn)?;
        settings::migrate_legacy_obsidian_dir(&mut conn)?;
        Ok(Self {
            conn,
            actor: "desktop".to_string(),
        })
    }

    pub fn open_in_memory() -> Result<Self, CoreError> {
        let mut conn = Connection::open_in_memory()?;
        schema::apply_pragmas(&conn)?;
        schema::migrate(&mut conn)?;
        settings::migrate_legacy_obsidian_dir(&mut conn)?;
        Ok(Self {
            conn,
            actor: "desktop".to_string(),
        })
    }

    pub fn set_actor(&mut self, actor: &str) {
        let actor = actor.trim();
        self.actor = if actor.is_empty() { "desktop" } else { actor }.to_string();
    }

    pub fn data_version(&self) -> Result<i64, CoreError> {
        rollover::data_version(&self.conn)
    }

    pub fn read_settings(&self) -> Result<Settings, CoreError> {
        settings::read_settings(&self.conn)
    }

    pub fn migrate_legacy_obsidian_settings(&mut self) -> Result<(), CoreError> {
        settings::migrate_legacy_obsidian_dir(&mut self.conn)
    }

    pub fn get_week(&mut self, week_start: &str) -> Result<WeekView, CoreError> {
        rollover::load_week_view(&mut self.conn, week_start)
    }

    pub fn set_intention(
        &mut self,
        week_start: &str,
        intention: &str,
    ) -> Result<String, CoreError> {
        goals::set_intention(&mut self.conn, week_start, intention, &self.actor)
    }

    pub fn add_block(&mut self, input: AddBlockInput) -> Result<Block, CoreError> {
        ops::add_block(&mut self.conn, input, &self.actor)
    }

    pub fn update_block_text(&mut self, block_id: &str, text_md: &str) -> Result<Block, CoreError> {
        ops::update_block_text(&mut self.conn, block_id, text_md, &self.actor)
    }

    pub fn toggle_todo(&mut self, block_id: &str) -> Result<Block, CoreError> {
        ops::toggle_todo(&mut self.conn, block_id, &self.actor)
    }

    pub fn move_block(
        &mut self,
        block_id: &str,
        target_day: DayKey,
        before_block_id: Option<&str>,
    ) -> Result<Block, CoreError> {
        ops::move_block(
            &mut self.conn,
            block_id,
            target_day,
            before_block_id,
            &self.actor,
        )
    }

    pub fn set_block_goal(
        &mut self,
        block_id: &str,
        goal_id: Option<&str>,
    ) -> Result<Block, CoreError> {
        ops::set_block_goal(&mut self.conn, block_id, goal_id, &self.actor)
    }

    pub fn set_block_minutes(
        &mut self,
        block_id: &str,
        minutes: Option<i64>,
    ) -> Result<Block, CoreError> {
        ops::set_block_minutes(&mut self.conn, block_id, minutes, &self.actor)
    }

    pub fn delete_block(&mut self, block_id: &str) -> Result<(), CoreError> {
        ops::delete_block(&mut self.conn, block_id, &self.actor)
    }

    pub fn create_goal(&mut self, name: &str, hue: i64) -> Result<Goal, CoreError> {
        goals::create_goal(&mut self.conn, name, hue, &self.actor)
    }

    pub fn archive_goal(&mut self, goal_id: &str) -> Result<(), CoreError> {
        goals::archive_goal(&mut self.conn, goal_id, &self.actor)
    }

    pub fn apply_settings_patch(
        &mut self,
        input: UpdateSettingsInput,
    ) -> Result<Settings, CoreError> {
        settings::apply_settings_patch(&mut self.conn, input)
    }

    pub fn update_settings(
        &mut self,
        theme: Option<&str>,
        density: Option<&str>,
        day_hours: Option<i64>,
        capture_shortcut: Option<&str>,
        obsidian_dir: Option<&str>,
    ) -> Result<Settings, CoreError> {
        settings::update_settings(
            &mut self.conn,
            theme,
            density,
            day_hours,
            capture_shortcut,
            obsidian_dir,
        )
    }

    pub fn undo_last(&mut self) -> Result<Option<String>, CoreError> {
        undo::undo_last(&mut self.conn)
    }

    pub fn redo_last(&mut self) -> Result<Option<String>, CoreError> {
        undo::redo_last(&mut self.conn)
    }

    pub fn undo_status(&self) -> Result<UndoStatus, CoreError> {
        undo::undo_status(&self.conn)
    }

    pub fn list_routines(&self) -> Result<Vec<Routine>, CoreError> {
        routines::list_routines(&self.conn)
    }

    pub fn add_routine(&mut self, input: AddRoutineInput) -> Result<Routine, CoreError> {
        routines::add_routine(&mut self.conn, input, &self.actor)
    }

    pub fn delete_routine(&mut self, routine_id: &str) -> Result<(), CoreError> {
        routines::delete_routine(&mut self.conn, routine_id, &self.actor)
    }

    pub fn seed_routines_for_week(&mut self, week_start: &str) -> Result<i64, CoreError> {
        routines::seed_routines_for_week(&mut self.conn, week_start)
    }

    pub fn list_icebox(&mut self) -> Result<Vec<Block>, CoreError> {
        review::list_icebox(&mut self.conn)
    }

    pub fn add_icebox_item(
        &mut self,
        text_md: &str,
        minutes: Option<i64>,
        goal_id: Option<&str>,
    ) -> Result<Block, CoreError> {
        review::add_icebox_item(&mut self.conn, text_md, minutes, goal_id, &self.actor)
    }

    pub fn move_block_to_week(
        &mut self,
        block_id: &str,
        target_week_start: &str,
        target_day: DayKey,
    ) -> Result<Block, CoreError> {
        review::move_block_to_week(
            &mut self.conn,
            block_id,
            target_week_start,
            target_day,
            &self.actor,
        )
    }

    pub fn list_archived_weeks(
        &self,
        current_week_start: &str,
    ) -> Result<Vec<ArchiveWeekSummary>, CoreError> {
        review::list_archived_weeks(&self.conn, current_week_start)
    }

    pub fn goal_balance(&self, week_start: &str) -> Result<Vec<GoalBalanceRow>, CoreError> {
        review::goal_balance(&self.conn, week_start)
    }

    pub fn get_stale_items(&self, min_carries: i64) -> Result<Vec<StaleItem>, CoreError> {
        review::get_stale_items(&self.conn, min_carries)
    }

    pub fn close_day(
        &mut self,
        week_start: &str,
        from_day: DayKey,
        to_day: DayKey,
        confirm_ids: Option<&[String]>,
    ) -> Result<CloseDayPlan, CoreError> {
        review::close_day(
            &mut self.conn,
            week_start,
            from_day,
            to_day,
            confirm_ids,
            &self.actor,
        )
    }

    pub fn mine_week_digest(&mut self, week_start: &str) -> Result<String, CoreError> {
        review::mine_week_digest(&mut self.conn, week_start)
    }

    pub fn plan_workback(
        &self,
        tasks: &[WorkbackTaskInput],
        anchor_date: &str,
        mode: &str,
        holiday_dates: &[String],
        extra_booked_minutes: Option<&HashMap<String, i64>>,
    ) -> Result<WorkbackPlan, CoreError> {
        self.plan_workback_for_plan(
            None,
            tasks,
            anchor_date,
            mode,
            holiday_dates,
            extra_booked_minutes,
        )
    }

    pub fn plan_workback_for_plan(
        &self,
        plan_id: Option<&str>,
        tasks: &[WorkbackTaskInput],
        anchor_date: &str,
        mode: &str,
        holiday_dates: &[String],
        extra_booked_minutes: Option<&HashMap<String, i64>>,
    ) -> Result<WorkbackPlan, CoreError> {
        workback_schedule::plan_with_calendar(
            &self.conn,
            plan_id,
            tasks,
            anchor_date,
            mode,
            holiday_dates,
            extra_booked_minutes,
        )
    }

    pub fn create_rotating_backup(
        &self,
        backup_dir: &Path,
        keep_days: usize,
    ) -> Result<BackupInfo, CoreError> {
        backup::create_rotating_backup(&self.conn, backup_dir, keep_days)
    }

    pub fn export_json_snapshot(&self) -> Result<String, CoreError> {
        backup::export_json_snapshot(&self.conn)
    }

    pub fn render_week_markdown(&mut self, week_start: &str) -> Result<String, CoreError> {
        let view = self.get_week(week_start)?;
        export::render_week_markdown(&view)
    }

    pub fn export_week_markdown(
        &mut self,
        week_start: &str,
        target: &Path,
    ) -> Result<ExportResult, CoreError> {
        let view = self.get_week(week_start)?;
        export::write_week_review_markdown(target, &view)
    }

    pub fn export_week_markdown_in_root(
        &mut self,
        week_start: String,
        vault_root: String,
        target: String,
    ) -> Result<ExportResult, CoreError> {
        let view = self.get_week(&week_start)?;
        export::write_week_review_markdown_in_root(
            Path::new(&vault_root),
            Path::new(&target),
            &view,
        )
    }

    pub fn export_week_to_obsidian(&mut self, week_start: &str) -> Result<ExportResult, CoreError> {
        let current = self.read_settings()?;
        let vault_dir = current
            .obsidian_dir
            .as_deref()
            .filter(|dir| !dir.trim().is_empty())
            .ok_or_else(|| {
                CoreError::Validation(
                    "Choose your Obsidian vault in Settings to export weekly reviews.".to_string(),
                )
            })?;
        let view = self.get_week(week_start)?;
        export::write_week_review_to_obsidian(vault_dir, &current.obsidian_export_subdir, &view)
    }

    pub fn trigger_rollover(
        &mut self,
        target_week_start: &str,
    ) -> Result<RolloverSummary, CoreError> {
        rollover::rollover_from_previous(&mut self.conn, target_week_start, &self.actor)
    }

    pub fn search_blocks(&self, query: &str, limit: i64) -> Result<Vec<SearchHit>, CoreError> {
        rollover::search_blocks(&self.conn, query, limit)
    }

    pub fn build_planner_context(&mut self, week_start: &str) -> Result<PlannerContext, CoreError> {
        plan_batch::build_planner_context(&mut self.conn, week_start)
    }

    pub fn apply_plan_batch(
        &mut self,
        week_start: &str,
        label: &str,
        actor: &str,
        mutations: &[PlanMutation],
    ) -> Result<ApplyPlanBatchResult, CoreError> {
        plan_batch::apply_plan_batch(&mut self.conn, week_start, label, actor, mutations)
    }
}
