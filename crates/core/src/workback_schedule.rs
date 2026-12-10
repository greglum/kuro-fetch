use chrono::{Duration, NaiveDate};
use rusqlite::{Connection, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

use crate::model::{AddBlockInput, BlockKind, CoreError, DayKey, WorkbackPlan, WorkbackTaskInput};
use crate::ops::{insert_block_tx, merge_field_clocks};
use crate::review::ICEBOX_START_DATE;
use crate::undo::{
    capture_block_snapshot, record_block_change, serialize_many_snapshots, snapshot_as_deleted,
};
use crate::week_math::{day_for_date, monday_of, next_hlc_after, parse_iso_date};

/// Sum existing scheduled meeting (`kind = 'event'`) minutes per `YYYY-MM-DD` date inside `[start_iso, end_iso]`.
pub fn booked_minutes_for_range(
    conn: &Connection,
    start_iso: &str,
    end_iso: &str,
) -> Result<HashMap<String, i64>, CoreError> {
    let start = parse_iso_date(start_iso)?;
    let end = parse_iso_date(end_iso)?;
    if end < start {
        return Ok(HashMap::new());
    }
    let min_week = monday_of(start).format("%Y-%m-%d").to_string();
    let max_week = monday_of(end).format("%Y-%m-%d").to_string();

    let mut stmt = conn.prepare(
        "SELECT w.start_date, b.day_key, COALESCE(SUM(MIN(MAX(b.minutes, 0), 1440)), 0)
         FROM blocks b
         JOIN weeks w ON w.id = b.week_id
         WHERE b.deleted_at IS NULL
           AND w.deleted_at IS NULL
           AND w.start_date != ?1
           AND b.kind = 'event'
           AND b.minutes IS NOT NULL
           AND b.minutes > 0
           AND b.day_key IN ('mon','tue','wed','thu','fri')
           AND w.start_date >= ?2
           AND w.start_date <= ?3
         GROUP BY w.start_date, b.day_key",
    )?;

    let mut out = HashMap::new();
    let rows = stmt.query(params![ICEBOX_START_DATE, min_week, max_week])?;
    add_minutes_by_date(rows, &mut out, |date| date >= start && date <= end)?;
    Ok(out)
}

/// Sum `(week_start, day_key, minutes)` rows into `out` keyed by `YYYY-MM-DD` weekday dates.
fn add_minutes_by_date(
    mut rows: rusqlite::Rows<'_>,
    out: &mut HashMap<String, i64>,
    keep: impl Fn(NaiveDate) -> bool,
) -> Result<(), CoreError> {
    while let Some(r) = rows.next()? {
        let (week_start, day_str, mins): (String, String, i64) = (r.get(0)?, r.get(1)?, r.get(2)?);
        let Some(date) = DayKey::parse(&day_str)
            .ok()
            .filter(|k| !matches!(k, DayKey::Weekend | DayKey::Notes))
            .and_then(|k| block_date(&week_start, k))
        else {
            continue;
        };
        if keep(date) {
            *out.entry(date.format("%Y-%m-%d").to_string()).or_insert(0) += mins;
        }
    }
    Ok(())
}

/// Minutes already held by live todo slices of active workback steps, per weekday date. Each block
/// counts once even when linked both through `workback_step_blocks` and `linked_block_id`. Pinned
/// steps consume no scheduler capacity, so counting their slices here never double-books a day.
fn workback_booked_minutes(conn: &Connection) -> Result<HashMap<String, i64>, CoreError> {
    let mut stmt = conn.prepare(
        "SELECT w.start_date, b.day_key, b.minutes
         FROM blocks b
         JOIN weeks w ON w.id = b.week_id AND w.deleted_at IS NULL
         WHERE b.deleted_at IS NULL
           AND b.kind = 'todo'
           AND b.minutes > 0
           AND w.start_date != ?1
           AND b.id IN (
               SELECT sb.block_id FROM workback_step_blocks sb
               JOIN workback_steps s ON s.id = sb.step_id AND s.deleted_at IS NULL
               UNION
               SELECT s.linked_block_id FROM workback_steps s
               WHERE s.deleted_at IS NULL AND s.linked_block_id IS NOT NULL)",
    )?;
    let mut out = HashMap::new();
    add_minutes_by_date(stmt.query([ICEBOX_START_DATE])?, &mut out, |_| true)?;
    Ok(out)
}
use crate::workback_store::{SavedWorkbackPlan, read_plan};
use crate::{Store, workback};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SchedulePlanResult {
    pub plan: SavedWorkbackPlan,
    pub computed: WorkbackPlan,
    pub created_block_ids: Vec<String>,
    pub skipped_already_scheduled: i64,
}

fn block_date(week_start: &str, day_key: DayKey) -> Option<NaiveDate> {
    if week_start == "backlog" {
        return None;
    }
    let monday = parse_iso_date(week_start).ok()?;
    let offset = match day_key {
        DayKey::Mon => 0,
        DayKey::Tue => 1,
        DayKey::Wed => 2,
        DayKey::Thu => 3,
        DayKey::Fri => 4,
        DayKey::Weekend => 5,
        DayKey::Notes => return None,
    };
    Some(monday + Duration::days(offset))
}

fn insert_scheduled_slices(
    tx: &rusqlite::Transaction<'_>,
    name: &str,
    fallback_date: &str,
    slices: &[(NaiveDate, i64)],
    before: &mut Vec<crate::undo::BlockSnapshot>,
    after: &mut Vec<crate::undo::BlockSnapshot>,
    created_ids: &mut Vec<String>,
) -> Result<Vec<String>, CoreError> {
    let entries: Vec<(NaiveDate, String, Option<i64>)> = match slices {
        [] => vec![(parse_iso_date(fallback_date)?, name.to_string(), None)],
        [(d, mins)] => vec![(*d, name.to_string(), Some(*mins))],
        many => many
            .iter()
            .enumerate()
            .map(|(i, (d, m))| (*d, format!("{name} ({}/{})", i + 1, many.len()), Some(*m)))
            .collect(),
    };
    let mut slice_ids = Vec::with_capacity(entries.len());
    for (date, text_md, minutes) in entries {
        let id = insert_block_tx(
            tx,
            AddBlockInput {
                week_start: monday_of(date).format("%Y-%m-%d").to_string(),
                day_key: day_for_date(date),
                kind: BlockKind::Todo,
                text_md,
                minutes,
                goal_id: None,
            },
            false,
        )?;
        let snapshot = capture_block_snapshot(tx, &id)?;
        before.push(snapshot_as_deleted(&snapshot));
        after.push(snapshot);
        created_ids.push(id.clone());
        slice_ids.push(id);
    }
    Ok(slice_ids)
}

pub(crate) fn plan_with_calendar(
    conn: &Connection,
    plan_id: Option<&str>,
    tasks: &[WorkbackTaskInput],
    anchor_date: &str,
    mode: &str,
    holiday_dates: &[String],
    extra_booked_minutes: Option<&HashMap<String, i64>>,
) -> Result<WorkbackPlan, CoreError> {
    // Hold one read snapshot so workback_booked_minutes, pins, and calendar events match.
    let tx = conn.unchecked_transaction()?;
    let (plan, _) = plan_with_reservations(
        &tx,
        plan_id,
        tasks,
        anchor_date,
        mode,
        holiday_dates,
        extra_booked_minutes,
    )?;
    tx.commit()?;
    Ok(plan)
}

fn step_live_dates(conn: &Connection, step_id: &str) -> Result<Vec<NaiveDate>, CoreError> {
    let mut stmt = conn.prepare(
        "SELECT w.start_date, b.day_key
         FROM blocks b
         JOIN weeks w ON w.id = b.week_id AND w.deleted_at IS NULL
         WHERE b.deleted_at IS NULL
           AND w.start_date != ?1
           AND b.id IN (
               SELECT block_id FROM workback_step_blocks WHERE step_id = ?2
               UNION
               SELECT linked_block_id FROM workback_steps
               WHERE id = ?2 AND linked_block_id IS NOT NULL
           )",
    )?;
    let mut dates = Vec::new();
    let mut rows = stmt.query(params![ICEBOX_START_DATE, step_id])?;
    while let Some(r) = rows.next()? {
        let (week_start, day_str): (String, String) = (r.get(0)?, r.get(1)?);
        if let Some(d) = DayKey::parse(&day_str)
            .ok()
            .and_then(|k| block_date(&week_start, k))
        {
            dates.push(d);
        }
    }
    Ok(dates)
}

#[allow(clippy::type_complexity)]
fn pinned_and_skipped_for_plan(
    conn: &Connection,
    plan_id: &str,
) -> Result<(HashMap<String, (NaiveDate, NaiveDate)>, HashSet<String>), CoreError> {
    let plan = read_plan(conn, plan_id)?;
    let mut pinned = HashMap::new();
    let mut skipped = HashSet::new();
    for step in &plan.steps {
        if step.linked_block_id.is_none() {
            continue;
        }
        let dates = step_live_dates(conn, &step.id)?;
        if let (Some(&min_d), Some(&max_d)) = (dates.iter().min(), dates.iter().max()) {
            pinned.insert(step.step_key.clone(), (min_d, max_d));
        } else {
            skipped.insert(step.step_key.clone());
        }
    }
    Ok((pinned, skipped))
}

pub(crate) fn plan_with_reservations(
    conn: &Connection,
    plan_id: Option<&str>,
    tasks: &[WorkbackTaskInput],
    anchor_date: &str,
    mode: &str,
    holiday_dates: &[String],
    extra_booked_minutes: Option<&HashMap<String, i64>>,
) -> Result<(WorkbackPlan, HashMap<String, workback::DaySlices>), CoreError> {
    let mut held = workback_booked_minutes(conn)?;
    if let Some(extra) = extra_booked_minutes {
        for (k, v) in extra {
            *held.entry(k.clone()).or_insert(0) += *v;
        }
    }
    let (pinned, skipped) = match plan_id {
        Some(id) => match pinned_and_skipped_for_plan(conn, id) {
            Ok(pair) => pair,
            Err(CoreError::NotFound(_)) => (HashMap::new(), HashSet::new()),
            Err(e) => return Err(e),
        },
        None => (HashMap::new(), HashSet::new()),
    };
    plan_with_calendar_pinned(
        conn,
        tasks,
        anchor_date,
        mode,
        holiday_dates,
        Some(&held),
        &pinned,
        &skipped,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn plan_with_calendar_pinned(
    conn: &Connection,
    tasks: &[WorkbackTaskInput],
    anchor_date: &str,
    mode: &str,
    holiday_dates: &[String],
    extra_booked_minutes: Option<&HashMap<String, i64>>,
    pinned: &HashMap<String, (NaiveDate, NaiveDate)>,
    skip_allocation: &HashSet<String>,
) -> Result<(WorkbackPlan, HashMap<String, workback::DaySlices>), CoreError> {
    let settings = crate::settings::read_settings(conn)?;
    let anchor = parse_iso_date(anchor_date)?;
    let (mut range_start, mut range_end) = if mode.eq_ignore_ascii_case("forward") {
        (anchor, anchor + Duration::days(365))
    } else {
        (anchor - Duration::days(365), anchor)
    };
    for &(pin_start, pin_end) in pinned.values() {
        range_start = range_start.min(pin_start - Duration::days(365));
        range_end = range_end.max(pin_end + Duration::days(365));
    }
    let mut booked = booked_minutes_for_range(
        conn,
        &range_start.format("%Y-%m-%d").to_string(),
        &range_end.format("%Y-%m-%d").to_string(),
    )?;
    if let Some(extra) = extra_booked_minutes {
        for (k, v) in extra {
            *booked.entry(k.clone()).or_insert(0) += *v;
        }
    }
    let holidays: HashSet<String> = holiday_dates.iter().cloned().collect();
    let forward = mode.eq_ignore_ascii_case("forward");
    let today_iso = if forward {
        anchor_date.to_string()
    } else {
        chrono::Local::now().format("%Y-%m-%d").to_string()
    };
    workback::plan_schedule(
        tasks,
        anchor_date,
        &today_iso,
        forward,
        settings.day_hours,
        &booked,
        &holidays,
        pinned,
        skip_allocation,
    )
}

impl Store {
    pub fn schedule_workback_plan(
        &mut self,
        plan_id: &str,
    ) -> Result<SchedulePlanResult, CoreError> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let plan = read_plan(&tx, plan_id)?;
        let tasks: Vec<_> = plan
            .steps
            .iter()
            .map(|s| WorkbackTaskInput {
                id: s.step_key.clone(),
                name: s.name.clone(),
                estimate_hours: s.estimate_hours,
                depends_on: s.depends_on.clone(),
            })
            .collect();
        let (computed, slices_by_key) = plan_with_reservations(
            &tx,
            Some(plan_id),
            &tasks,
            &plan.anchor_date,
            &plan.mode,
            &plan.holiday_dates,
            None,
        )?;
        let step_by_key: HashMap<_, _> = plan
            .steps
            .iter()
            .map(|s| (s.step_key.as_str(), s))
            .collect();
        let (mut created_block_ids, mut before, mut after) = (Vec::new(), Vec::new(), Vec::new());
        let mut skipped_already_scheduled = 0;
        for task in &computed.tasks {
            let step = step_by_key[task.id.as_str()];
            if step.linked_block_id.is_some() {
                skipped_already_scheduled += 1;
                continue;
            }
            let slices = slices_by_key
                .get(task.id.trim())
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            let slice_ids = insert_scheduled_slices(
                &tx,
                &task.name,
                &task.start_date,
                slices,
                &mut before,
                &mut after,
                &mut created_block_ids,
            )?;
            let (step_updated, clocks): (String, String) = tx.query_row(
                "SELECT updated_at, field_clocks FROM workback_steps WHERE id = ?1",
                [&step.id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            // One stamp per pass, newer than any earlier pass, so undo can tell stale slices apart.
            let prior_pass: Option<String> = tx.query_row(
                "SELECT MAX(schedule_hlc) FROM workback_step_blocks WHERE step_id = ?1",
                [&step.id],
                |r| r.get(0),
            )?;
            let now = next_hlc_after(prior_pass.max(Some(step_updated)).as_deref());
            for (slice_index, block_id) in slice_ids.iter().enumerate() {
                tx.execute(
                    "INSERT OR IGNORE INTO workback_step_blocks (step_id, block_id, slice_index, schedule_hlc)
                     VALUES (?1, ?2, ?3, ?4)",
                    params![step.id, block_id, slice_index as i64, now],
                )?;
            }
            // `linked_block_id` keeps naming the last slice for older readers.
            if let Some(link_id) = slice_ids.last() {
                tx.execute(
                    "UPDATE workback_steps SET linked_block_id = ?1, updated_at = ?2, field_clocks = ?3 WHERE id = ?4",
                    params![link_id, now, merge_field_clocks(&clocks, &[("linked_block_id", &now)]), step.id],
                )?;
            }
        }
        if !created_block_ids.is_empty() {
            let (plan_updated, plan_clocks): (String, String) = tx.query_row(
                "SELECT updated_at, field_clocks FROM workback_plans WHERE id = ?1",
                [plan_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            let plan_now = next_hlc_after(Some(&plan_updated));
            let plan_clocks = merge_field_clocks(&plan_clocks, &[("steps", &plan_now)]);
            tx.execute(
                "UPDATE workback_plans SET updated_at = ?1, field_clocks = ?2 WHERE id = ?3",
                params![plan_now, plan_clocks, plan_id],
            )?;
            record_block_change(
                &tx,
                "Schedule workback plan",
                &serialize_many_snapshots(&before)?,
                &serialize_many_snapshots(&after)?,
                &self.actor,
            )?;
        }
        let plan = read_plan(&tx, plan_id)?;
        tx.commit()?;
        Ok(SchedulePlanResult {
            plan,
            computed,
            created_block_ids,
            skipped_already_scheduled,
        })
    }
}
