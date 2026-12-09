use kuro_fetch_core::{
    ActivityEntry, Block, DayKey, ParsedCapture, SaveWorkbackPlanInput, SavedWorkbackPlan,
    SchedulePlanResult,
};
use tauri::State;

use crate::AppState;
use crate::commands::run_store;

#[tauri::command]
pub async fn list_workback_plans(
    state: State<'_, AppState>,
) -> Result<Vec<SavedWorkbackPlan>, String> {
    run_store(&state, |s| s.list_workback_plans()).await
}

#[tauri::command]
pub async fn save_workback_plan(
    state: State<'_, AppState>,
    input: SaveWorkbackPlanInput,
) -> Result<SavedWorkbackPlan, String> {
    run_store(&state, move |s| s.save_workback_plan(input)).await
}

#[tauri::command]
pub async fn delete_workback_plan(
    state: State<'_, AppState>,
    plan_id: String,
) -> Result<(), String> {
    run_store(&state, move |s| s.delete_workback_plan(&plan_id)).await
}

#[tauri::command]
pub async fn schedule_workback_plan(
    state: State<'_, AppState>,
    plan_id: String,
) -> Result<SchedulePlanResult, String> {
    run_store(&state, move |s| s.schedule_workback_plan(&plan_id)).await
}

#[tauri::command]
pub async fn list_activity(
    state: State<'_, AppState>,
    limit: i64,
) -> Result<Vec<ActivityEntry>, String> {
    run_store(&state, move |s| s.list_activity(limit)).await
}

#[tauri::command]
pub async fn undo_activity_entry(state: State<'_, AppState>, seq: i64) -> Result<String, String> {
    run_store(&state, move |s| s.undo_activity_entry(seq)).await
}

#[tauri::command]
pub async fn preview_quick_capture(
    state: State<'_, AppState>,
    raw: String,
    reference_week_start: String,
    default_day: DayKey,
) -> Result<ParsedCapture, String> {
    run_store(&state, move |s| {
        s.preview_quick_capture(&raw, &reference_week_start, default_day)
    })
    .await
}

#[tauri::command]
pub async fn set_block_minutes(
    state: State<'_, AppState>,
    block_id: String,
    minutes: Option<i64>,
) -> Result<Block, String> {
    run_store(&state, move |s| s.set_block_minutes(&block_id, minutes)).await
}

#[tauri::command]
pub async fn quick_capture(
    state: State<'_, AppState>,
    raw: String,
    reference_week_start: String,
    default_day: DayKey,
) -> Result<Block, String> {
    run_store(&state, move |s| {
        s.quick_capture(&raw, &reference_week_start, default_day)
    })
    .await
}
