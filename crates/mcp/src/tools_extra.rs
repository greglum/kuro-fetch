use kuro_fetch_core::{
    DayKey, SaveWorkbackPlanInput, Store, UpdateRoutineInput, UpdateSettingsInput,
    current_week_start,
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::tools::{opt_bool, opt_i64, opt_str, str_arg, to_json, week_arg};

pub(super) fn call_tool(store: &mut Store, name: &str, args: &Value) -> Result<Value, String> {
    match name {
        "list_workback_plans" => to_json(store.list_workback_plans().map_err(|e| e.to_string())?),
        "save_workback_plan" => {
            let input = SaveWorkbackPlanInput::deserialize(args).map_err(|e| e.to_string())?;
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
        "update_goal" => {
            let goal_id = str_arg(args, "goalId")?;
            let name = opt_str(args, "name")?;
            let hue = opt_i64(args, "hue")?;
            let archived = opt_bool(args, "archived")?;
            to_json(
                store
                    .update_goal(goal_id, name, hue, archived)
                    .map_err(|e| e.to_string())?,
            )
        }
        "archive_goal" => {
            let goal_id = str_arg(args, "goalId")?;
            store.archive_goal(goal_id).map_err(|e| e.to_string())?;
            Ok(json!({ "archived": goal_id }))
        }
        "update_routine" => {
            let id = str_arg(args, "routineId")?.to_string();
            let text_md = str_arg(args, "text")?.to_string();
            let days_val = args
                .get("days")
                .ok_or_else(|| "missing array argument 'days'".to_string())?;
            let days = Vec::<DayKey>::deserialize(days_val).map_err(|e| e.to_string())?;
            let minutes = opt_i64(args, "minutes")?;
            let goal_id = opt_str(args, "goalId")?
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            to_json(
                store
                    .update_routine(UpdateRoutineInput {
                        id,
                        text_md,
                        days,
                        minutes,
                        goal_id,
                    })
                    .map_err(|e| e.to_string())?,
            )
        }
        "start_next_week" => {
            let current = opt_str(args, "currentWeekStart")?
                .filter(|s| !s.trim().is_empty())
                .map(str::to_string)
                .unwrap_or_else(current_week_start);
            to_json(store.start_next_week(&current).map_err(|e| e.to_string())?)
        }
        "mark_week_reviewed" => {
            let start = week_arg(args)?;
            let reviewed = opt_bool(args, "reviewed")?
                .ok_or_else(|| "missing boolean argument 'reviewed'".to_string())?;
            let next = store
                .mark_week_reviewed(&start, reviewed)
                .map_err(|e| e.to_string())?;
            Ok(json!({ "weekStart": start, "reviewed": next }))
        }
        "set_week_reflection" => {
            let start = week_arg(args)?;
            let reflection = str_arg(args, "reflection")?;
            let saved = store
                .set_week_reflection(&start, reflection)
                .map_err(|e| e.to_string())?;
            Ok(json!({ "weekStart": start, "reflectionMd": saved }))
        }
        "prep_meetings" => {
            let start = week_arg(args)?;
            let apply = opt_bool(args, "apply")?.unwrap_or(false);
            let ids: Option<Vec<String>> = match args.get("eventBlockIds") {
                None | Some(Value::Null) => None,
                Some(v) => {
                    let list = v
                        .as_array()
                        .ok_or("argument 'eventBlockIds' must be an array of strings")?;
                    let parsed = list
                        .iter()
                        .map(|item| item.as_str().map(str::to_string))
                        .collect::<Option<Vec<_>>>()
                        .ok_or("'eventBlockIds' must be an array of strings")?;
                    Some(parsed)
                }
            };
            to_json(
                store
                    .prep_meetings(&start, ids.as_deref(), apply)
                    .map_err(|e| e.to_string())?,
            )
        }
        "update_settings" => {
            let obj = args
                .as_object()
                .ok_or_else(|| "arguments must be a JSON object".to_string())?;
            for key in obj.keys() {
                if !matches!(
                    key.as_str(),
                    "theme"
                        | "density"
                        | "surface"
                        | "dayHours"
                        | "calendarAutoSync"
                        | "hideMeetingTimes"
                        | "soundEffects"
                ) {
                    return Err(format!(
                        "update_settings rejects unsupported or restricted key '{key}'"
                    ));
                }
            }
            let input = UpdateSettingsInput {
                theme: opt_str(args, "theme")?.map(str::to_string),
                density: opt_str(args, "density")?.map(str::to_string),
                surface: opt_str(args, "surface")?.map(str::to_string),
                day_hours: opt_i64(args, "dayHours")?,
                calendar_auto_sync: opt_bool(args, "calendarAutoSync")?,
                hide_meeting_times: opt_bool(args, "hideMeetingTimes")?,
                sound_effects: opt_bool(args, "soundEffects")?,
                ..Default::default()
            };
            to_json(
                store
                    .apply_settings_patch(input)
                    .map_err(|e| e.to_string())?,
            )
        }
        other => Err(format!("unknown tool '{other}'")),
    }
}
