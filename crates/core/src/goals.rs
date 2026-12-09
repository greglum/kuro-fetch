use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};

use crate::model::{CoreError, Goal};
use crate::ops::{ensure_week_tx, merge_field_clocks};
use crate::week_math::{new_id, next_hlc, next_hlc_after};

pub fn set_intention(
    conn: &mut Connection,
    week_start: &str,
    intention: &str,
) -> Result<String, CoreError> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let (week_id, _) = ensure_week_tx(&tx, week_start)?;
    let (existing_clocks, prev): (String, String) = tx.query_row(
        "SELECT field_clocks, updated_at FROM weeks WHERE id = ?1",
        params![week_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let clean = intention.trim().to_string();
    let hlc = next_hlc_after(Some(&prev));
    let clocks = merge_field_clocks(&existing_clocks, &[("intention", &hlc)]);
    tx.execute(
        "UPDATE weeks SET intention = ?1, updated_at = ?2, field_clocks = ?3 WHERE id = ?4",
        params![clean, hlc, clocks, week_id],
    )?;
    tx.commit()?;
    Ok(clean)
}

pub fn create_goal(conn: &mut Connection, name: &str, hue: i64) -> Result<Goal, CoreError> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(CoreError::Validation(
            "goal name cannot be empty".to_string(),
        ));
    }
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let id = new_id();
    let hlc = next_hlc();
    let clocks = merge_field_clocks("{}", &[("name", &hlc), ("hue", &hlc)]);
    tx.execute(
        "INSERT INTO goals (id, name, hue, archived, updated_at, field_clocks, deleted_at)
         VALUES (?1, ?2, ?3, 0, ?4, ?5, NULL)",
        params![id, trimmed, hue.rem_euclid(6), hlc, clocks],
    )?;
    tx.commit()?;
    Ok(Goal {
        id,
        name: trimmed.to_string(),
        hue: hue.rem_euclid(6),
        archived: false,
        updated_at: hlc,
    })
}

pub fn archive_goal(conn: &mut Connection, goal_id: &str) -> Result<(), CoreError> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let (existing_clocks, prev): (String, String) = tx
        .query_row(
            "SELECT field_clocks, updated_at FROM goals WHERE id = ?1 AND deleted_at IS NULL",
            params![goal_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?
        .ok_or_else(|| CoreError::NotFound(format!("goal {goal_id}")))?;
    let hlc = next_hlc_after(Some(&prev));
    let clocks = merge_field_clocks(&existing_clocks, &[("archived", &hlc)]);
    tx.execute(
        "UPDATE goals SET archived = 1, updated_at = ?1, field_clocks = ?2 WHERE id = ?3",
        params![hlc, clocks, goal_id],
    )?;
    tx.commit()?;
    Ok(())
}

pub(crate) fn list_active_goals(conn: &Connection) -> Result<Vec<Goal>, CoreError> {
    let mut goal_stmt = conn.prepare(
        "SELECT id, name, hue, archived, updated_at
         FROM goals
         WHERE deleted_at IS NULL AND archived = 0
         ORDER BY name COLLATE NOCASE ASC",
    )?;
    let goals = goal_stmt
        .query_map([], |r| {
            Ok(Goal {
                id: r.get(0)?,
                name: r.get(1)?,
                hue: r.get(2)?,
                archived: r.get::<_, i64>(3)? != 0,
                updated_at: r.get(4)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    Ok(goals)
}
