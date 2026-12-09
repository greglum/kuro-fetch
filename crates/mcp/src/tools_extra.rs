use kuro_fetch_core::{DayKey, SaveWorkbackPlanInput, Store, current_week_start};
use serde_json::{Value, json};

use crate::tools::{opt_i64, opt_str, str_arg, to_json};

pub(super) fn call_tool(store: &mut Store, name: &str, args: &Value) -> Result<Value, String> {
    match name {
        "list_workback_plans" => to_json(store.list_workback_plans().map_err(|e| e.to_string())?),
        "save_workback_plan" => {
            let input: SaveWorkbackPlanInput =
                serde_json::from_value(args.clone()).map_err(|e| e.to_string())?;
            to_json(store.save_workback_plan(input).map_err(|e| e.to_string())?)
        }
        "delete_workback_plan" => {
            let id = str_arg(args, "planId")?;
            store.delete_workback_plan(id).map_err(|e| e.to_string())?;
            Ok(json!({ "deleted": id }))
        }
        "schedule_workback_plan" => to_json(
            store
                .schedule_workback_plan(str_arg(args, "planId")?)
                .map_err(|e| e.to_string())?,
        ),
        "list_activity" => {
            let limit = opt_i64(args, "limit")?.unwrap_or(20);
            to_json(store.list_activity(limit).map_err(|e| e.to_string())?)
        }
        "quick_capture" => {
            let raw = str_arg(args, "raw")?;
            let week = opt_str(args, "referenceWeekStart")?
                .filter(|s| !s.trim().is_empty())
                .map(str::to_string)
                .unwrap_or_else(current_week_start);
            let day = DayKey::parse(opt_str(args, "defaultDay")?.unwrap_or("notes"))
                .map_err(|e| e.to_string())?;
            to_json(
                store
                    .quick_capture(raw, &week, day)
                    .map_err(|e| e.to_string())?,
            )
        }
        "set_block_goal" => {
            let block_id = str_arg(args, "blockId")?;
            let goal_id = opt_str(args, "goalId")?.filter(|s| !s.trim().is_empty());
            to_json(
                store
                    .set_block_goal(block_id, goal_id)
                    .map_err(|e| e.to_string())?,
            )
        }
        "set_block_minutes" => {
            let block_id = str_arg(args, "blockId")?;
            let minutes = opt_i64(args, "minutes")?;
            to_json(
                store
                    .set_block_minutes(block_id, minutes)
                    .map_err(|e| e.to_string())?,
            )
        }
        "create_goal" => {
            let name = str_arg(args, "name")?;
            let hue = opt_i64(args, "hue")?.unwrap_or(0);
            to_json(store.create_goal(name, hue).map_err(|e| e.to_string())?)
        }
        "undo_activity_entry" => {
            let seq = opt_i64(args, "seq")?.ok_or("missing integer argument 'seq'")?;
            let label = store.undo_activity_entry(seq).map_err(|e| e.to_string())?;
            Ok(json!({ "reverted": label, "seq": seq }))
        }
        other => Err(format!("unknown tool '{other}'")),
    }
}
