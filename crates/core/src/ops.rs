use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use std::collections::BTreeMap;

use crate::model::{AddBlockInput, Block, BlockKind, CoreError, DayKey};
use crate::undo::{
    BlockSnapshot, capture_block_snapshot, capture_block_state, record_block_change,
    snapshot_as_deleted_json,
};
use crate::week_math::{
    extract_trailing_duration, new_id, next_hlc, next_hlc_after, normalize_week_start,
    sort_key_between, week_id_for,
};

pub fn merge_field_clocks(existing_json: &str, fields: &[(&str, &str)]) -> String {
    let mut map: BTreeMap<String, String> = serde_json::from_str(existing_json).unwrap_or_default();
    for (field, hlc) in fields {
        map.insert((*field).to_string(), (*hlc).to_string());
    }
    serde_json::to_string(&map).unwrap_or_else(|_| "{}".to_string())
}

pub fn ensure_week_tx(
    tx: &Transaction<'_>,
    raw_start: &str,
) -> Result<(String, String), CoreError> {
    let start = normalize_week_start(raw_start)?;
    if start == crate::review::ICEBOX_START_DATE {
        return Err(CoreError::InvalidDate(format!(
            "{raw_start} is reserved for the icebox"
        )));
    }
    let existing: Option<String> = tx
        .query_row(
            "SELECT id FROM weeks WHERE start_date = ?1 AND deleted_at IS NULL",
            params![start],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(id) = existing {
        return Ok((id, start));
    }
    let id = week_id_for(&start);
    let hlc = next_hlc();
    let clocks = merge_field_clocks("{}", &[("intention", &hlc)]);
    tx.execute(
        "INSERT INTO weeks (id, start_date, intention, updated_at, field_clocks, deleted_at)
         VALUES (?1, ?2, '', ?3, ?4, NULL)
         ON CONFLICT(id) DO UPDATE SET deleted_at = NULL, updated_at = excluded.updated_at",
        params![id, start, hlc, clocks],
    )?;
    Ok((id, start))
}

pub fn upsert_fts(tx: &Transaction<'_>, block_id: &str, text_md: &str) -> Result<(), CoreError> {
    tx.execute(
        "DELETE FROM block_search WHERE block_id = ?1",
        params![block_id],
    )?;
    tx.execute(
        "INSERT INTO block_search (block_id, text_md) VALUES (?1, ?2)",
        params![block_id, text_md],
    )?;
    Ok(())
}

pub fn remove_fts(tx: &Transaction<'_>, block_id: &str) -> Result<(), CoreError> {
    tx.execute(
        "DELETE FROM block_search WHERE block_id = ?1",
        params![block_id],
    )?;
    Ok(())
}

pub fn last_sort_key(
    tx: &Transaction<'_>,
    week_id: &str,
    day_key: DayKey,
) -> Result<Option<String>, CoreError> {
    tx.query_row(
        "SELECT sort_key FROM blocks
         WHERE week_id = ?1 AND day_key = ?2 AND deleted_at IS NULL
         ORDER BY sort_key DESC LIMIT 1",
        params![week_id, day_key.as_str()],
        |r| r.get(0),
    )
    .optional()
    .map_err(Into::into)
}

pub fn read_block_tx(tx: &Transaction<'_>, id: &str) -> Result<Block, CoreError> {
    tx.query_row(
        "SELECT id, week_id, day_key, kind, text_md, done, minutes, carries, goal_id, sort_key, updated_at
         FROM blocks WHERE id = ?1 AND deleted_at IS NULL",
        params![id],
        row_to_block,
    )
    .optional()?
    .ok_or_else(|| CoreError::NotFound(format!("block {id}")))
}

pub fn row_to_block(row: &rusqlite::Row<'_>) -> rusqlite::Result<Block> {
    let day_str: String = row.get(2)?;
    let kind_str: String = row.get(3)?;
    let done_int: i64 = row.get(5)?;
    let day_key = DayKey::parse(&day_str).unwrap_or(DayKey::Notes);
    let kind = BlockKind::parse(&kind_str).unwrap_or(BlockKind::Text);
    Ok(Block {
        id: row.get(0)?,
        week_id: row.get(1)?,
        day_key,
        kind,
        text_md: row.get(4)?,
        done: done_int != 0,
        minutes: row.get(6)?,
        carries: row.get(7)?,
        goal_id: row.get(8)?,
        sort_key: row.get(9)?,
        updated_at: row.get(10)?,
    })
}

fn load_active_block_for_edit(
    tx: &Transaction<'_>,
    block_id: &str,
) -> Result<(BlockSnapshot, String), CoreError> {
    let snap = capture_block_snapshot(tx, block_id)?;
    if snap.deleted_at.is_some() {
        return Err(CoreError::NotFound(format!("block {block_id}")));
    }
    let json = serde_json::to_string(&snap).map_err(|e| CoreError::Database(e.to_string()))?;
    Ok((snap, json))
}

pub(crate) fn resolve_text_and_minutes(
    text_md: &str,
    minutes: Option<i64>,
    empty_err: &str,
) -> Result<(String, Option<i64>), CoreError> {
    let (clean_text, parsed_mins) = if minutes.is_none() {
        extract_trailing_duration(text_md)
    } else {
        (text_md.trim().to_string(), minutes)
    };
    if clean_text.is_empty() {
        return Err(CoreError::Validation(empty_err.to_string()));
    }
    let resolved = minutes.or(parsed_mins);
    if let Some(m) = resolved
        && m < 0
    {
        return Err(CoreError::Validation("minutes must be >= 0".to_string()));
    }
    Ok((clean_text, resolved))
}

pub fn add_block(
    conn: &mut Connection,
    input: AddBlockInput,
    actor: &str,
) -> Result<Block, CoreError> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let id = insert_block_tx(&tx, input, true)?;
    let after_snap = capture_block_snapshot(&tx, &id)?;
    let before_json = snapshot_as_deleted_json(&after_snap)?;
    let after_json =
        serde_json::to_string(&after_snap).map_err(|e| CoreError::Database(e.to_string()))?;
    record_block_change(&tx, "Add item", &before_json, &after_json, actor)?;
    let block = read_block_tx(&tx, &id)?;
    tx.commit()?;
    Ok(block)
}

pub(crate) fn insert_block_tx(
    tx: &Transaction<'_>,
    input: AddBlockInput,
    parse_duration: bool,
) -> Result<String, CoreError> {
    let (clean_text, minutes) = if parse_duration {
        resolve_text_and_minutes(&input.text_md, input.minutes, "block text cannot be empty")?
    } else {
        let trimmed = input.text_md.trim().to_string();
        if trimmed.is_empty() {
            return Err(CoreError::Validation(
                "block text cannot be empty".to_string(),
            ));
        }
        if let Some(m) = input.minutes
            && m < 0
        {
            return Err(CoreError::Validation("minutes must be >= 0".to_string()));
        }
        (trimmed, input.minutes)
    };

    let (week_id, _) = ensure_week_tx(tx, &input.week_start)?;
    insert_block_row(
        tx,
        &week_id,
        input.day_key,
        input.kind,
        &clean_text,
        minutes,
        input.goal_id.as_deref(),
    )
}

pub(crate) fn insert_block_row(
    tx: &Transaction<'_>,
    week_id: &str,
    day_key: DayKey,
    kind: BlockKind,
    clean_text: &str,
    minutes: Option<i64>,
    goal_id: Option<&str>,
) -> Result<String, CoreError> {
    let prev_key = last_sort_key(tx, week_id, day_key)?;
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
         VALUES (?1, ?2, ?3, ?4, ?5, 0, ?6, 0, ?7, ?8, ?9, ?10, NULL)",
        params![
            id,
            week_id,
            day_key.as_str(),
            kind.as_str(),
            clean_text,
            minutes,
            goal_id,
            sort_key,
            hlc,
            clocks
        ],
    )?;
    upsert_fts(tx, &id, clean_text)?;
    Ok(id)
}

/// Edit an item's text. A trailing duration (`2h`, `45m`, `1h30`) updates its minutes, the same
/// way `add_block` parses new items, so durations stay editable after creation.
pub fn update_block_text(
    conn: &mut Connection,
    block_id: &str,
    text_md: &str,
    actor: &str,
) -> Result<Block, CoreError> {
    let (text, minutes) = extract_trailing_duration(text_md);
    if text.is_empty() {
        return Err(CoreError::Validation(
            "block text cannot be empty".to_string(),
        ));
    }
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let (before, before_json) = load_active_block_for_edit(&tx, block_id)?;
    let hlc = next_hlc_after(Some(&before.updated_at));
    let mut fields = vec![
        ("text_md", hlc.as_str()),
        ("user_edited_text", hlc.as_str()),
    ];
    if minutes.is_some() {
        fields.extend([
            ("minutes", hlc.as_str()),
            ("user_edited_minutes", hlc.as_str()),
        ]);
    }
    let clocks = merge_field_clocks(&before.field_clocks, &fields);
    tx.execute(
        "UPDATE blocks SET text_md = ?1, minutes = COALESCE(?2, minutes), updated_at = ?3,
                field_clocks = ?4
         WHERE id = ?5",
        params![text, minutes, hlc, clocks, block_id],
    )?;
    upsert_fts(&tx, block_id, &text)?;
    let after_json = capture_block_state(&tx, block_id)?;
    record_block_change(&tx, "Edit text", &before_json, &after_json, actor)?;
    let block = read_block_tx(&tx, block_id)?;
    tx.commit()?;
    Ok(block)
}

pub fn toggle_todo(conn: &mut Connection, block_id: &str, actor: &str) -> Result<Block, CoreError> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let (before, before_json) = load_active_block_for_edit(&tx, block_id)?;
    let next_done = if before.done == 0 { 1 } else { 0 };
    let hlc = next_hlc_after(Some(&before.updated_at));
    let clocks = merge_field_clocks(&before.field_clocks, &[("done", &hlc)]);
    tx.execute(
        "UPDATE blocks SET done = ?1, updated_at = ?2, field_clocks = ?3 WHERE id = ?4",
        params![next_done, hlc, clocks, block_id],
    )?;
    let after_json = capture_block_state(&tx, block_id)?;
    let label = if next_done == 1 {
        "Complete item"
    } else {
        "Reopen item"
    };
    record_block_change(&tx, label, &before_json, &after_json, actor)?;
    let block = read_block_tx(&tx, block_id)?;
    tx.commit()?;
    Ok(block)
}

pub fn move_block(
    conn: &mut Connection,
    block_id: &str,
    target_day: DayKey,
    before_block_id: Option<&str>,
    actor: &str,
) -> Result<Block, CoreError> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let (before, before_json) = load_active_block_for_edit(&tx, block_id)?;

    let sort_key = if let Some(anchor_id) = before_block_id {
        let mut stmt = tx.prepare(
            "SELECT id, sort_key FROM blocks
             WHERE week_id = ?1 AND day_key = ?2 AND deleted_at IS NULL AND id != ?3
             ORDER BY sort_key ASC",
        )?;
        let rows: Vec<(String, String)> = stmt
            .query_map(
                params![before.week_id, target_day.as_str(), block_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?
            .collect::<Result<_, _>>()?;
        if let Some(pos) = rows.iter().position(|(id, _)| id == anchor_id) {
            let prev = pos.checked_sub(1).map(|i| rows[i].1.as_str());
            let next = Some(rows[pos].1.as_str());
            sort_key_between(prev, next)
        } else {
            let last = rows.last().map(|(_, k)| k.as_str());
            sort_key_between(last, None)
        }
    } else {
        let last = last_sort_key(&tx, &before.week_id, target_day)?;
        sort_key_between(last.as_deref(), None)
    };

    let hlc = next_hlc_after(Some(&before.updated_at));
    let mut clock_fields = vec![("day_key", hlc.as_str()), ("sort_key", hlc.as_str())];
    if before.kind == "event" && before.day_key != target_day.as_str() {
        clock_fields.push(("user_moved_day", hlc.as_str()));
    }
    let clocks = merge_field_clocks(&before.field_clocks, &clock_fields);
    tx.execute(
        "UPDATE blocks SET day_key = ?1, sort_key = ?2, updated_at = ?3, field_clocks = ?4 WHERE id = ?5",
        params![target_day.as_str(), sort_key, hlc, clocks, block_id],
    )?;
    let after_json = capture_block_state(&tx, block_id)?;
    record_block_change(&tx, "Move item", &before_json, &after_json, actor)?;
    let block = read_block_tx(&tx, block_id)?;
    tx.commit()?;
    Ok(block)
}

pub fn set_block_goal(
    conn: &mut Connection,
    block_id: &str,
    goal_id: Option<&str>,
    actor: &str,
) -> Result<Block, CoreError> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let (before, before_json) = load_active_block_for_edit(&tx, block_id)?;
    let hlc = next_hlc_after(Some(&before.updated_at));
    let clocks = merge_field_clocks(&before.field_clocks, &[("goal_id", &hlc)]);
    tx.execute(
        "UPDATE blocks SET goal_id = ?1, updated_at = ?2, field_clocks = ?3 WHERE id = ?4",
        params![goal_id, hlc, clocks, block_id],
    )?;
    let after_json = capture_block_state(&tx, block_id)?;
    record_block_change(&tx, "Assign goal", &before_json, &after_json, actor)?;
    let block = read_block_tx(&tx, block_id)?;
    tx.commit()?;
    Ok(block)
}

pub fn set_block_minutes(
    conn: &mut Connection,
    block_id: &str,
    minutes: Option<i64>,
    actor: &str,
) -> Result<Block, CoreError> {
    if minutes.is_some_and(|m| !(0..=1440).contains(&m)) {
        return Err(CoreError::Validation(
            "minutes must be between 0 and 1440".to_string(),
        ));
    }
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let (before, before_json) = load_active_block_for_edit(&tx, block_id)?;
    let hlc = next_hlc_after(Some(&before.updated_at));
    let clocks = merge_field_clocks(
        &before.field_clocks,
        &[("minutes", &hlc), ("user_edited_minutes", &hlc)],
    );
    tx.execute(
        "UPDATE blocks SET minutes = ?1, updated_at = ?2, field_clocks = ?3 WHERE id = ?4",
        params![minutes, hlc, clocks, block_id],
    )?;
    let after_json = capture_block_state(&tx, block_id)?;
    record_block_change(&tx, "Set duration", &before_json, &after_json, actor)?;
    let block = read_block_tx(&tx, block_id)?;
    tx.commit()?;
    Ok(block)
}

pub fn delete_block(conn: &mut Connection, block_id: &str, actor: &str) -> Result<(), CoreError> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let (before, before_json) = load_active_block_for_edit(&tx, block_id)?;
    let hlc = next_hlc_after(Some(&before.updated_at));
    let clocks = merge_field_clocks(
        &before.field_clocks,
        &[("deleted_at", &hlc), ("user_deleted", &hlc)],
    );
    tx.execute(
        "UPDATE blocks SET deleted_at = ?1, updated_at = ?1, field_clocks = ?2 WHERE id = ?3",
        params![hlc, clocks, block_id],
    )?;
    remove_fts(&tx, block_id)?;
    let after_json = capture_block_state(&tx, block_id)?;
    record_block_change(&tx, "Delete item", &before_json, &after_json, actor)?;
    tx.commit()?;
    Ok(())
}
