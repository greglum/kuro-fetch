use rusqlite::{Connection, Transaction, TransactionBehavior, params};

use crate::model::{Block, BlockKind, CoreError, DayKey, PlaceBlockInput};
use crate::ops::{
    ensure_week_tx, insert_block_row, last_sort_key, merge_field_clocks, read_block_tx,
    resolve_text_and_minutes, row_to_block,
};
use crate::undo::{capture_block_snapshot, record_block_change, snapshot_as_deleted_json};
use crate::week_math::{next_hlc, next_hlc_after, sort_key_between};

pub const ICEBOX_WEEK_ID: &str = "wm-icebox";
pub const ICEBOX_START_DATE: &str = "1970-01-05";

pub(crate) fn ensure_icebox_week_tx(tx: &Transaction<'_>) -> Result<(), CoreError> {
    let hlc = next_hlc();
    let clocks = merge_field_clocks("{}", &[("intention", &hlc)]);
    tx.execute(
        "INSERT INTO weeks (id, start_date, intention, updated_at, field_clocks, deleted_at)
         VALUES (?1, ?2, 'Icebox', ?3, ?4, NULL)
         ON CONFLICT(id) DO UPDATE SET deleted_at = NULL",
        params![ICEBOX_WEEK_ID, ICEBOX_START_DATE, hlc, clocks],
    )?;
    Ok(())
}

pub fn list_icebox(conn: &mut Connection) -> Result<Vec<Block>, CoreError> {
    read_icebox(conn)
}

pub(crate) fn read_icebox(conn: &Connection) -> Result<Vec<Block>, CoreError> {
    let mut stmt = conn.prepare(
        "SELECT id, week_id, day_key, kind, text_md, done, minutes, carries, goal_id, sort_key, updated_at
         FROM blocks
         WHERE week_id = ?1 AND deleted_at IS NULL
         ORDER BY sort_key ASC",
    )?;
    let rows = stmt
        .query_map(params![ICEBOX_WEEK_ID], row_to_block)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn add_icebox_item(
    conn: &mut Connection,
    text_md: &str,
    minutes: Option<i64>,
    goal_id: Option<&str>,
    actor: &str,
) -> Result<Block, CoreError> {
    let (clean_text, resolved_mins) =
        resolve_text_and_minutes(text_md, minutes, "icebox item text cannot be empty")?;

    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    ensure_icebox_week_tx(&tx)?;
    let id = insert_block_row(
        &tx,
        ICEBOX_WEEK_ID,
        DayKey::Notes,
        BlockKind::Todo,
        &clean_text,
        resolved_mins,
        goal_id,
    )?;
    let after = capture_block_snapshot(&tx, &id)?;
    let before_json = snapshot_as_deleted_json(&after)?;
    let after_json =
        serde_json::to_string(&after).map_err(|e| CoreError::Database(e.to_string()))?;
    record_block_change(&tx, "Add to icebox", &before_json, &after_json, actor)?;
    let block = read_block_tx(&tx, &id)?;
    tx.commit()?;
    Ok(block)
}

pub fn move_block_to_week(
    conn: &mut Connection,
    block_id: &str,
    target_week_start: &str,
    target_day: DayKey,
    actor: &str,
) -> Result<Block, CoreError> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let before = capture_block_snapshot(&tx, block_id)?;
    if before.deleted_at.is_some() {
        return Err(CoreError::NotFound(format!("block {block_id}")));
    }

    let (target_week_id, resolved_day) = resolve_target_tx(&tx, target_week_start, target_day)?;

    let prev_key = last_sort_key(&tx, &target_week_id, resolved_day)?;
    let sort_key = sort_key_between(prev_key.as_deref(), None);
    let hlc = next_hlc_after(Some(&before.updated_at));
    let clocks = merge_field_clocks(
        &before.field_clocks,
        &[("week_id", &hlc), ("day_key", &hlc), ("sort_key", &hlc)],
    );
    tx.execute(
        "UPDATE blocks SET week_id = ?1, day_key = ?2, sort_key = ?3, updated_at = ?4, field_clocks = ?5 WHERE id = ?6",
        params![
            target_week_id,
            resolved_day.as_str(),
            sort_key,
            hlc,
            clocks,
            block_id
        ],
    )?;

    let after = capture_block_snapshot(&tx, block_id)?;
    let before_json =
        serde_json::to_string(&before).map_err(|e| CoreError::Database(e.to_string()))?;
    let after_json =
        serde_json::to_string(&after).map_err(|e| CoreError::Database(e.to_string()))?;
    let label = placement_label(&before.week_id, &target_week_id);
    record_block_change(&tx, label, &before_json, &after_json, actor)?;
    let block = read_block_tx(&tx, block_id)?;
    tx.commit()?;
    Ok(block)
}

/// Activity label for a cross-bucket placement, shared by `move_block_to_week` and `place_block`.
fn placement_label(from_week_id: &str, to_week_id: &str) -> &'static str {
    if to_week_id == ICEBOX_WEEK_ID {
        "Move to icebox"
    } else if from_week_id == ICEBOX_WEEK_ID {
        "Schedule from icebox"
    } else {
        "Move to week"
    }
}

/// Resolve `"icebox"` / `"backlog"` / the icebox date to the icebox Notes bucket, or ensure the
/// target week row exists and keep `target_day`.
fn resolve_target_tx(
    tx: &Transaction<'_>,
    target_week_start: &str,
    target_day: DayKey,
) -> Result<(String, DayKey), CoreError> {
    let trimmed = target_week_start.trim();
    if trimmed.eq_ignore_ascii_case("icebox")
        || trimmed.eq_ignore_ascii_case("backlog")
        || trimmed == ICEBOX_START_DATE
    {
        ensure_icebox_week_tx(tx)?;
        return Ok((ICEBOX_WEEK_ID.to_string(), DayKey::Notes));
    }
    let (week_id, _) = ensure_week_tx(tx, target_week_start)?;
    Ok((week_id, target_day))
}

/// Ordered `(id, sort_key)` rows of one active bucket, leaving out `exclude_id`.
fn bucket_rows_excluding(
    tx: &Transaction<'_>,
    week_id: &str,
    day: DayKey,
    exclude_id: &str,
) -> Result<Vec<(String, String)>, CoreError> {
    let mut stmt = tx.prepare(
        "SELECT id, sort_key FROM blocks
         WHERE week_id = ?1 AND day_key = ?2 AND deleted_at IS NULL AND id != ?3
         ORDER BY sort_key ASC",
    )?;
    let rows = stmt
        .query_map(params![week_id, day.as_str(), exclude_id], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?
        .collect::<Result<_, _>>()?;
    Ok(rows)
}

/// Move one block to any week/day (or the icebox) and position it, in one `BEGIN IMMEDIATE`
/// transaction and one Activity entry. Rejects with a `conflict:` validation error when the block
/// no longer sits where the caller saw it or the anchor is not in the destination bucket.
pub fn place_block(
    conn: &mut Connection,
    input: &PlaceBlockInput,
    actor: &str,
) -> Result<Block, CoreError> {
    let block_id = input.block_id.as_str();
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let before = capture_block_snapshot(&tx, block_id)?;
    if before.deleted_at.is_some() {
        return Err(CoreError::NotFound(format!("block {block_id}")));
    }
    if before.week_id != input.expected_week_id || before.day_key != input.expected_day_key.as_str()
    {
        return Err(CoreError::Validation(format!(
            "conflict: block {block_id} is now in {}/{}, not {}/{}; refresh and retry",
            before.week_id,
            before.day_key,
            input.expected_week_id,
            input.expected_day_key.as_str()
        )));
    }

    let (target_week_id, day) = resolve_target_tx(&tx, &input.target_week_start, input.target_day)?;
    let rows = bucket_rows_excluding(&tx, &target_week_id, day, block_id)?;
    let insert_at = match input.before_block_id.as_deref() {
        Some(anchor) if anchor == block_id => {
            return Err(CoreError::Validation(
                "cannot place a block before itself".to_string(),
            ));
        }
        Some(anchor) => rows.iter().position(|(id, _)| id == anchor).ok_or_else(|| {
            CoreError::Validation(format!(
                "conflict: anchor block {anchor} is not in {target_week_id}/{}; refresh and retry",
                day.as_str()
            ))
        })?,
        None => rows.len(),
    };

    let same_week = before.week_id == target_week_id;
    let same_bucket = same_week && before.day_key == day.as_str();
    let current_index = rows
        .iter()
        .filter(|(_, key)| key.as_str() < before.sort_key.as_str())
        .count();
    if same_bucket && current_index == insert_at {
        let block = read_block_tx(&tx, block_id)?;
        tx.commit()?;
        return Ok(block);
    }

    let prev = insert_at.checked_sub(1).map(|i| rows[i].1.as_str());
    let next = rows.get(insert_at).map(|(_, key)| key.as_str());
    let sort_key = sort_key_between(prev, next);
    let hlc = next_hlc_after(Some(&before.updated_at));
    let mut fields = vec![("day_key", hlc.as_str()), ("sort_key", hlc.as_str())];
    if !same_week {
        fields.push(("week_id", hlc.as_str()));
    }
    if before.kind == "event" && !same_bucket {
        fields.push(("user_moved_day", hlc.as_str()));
    }
    let clocks = merge_field_clocks(&before.field_clocks, &fields);
    tx.execute(
        "UPDATE blocks SET week_id = ?1, day_key = ?2, sort_key = ?3, updated_at = ?4, field_clocks = ?5 WHERE id = ?6",
        params![target_week_id, day.as_str(), sort_key, hlc, clocks, block_id],
    )?;

    let after = capture_block_snapshot(&tx, block_id)?;
    let before_json =
        serde_json::to_string(&before).map_err(|e| CoreError::Database(e.to_string()))?;
    let after_json =
        serde_json::to_string(&after).map_err(|e| CoreError::Database(e.to_string()))?;
    let label = if same_week {
        "Move block"
    } else {
        placement_label(&before.week_id, &target_week_id)
    };
    record_block_change(&tx, label, &before_json, &after_json, actor)?;
    let block = read_block_tx(&tx, block_id)?;
    tx.commit()?;
    Ok(block)
}

impl crate::Store {
    /// Guarded cross-week or same-week placement; see [`place_block`].
    pub fn place_block(&mut self, input: PlaceBlockInput) -> Result<Block, CoreError> {
        place_block(&mut self.conn, &input, &self.actor)
    }
}
