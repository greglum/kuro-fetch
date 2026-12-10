use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};

use crate::model::{CoreError, Goal};
use crate::ops::{ensure_week_tx, merge_field_clocks};
use crate::undo_entity::{
    capture_goal_snapshot, capture_week_intention_snapshot, record_entity_change_tx,
};
use crate::week_math::{new_id, next_hlc, next_hlc_after};

pub fn set_intention(
    conn: &mut Connection,
    week_start: &str,
    intention: &str,
    actor: &str,
) -> Result<String, CoreError> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let (week_id, _) = ensure_week_tx(&tx, week_start)?;
    let (cur_intention, existing_clocks, prev): (String, String, String) = tx.query_row(
        "SELECT intention, field_clocks, updated_at FROM weeks WHERE id = ?1",
        params![week_id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    let clean = intention.trim().to_string();
    if clean == cur_intention {
        tx.commit()?;
        return Ok(clean);
    }
    let before = capture_week_intention_snapshot(&tx, &week_id)?;
    let hlc = next_hlc_after(Some(&prev));
    let clocks = merge_field_clocks(&existing_clocks, &[("intention", &hlc)]);
    tx.execute(
        "UPDATE weeks SET intention = ?1, updated_at = ?2, field_clocks = ?3 WHERE id = ?4",
        params![clean, hlc, clocks, week_id],
    )?;
    let after = capture_week_intention_snapshot(&tx, &week_id)?;
    record_entity_change_tx(&tx, "Set week objective", &before, &after, actor)?;
    tx.commit()?;
    Ok(clean)
}

pub fn create_goal(
    conn: &mut Connection,
    name: &str,
    hue: i64,
    actor: &str,
) -> Result<Goal, CoreError> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(CoreError::Validation(
            "goal name cannot be empty".to_string(),
        ));
    }
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let id = new_id();
    let hlc = next_hlc();
    let norm_hue = hue.rem_euclid(6);
    let clocks = merge_field_clocks("{}", &[("name", &hlc), ("hue", &hlc)]);
    tx.execute(
        "INSERT INTO goals (id, name, hue, archived, updated_at, field_clocks, deleted_at)
         VALUES (?1, ?2, ?3, 0, ?4, ?5, NULL)",
        params![id, trimmed, norm_hue, hlc, clocks],
    )?;
    let after = capture_goal_snapshot(&tx, &id)?;
    record_entity_change_tx(&tx, "Create goal", &after.as_deleted(), &after, actor)?;
    tx.commit()?;
    Ok(Goal {
        id,
        name: trimmed.to_string(),
        hue: norm_hue,
        archived: false,
        updated_at: hlc,
    })
}

pub fn archive_goal(conn: &mut Connection, goal_id: &str, actor: &str) -> Result<(), CoreError> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let (archived, existing_clocks, prev): (i64, String, String) = tx
        .query_row(
            "SELECT archived, field_clocks, updated_at FROM goals WHERE id = ?1 AND deleted_at IS NULL",
            params![goal_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?
        .ok_or_else(|| CoreError::NotFound(format!("goal {goal_id}")))?;
    if archived != 0 {
        tx.commit()?;
        return Ok(());
    }
    let before = capture_goal_snapshot(&tx, goal_id)?;
    let hlc = next_hlc_after(Some(&prev));
    let clocks = merge_field_clocks(&existing_clocks, &[("archived", &hlc)]);
    tx.execute(
        "UPDATE goals SET archived = 1, updated_at = ?1, field_clocks = ?2 WHERE id = ?3",
        params![hlc, clocks, goal_id],
    )?;
    let after = capture_goal_snapshot(&tx, goal_id)?;
    record_entity_change_tx(&tx, "Archive goal", &before, &after, actor)?;
    tx.commit()?;
    Ok(())
}

pub fn update_goal(
    conn: &mut Connection,
    goal_id: &str,
    name: Option<&str>,
    hue: Option<i64>,
    archived: Option<bool>,
    actor: &str,
) -> Result<Goal, CoreError> {
    let clean_name = match name {
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return Err(CoreError::Validation(
                    "goal name cannot be empty".to_string(),
                ));
            }
            Some(trimmed.to_string())
        }
        None => None,
    };
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    #[allow(clippy::type_complexity)]
    let (cur_name, cur_hue, cur_archived, existing_clocks, prev): (
        String,
        i64,
        i64,
        String,
        String,
    ) = tx
        .query_row(
            "SELECT name, hue, archived, field_clocks, updated_at FROM goals WHERE id = ?1 AND deleted_at IS NULL",
            params![goal_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()?
        .ok_or_else(|| CoreError::NotFound(format!("goal {goal_id}")))?;
    let next_name = clean_name.unwrap_or_else(|| cur_name.clone());
    let next_hue = hue.map_or(cur_hue, |h| h.rem_euclid(6));
    let next_archived = archived.unwrap_or(cur_archived != 0);
    if next_name == cur_name && next_hue == cur_hue && next_archived == (cur_archived != 0) {
        tx.commit()?;
        return Ok(Goal {
            id: goal_id.to_string(),
            name: cur_name,
            hue: cur_hue,
            archived: cur_archived != 0,
            updated_at: prev,
        });
    }
    let before = capture_goal_snapshot(&tx, goal_id)?;
    let hlc = next_hlc_after(Some(&prev));
    let mut touched = Vec::new();
    if name.is_some() {
        touched.push(("name", hlc.as_str()));
    }
    if hue.is_some() {
        touched.push(("hue", hlc.as_str()));
    }
    if archived.is_some() {
        touched.push(("archived", hlc.as_str()));
    }
    let clocks = merge_field_clocks(&existing_clocks, &touched);
    tx.execute(
        "UPDATE goals SET name = ?1, hue = ?2, archived = ?3, updated_at = ?4, field_clocks = ?5 WHERE id = ?6",
        params![next_name, next_hue, i64::from(next_archived), hlc, clocks, goal_id],
    )?;
    let label =
        if next_archived != (cur_archived != 0) && next_name == cur_name && next_hue == cur_hue {
            if next_archived {
                "Archive goal"
            } else {
                "Restore goal"
            }
        } else {
            "Edit goal"
        };
    let after = capture_goal_snapshot(&tx, goal_id)?;
    record_entity_change_tx(&tx, label, &before, &after, actor)?;
    tx.commit()?;
    Ok(Goal {
        id: goal_id.to_string(),
        name: next_name,
        hue: next_hue,
        archived: next_archived,
        updated_at: hlc,
    })
}

fn map_goal_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Goal> {
    Ok(Goal {
        id: r.get(0)?,
        name: r.get(1)?,
        hue: r.get(2)?,
        archived: r.get::<_, i64>(3)? != 0,
        updated_at: r.get(4)?,
    })
}

pub(crate) fn list_active_goals(conn: &Connection) -> Result<Vec<Goal>, CoreError> {
    let mut goal_stmt = conn.prepare(
        "SELECT id, name, hue, archived, updated_at
         FROM goals
         WHERE deleted_at IS NULL AND archived = 0
         ORDER BY name COLLATE NOCASE ASC",
    )?;
    let goals = goal_stmt
        .query_map([], map_goal_row)?
        .collect::<Result<_, _>>()?;
    Ok(goals)
}

pub fn list_all_goals(conn: &Connection) -> Result<Vec<Goal>, CoreError> {
    let mut goal_stmt = conn.prepare(
        "SELECT id, name, hue, archived, updated_at
         FROM goals
         WHERE deleted_at IS NULL
         ORDER BY archived ASC, name COLLATE NOCASE ASC",
    )?;
    let goals = goal_stmt
        .query_map([], map_goal_row)?
        .collect::<Result<_, _>>()?;
    Ok(goals)
}

impl crate::Store {
    pub fn list_all_goals(&self) -> Result<Vec<Goal>, CoreError> {
        list_all_goals(&self.conn)
    }

    pub fn update_goal(
        &mut self,
        goal_id: &str,
        name: Option<&str>,
        hue: Option<i64>,
        archived: Option<bool>,
    ) -> Result<Goal, CoreError> {
        update_goal(&mut self.conn, goal_id, name, hue, archived, &self.actor)
    }
}
