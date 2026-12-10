use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use std::collections::BTreeMap;

use crate::model::{
    Block, BlockKind, CoreError, DayBucket, DayKey, RolloverSummary, SearchHit, WeekView,
};
use crate::ops::{ensure_week_tx, last_sort_key, merge_field_clocks, row_to_block, upsert_fts};
use crate::settings::read_settings;
use crate::week_math::{
    carry_id_for, next_hlc, normalize_week_start, prev_week_start, sort_key_between,
};

pub fn data_version(conn: &Connection) -> Result<i64, CoreError> {
    conn.query_row("PRAGMA data_version", [], |r| r.get(0))
        .map_err(Into::into)
}

pub fn load_week_view(conn: &mut Connection, raw_start: &str) -> Result<WeekView, CoreError> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let week = load_week_view_tx(&tx, raw_start)?;
    tx.commit()?;
    Ok(week)
}

pub(crate) fn load_week_view_tx(
    tx: &Transaction<'_>,
    raw_start: &str,
) -> Result<WeekView, CoreError> {
    let (week_id, start_date) = ensure_week_tx(tx, raw_start)?;
    // Routines seed only into the current or a future week, never back into closed weeks.
    if start_date >= crate::week_math::current_week_start() {
        let has_routines: i64 = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM routines WHERE deleted_at IS NULL)",
            [],
            |r| r.get(0),
        )?;
        if has_routines != 0 {
            crate::routines::seed_routines_for_week_tx(tx, &week_id, &start_date)?;
        }
    }
    build_week_view(tx, week_id, start_date)
}

/// Read-only assembly of a `WeekView` for an existing week row. Never inserts or seeds.
pub(crate) fn build_week_view(
    conn: &Connection,
    week_id: String,
    start_date: String,
) -> Result<WeekView, CoreError> {
    let (intention, reflection_md, reviewed): (String, String, i64) = conn.query_row(
        "SELECT intention, reflection_md, reviewed FROM weeks WHERE id = ?1",
        params![week_id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    let blocks: Vec<Block> = {
        let mut stmt = conn.prepare(
            "SELECT id, week_id, day_key, kind, text_md, done, minutes, carries, goal_id, sort_key, updated_at
             FROM blocks
             WHERE week_id = ?1 AND deleted_at IS NULL
             ORDER BY sort_key ASC",
        )?;
        stmt.query_map(params![week_id], row_to_block)?
            .collect::<Result<_, _>>()?
    };
    let goals = crate::goals::list_active_goals(conn)?;
    let settings = read_settings(conn)?;
    let version = data_version(conn)?;
    let mut days = Vec::with_capacity(DayKey::ALL.len());
    let mut total_open = 0_i64;
    let mut total_done = 0_i64;
    let mut total_planned_minutes = 0_i64;

    // One pass moves each block into its day bucket; sort order survives within each bucket.
    let mut buckets: [Vec<Block>; DayKey::ALL.len()] = Default::default();
    for block in blocks {
        if let Some(slot) = DayKey::ALL.iter().position(|d| *d == block.day_key) {
            buckets[slot].push(block);
        }
    }
    for (day_key, day_blocks) in DayKey::ALL.into_iter().zip(buckets) {
        let mut planned_minutes = 0_i64;
        let mut open_todos = 0_i64;
        let mut done_todos = 0_i64;
        for b in &day_blocks {
            if let Some(m) = b.minutes {
                planned_minutes = planned_minutes.saturating_add(m.max(0));
            }
            if b.kind == BlockKind::Todo {
                if b.done {
                    done_todos += 1;
                } else {
                    open_todos += 1;
                }
            }
        }
        if day_key.is_weekday() {
            total_planned_minutes = total_planned_minutes.saturating_add(planned_minutes);
        }
        total_open += open_todos;
        total_done += done_todos;
        days.push(DayBucket {
            day_key,
            blocks: day_blocks,
            planned_minutes,
            open_todos,
            done_todos,
        });
    }

    Ok(WeekView {
        id: week_id,
        start_date,
        intention,
        reflection_md,
        reviewed: reviewed != 0,
        days,
        goals,
        week_capacity_minutes: settings.day_hours * 60 * 5,
        settings,
        total_open,
        total_done,
        total_planned_minutes,
        data_version: version,
    })
}

/// Idempotently copy unfinished todos from all buckets of the previous week (`mon..fri`, `weekend`,
/// `notes`) into `target_week_start`'s `Notes` card using deterministic FNV-1a IDs inside
/// `BEGIN IMMEDIATE`, recording an undoable batch when new items are carried.
pub fn rollover_from_previous(
    conn: &mut Connection,
    target_week_start: &str,
    actor: &str,
) -> Result<RolloverSummary, CoreError> {
    let to_start = normalize_week_start(target_week_start)?;
    let from_start = prev_week_start(&to_start)?;

    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let (to_week_id, _) = ensure_week_tx(&tx, &to_start)?;
    let from_week_id: Option<String> = tx
        .query_row(
            "SELECT id FROM weeks WHERE start_date = ?1 AND id != ?2 AND deleted_at IS NULL",
            params![from_start, crate::review::ICEBOX_WEEK_ID],
            |r| r.get(0),
        )
        .optional()?;

    let Some(from_week_id) = from_week_id else {
        tx.commit()?;
        return Ok(RolloverSummary {
            from_week_start: from_start,
            to_week_start: to_start,
            carried_count: 0,
            skipped_existing: 0,
        });
    };

    struct CarryCandidate {
        id: String,
        text_md: String,
        minutes: Option<i64>,
        carries: i64,
        goal_id: Option<String>,
        source_edit_clocks: String,
    }

    let candidates: Vec<CarryCandidate> = {
        let mut stmt = tx.prepare(
            "SELECT id, text_md, minutes, carries, goal_id,
                    CASE WHEN EXISTS (SELECT 1 FROM external_links WHERE block_id = blocks.id)
                         THEN field_clocks ELSE '{}' END
             FROM blocks
             WHERE week_id = ?1
               AND day_key IN ('mon','tue','wed','thu','fri','weekend','notes')
               AND kind = 'todo'
               AND done = 0
               AND deleted_at IS NULL
               AND id NOT LIKE 'rt-%'
             ORDER BY
               CASE day_key
                 WHEN 'mon' THEN 1 WHEN 'tue' THEN 2 WHEN 'wed' THEN 3
                 WHEN 'thu' THEN 4 WHEN 'fri' THEN 5 WHEN 'weekend' THEN 6 ELSE 7
               END,
               sort_key ASC",
        )?;
        let rows = stmt.query_map(params![from_week_id], |r| {
            Ok(CarryCandidate {
                id: r.get(0)?,
                text_md: r.get(1)?,
                minutes: r.get(2)?,
                carries: r.get(3)?,
                goal_id: r.get(4)?,
                source_edit_clocks: r.get(5)?,
            })
        })?;
        rows.collect::<Result<_, _>>()?
    };

    let mut last_key = last_sort_key(&tx, &to_week_id, DayKey::Notes)?;
    let mut carried_count = 0_i64;
    let mut skipped_existing = 0_i64;
    let mut before_snaps = Vec::new();
    let mut after_snaps = Vec::new();

    for CarryCandidate {
        id: src_id,
        text_md,
        minutes,
        carries,
        goal_id,
        source_edit_clocks,
    } in candidates
    {
        let new_block_id = carry_id_for(&src_id, &to_start);
        let existing: Option<(Option<String>, String)> = tx
            .query_row(
                "SELECT deleted_at, field_clocks FROM blocks WHERE id = ?1",
                params![new_block_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        if let Some((del, fc)) = existing
            && is_carried_or_user_deleted(del.as_deref(), &fc)
        {
            skipped_existing += 1;
            continue;
        }
        let next_key = sort_key_between(last_key.as_deref(), None);
        let hlc = next_hlc();
        let mut protected: BTreeMap<String, String> =
            serde_json::from_str(&source_edit_clocks).unwrap_or_default();
        protected
            .retain(|key, _| matches!(key.as_str(), "user_edited_text" | "user_edited_minutes"));
        let clocks = merge_field_clocks(
            &serde_json::to_string(&protected).map_err(|e| CoreError::Database(e.to_string()))?,
            &[
                ("day_key", &hlc),
                ("kind", &hlc),
                ("text_md", &hlc),
                ("done", &hlc),
                ("minutes", &hlc),
                ("carries", &hlc),
                ("goal_id", &hlc),
                ("sort_key", &hlc),
            ],
        );
        tx.execute(
            "INSERT INTO blocks
                (id, week_id, day_key, kind, text_md, done, minutes, carries, goal_id, sort_key, updated_at, field_clocks, deleted_at)
             VALUES (?1, ?2, 'notes', 'todo', ?3, 0, ?4, ?5, ?6, ?7, ?8, ?9, NULL)
             ON CONFLICT(id) DO UPDATE SET
                week_id = excluded.week_id,
                day_key = excluded.day_key,
                kind = excluded.kind,
                text_md = excluded.text_md,
                done = excluded.done,
                minutes = excluded.minutes,
                carries = excluded.carries,
                goal_id = excluded.goal_id,
                sort_key = excluded.sort_key,
                updated_at = excluded.updated_at,
                field_clocks = excluded.field_clocks,
                deleted_at = NULL",
            params![
                new_block_id,
                to_week_id,
                text_md,
                minutes,
                carries + 1,
                goal_id,
                next_key,
                hlc,
                clocks
            ],
        )?;
        upsert_fts(&tx, &new_block_id, &text_md)?;
        crate::external_links::repoint_links_on_rollover_tx(&tx, &src_id, &new_block_id, &hlc)?;
        let snap = crate::undo::capture_block_snapshot(&tx, &new_block_id)?;
        before_snaps.push(crate::undo::snapshot_as_deleted(&snap));
        after_snaps.push(snap);
        last_key = Some(next_key);
        carried_count += 1;
    }

    if !after_snaps.is_empty() {
        crate::undo::record_block_batch_tx(
            &tx,
            "Rollover week",
            &before_snaps,
            &after_snaps,
            actor,
        )?;
    }

    tx.commit()?;
    Ok(RolloverSummary {
        from_week_start: from_start,
        to_week_start: to_start,
        carried_count,
        skipped_existing,
    })
}

fn is_carried_or_user_deleted(deleted_at: Option<&str>, field_clocks: &str) -> bool {
    if deleted_at.is_none() {
        return true;
    }
    let clocks: BTreeMap<String, String> = serde_json::from_str(field_clocks).unwrap_or_default();
    clocks.contains_key("user_deleted")
}

/// Read-only count of unfinished non-routine todos in the week before `target_week_start` whose
/// deterministic carry ID does not yet exist in `target_week_start`.
pub fn count_unrolled_previous_todos(
    conn: &Connection,
    target_week_start: &str,
) -> Result<i64, CoreError> {
    let to_start = normalize_week_start(target_week_start)?;
    let from_start = prev_week_start(&to_start)?;
    let from_week_id: Option<String> = conn
        .query_row(
            "SELECT id FROM weeks WHERE start_date = ?1 AND id != ?2 AND deleted_at IS NULL",
            params![from_start, crate::review::ICEBOX_WEEK_ID],
            |r| r.get(0),
        )
        .optional()?;
    let Some(from_week_id) = from_week_id else {
        return Ok(0);
    };
    let mut stmt = conn.prepare(
        "SELECT id FROM blocks
         WHERE week_id = ?1
           AND day_key IN ('mon','tue','wed','thu','fri','weekend','notes')
           AND kind = 'todo'
           AND done = 0
           AND deleted_at IS NULL
           AND id NOT LIKE 'rt-%'",
    )?;
    let src_ids: Vec<String> = stmt
        .query_map(params![from_week_id], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    let mut exists_stmt =
        conn.prepare("SELECT deleted_at, field_clocks FROM blocks WHERE id = ?1")?;
    let mut count = 0_i64;
    for src_id in src_ids {
        let candidate_id = carry_id_for(&src_id, &to_start);
        let existing: Option<(Option<String>, String)> = exists_stmt
            .query_row(params![candidate_id], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        if !existing.is_some_and(|(del, fc)| is_carried_or_user_deleted(del.as_deref(), &fc)) {
            count += 1;
        }
    }
    Ok(count)
}

pub fn start_next_week(
    conn: &mut Connection,
    current_week_start: &str,
    actor: &str,
) -> Result<RolloverSummary, CoreError> {
    let normalized = normalize_week_start(current_week_start)?;
    let next_start = crate::week_math::next_week_start(&normalized)?;
    rollover_from_previous(conn, &next_start, actor)
}

impl crate::Store {
    pub fn count_unrolled_previous_todos(&self, target_week_start: &str) -> Result<i64, CoreError> {
        count_unrolled_previous_todos(&self.conn, target_week_start)
    }

    pub fn start_next_week(
        &mut self,
        current_week_start: &str,
    ) -> Result<RolloverSummary, CoreError> {
        start_next_week(&mut self.conn, current_week_start, &self.actor)
    }
}

/// Full-text search across active (non-tombstoned) blocks using SQLite FTS5.
pub fn search_blocks(
    conn: &Connection,
    raw_query: &str,
    limit: i64,
) -> Result<Vec<SearchHit>, CoreError> {
    let tokens: Vec<String> = raw_query
        .split_whitespace()
        .map(|t| t.trim_matches(|c: char| !c.is_alphanumeric()))
        .filter(|t| !t.is_empty())
        .map(|t| format!("\"{}\"*", t.replace('"', "\"\"")))
        .collect();
    if tokens.is_empty() {
        return Ok(Vec::new());
    }
    let fts_query = tokens.join(" AND ");
    let bounded = limit.clamp(1, 100);

    let mut stmt = conn.prepare(
        "SELECT b.id, w.start_date, b.day_key, b.kind, b.text_md, b.done, b.goal_id
         FROM block_search s
         JOIN blocks b ON b.id = s.block_id
         JOIN weeks w ON w.id = b.week_id
         WHERE block_search MATCH ?1
           AND b.deleted_at IS NULL
           AND w.deleted_at IS NULL
         ORDER BY w.start_date DESC, bm25(block_search) ASC
         LIMIT ?2",
    )?;
    let hits = stmt
        .query_map(params![fts_query, bounded], |r| {
            let day_str: String = r.get(2)?;
            let kind_str: String = r.get(3)?;
            Ok(SearchHit {
                block_id: r.get(0)?,
                week_start: r.get(1)?,
                day_key: DayKey::parse(&day_str).unwrap_or(DayKey::Notes),
                kind: BlockKind::parse(&kind_str).unwrap_or(BlockKind::Text),
                text_md: r.get(4)?,
                done: r.get::<_, i64>(5)? != 0,
                goal_id: r.get(6)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    Ok(hits)
}
