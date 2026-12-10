use kuro_fetch_core::{DayKey, settings};
use kuro_fetch_runtime::KuroRuntime;
use std::collections::HashMap;
use std::path::Path;

use crate::types_core::{
    FfiAddBlockInput, FfiBlock, FfiDayKey, FfiGoal, FfiRolloverSummary, FfiSearchHit, FfiSettings,
    FfiUpdateSettingsInput, FfiWeekView, KuroFfiError,
};
use crate::types_features::{
    FfiAddRoutineInput, FfiArchiveWeekSummary, FfiBackupInfo, FfiCalendarEventInput,
    FfiCalendarImportSummary, FfiCloseDayPlan, FfiExportResult, FfiGoalBalanceRow,
    FfiParsedCapture, FfiRoutine, FfiStaleItem, FfiUndoStatus,
};
use crate::types_plan::{
    FfiSaveWorkbackPlanInput, FfiSavedWorkbackPlan, FfiSchedulePlanResult, FfiWorkbackPlan,
    FfiWorkbackTaskInput,
};

pub(crate) fn get_data_version(rt: &KuroRuntime) -> Result<i64, KuroFfiError> {
    rt.with_store(|s| s.data_version()).map_err(Into::into)
}

pub(crate) fn read_settings(rt: &KuroRuntime) -> Result<FfiSettings, KuroFfiError> {
    rt.with_store(|s| s.read_settings())
        .map(Into::into)
        .map_err(Into::into)
}

pub(crate) fn get_week(rt: &KuroRuntime, week_start: String) -> Result<FfiWeekView, KuroFfiError> {
    rt.with_store_mut(|s| s.get_week(&week_start))
        .map(Into::into)
        .map_err(Into::into)
}

pub(crate) fn set_intention(
    rt: &KuroRuntime,
    week_start: String,
    intention: String,
) -> Result<String, KuroFfiError> {
    rt.with_store_mut(|s| s.set_intention(&week_start, &intention))
        .map_err(Into::into)
}

pub(crate) fn add_block(
    rt: &KuroRuntime,
    input: FfiAddBlockInput,
) -> Result<FfiBlock, KuroFfiError> {
    rt.with_store_mut(|s| s.add_block(input.into()))
        .map(Into::into)
        .map_err(Into::into)
}

pub(crate) fn update_block_text(
    rt: &KuroRuntime,
    block_id: String,
    text_md: String,
) -> Result<FfiBlock, KuroFfiError> {
    rt.with_store_mut(|s| s.update_block_text(&block_id, &text_md))
        .map(Into::into)
        .map_err(Into::into)
}

pub(crate) fn toggle_todo(rt: &KuroRuntime, block_id: String) -> Result<FfiBlock, KuroFfiError> {
    rt.with_store_mut(|s| s.toggle_todo(&block_id))
        .map(Into::into)
        .map_err(Into::into)
}

pub(crate) fn move_block(
    rt: &KuroRuntime,
    block_id: String,
    target_day: FfiDayKey,
    before_block_id: Option<String>,
) -> Result<FfiBlock, KuroFfiError> {
    rt.with_store_mut(|s| s.move_block(&block_id, target_day.into(), before_block_id.as_deref()))
        .map(Into::into)
        .map_err(Into::into)
}

pub(crate) fn set_block_goal(
    rt: &KuroRuntime,
    block_id: String,
    goal_id: Option<String>,
) -> Result<FfiBlock, KuroFfiError> {
    rt.with_store_mut(|s| s.set_block_goal(&block_id, goal_id.as_deref()))
        .map(Into::into)
        .map_err(Into::into)
}

pub(crate) fn set_block_minutes(
    rt: &KuroRuntime,
    block_id: String,
    minutes: Option<i64>,
) -> Result<FfiBlock, KuroFfiError> {
    rt.with_store_mut(|s| s.set_block_minutes(&block_id, minutes))
        .map(Into::into)
        .map_err(Into::into)
}

pub(crate) fn delete_block(rt: &KuroRuntime, block_id: String) -> Result<(), KuroFfiError> {
    rt.with_store_mut(|s| s.delete_block(&block_id))
        .map_err(Into::into)
}

pub(crate) fn create_goal(
    rt: &KuroRuntime,
    name: String,
    hue: i64,
) -> Result<FfiGoal, KuroFfiError> {
    rt.with_store_mut(|s| s.create_goal(&name, hue))
        .map(Into::into)
        .map_err(Into::into)
}

pub(crate) fn archive_goal(rt: &KuroRuntime, goal_id: String) -> Result<(), KuroFfiError> {
    rt.with_store_mut(|s| s.archive_goal(&goal_id))
        .map_err(Into::into)
}

pub(crate) fn update_settings(
    rt: &KuroRuntime,
    input: FfiUpdateSettingsInput,
) -> Result<FfiSettings, KuroFfiError> {
    rt.with_store_mut(|s| s.apply_settings_patch(input.into()))
        .map(Into::into)
        .map_err(Into::into)
}

pub(crate) fn trigger_rollover(
    rt: &KuroRuntime,
    target_week_start: String,
) -> Result<FfiRolloverSummary, KuroFfiError> {
    rt.with_store_mut(|s| s.trigger_rollover(&target_week_start))
        .map(Into::into)
        .map_err(Into::into)
}

pub(crate) fn search_blocks(
    rt: &KuroRuntime,
    query: String,
    limit: i64,
) -> Result<Vec<FfiSearchHit>, KuroFfiError> {
    rt.with_store(|s| s.search_blocks(&query, limit))
        .map(|v| v.into_iter().map(Into::into).collect())
        .map_err(Into::into)
}

pub(crate) fn import_calendar_events(
    rt: &KuroRuntime,
    week_start: String,
    events: Vec<FfiCalendarEventInput>,
    reconcile_source_prefix: Option<String>,
) -> Result<FfiCalendarImportSummary, KuroFfiError> {
    let core_events: Vec<kuro_fetch_core::CalendarEventInput> =
        events.into_iter().map(Into::into).collect();
    rt.with_store_mut(|s| {
        s.import_calendar_events(
            &week_start,
            &core_events,
            reconcile_source_prefix.as_deref(),
        )
    })
    .map(Into::into)
    .map_err(Into::into)
}

pub(crate) fn import_ics_file(
    rt: &KuroRuntime,
    week_start: String,
    file_path: String,
) -> Result<FfiCalendarImportSummary, KuroFfiError> {
    use std::io::Read;
    const MAX_ICS_BYTES: usize = 16 * 1024 * 1024;
    let file = std::fs::File::open(&file_path).map_err(|e| KuroFfiError::Io {
        message: format!("could not open .ics file: {e}"),
    })?;
    let meta = file.metadata().map_err(|e| KuroFfiError::Io {
        message: format!("could not inspect .ics file: {e}"),
    })?;
    if !meta.is_file() {
        return Err(KuroFfiError::Validation {
            message: ".ics path must be a regular file".to_string(),
        });
    }
    if meta.len() > MAX_ICS_BYTES as u64 {
        return Err(KuroFfiError::Validation {
            message: ".ics file exceeds 16 MiB limit".to_string(),
        });
    }
    let mut bytes = Vec::with_capacity((meta.len() as usize).min(64 * 1024));
    file.take(MAX_ICS_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| KuroFfiError::Io {
            message: format!("could not read .ics file: {e}"),
        })?;
    if bytes.len() > MAX_ICS_BYTES {
        return Err(KuroFfiError::Validation {
            message: ".ics file exceeds 16 MiB limit".to_string(),
        });
    }
    let text = String::from_utf8(bytes).map_err(|_| KuroFfiError::Validation {
        message: ".ics file must be valid UTF-8".to_string(),
    })?;
    rt.with_store_mut(|s| s.import_ics(&week_start, &text))
        .map(Into::into)
        .map_err(Into::into)
}

pub(crate) fn export_week_markdown(
    rt: &KuroRuntime,
    week_start: String,
    target_path: String,
) -> Result<FfiExportResult, KuroFfiError> {
    rt.with_store_mut(|s| s.export_week_markdown(&week_start, Path::new(&target_path)))
        .map(Into::into)
        .map_err(Into::into)
}

pub(crate) fn undo_last(rt: &KuroRuntime) -> Result<Option<String>, KuroFfiError> {
    rt.with_store_mut(|s| s.undo_last()).map_err(Into::into)
}

pub(crate) fn redo_last(rt: &KuroRuntime) -> Result<Option<String>, KuroFfiError> {
    rt.with_store_mut(|s| s.redo_last()).map_err(Into::into)
}

pub(crate) fn get_undo_status(rt: &KuroRuntime) -> Result<FfiUndoStatus, KuroFfiError> {
    rt.with_store(|s| s.undo_status())
        .map(Into::into)
        .map_err(Into::into)
}

pub(crate) fn list_routines(rt: &KuroRuntime) -> Result<Vec<FfiRoutine>, KuroFfiError> {
    rt.with_store(|s| s.list_routines())
        .map(|v| v.into_iter().map(Into::into).collect())
        .map_err(Into::into)
}

pub(crate) fn add_routine(
    rt: &KuroRuntime,
    input: FfiAddRoutineInput,
) -> Result<FfiRoutine, KuroFfiError> {
    rt.with_store_mut(|s| s.add_routine(input.into()))
        .map(Into::into)
        .map_err(Into::into)
}

pub(crate) fn delete_routine(rt: &KuroRuntime, routine_id: String) -> Result<(), KuroFfiError> {
    rt.with_store_mut(|s| s.delete_routine(&routine_id))
        .map_err(Into::into)
}

pub(crate) fn seed_week_routines(
    rt: &KuroRuntime,
    week_start: String,
) -> Result<i64, KuroFfiError> {
    rt.with_store_mut(|s| s.seed_routines_for_week(&week_start))
        .map_err(Into::into)
}

pub(crate) fn list_icebox(rt: &KuroRuntime) -> Result<Vec<FfiBlock>, KuroFfiError> {
    rt.with_store_mut(|s| s.list_icebox())
        .map(|v| v.into_iter().map(Into::into).collect())
        .map_err(Into::into)
}

pub(crate) fn add_icebox_item(
    rt: &KuroRuntime,
    text_md: String,
    minutes: Option<i64>,
    goal_id: Option<String>,
) -> Result<FfiBlock, KuroFfiError> {
    rt.with_store_mut(|s| s.add_icebox_item(&text_md, minutes, goal_id.as_deref()))
        .map(Into::into)
        .map_err(Into::into)
}

pub(crate) fn move_block_to_week(
    rt: &KuroRuntime,
    block_id: String,
    target_week_start: String,
    target_day: FfiDayKey,
) -> Result<FfiBlock, KuroFfiError> {
    rt.with_store_mut(|s| s.move_block_to_week(&block_id, &target_week_start, target_day.into()))
        .map(Into::into)
        .map_err(Into::into)
}

pub(crate) fn list_archived_weeks(
    rt: &KuroRuntime,
    current_week_start: String,
) -> Result<Vec<FfiArchiveWeekSummary>, KuroFfiError> {
    rt.with_store(|s| s.list_archived_weeks(&current_week_start))
        .map(|v| v.into_iter().map(Into::into).collect())
        .map_err(Into::into)
}

pub(crate) fn goal_balance(
    rt: &KuroRuntime,
    week_start: String,
) -> Result<Vec<FfiGoalBalanceRow>, KuroFfiError> {
    rt.with_store(|s| s.goal_balance(&week_start))
        .map(|v| v.into_iter().map(Into::into).collect())
        .map_err(Into::into)
}

pub(crate) fn get_stale_items(
    rt: &KuroRuntime,
    min_carries: i64,
) -> Result<Vec<FfiStaleItem>, KuroFfiError> {
    rt.with_store(|s| s.get_stale_items(min_carries))
        .map(|v| v.into_iter().map(Into::into).collect())
        .map_err(Into::into)
}

pub(crate) fn close_day(
    rt: &KuroRuntime,
    week_start: String,
    from_day: FfiDayKey,
    to_day: FfiDayKey,
    block_ids: Option<Vec<String>>,
) -> Result<FfiCloseDayPlan, KuroFfiError> {
    rt.with_store_mut(|s| {
        s.close_day(
            &week_start,
            from_day.into(),
            to_day.into(),
            block_ids.as_deref(),
        )
    })
    .map(Into::into)
    .map_err(Into::into)
}

pub(crate) fn mine_week_digest(
    rt: &KuroRuntime,
    week_start: String,
) -> Result<String, KuroFfiError> {
    rt.with_store_mut(|s| s.mine_week_digest(&week_start))
        .map_err(Into::into)
}

pub(crate) fn plan_workback(
    rt: &KuroRuntime,
    plan_id: Option<String>,
    tasks: Vec<FfiWorkbackTaskInput>,
    anchor_date: String,
    mode: String,
    holiday_dates: Vec<String>,
    extra_booked_minutes: Option<HashMap<String, i64>>,
) -> Result<FfiWorkbackPlan, KuroFfiError> {
    let core_tasks: Vec<kuro_fetch_core::WorkbackTaskInput> =
        tasks.into_iter().map(Into::into).collect();
    rt.with_store(|s| {
        s.plan_workback_for_plan(
            plan_id.as_deref(),
            &core_tasks,
            &anchor_date,
            &mode,
            &holiday_dates,
            extra_booked_minutes.as_ref(),
        )
    })
    .map(Into::into)
    .map_err(Into::into)
}

pub(crate) fn list_workback_plans(
    rt: &KuroRuntime,
) -> Result<Vec<FfiSavedWorkbackPlan>, KuroFfiError> {
    rt.with_store(|s| s.list_workback_plans())
        .map(|v| v.into_iter().map(Into::into).collect())
        .map_err(Into::into)
}

pub(crate) fn save_workback_plan(
    rt: &KuroRuntime,
    input: FfiSaveWorkbackPlanInput,
) -> Result<FfiSavedWorkbackPlan, KuroFfiError> {
    rt.with_store_mut(|s| s.save_workback_plan(input.into()))
        .map(Into::into)
        .map_err(Into::into)
}

pub(crate) fn delete_workback_plan(rt: &KuroRuntime, plan_id: String) -> Result<(), KuroFfiError> {
    rt.with_store_mut(|s| s.delete_workback_plan(&plan_id))
        .map_err(Into::into)
}

pub(crate) fn schedule_workback_plan(
    rt: &KuroRuntime,
    plan_id: String,
) -> Result<FfiSchedulePlanResult, KuroFfiError> {
    rt.with_store_mut(|s| s.schedule_workback_plan(&plan_id))
        .map(Into::into)
        .map_err(Into::into)
}

pub(crate) fn preview_quick_capture(
    rt: &KuroRuntime,
    raw: String,
    reference_week_start: String,
    default_day: FfiDayKey,
) -> Result<FfiParsedCapture, KuroFfiError> {
    rt.with_store(|s| s.preview_quick_capture(&raw, &reference_week_start, default_day.into()))
        .map(Into::into)
        .map_err(Into::into)
}

pub(crate) fn quick_capture(
    rt: &KuroRuntime,
    raw: String,
    reference_week_start: String,
    default_day: FfiDayKey,
) -> Result<FfiBlock, KuroFfiError> {
    rt.with_store_mut(|s| s.quick_capture(&raw, &reference_week_start, default_day.into()))
        .map(Into::into)
        .map_err(Into::into)
}

pub(crate) fn create_backup(
    rt: &KuroRuntime,
    keep_days: u32,
) -> Result<FfiBackupInfo, KuroFfiError> {
    rt.create_rotating_backup(keep_days as usize)
        .map(Into::into)
        .map_err(Into::into)
}

pub(crate) fn export_json_snapshot(rt: &KuroRuntime) -> Result<String, KuroFfiError> {
    rt.with_store(|s| s.export_json_snapshot())
        .map_err(Into::into)
}

pub(crate) fn export_json_snapshot_to(
    rt: &KuroRuntime,
    target_path: String,
) -> Result<FfiBackupInfo, KuroFfiError> {
    rt.export_json_snapshot_to(Path::new(&target_path))
        .map(Into::into)
        .map_err(Into::into)
}

pub(crate) fn default_capture_shortcut() -> String {
    settings::DEFAULT_CAPTURE_SHORTCUT.to_string()
}

pub(crate) fn default_ollama_url() -> String {
    settings::DEFAULT_OLLAMA_URL.to_string()
}

pub(crate) fn day_key_as_str(day: FfiDayKey) -> String {
    DayKey::from(day).as_str().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn import_ics_file_rejects_directory_and_oversized_file() {
        let rt = KuroRuntime::open_in_memory().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let dir_err = import_ics_file(
            &rt,
            "2026-12-07".into(),
            dir.path().to_string_lossy().into(),
        )
        .unwrap_err();
        assert!(
            matches!(dir_err, KuroFfiError::Validation { .. }),
            "{dir_err:?}"
        );

        let big_path = dir.path().join("huge.ics");
        let file = std::fs::File::create(&big_path).unwrap();
        file.set_len(16 * 1024 * 1024 + 1).unwrap();
        let big_err = import_ics_file(&rt, "2026-12-07".into(), big_path.to_string_lossy().into())
            .unwrap_err();
        assert!(
            matches!(big_err, KuroFfiError::Validation { .. }),
            "{big_err:?}"
        );
    }
}
