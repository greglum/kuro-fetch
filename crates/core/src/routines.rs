use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use std::collections::BTreeSet;

use crate::model::{AddRoutineInput, CoreError, DayKey, Routine, UpdateRoutineInput};
use crate::ops::{
    ensure_week_tx, last_sort_key, merge_field_clocks, resolve_text_and_minutes, upsert_fts,
};
use crate::undo_entity::{capture_routine_snapshot, record_entity_change_tx};
use crate::week_math::{
    new_id, next_hlc, next_hlc_after, normalize_week_start, sort_key_between, stable_id,
};

fn parse_days_csv(csv: &str) -> Vec<DayKey> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for raw in csv.split(',') {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Ok(day) = DayKey::parse(trimmed)
            && day != DayKey::Notes
            && seen.insert(day.as_str())
        {
            out.push(day);
        }
    }
    out
}

pub fn routine_block_id(routine_id: &str, week_start: &str, day: DayKey) -> String {
    let hash = stable_id(&format!(
        "routine:{routine_id}:{week_start}:{}",
        day.as_str()
    ));
    format!("rt-{}", hash.trim_start_matches("wm-"))
}

pub fn list_routines(conn: &Connection) -> Result<Vec<Routine>, CoreError> {
    let mut stmt = conn.prepare(
        "SELECT id, text_md, days_csv, minutes, goal_id, updated_at
         FROM routines
         WHERE deleted_at IS NULL
         ORDER BY updated_at ASC, id ASC",
    )?;
    let rows = stmt
        .query_map([], |r| {
            let days_csv: String = r.get(2)?;
            Ok(Routine {
                id: r.get(0)?,
                text_md: r.get(1)?,
                days: parse_days_csv(&days_csv),
                minutes: r.get(3)?,
                goal_id: r.get(4)?,
                updated_at: r.get(5)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

fn validate_routine_fields(
    text_md: &str,
    days: &[DayKey],
    minutes: Option<i64>,
) -> Result<(String, Option<i64>, Vec<DayKey>, String), CoreError> {
    let (clean_text, minutes) =
        resolve_text_and_minutes(text_md, minutes, "routine text cannot be empty")?;
    if days.contains(&DayKey::Notes) {
        return Err(CoreError::Validation(
            "routines cannot target Notes; pick Mon-Fri or Weekend".to_string(),
        ));
    }

    let ordered_days: Vec<DayKey> = DayKey::ALL
        .iter()
        .copied()
        .filter(|d| *d != DayKey::Notes && days.contains(d))
        .collect();
    if ordered_days.is_empty() {
        return Err(CoreError::Validation(
            "routine must specify at least one day".to_string(),
        ));
    }

    let days_csv = ordered_days
        .iter()
        .map(|d| d.as_str())
        .collect::<Vec<_>>()
        .join(",");
    Ok((clean_text, minutes, ordered_days, days_csv))
}

pub fn add_routine(
    conn: &mut Connection,
    input: AddRoutineInput,
    actor: &str,
) -> Result<Routine, CoreError> {
    let (clean_text, minutes, ordered_days, days_csv) =
        validate_routine_fields(&input.text_md, &input.days, input.minutes)?;
    let id = new_id();
    let hlc = next_hlc();

    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.execute(
        "INSERT INTO routines (id, text_md, days_csv, minutes, goal_id, updated_at, deleted_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL)",
        params![id, clean_text, days_csv, minutes, input.goal_id, hlc],
    )?;
    let after = capture_routine_snapshot(&tx, &id)?;
    record_entity_change_tx(&tx, "Add routine", &after.as_deleted(), &after, actor)?;
    tx.commit()?;

    Ok(Routine {
        id,
        text_md: clean_text,
        days: ordered_days,
        minutes,
        goal_id: input.goal_id,
        updated_at: hlc,
    })
}

pub fn update_routine(
    conn: &mut Connection,
    input: UpdateRoutineInput,
    actor: &str,
) -> Result<Routine, CoreError> {
    let (clean_text, minutes, ordered_days, days_csv) =
        validate_routine_fields(&input.text_md, &input.days, input.minutes)?;
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    #[allow(clippy::type_complexity)]
    let (cur_text, cur_days, cur_mins, cur_gid, prev): (
        String,
        String,
        Option<i64>,
        Option<String>,
        String,
    ) = tx
        .query_row(
            "SELECT text_md, days_csv, minutes, goal_id, updated_at FROM routines WHERE id = ?1 AND deleted_at IS NULL",
            [&input.id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()?
        .ok_or_else(|| CoreError::NotFound(format!("routine {}", input.id)))?;
    if clean_text == cur_text
        && days_csv == cur_days
        && minutes == cur_mins
        && input.goal_id == cur_gid
    {
        tx.commit()?;
        return Ok(Routine {
            id: input.id,
            text_md: clean_text,
            days: ordered_days,
            minutes,
            goal_id: input.goal_id,
            updated_at: prev,
        });
    }
    let before = capture_routine_snapshot(&tx, &input.id)?;
    let hlc = next_hlc_after(Some(&prev));
    tx.execute(
        "UPDATE routines
         SET text_md = ?1, days_csv = ?2, minutes = ?3, goal_id = ?4, updated_at = ?5
         WHERE id = ?6 AND deleted_at IS NULL",
        params![clean_text, days_csv, minutes, input.goal_id, hlc, input.id],
    )?;
    let after = capture_routine_snapshot(&tx, &input.id)?;
    record_entity_change_tx(&tx, "Edit routine", &before, &after, actor)?;
    tx.commit()?;
    Ok(Routine {
        id: input.id,
        text_md: clean_text,
        days: ordered_days,
        minutes,
        goal_id: input.goal_id,
        updated_at: hlc,
    })
}

impl crate::Store {
    pub fn update_routine(&mut self, input: UpdateRoutineInput) -> Result<Routine, CoreError> {
        update_routine(&mut self.conn, input, &self.actor)
    }
}

pub fn delete_routine(
    conn: &mut Connection,
    routine_id: &str,
    actor: &str,
) -> Result<(), CoreError> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let prev: String = tx
        .query_row(
            "SELECT updated_at FROM routines WHERE id = ?1 AND deleted_at IS NULL",
            [routine_id],
            |r| r.get(0),
        )
        .optional()?
        .ok_or_else(|| CoreError::NotFound(format!("routine {routine_id}")))?;
    let before = capture_routine_snapshot(&tx, routine_id)?;
    let hlc = next_hlc_after(Some(&prev));
    tx.execute(
        "UPDATE routines SET deleted_at = ?1, updated_at = ?1 WHERE id = ?2 AND deleted_at IS NULL",
        params![hlc, routine_id],
    )?;
    let after = capture_routine_snapshot(&tx, routine_id)?;
    record_entity_change_tx(&tx, "Delete routine", &before, &after, actor)?;
    tx.commit()?;
    Ok(())
}

pub(crate) fn seed_routines_for_week_tx(
    tx: &Transaction<'_>,
    week_id: &str,
    normalized_week_start: &str,
) -> Result<i64, CoreError> {
    struct RoutineRow {
        id: String,
        text_md: String,
        days_csv: String,
        minutes: Option<i64>,
        goal_id: Option<String>,
    }

    let routines: Vec<RoutineRow> = {
        let mut stmt = tx.prepare(
            "SELECT id, text_md, days_csv, minutes, goal_id
             FROM routines
             WHERE deleted_at IS NULL
             ORDER BY updated_at ASC, id ASC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(RoutineRow {
                id: r.get(0)?,
                text_md: r.get(1)?,
                days_csv: r.get(2)?,
                minutes: r.get(3)?,
                goal_id: r.get(4)?,
            })
        })?;
        rows.collect::<Result<_, _>>()?
    };

    if routines.is_empty() {
        return Ok(0);
    }

    let mut seeded = 0_i64;
    for r in routines {
        for day in parse_days_csv(&r.days_csv) {
            let block_id = routine_block_id(&r.id, normalized_week_start, day);
            let exists: Option<i64> = tx
                .query_row(
                    "SELECT 1 FROM blocks WHERE id = ?1",
                    params![block_id],
                    |row| row.get(0),
                )
                .optional()?;
            if exists.is_some() {
                continue;
            }
            let last_key = last_sort_key(tx, week_id, day)?;
            let sort_key = sort_key_between(last_key.as_deref(), None);
            let hlc = next_hlc();
            let clocks = merge_field_clocks(
                "{}",
                &[
                    ("day_key", &hlc),
                    ("kind", &hlc),
                    ("text_md", &hlc),
                    ("done", &hlc),
                    ("minutes", &hlc),
                    ("goal_id", &hlc),
                    ("sort_key", &hlc),
                ],
            );
            tx.execute(
                "INSERT INTO blocks
                    (id, week_id, day_key, kind, text_md, done, minutes, carries, goal_id, sort_key, updated_at, field_clocks, deleted_at)
                 VALUES (?1, ?2, ?3, 'todo', ?4, 0, ?5, 0, ?6, ?7, ?8, ?9, NULL)",
                params![
                    block_id,
                    week_id,
                    day.as_str(),
                    r.text_md,
                    r.minutes,
                    r.goal_id,
                    sort_key,
                    hlc,
                    clocks
                ],
            )?;
            upsert_fts(tx, &block_id, &r.text_md)?;
            seeded += 1;
        }
    }

    Ok(seeded)
}

pub fn seed_routines_for_week(conn: &mut Connection, week_start: &str) -> Result<i64, CoreError> {
    let normalized = normalize_week_start(week_start)?;
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let (week_id, _) = ensure_week_tx(&tx, &normalized)?;
    let seeded = seed_routines_for_week_tx(&tx, &week_id, &normalized)?;
    tx.commit()?;
    Ok(seeded)
}
