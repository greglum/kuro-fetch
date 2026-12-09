use rusqlite::{Connection, Transaction, TransactionBehavior, params};

use crate::model::{Block, CoreError, DayKey};
use crate::ops::{
    ensure_week_tx, last_sort_key, merge_field_clocks, read_block_tx, resolve_text_and_minutes,
    row_to_block, upsert_fts,
};
use crate::undo::{capture_block_snapshot, record_block_change, snapshot_as_deleted_json};
use crate::week_math::{new_id, next_hlc, next_hlc_after, sort_key_between};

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
    let prev_key = last_sort_key(&tx, ICEBOX_WEEK_ID, DayKey::Notes)?;
    let sort_key = sort_key_between(prev_key.as_deref(), None);
    let id = new_id();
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
         VALUES (?1, ?2, 'notes', 'todo', ?3, 0, ?4, 0, ?5, ?6, ?7, ?8, NULL)",
        params![
            id,
            ICEBOX_WEEK_ID,
            clean_text,
            resolved_mins,
            goal_id,
            sort_key,
            hlc,
            clocks
        ],
    )?;
    upsert_fts(&tx, &id, &clean_text)?;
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
    let trimmed_target = target_week_start.trim();
    let is_icebox = trimmed_target.eq_ignore_ascii_case("icebox")
        || trimmed_target.eq_ignore_ascii_case("backlog")
        || trimmed_target == ICEBOX_START_DATE;

    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let before = capture_block_snapshot(&tx, block_id)?;
    if before.deleted_at.is_some() {
        return Err(CoreError::NotFound(format!("block {block_id}")));
    }

    let (target_week_id, resolved_day) = if is_icebox {
        ensure_icebox_week_tx(&tx)?;
        (ICEBOX_WEEK_ID.to_string(), DayKey::Notes)
    } else {
        let (wid, _) = ensure_week_tx(&tx, target_week_start)?;
        (wid, target_day)
    };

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
    let label = if is_icebox {
        "Move to icebox"
    } else {
        "Schedule from icebox"
    };
    record_block_change(&tx, label, &before_json, &after_json, actor)?;
    let block = read_block_tx(&tx, block_id)?;
    tx.commit()?;
    Ok(block)
}
