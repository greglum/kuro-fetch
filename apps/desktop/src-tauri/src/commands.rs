use kuro_fetch_core::{
    AddBlockInput, AddRoutineInput, ArchiveWeekSummary, BackupInfo, Block, CalendarImportSummary,
    CloseDayPlan, DayKey, ExportResult, Goal, GoalBalanceRow, RolloverSummary, Routine, SearchHit,
    Settings, StaleItem, Store, UndoStatus, UpdateSettingsInput, WeekView, WorkbackPlan,
    WorkbackTaskInput, current_week_start, shift_week_start as core_shift_week_start,
};
use std::path::PathBuf;
use std::sync::Arc;
use tauri::State;

use crate::AppState;
use crate::desktop;

/// Run one store operation on a blocking worker so the UI thread never waits on SQLite.
pub async fn run_store<T, E, F>(state: &State<'_, AppState>, f: F) -> Result<T, String>
where
    T: Send + 'static,
    E: ToString,
    F: FnOnce(&mut Store) -> Result<T, E> + Send + 'static,
{
    let store = Arc::clone(&state.store);
    tauri::async_runtime::spawn_blocking(move || {
        let mut guard = store
            .lock()
            .map_err(|_| "database mutex poisoned".to_string())?;
        f(&mut guard).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("worker join error: {e}"))?
}

#[tauri::command]
pub fn get_current_week_start() -> String {
    current_week_start()
}

#[tauri::command]
pub fn shift_week_start(week_start: String, delta_weeks: i64) -> Result<String, String> {
    core_shift_week_start(&week_start, delta_weeks).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_shortcut_status(runtime: State<'_, desktop::DesktopRuntime>) -> String {
    runtime.get_shortcut_status()
}

#[tauri::command]
pub async fn get_data_version(state: State<'_, AppState>) -> Result<i64, String> {
    run_store(&state, |s| s.data_version()).await
}

#[tauri::command]
pub async fn get_week(state: State<'_, AppState>, week_start: String) -> Result<WeekView, String> {
    run_store(&state, move |s| s.get_week(&week_start)).await
}

#[tauri::command]
pub async fn set_intention(
    state: State<'_, AppState>,
    week_start: String,
    intention: String,
) -> Result<String, String> {
    run_store(&state, move |s| s.set_intention(&week_start, &intention)).await
}

#[tauri::command]
pub async fn add_block(state: State<'_, AppState>, input: AddBlockInput) -> Result<Block, String> {
    run_store(&state, move |s| s.add_block(input)).await
}

#[tauri::command]
pub async fn update_block_text(
    state: State<'_, AppState>,
    block_id: String,
    text_md: String,
) -> Result<Block, String> {
    run_store(&state, move |s| s.update_block_text(&block_id, &text_md)).await
}

#[tauri::command]
pub async fn toggle_todo(state: State<'_, AppState>, block_id: String) -> Result<Block, String> {
    run_store(&state, move |s| s.toggle_todo(&block_id)).await
}

#[tauri::command]
pub async fn move_block(
    state: State<'_, AppState>,
    block_id: String,
    target_day: DayKey,
    before_block_id: Option<String>,
) -> Result<Block, String> {
    run_store(&state, move |s| {
        s.move_block(&block_id, target_day, before_block_id.as_deref())
    })
    .await
}

#[tauri::command]
pub async fn set_block_goal(
    state: State<'_, AppState>,
    block_id: String,
    goal_id: Option<String>,
) -> Result<Block, String> {
    run_store(&state, move |s| {
        s.set_block_goal(&block_id, goal_id.as_deref())
    })
    .await
}

#[tauri::command]
pub async fn delete_block(state: State<'_, AppState>, block_id: String) -> Result<(), String> {
    run_store(&state, move |s| s.delete_block(&block_id)).await
}

#[tauri::command]
pub async fn create_goal(
    state: State<'_, AppState>,
    name: String,
    hue: i64,
) -> Result<Goal, String> {
    run_store(&state, move |s| s.create_goal(&name, hue)).await
}

#[tauri::command]
pub async fn archive_goal(state: State<'_, AppState>, goal_id: String) -> Result<(), String> {
    run_store(&state, move |s| s.archive_goal(&goal_id)).await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn update_settings(
    state: State<'_, AppState>,
    theme: Option<String>,
    density: Option<String>,
    surface: Option<String>,
    accent: Option<String>,
    day_hours: Option<i64>,
    capture_shortcut: Option<String>,
    obsidian_dir: Option<String>,
    ai_provider: Option<String>,
    ai_model: Option<String>,
    ai_ollama_url: Option<String>,
) -> Result<Settings, String> {
    run_store(&state, move |s| {
        s.apply_settings_patch(UpdateSettingsInput {
            theme,
            density,
            surface,
            accent,
            day_hours,
            capture_shortcut,
            obsidian_dir,
            ai_provider,
            ai_model,
            ai_ollama_url,
        })
    })
    .await
}

#[tauri::command]
pub async fn trigger_rollover(
    state: State<'_, AppState>,
    target_week_start: String,
) -> Result<RolloverSummary, String> {
    run_store(&state, move |s| s.trigger_rollover(&target_week_start)).await
}

#[tauri::command]
pub async fn search_blocks(
    state: State<'_, AppState>,
    query: String,
    limit: Option<i64>,
) -> Result<Vec<SearchHit>, String> {
    run_store(&state, move |s| {
        s.search_blocks(&query, limit.unwrap_or(20))
    })
    .await
}

#[tauri::command]
pub async fn sync_macos_calendar(
    state: State<'_, AppState>,
    week_start: String,
) -> Result<CalendarImportSummary, String> {
    // Fetch outside the store lock: the first EventKit call can wait on a permission prompt.
    let start = week_start.clone();
    let events =
        tauri::async_runtime::spawn_blocking(move || crate::eventkit::fetch_week_events(&start))
            .await
            .map_err(|e| format!("worker join error: {e}"))??;
    run_store(&state, move |s| {
        s.import_calendar_events(&week_start, &events, Some("ek"))
    })
    .await
}

#[tauri::command]
pub async fn import_ics_file(
    state: State<'_, AppState>,
    week_start: String,
    file_path: String,
) -> Result<CalendarImportSummary, String> {
    // Read outside the store lock: the file may sit on a slow or unmounted volume.
    let text = tauri::async_runtime::spawn_blocking(move || {
        std::fs::read_to_string(&file_path).map_err(|e| format!("could not read .ics file: {e}"))
    })
    .await
    .map_err(|e| format!("worker join error: {e}"))??;
    run_store(&state, move |s| s.import_ics(&week_start, &text)).await
}

#[tauri::command]
pub async fn export_week_markdown(
    state: State<'_, AppState>,
    week_start: String,
    target_path: String,
) -> Result<ExportResult, String> {
    let path = PathBuf::from(target_path);
    run_store(&state, move |s| s.export_week_markdown(&week_start, &path)).await
}

#[tauri::command]
pub async fn undo_last(state: State<'_, AppState>) -> Result<Option<String>, String> {
    run_store(&state, |s| s.undo_last()).await
}

#[tauri::command]
pub async fn redo_last(state: State<'_, AppState>) -> Result<Option<String>, String> {
    run_store(&state, |s| s.redo_last()).await
}

#[tauri::command]
pub async fn get_undo_status(state: State<'_, AppState>) -> Result<UndoStatus, String> {
    run_store(&state, |s| s.undo_status()).await
}

#[tauri::command]
pub async fn list_routines(state: State<'_, AppState>) -> Result<Vec<Routine>, String> {
    run_store(&state, |s| s.list_routines()).await
}

#[tauri::command]
pub async fn add_routine(
    state: State<'_, AppState>,
    input: AddRoutineInput,
) -> Result<Routine, String> {
    run_store(&state, move |s| s.add_routine(input)).await
}

#[tauri::command]
pub async fn delete_routine(state: State<'_, AppState>, routine_id: String) -> Result<(), String> {
    run_store(&state, move |s| s.delete_routine(&routine_id)).await
}

#[tauri::command]
pub async fn seed_week_routines(
    state: State<'_, AppState>,
    week_start: String,
) -> Result<i64, String> {
    run_store(&state, move |s| s.seed_routines_for_week(&week_start)).await
}

#[tauri::command]
pub async fn list_icebox(state: State<'_, AppState>) -> Result<Vec<Block>, String> {
    run_store(&state, |s| s.list_icebox()).await
}

#[tauri::command]
pub async fn add_icebox_item(
    state: State<'_, AppState>,
    text_md: String,
    minutes: Option<i64>,
    goal_id: Option<String>,
) -> Result<Block, String> {
    run_store(&state, move |s| {
        s.add_icebox_item(&text_md, minutes, goal_id.as_deref())
    })
    .await
}

#[tauri::command]
pub async fn move_block_to_week(
    state: State<'_, AppState>,
    block_id: String,
    target_week_start: String,
    target_day: DayKey,
) -> Result<Block, String> {
    run_store(&state, move |s| {
        s.move_block_to_week(&block_id, &target_week_start, target_day)
    })
    .await
}

#[tauri::command]
pub async fn list_archived_weeks(
    state: State<'_, AppState>,
    current_week_start: String,
) -> Result<Vec<ArchiveWeekSummary>, String> {
    run_store(&state, move |s| s.list_archived_weeks(&current_week_start)).await
}

#[tauri::command]
pub async fn goal_balance(
    state: State<'_, AppState>,
    week_start: String,
) -> Result<Vec<GoalBalanceRow>, String> {
    run_store(&state, move |s| s.goal_balance(&week_start)).await
}

#[tauri::command]
pub async fn get_stale_items(
    state: State<'_, AppState>,
    min_carries: Option<i64>,
) -> Result<Vec<StaleItem>, String> {
    run_store(&state, move |s| s.get_stale_items(min_carries.unwrap_or(2))).await
}

#[tauri::command]
pub async fn close_day(
    state: State<'_, AppState>,
    week_start: String,
    from_day: DayKey,
    to_day: DayKey,
    block_ids: Option<Vec<String>>,
) -> Result<CloseDayPlan, String> {
    run_store(&state, move |s| {
        s.close_day(&week_start, from_day, to_day, block_ids.as_deref())
    })
    .await
}

#[tauri::command]
pub async fn mine_week_digest(
    state: State<'_, AppState>,
    week_start: String,
) -> Result<String, String> {
    run_store(&state, move |s| s.mine_week_digest(&week_start)).await
}

#[tauri::command]
pub async fn plan_workback(
    state: State<'_, AppState>,
    tasks: Vec<WorkbackTaskInput>,
    anchor_date: String,
    mode: String,
    holiday_dates: Vec<String>,
    plan_id: Option<String>,
) -> Result<WorkbackPlan, String> {
    run_store(&state, move |s| {
        s.plan_workback_for_plan(
            plan_id.as_deref(),
            &tasks,
            &anchor_date,
            &mode,
            &holiday_dates,
            None,
        )
    })
    .await
}

#[tauri::command]
pub async fn create_backup(state: State<'_, AppState>) -> Result<BackupInfo, String> {
    let dir = Arc::clone(&state.backup_dir);
    run_store(&state, move |s| s.create_rotating_backup(&dir, 7)).await
}

#[tauri::command]
pub async fn export_json_snapshot(state: State<'_, AppState>) -> Result<String, String> {
    run_store(&state, |s| s.export_json_snapshot()).await
}
