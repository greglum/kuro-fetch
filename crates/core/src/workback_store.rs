use rusqlite::{OptionalExtension, Transaction, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use crate::model::{CoreError, DayKey, WorkbackTaskInput};
use crate::ops::merge_field_clocks;
use crate::week_math::{new_id, next_hlc_after, parse_iso_date};
pub(crate) use crate::workback_read::{list_workback_plans, missing_plan, read_plan};
use crate::{Store, workback};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedWorkbackStep {
    pub id: String,
    pub step_key: String,
    pub name: String,
    pub estimate_hours: i64,
    pub depends_on: Vec<String>,
    pub linked_block_id: Option<String>,
    pub linked_week_start: Option<String>,
    pub linked_day_key: Option<DayKey>,
    pub linked_done: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedWorkbackPlan {
    pub id: String,
    pub name: String,
    pub anchor_date: String,
    pub mode: String,
    pub holiday_dates: Vec<String>,
    pub steps: Vec<SavedWorkbackStep>,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveWorkbackPlanInput {
    pub id: Option<String>,
    pub name: String,
    pub anchor_date: String,
    pub mode: String,
    #[serde(default)]
    pub holiday_dates: Vec<String>,
    pub steps: Vec<WorkbackTaskInput>,
    #[serde(default)]
    pub expected_updated_at: Option<String>,
}

fn join_dependencies(dependencies: &[String]) -> String {
    dependencies
        .iter()
        .map(|raw| {
            let id = raw.trim();
            if id.contains([',', '"', '\n', '\r']) {
                format!("\"{}\"", id.replace('"', "\"\""))
            } else {
                id.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(",")
}

struct ExistingPlan {
    name: String,
    anchor_date: String,
    mode: String,
    holidays_csv: String,
    updated_at: String,
    clocks: String,
}

struct StepRow {
    id: String,
    name: String,
    estimate_hours: i64,
    depends_on_csv: String,
    sort_order: i64,
    updated_at: String,
    clocks: String,
}

fn active_steps(
    tx: &Transaction<'_>,
    plan_id: &str,
) -> Result<HashMap<String, StepRow>, CoreError> {
    let mut stmt = tx.prepare(
        "SELECT step_key, id, name, estimate_hours, depends_on_csv, sort_order, updated_at, field_clocks
         FROM workback_steps WHERE plan_id = ?1 AND deleted_at IS NULL",
    )?;
    let steps = stmt
        .query_map([plan_id], |row| {
            Ok((
                row.get(0)?,
                StepRow {
                    id: row.get(1)?,
                    name: row.get(2)?,
                    estimate_hours: row.get(3)?,
                    depends_on_csv: row.get(4)?,
                    sort_order: row.get(5)?,
                    updated_at: row.get(6)?,
                    clocks: row.get(7)?,
                },
            ))
        })?
        .collect::<Result<_, _>>()?;
    Ok(steps)
}

fn tombstone_steps(
    tx: &Transaction<'_>,
    steps: HashMap<String, StepRow>,
    now: &str,
) -> Result<(), CoreError> {
    let mut stmt = tx.prepare(
        "UPDATE workback_steps SET deleted_at = ?1, updated_at = ?1, field_clocks = ?2 WHERE id = ?3",
    )?;
    for step in steps.into_values() {
        let clocks = merge_field_clocks(&step.clocks, &[("deleted_at", now)]);
        stmt.execute(params![now, clocks, step.id])?;
    }
    Ok(())
}

fn active_plan_state(tx: &Transaction<'_>, id: &str) -> Result<ExistingPlan, CoreError> {
    tx.query_row(
        "SELECT name, anchor_date, mode, holidays_csv, updated_at, field_clocks
         FROM workback_plans WHERE id = ?1 AND deleted_at IS NULL",
        [id],
        |row| {
            Ok(ExistingPlan {
                name: row.get(0)?,
                anchor_date: row.get(1)?,
                mode: row.get(2)?,
                holidays_csv: row.get(3)?,
                updated_at: row.get(4)?,
                clocks: row.get(5)?,
            })
        },
    )
    .optional()?
    .ok_or_else(|| missing_plan(id))
}

/// Newest stored stamp across a plan row and its steps, so one fresh HLC beats every row it stamps.
fn newest_stamp<'a>(plan: Option<&'a str>, steps: &'a HashMap<String, StepRow>) -> Option<&'a str> {
    steps
        .values()
        .map(|s| s.updated_at.as_str())
        .chain(plan)
        .max()
}

fn bump_changed<'a>(out: &mut Vec<(&'a str, &'a str)>, hlc: &'a str, col: &'a str, changed: bool) {
    if changed {
        out.push((col, hlc));
    }
}

impl Store {
    pub fn list_workback_plans(&self) -> Result<Vec<SavedWorkbackPlan>, CoreError> {
        let tx = self.conn.unchecked_transaction()?;
        list_workback_plans(&tx)
    }

    pub fn save_workback_plan(
        &mut self,
        input: SaveWorkbackPlanInput,
    ) -> Result<SavedWorkbackPlan, CoreError> {
        let name = input.name.trim();
        if name.is_empty() {
            return Err(CoreError::Validation(
                "workback plan name cannot be empty".into(),
            ));
        }
        if !matches!(input.mode.as_str(), "workback" | "forward") {
            return Err(CoreError::Validation(
                "mode must be 'workback' or 'forward'".into(),
            ));
        }
        let anchor_date = parse_iso_date(&input.anchor_date)?
            .format("%Y-%m-%d")
            .to_string();
        let holidays = input
            .holiday_dates
            .iter()
            .map(|d| parse_iso_date(d).map(|d| d.format("%Y-%m-%d").to_string()))
            .collect::<Result<Vec<_>, _>>()?
            .join(",");
        workback::validate_and_toposort(&input.steps)?;

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (id, existing) = match input.id {
            Some(id) => {
                let prev = active_plan_state(&tx, &id)?;
                let expected = input
                    .expected_updated_at
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| {
                        CoreError::Validation(
                            "expectedUpdatedAt is required when updating an existing workback plan"
                                .into(),
                        )
                    })?;
                if expected != prev.updated_at {
                    return Err(CoreError::Validation(
                        "workback plan changed elsewhere; reload before saving".into(),
                    ));
                }
                (id, Some(prev))
            }
            None => (new_id(), None),
        };
        let mut old_steps = active_steps(&tx, &id)?;
        let now = next_hlc_after(newest_stamp(
            existing.as_ref().map(|p| p.updated_at.as_str()),
            &old_steps,
        ));
        let existing_clocks = existing.as_ref().map_or("{}", |p| p.clocks.as_str());
        let mut plan_fields = Vec::new();
        bump_changed(
            &mut plan_fields,
            &now,
            "name",
            existing.as_ref().is_none_or(|p| p.name != name),
        );
        bump_changed(
            &mut plan_fields,
            &now,
            "anchor_date",
            existing
                .as_ref()
                .is_none_or(|p| p.anchor_date != anchor_date),
        );
        bump_changed(
            &mut plan_fields,
            &now,
            "mode",
            existing.as_ref().is_none_or(|p| p.mode != input.mode),
        );
        bump_changed(
            &mut plan_fields,
            &now,
            "holidays_csv",
            existing.as_ref().is_none_or(|p| p.holidays_csv != holidays),
        );
        if existing.is_none() {
            plan_fields.push(("steps", now.as_str()));
            let clocks = merge_field_clocks(existing_clocks, &plan_fields);
            tx.execute(
                "INSERT INTO workback_plans (id, name, anchor_date, mode, holidays_csv, updated_at, field_clocks)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![id, name, anchor_date, input.mode, holidays, now, clocks],
            )?;
        }

        let mut steps_changed = false;
        for (sort_order, task) in input.steps.iter().enumerate() {
            let step_key = task.id.trim();
            let step_name = task.name.trim();
            let deps_csv = join_dependencies(&task.depends_on);
            let order_i64 = sort_order as i64;
            let (step_id, step_clocks, prev) = match old_steps.remove(step_key) {
                Some(s) => (s.id.clone(), s.clocks.clone(), Some(s)),
                None => (new_id(), "{}".to_string(), None),
            };
            let mut fields = Vec::new();
            if prev.is_none() {
                fields.extend([("plan_id", now.as_str()), ("step_key", now.as_str())]);
            }
            bump_changed(
                &mut fields,
                &now,
                "name",
                prev.as_ref().is_none_or(|s| s.name != step_name),
            );
            bump_changed(
                &mut fields,
                &now,
                "estimate_hours",
                prev.as_ref()
                    .is_none_or(|s| s.estimate_hours != task.estimate_hours),
            );
            bump_changed(
                &mut fields,
                &now,
                "depends_on_csv",
                prev.as_ref().is_none_or(|s| s.depends_on_csv != deps_csv),
            );
            bump_changed(
                &mut fields,
                &now,
                "sort_order",
                prev.as_ref().is_none_or(|s| s.sort_order != order_i64),
            );
            if !fields.is_empty() {
                steps_changed = true;
                let clocks = merge_field_clocks(&step_clocks, &fields);
                tx.execute(
                "INSERT INTO workback_steps (id, plan_id, step_key, name, estimate_hours, depends_on_csv, sort_order, updated_at, field_clocks)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                 ON CONFLICT(id) DO UPDATE SET name = excluded.name, estimate_hours = excluded.estimate_hours,
                    depends_on_csv = excluded.depends_on_csv, sort_order = excluded.sort_order,
                    updated_at = excluded.updated_at, field_clocks = excluded.field_clocks",
                params![step_id, id, step_key, step_name, task.estimate_hours, deps_csv, order_i64, now, clocks],
            )?;
            }
        }
        if !old_steps.is_empty() {
            steps_changed = true;
            tombstone_steps(&tx, old_steps, &now)?;
        }
        if existing.is_some() {
            if steps_changed {
                plan_fields.push(("steps", now.as_str()));
            }
            if !plan_fields.is_empty() {
                let clocks = merge_field_clocks(existing_clocks, &plan_fields);
                tx.execute(
                    "UPDATE workback_plans
                     SET name = ?1, anchor_date = ?2, mode = ?3, holidays_csv = ?4, updated_at = ?5, field_clocks = ?6
                     WHERE id = ?7",
                    params![name, anchor_date, input.mode, holidays, now, clocks, id],
                )?;
            }
        }
        let plan = read_plan(&tx, &id)?;
        tx.commit()?;
        Ok(plan)
    }

    pub fn delete_workback_plan(&mut self, plan_id: &str) -> Result<(), CoreError> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let existing = active_plan_state(&tx, plan_id)?;
        let steps = active_steps(&tx, plan_id)?;
        let now = next_hlc_after(newest_stamp(Some(&existing.updated_at), &steps));
        let clocks = merge_field_clocks(&existing.clocks, &[("deleted_at", &now)]);
        tx.execute(
            "UPDATE workback_plans SET deleted_at = ?1, updated_at = ?1, field_clocks = ?2 WHERE id = ?3",
            params![now, clocks, plan_id],
        )?;
        tombstone_steps(&tx, steps, &now)?;
        tx.commit()?;
        Ok(())
    }
}
