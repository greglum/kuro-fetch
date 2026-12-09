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
        other => Err(format!("unknown tool '{other}'")),
    }
}
