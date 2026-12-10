use kuro_fetch_core::{
    AddBlockInput, AddRoutineInput, BlockKind, DayKey, Store, WorkbackTaskInput, current_week_start,
};
use serde::Deserialize;
use serde_json::{Value, json};

pub use crate::schemas::tool_definitions;

pub(super) fn str_arg<'a>(args: &'a Value, key: &str) -> Result<&'a str, String> {
    args.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("missing string argument '{key}'"))
}

pub(super) fn week_arg(args: &Value) -> Result<String, String> {
    match args.get("weekStart") {
        None | Some(Value::Null) => Ok(current_week_start()),
        Some(Value::String(s)) if s.trim().is_empty() => Ok(current_week_start()),
        Some(Value::String(s)) => Ok(s.clone()),
        Some(_) => Err("argument 'weekStart' must be a YYYY-MM-DD string".to_string()),
    }
}

/// Optional arguments: absent or null is `None`; present with the wrong JSON type is an error,
/// so a malformed call fails loudly instead of silently using a default.
pub(super) fn opt_str<'a>(args: &'a Value, key: &str) -> Result<Option<&'a str>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s)),
        Some(_) => Err(format!("argument '{key}' must be a string")),
    }
}

pub(super) fn opt_i64(args: &Value, key: &str) -> Result<Option<i64>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_i64()
            .map(Some)
            .ok_or_else(|| format!("argument '{key}' must be an integer")),
    }
}

pub(super) fn opt_bool(args: &Value, key: &str) -> Result<Option<bool>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(*b)),
        Some(_) => Err(format!("argument '{key}' must be a boolean")),
    }
}

/// Agents may only write review files inside the Obsidian folder chosen in Settings.
fn export_target_in_vault(
    store: &Store,
    target: &std::path::Path,
) -> Result<(std::path::PathBuf, std::path::PathBuf), String> {
    use std::path::Component;
    let vault = store
        .read_settings()
        .map_err(|e| e.to_string())?
        .obsidian_dir
        .ok_or("set an Obsidian folder in Kuro Fetch settings before exporting to a path")?;
    let vault_path =
        kuro_fetch_core::settings::expand_tilde_path(&vault).map_err(|e| e.to_string())?;
    let target_buf = match target.to_str() {
        Some(raw) => {
            kuro_fetch_core::settings::expand_tilde_path(raw).map_err(|e| e.to_string())?
        }
        None => target.to_path_buf(),
    };
    let target = target_buf.as_path();
    if !target.is_absolute()
        || target
            .components()
            .any(|c| matches!(c, Component::ParentDir))
    {
        return Err("targetPath must be an absolute path without '..'".to_string());
    }
    let vault_real =
        std::fs::canonicalize(&vault_path).map_err(|e| format!("Obsidian folder {vault}: {e}"))?;
    let mut existing = target;
    let mut rest = Vec::new();
    while let Err(err) = std::fs::symlink_metadata(existing) {
        if err.kind() != std::io::ErrorKind::NotFound {
            return Err(err.to_string());
        }
        let Some(name) = existing.file_name() else {
            return Err("targetPath has no existing parent".to_string());
        };
        rest.push(name);
        existing = existing
            .parent()
            .ok_or("targetPath has no existing parent")?;
    }
    if existing == target
        && std::fs::symlink_metadata(existing).is_ok_and(|m| m.file_type().is_symlink())
    {
        return Err("targetPath must not be a symlink".to_string());
    }
    let mut resolved = std::fs::canonicalize(existing).map_err(|e| e.to_string())?;
    resolved.extend(rest.iter().rev());
    if !resolved.starts_with(&vault_real) {
        return Err(format!(
            "targetPath must be inside the Obsidian folder {vault}"
        ));
    }
    Ok((vault_real, resolved))
}

pub(super) fn to_json<T: serde::Serialize>(val: T) -> Result<Value, String> {
    serde_json::to_value(val).map_err(|e| e.to_string())
}

pub fn call_tool(store: &mut Store, name: &str, args: &Value) -> Result<Value, String> {
    match name {
        "get_week" => to_json(
            store
                .get_week(&week_arg(args)?)
                .map_err(|e| e.to_string())?,
        ),
        "set_intention" => {
            let start = week_arg(args)?;
            let saved = store
                .set_intention(&start, str_arg(args, "intention")?)
                .map_err(|e| e.to_string())?;
            Ok(json!({ "weekStart": start, "intention": saved }))
        }
        "add_block" => {
            let day_key = DayKey::parse(str_arg(args, "day")?).map_err(|e| e.to_string())?;
            let kind_str = opt_str(args, "kind")?.unwrap_or("todo");
            let kind = BlockKind::parse(kind_str).map_err(|e| e.to_string())?;
            let block = store
                .add_block(AddBlockInput {
                    week_start: week_arg(args)?,
                    day_key,
                    kind,
                    text_md: str_arg(args, "text")?.to_string(),
                    minutes: opt_i64(args, "minutes")?,
                    goal_id: opt_str(args, "goalId")?.map(str::to_string),
                })
                .map_err(|e| e.to_string())?;
            to_json(block)
        }
        "update_block_text" => to_json(
            store
                .update_block_text(str_arg(args, "blockId")?, str_arg(args, "text")?)
                .map_err(|e| e.to_string())?,
        ),
        "toggle_todo" => to_json(
            store
                .toggle_todo(str_arg(args, "blockId")?)
                .map_err(|e| e.to_string())?,
        ),
        "move_block" => {
            let block_id = str_arg(args, "blockId")?;
            let target_day =
                DayKey::parse(str_arg(args, "targetDay")?).map_err(|e| e.to_string())?;
            let before = opt_str(args, "beforeBlockId")?;
            to_json(
                store
                    .move_block(block_id, target_day, before)
                    .map_err(|e| e.to_string())?,
            )
        }
        "delete_block" => {
            let block_id = str_arg(args, "blockId")?;
            store.delete_block(block_id).map_err(|e| e.to_string())?;
            Ok(json!({ "deleted": block_id }))
        }
        "search_blocks" => {
            let limit = opt_i64(args, "limit")?.unwrap_or(20);
            to_json(
                store
                    .search_blocks(str_arg(args, "query")?, limit)
                    .map_err(|e| e.to_string())?,
            )
        }
        "trigger_rollover" => to_json(
            store
                .trigger_rollover(&week_arg(args)?)
                .map_err(|e| e.to_string())?,
        ),
        "import_ics" => to_json(
            store
                .import_ics(&week_arg(args)?, str_arg(args, "icsText")?)
                .map_err(|e| e.to_string())?,
        ),
        "export_week_markdown" => {
            let start = kuro_fetch_core::normalize_week_start(&week_arg(args)?)
                .map_err(|e| e.to_string())?;
            if let Some(target) = opt_str(args, "targetPath")?.filter(|s| !s.trim().is_empty()) {
                let final_path = kuro_fetch_core::export::resolve_week_review_path(
                    std::path::Path::new(target),
                    &start,
                );
                let (vault_real, resolved) = export_target_in_vault(store, &final_path)?;
                to_json(
                    store
                        .export_week_markdown_in_root(
                            start,
                            vault_real.to_string_lossy().into_owned(),
                            resolved.to_string_lossy().into_owned(),
                        )
                        .map_err(|e| e.to_string())?,
                )
            } else {
                let md = store
                    .render_week_markdown(&start)
                    .map_err(|e| e.to_string())?;
                Ok(json!({ "weekStart": start, "markdown": md }))
            }
        }
        "undo_last" => {
            let undone = store.undo_last().map_err(|e| e.to_string())?;
            let status = store.undo_status().map_err(|e| e.to_string())?;
            Ok(json!({ "undone": undone, "status": status }))
        }
        "redo_last" => {
            let redone = store.redo_last().map_err(|e| e.to_string())?;
            let status = store.undo_status().map_err(|e| e.to_string())?;
            Ok(json!({ "redone": redone, "status": status }))
        }
        "list_routines" => to_json(store.list_routines().map_err(|e| e.to_string())?),
        "add_routine" => {
            let days_raw = args
                .get("days")
                .and_then(Value::as_array)
                .ok_or_else(|| "missing array argument 'days'".to_string())?;
            let mut days = Vec::with_capacity(days_raw.len());
            for item in days_raw {
                let raw = item
                    .as_str()
                    .ok_or_else(|| "days entries must be strings".to_string())?;
                days.push(DayKey::parse(raw).map_err(|e| e.to_string())?);
            }
            let routine = store
                .add_routine(AddRoutineInput {
                    text_md: str_arg(args, "text")?.to_string(),
                    days,
                    minutes: opt_i64(args, "minutes")?,
                    goal_id: opt_str(args, "goalId")?.map(str::to_string),
                })
                .map_err(|e| e.to_string())?;
            to_json(routine)
        }
        "delete_routine" => {
            let id = str_arg(args, "routineId")?;
            store.delete_routine(id).map_err(|e| e.to_string())?;
            Ok(json!({ "deleted": id }))
        }
        "list_icebox" => to_json(store.list_icebox().map_err(|e| e.to_string())?),
        "add_icebox_item" => to_json(
            store
                .add_icebox_item(
                    str_arg(args, "text")?,
                    opt_i64(args, "minutes")?,
                    opt_str(args, "goalId")?,
                )
                .map_err(|e| e.to_string())?,
        ),
        "move_block_to_week" => {
            let block_id = str_arg(args, "blockId")?;
            let target_week = str_arg(args, "targetWeekStart")?;
            let target_day =
                DayKey::parse(str_arg(args, "targetDay")?).map_err(|e| e.to_string())?;
            to_json(
                store
                    .move_block_to_week(block_id, target_week, target_day)
                    .map_err(|e| e.to_string())?,
            )
        }
        "goal_balance" => to_json(
            store
                .goal_balance(&week_arg(args)?)
                .map_err(|e| e.to_string())?,
        ),
        "get_stale_items" => {
            let min = opt_i64(args, "minCarries")?.unwrap_or(2);
            to_json(store.get_stale_items(min).map_err(|e| e.to_string())?)
        }
        "close_day" => {
            let start = week_arg(args)?;
            let from_day = DayKey::parse(str_arg(args, "fromDay")?).map_err(|e| e.to_string())?;
            let to_day = DayKey::parse(str_arg(args, "toDay")?).map_err(|e| e.to_string())?;
            let confirmed = opt_bool(args, "confirmed")?.unwrap_or(false);
            let ids: Option<Vec<String>> = if confirmed {
                let list = args
                    .get("blockIds")
                    .and_then(Value::as_array)
                    .ok_or("confirmed=true needs 'blockIds' from a preview (confirmed=false)")?;
                let ids = list
                    .iter()
                    .map(|v| v.as_str().map(str::to_string))
                    .collect::<Option<Vec<_>>>()
                    .ok_or("'blockIds' must be an array of strings")?;
                Some(ids)
            } else {
                None
            };
            to_json(
                store
                    .close_day(&start, from_day, to_day, ids.as_deref())
                    .map_err(|e| e.to_string())?,
            )
        }
        "mine_week_digest" => {
            let start = week_arg(args)?;
            let md = store.mine_week_digest(&start).map_err(|e| e.to_string())?;
            Ok(json!({ "weekStart": start, "markdown": md }))
        }
        "plan_workback" => {
            let anchor = str_arg(args, "anchorDate")?;
            let mode = opt_str(args, "mode")?.unwrap_or("workback");
            if !matches!(mode, "workback" | "forward") {
                return Err("argument 'mode' must be 'workback' or 'forward'".to_string());
            }
            let holidays = match args.get("holidayDates") {
                None | Some(Value::Null) => Vec::new(),
                Some(v) => Vec::<String>::deserialize(v)
                    .map_err(|_| "argument 'holidayDates' must be an array of strings")?,
            };
            let tasks_val = args
                .get("tasks")
                .ok_or_else(|| "missing array argument 'tasks'".to_string())?;
            let tasks =
                Vec::<WorkbackTaskInput>::deserialize(tasks_val).map_err(|e| e.to_string())?;
            to_json(
                store
                    .plan_workback(&tasks, anchor, mode, &holidays, None)
                    .map_err(|e| e.to_string())?,
            )
        }
        "list_archived_weeks" => {
            let current = opt_str(args, "currentWeekStart")?
                .filter(|s| !s.trim().is_empty())
                .map(str::to_string)
                .unwrap_or_else(current_week_start);
            to_json(
                store
                    .list_archived_weeks(&current)
                    .map_err(|e| e.to_string())?,
            )
        }
        "export_json_snapshot" => {
            let json_str = store.export_json_snapshot().map_err(|e| e.to_string())?;
            Ok(json!({ "snapshotJson": json_str }))
        }
        other => crate::tools_extra::call_tool(store, other, args),
    }
}

#[cfg(test)]
#[path = "tools_tests.rs"]
mod tests;
