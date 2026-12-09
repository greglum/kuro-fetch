use kuro_fetch_core::{
    AddBlockInput, AddRoutineInput, BlockKind, DayKey, Store, WorkbackTaskInput, current_week_start,
};
use serde_json::{Value, json};

pub use crate::schemas::tool_definitions;

pub(super) fn str_arg<'a>(args: &'a Value, key: &str) -> Result<&'a str, String> {
    args.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("missing string argument '{key}'"))
}

fn week_arg(args: &Value) -> Result<String, String> {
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

fn opt_bool(args: &Value, key: &str) -> Result<Option<bool>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(*b)),
        Some(_) => Err(format!("argument '{key}' must be a boolean")),
    }
}

/// Agents may only write review files inside the Obsidian folder chosen in Settings.
fn export_target_in_vault(store: &Store, target: &str) -> Result<std::path::PathBuf, String> {
    use std::path::{Component, Path};
    let vault = store
        .read_settings()
        .map_err(|e| e.to_string())?
        .obsidian_dir
        .ok_or("set an Obsidian folder in Kuro Fetch settings before exporting to a path")?;
    let path = Path::new(target);
    if !path.is_absolute() || path.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err("targetPath must be an absolute path without '..'".to_string());
    }
    // Resolve symlinks on the existing part of the path so a link inside the vault cannot send
    // the export elsewhere. The part that does not exist yet cannot contain a link.
    let vault_real =
        std::fs::canonicalize(&vault).map_err(|e| format!("Obsidian folder {vault}: {e}"))?;
    let mut existing = path;
    let mut rest = Vec::new();
    // symlink_metadata sees a dangling link, which canonicalize then refuses.
    while std::fs::symlink_metadata(existing).is_err() {
        rest.push(
            existing
                .file_name()
                .ok_or("targetPath has no existing parent")?,
        );
        existing = existing
            .parent()
            .ok_or("targetPath has no existing parent")?;
    }
    let mut resolved = std::fs::canonicalize(existing).map_err(|e| e.to_string())?;
    resolved.extend(rest.iter().rev());
    if !resolved.starts_with(&vault_real) {
        return Err(format!(
            "targetPath must be inside the Obsidian folder {vault}"
        ));
    }
    Ok(resolved)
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
            let start = week_arg(args)?;
            if let Some(target) = opt_str(args, "targetPath")?.filter(|s| !s.trim().is_empty()) {
                let path = export_target_in_vault(store, target)?;
                to_json(
                    store
                        .export_week_markdown(&start, &path)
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
            let holidays: Vec<String> = args
                .get("holidayDates")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default();
            let tasks_val = args
                .get("tasks")
                .ok_or_else(|| "missing array argument 'tasks'".to_string())?;
            let tasks: Vec<WorkbackTaskInput> =
                serde_json::from_value(tasks_val.clone()).map_err(|e| e.to_string())?;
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
mod tests {
    use super::*;

    #[test]
    fn mcp_round3_tools_save_schedule_capture_and_list_activity() {
        let defs = tool_definitions();
        let mut store = Store::open_in_memory().unwrap();
        store.set_actor("mcp");
        let mut call = |name, args| {
            assert!(
                defs.as_array()
                    .unwrap()
                    .iter()
                    .any(|tool| tool["name"] == name)
            );
            call_tool(&mut store, name, &args).unwrap()
        };
        let saved = call(
            "save_workback_plan",
            json!({
                "name": "Release", "anchorDate": "2030-01-07", "mode": "forward",
                "steps": [{ "id": "prep", "name": "Prepare release", "estimateHours": 1 }]
            }),
        );
        let id = &saved["id"];
        let scheduled = call("schedule_workback_plan", json!({ "planId": id }));
        let block_id = &scheduled["createdBlockIds"][0];
        assert!(block_id.is_string());
        let plans = call("list_workback_plans", json!({}));
        assert_eq!(&plans[0]["steps"][0]["linkedBlockId"], block_id);
        let captured = call(
            "quick_capture",
            json!({
                "raw": "@ Client review #123 45m",
                "referenceWeekStart": "2030-01-07", "defaultDay": "thu"
            }),
        );
        assert_eq!(captured["kind"], "event");
        assert_eq!(captured["dayKey"], "thu");
        assert_eq!(captured["textMd"], "Client review #123");
        assert_eq!(captured["minutes"], 45);
        let activity = call("list_activity", json!({ "limit": 2 }));
        assert_eq!(activity[0]["actor"], "mcp");
        assert_eq!(activity[0]["summary"], "Client review #123");
        assert_eq!(activity[1]["label"], "Schedule workback plan");
        assert_eq!(activity[1]["reversible"], true);
        assert_eq!(
            &call("delete_workback_plan", json!({ "planId": id }))["deleted"],
            id
        );
        assert_eq!(call("list_workback_plans", json!({})), json!([]));
    }

    #[test]
    fn mcp_exposes_at_least_18_tools_and_supports_undo_close_day_and_workback() {
        let defs = tool_definitions();
        let arr = defs.as_array().expect("tools array");
        assert!(arr.len() >= 18, "expected >= 18 tools, got {}", arr.len());

        let mut store = Store::open_in_memory().expect("open");
        let added = call_tool(
            &mut store,
            "add_block",
            &json!({ "weekStart": "2026-12-07", "day": "mon", "text": "Draft spec 1h" }),
        )
        .expect("add");
        let block_id = added["id"].as_str().expect("id").to_string();

        let preview = call_tool(
            &mut store,
            "close_day",
            &json!({ "weekStart": "2026-12-07", "fromDay": "mon", "toDay": "tue", "confirmed": false }),
        )
        .expect("dry run");
        assert_eq!(preview["applied"], false);
        assert_eq!(preview["openBlockIds"].as_array().unwrap().len(), 1);

        let applied = call_tool(
            &mut store,
            "close_day",
            &json!({
                "weekStart": "2026-12-07", "fromDay": "mon", "toDay": "tue",
                "confirmed": true, "blockIds": preview["openBlockIds"].clone()
            }),
        )
        .expect("confirmed");
        assert_eq!(applied["applied"], true);

        let undone = call_tool(&mut store, "undo_last", &json!({})).expect("undo");
        assert_eq!(undone["undone"], "Close day");
        assert_eq!(undone["status"]["canRedo"], true);

        let redone = call_tool(&mut store, "redo_last", &json!({})).expect("redo");
        assert_eq!(redone["redone"], "Close day");

        let week = call_tool(
            &mut store,
            "get_week",
            &json!({ "weekStart": "2026-12-07" }),
        )
        .expect("week");
        let tue_blocks = week["days"][1]["blocks"].as_array().unwrap();
        assert_eq!(tue_blocks[0]["id"], block_id);

        let plan = call_tool(
            &mut store,
            "plan_workback",
            &json!({
                "anchorDate": "2026-12-11",
                "mode": "workback",
                "tasks": [
                    { "id": "t1", "name": "Design", "estimateHours": 6, "dependsOn": [] },
                    { "id": "t2", "name": "Build", "estimateHours": 8, "dependsOn": ["t1"] }
                ]
            }),
        )
        .expect("workback");
        assert_eq!(plan["tasks"].as_array().unwrap().len(), 2);
    }
    #[test]
    fn export_target_refuses_a_symlink_that_leaves_the_vault() {
        let root = std::env::temp_dir().join(format!("kf-vault-{}", std::process::id()));
        let (vault, outside) = (root.join("vault"), root.join("outside"));
        std::fs::create_dir_all(&vault).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::os::unix::fs::symlink(&outside, vault.join("link")).unwrap();
        let mut store = Store::open_in_memory().expect("open");
        store
            .update_settings(None, None, None, None, None, vault.to_str())
            .unwrap();

        let inside = vault.join("weeks").join("w.json");
        assert!(export_target_in_vault(&store, inside.to_str().unwrap()).is_ok());
        let escaped = vault.join("link").join("w.json");
        assert!(export_target_in_vault(&store, escaped.to_str().unwrap()).is_err());
        std::fs::remove_dir_all(&root).unwrap();
    }
}
