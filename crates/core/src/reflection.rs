//! Weekly reflection (`weeks.reflection_md`) writes with their own undo slice, plus the read-only
//! `peek_week` used by glance surfaces that must never create rows or seed routines.

use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};

use crate::model::{CoreError, WeekView};
use crate::ops::{ensure_week_tx, merge_field_clocks};
use crate::review::ICEBOX_START_DATE;
use crate::undo_entity::{EntitySnapshot, record_entity_change_tx};
use crate::week_math::{next_hlc_after, normalize_week_start};

/// Unify line endings, drop trailing whitespace and leading blank lines, and keep the
/// indentation and inner line breaks the user typed.
pub(crate) fn normalize_reflection(raw: &str) -> String {
    let unified = raw.replace("\r\n", "\n").replace('\r', "\n");
    let body = unified.trim_end();
    let first = body
        .find(|c: char| !c.is_whitespace())
        .unwrap_or(body.len());
    let line_start = body[..first].rfind('\n').map_or(0, |i| i + 1);
    body[line_start..].to_string()
}

pub fn set_week_reflection(
    conn: &mut Connection,
    week_start: &str,
    reflection_md: &str,
    actor: &str,
) -> Result<String, CoreError> {
    let clean = normalize_reflection(reflection_md);
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let (week_id, _) = ensure_week_tx(&tx, week_start)?;
    let (current, existing_clocks, prev): (String, String, String) = tx.query_row(
        "SELECT reflection_md, field_clocks, updated_at FROM weeks WHERE id = ?1",
        params![week_id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    if clean == current {
        tx.commit()?;
        return Ok(clean);
    }
    let before = capture_week_reflection_snapshot(&tx, &week_id)?;
    let hlc = next_hlc_after(Some(&prev));
    let clocks = merge_field_clocks(&existing_clocks, &[("reflection_md", &hlc)]);
    tx.execute(
        "UPDATE weeks SET reflection_md = ?1, updated_at = ?2, field_clocks = ?3 WHERE id = ?4",
        params![clean, hlc, clocks, week_id],
    )?;
    let after = capture_week_reflection_snapshot(&tx, &week_id)?;
    record_entity_change_tx(&tx, "Set weekly reflection", &before, &after, actor)?;
    tx.commit()?;
    Ok(clean)
}

/// Read an existing week without writing anything. Returns `None` when no active week row exists
/// for the normalized start date. Runs inside one deferred read transaction for a consistent view.
pub fn peek_week(conn: &Connection, raw_start: &str) -> Result<Option<WeekView>, CoreError> {
    let start = normalize_week_start(raw_start)?;
    if start == ICEBOX_START_DATE {
        return Err(CoreError::InvalidDate(format!(
            "{raw_start} is reserved for the icebox"
        )));
    }
    let tx = conn.unchecked_transaction()?;
    let week_id: Option<String> = tx
        .query_row(
            "SELECT id FROM weeks WHERE start_date = ?1 AND deleted_at IS NULL",
            params![start],
            |r| r.get(0),
        )
        .optional()?;
    let view = match week_id {
        Some(id) => Some(crate::rollover::build_week_view(&tx, id, start)?),
        None => None,
    };
    tx.commit()?;
    Ok(view)
}

pub(crate) fn capture_week_reflection_snapshot(
    tx: &Transaction<'_>,
    week_id: &str,
) -> Result<EntitySnapshot, CoreError> {
    tx.query_row(
        "SELECT id, start_date, reflection_md, updated_at, field_clocks, deleted_at
         FROM weeks WHERE id = ?1",
        params![week_id],
        |r| {
            Ok(EntitySnapshot::WeekReflection {
                id: r.get(0)?,
                start_date: r.get(1)?,
                reflection_md: r.get(2)?,
                updated_at: r.get(3)?,
                field_clocks: r.get(4)?,
                deleted_at: r.get(5)?,
            })
        },
    )
    .optional()?
    .ok_or_else(|| CoreError::NotFound(format!("week {week_id}")))
}

/// Conflict guard for undo/redo: compares only `reflection_md` and tombstone state, so an
/// intention edit on the same week never blocks a reflection undo (and vice versa).
pub(crate) fn reflection_matches_current(
    tx: &Transaction<'_>,
    id: &str,
    reflection_md: &str,
    deleted: bool,
) -> Result<bool, CoreError> {
    match capture_week_reflection_snapshot(tx, id) {
        Ok(EntitySnapshot::WeekReflection {
            reflection_md: cur,
            deleted_at,
            ..
        }) => Ok(cur == reflection_md && deleted_at.is_some() == deleted),
        Ok(_) => Ok(false),
        Err(CoreError::NotFound(_)) => Ok(deleted),
        Err(e) => Err(e),
    }
}

/// Restore `reflection_md` from an undo snapshot, touching no other week field.
pub(crate) fn apply_week_reflection(
    tx: &Transaction<'_>,
    id: &str,
    start_date: &str,
    reflection_md: &str,
    snap_updated_at: &str,
    snap_clocks: &str,
) -> Result<(), CoreError> {
    let current: Option<(String, String)> = tx
        .query_row(
            "SELECT updated_at, field_clocks FROM weeks WHERE id = ?1",
            params![id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let (prev, base_clocks) =
        current.unwrap_or_else(|| (snap_updated_at.to_string(), snap_clocks.to_string()));
    let hlc = next_hlc_after(Some(&prev));
    let clocks = merge_field_clocks(&base_clocks, &[("reflection_md", &hlc)]);
    tx.execute(
        "INSERT INTO weeks (id, start_date, intention, reflection_md, updated_at, field_clocks, deleted_at)
         VALUES (?1, ?2, '', ?3, ?4, ?5, NULL)
         ON CONFLICT(id) DO UPDATE SET
            reflection_md = excluded.reflection_md,
            updated_at = excluded.updated_at,
            field_clocks = excluded.field_clocks",
        params![id, start_date, reflection_md, hlc, clocks],
    )?;
    Ok(())
}

impl crate::Store {
    /// Set the week's reflection Markdown (empty clears it) as one undoable entry.
    pub fn set_week_reflection(
        &mut self,
        week_start: &str,
        reflection_md: &str,
    ) -> Result<String, CoreError> {
        set_week_reflection(&mut self.conn, week_start, reflection_md, &self.actor)
    }

    /// Read-only week lookup: `Ok(None)` when the week was never created.
    pub fn peek_week(&self, week_start: &str) -> Result<Option<WeekView>, CoreError> {
        peek_week(&self.conn, week_start)
    }
}
