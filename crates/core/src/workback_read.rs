//! Read queries for saved workback plans and their steps.
use rusqlite::{Connection, params};
use std::collections::HashMap;

use crate::model::{CoreError, DayKey};
use crate::workback_store::{SavedWorkbackPlan, SavedWorkbackStep};

fn split_dependencies(csv: &str) -> Vec<String> {
    if csv.is_empty() {
        return Vec::new();
    }
    let mut values = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = csv.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                field.push('"');
            }
            '"' => quoted = !quoted,
            ',' if !quoted => values.push(std::mem::take(&mut field)),
            _ => field.push(ch),
        }
    }
    values.push(field);
    values
}

const PLAN_COLUMNS: &str =
    "SELECT id, name, anchor_date, mode, holidays_csv, updated_at FROM workback_plans";

/// A step links to `linked_block_id` while that block is live, else to its latest live slice,
/// so deleting the final slice of a split step never makes it look unscheduled.
const STEP_COLUMNS: &str =
    "SELECT s.plan_id, s.id, s.step_key, s.name, s.estimate_hours, s.depends_on_csv,
        b.id, CASE WHEN w.id = ?1 THEN 'backlog' ELSE w.start_date END,
        b.day_key, COALESCE(b.done, 0)
 FROM workback_steps s
 LEFT JOIN blocks b ON b.deleted_at IS NULL AND b.id = COALESCE(
     (SELECT lb.id FROM blocks lb WHERE lb.id = s.linked_block_id AND lb.deleted_at IS NULL),
     (SELECT sb.block_id FROM workback_step_blocks sb
      JOIN blocks sl ON sl.id = sb.block_id AND sl.deleted_at IS NULL
      WHERE sb.step_id = s.id ORDER BY sb.slice_index DESC LIMIT 1))
 LEFT JOIN weeks w ON w.id = b.week_id AND w.deleted_at IS NULL";

fn plan_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<SavedWorkbackPlan> {
    let holidays: String = row.get(4)?;
    Ok(SavedWorkbackPlan {
        id: row.get(0)?,
        name: row.get(1)?,
        anchor_date: row.get(2)?,
        mode: row.get(3)?,
        holiday_dates: holidays
            .split(',')
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect(),
        steps: Vec::new(),
        updated_at: row.get(5)?,
    })
}

fn step_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<(String, SavedWorkbackStep)> {
    let day: Option<String> = row.get(8)?;
    Ok((
        row.get(0)?,
        SavedWorkbackStep {
            id: row.get(1)?,
            step_key: row.get(2)?,
            name: row.get(3)?,
            estimate_hours: row.get(4)?,
            depends_on: split_dependencies(&row.get::<_, String>(5)?),
            linked_block_id: row.get(6)?,
            linked_week_start: row.get(7)?,
            linked_day_key: day.as_deref().and_then(|key| DayKey::parse(key).ok()),
            linked_done: row.get(9)?,
        },
    ))
}

fn read_plans(conn: &Connection, id: Option<&str>) -> Result<Vec<SavedWorkbackPlan>, CoreError> {
    let icebox = crate::review::ICEBOX_WEEK_ID;
    let (mut plans, steps) = match id {
        Some(id) => {
            let plans = conn
                .prepare(&format!(
                    "{PLAN_COLUMNS} WHERE id = ?1 AND deleted_at IS NULL"
                ))?
                .query_map([id], plan_from_row)?
                .collect::<Result<Vec<_>, _>>()?;
            let steps = conn
                .prepare(&format!(
                    "{STEP_COLUMNS} WHERE s.plan_id = ?2 AND s.deleted_at IS NULL
                     ORDER BY s.sort_order, s.id"
                ))?
                .query_map(params![icebox, id], step_from_row)?
                .collect::<Result<Vec<_>, _>>()?;
            (plans, steps)
        }
        None => {
            let plans = conn
                .prepare(&format!(
                    "{PLAN_COLUMNS} WHERE deleted_at IS NULL ORDER BY updated_at DESC, id ASC"
                ))?
                .query_map([], plan_from_row)?
                .collect::<Result<Vec<_>, _>>()?;
            let steps = conn
                .prepare(&format!(
                    "{STEP_COLUMNS} JOIN workback_plans p ON p.id = s.plan_id AND p.deleted_at IS NULL
                     WHERE s.deleted_at IS NULL ORDER BY s.plan_id, s.sort_order, s.id"
                ))?
                .query_map([icebox], step_from_row)?
                .collect::<Result<Vec<_>, _>>()?;
            (plans, steps)
        }
    };
    let mut by_plan: HashMap<String, Vec<SavedWorkbackStep>> = HashMap::new();
    for (plan_id, step) in steps {
        by_plan.entry(plan_id).or_default().push(step);
    }
    for plan in &mut plans {
        plan.steps = by_plan.remove(&plan.id).unwrap_or_default();
    }
    Ok(plans)
}

pub(crate) fn list_workback_plans(conn: &Connection) -> Result<Vec<SavedWorkbackPlan>, CoreError> {
    read_plans(conn, None)
}

pub(crate) fn read_plan(conn: &Connection, id: &str) -> Result<SavedWorkbackPlan, CoreError> {
    read_plans(conn, Some(id))?
        .pop()
        .ok_or_else(|| missing_plan(id))
}

pub(crate) fn missing_plan(id: &str) -> CoreError {
    CoreError::NotFound(format!("workback plan {id}"))
}
