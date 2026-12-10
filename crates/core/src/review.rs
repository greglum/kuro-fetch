use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use std::collections::BTreeMap;

pub use crate::icebox::{
    ICEBOX_START_DATE, ICEBOX_WEEK_ID, add_icebox_item, list_icebox, move_block_to_week,
};
use crate::model::{
    ArchiveWeekSummary, BlockKind, CloseDayPlan, CoreError, DayKey, GoalBalanceRow, StaleItem,
};
use crate::ops::{ensure_week_tx, last_sort_key, merge_field_clocks};
use crate::rollover::load_week_view;
use crate::undo::{capture_block_snapshot, record_block_change, serialize_many_snapshots};
use crate::week_math::{next_hlc_after, normalize_week_start, sort_key_between};

pub fn list_archived_weeks(
    conn: &Connection,
    current_week_start: &str,
) -> Result<Vec<ArchiveWeekSummary>, CoreError> {
    let cutoff = normalize_week_start(current_week_start)?;
    let mut stmt = conn.prepare(
        "SELECT w.id,
                w.start_date,
                w.intention,
                COALESCE(SUM(CASE WHEN b.id IS NOT NULL AND b.kind = 'todo' AND b.done = 1 THEN 1 ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN b.id IS NOT NULL AND b.kind = 'todo' AND b.done = 0 THEN 1 ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN b.id IS NOT NULL THEN COALESCE(b.minutes, 0) ELSE 0 END), 0)
         FROM weeks w
         LEFT JOIN blocks b ON b.week_id = w.id AND b.deleted_at IS NULL
         WHERE w.deleted_at IS NULL
           AND w.id != ?1
           AND w.start_date != ?2
           AND w.start_date < ?3
         GROUP BY w.id, w.start_date, w.intention
         ORDER BY w.start_date DESC",
    )?;
    let rows = stmt
        .query_map(params![ICEBOX_WEEK_ID, ICEBOX_START_DATE, cutoff], |r| {
            Ok(ArchiveWeekSummary {
                week_id: r.get(0)?,
                start_date: r.get(1)?,
                intention: r.get(2)?,
                done_count: r.get(3)?,
                open_count: r.get(4)?,
                planned_minutes: r.get(5)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn goal_balance(conn: &Connection, week_start: &str) -> Result<Vec<GoalBalanceRow>, CoreError> {
    let normalized = normalize_week_start(week_start)?;
    let week_id: Option<String> = conn
        .query_row(
            "SELECT id FROM weeks WHERE start_date = ?1 AND deleted_at IS NULL",
            params![normalized],
            |r| r.get(0),
        )
        .optional()?;
    let target_week_id = week_id.unwrap_or_default();

    let mut stmt = conn.prepare(
        "SELECT g.id,
                g.name,
                g.hue,
                COALESCE(SUM(CASE WHEN b.id IS NOT NULL AND b.done = 1 THEN COALESCE(b.minutes, 0) ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN b.id IS NOT NULL AND b.done = 0 THEN COALESCE(b.minutes, 0) ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN b.id IS NOT NULL AND b.kind = 'todo' AND b.done = 1 THEN 1 ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN b.id IS NOT NULL AND b.kind = 'todo' AND b.done = 0 THEN 1 ELSE 0 END), 0)
         FROM goals g
         LEFT JOIN blocks b
           ON b.goal_id = g.id
          AND b.week_id = ?1
          AND b.deleted_at IS NULL
         WHERE g.deleted_at IS NULL
           AND g.archived = 0
         GROUP BY g.id, g.name, g.hue
         ORDER BY g.name COLLATE NOCASE ASC",
    )?;
    let rows = stmt
        .query_map(params![target_week_id], |r| {
            Ok(GoalBalanceRow {
                goal_id: r.get(0)?,
                goal_name: r.get(1)?,
                hue: r.get(2)?,
                done_minutes: r.get(3)?,
                open_minutes: r.get(4)?,
                done_count: r.get(5)?,
                open_count: r.get(6)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn get_stale_items(conn: &Connection, min_carries: i64) -> Result<Vec<StaleItem>, CoreError> {
    let threshold = min_carries.max(1);
    let mut stmt = conn.prepare(
        "SELECT b.id, w.start_date, b.day_key, b.text_md, b.carries, b.minutes, b.goal_id
         FROM blocks b
         JOIN weeks w ON w.id = b.week_id
         WHERE b.deleted_at IS NULL
           AND w.deleted_at IS NULL
           AND w.id != ?1
           AND b.kind = 'todo'
           AND b.done = 0
           AND b.carries >= ?2
         ORDER BY b.carries DESC, w.start_date DESC, b.sort_key ASC",
    )?;
    let rows = stmt
        .query_map(params![ICEBOX_WEEK_ID, threshold], |r| {
            let day_str: String = r.get(2)?;
            Ok(StaleItem {
                block_id: r.get(0)?,
                week_start: r.get(1)?,
                day_key: DayKey::parse(&day_str).unwrap_or(DayKey::Notes),
                text_md: r.get(3)?,
                carries: r.get(4)?,
                minutes: r.get(5)?,
                goal_id: r.get(6)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    // Rollover copies a todo forward and leaves the source open, so keep only the newest link of
    // each carry chain: drop rows whose live carried copy exists in the following week. A deleted
    // copy does not count, since rollover will not recreate it and the source is still open.
    let mut carried =
        conn.prepare("SELECT EXISTS(SELECT 1 FROM blocks WHERE id = ?1 AND deleted_at IS NULL)")?;
    let mut latest = Vec::with_capacity(rows.len());
    for item in rows {
        let next = crate::week_math::next_week_start(&item.week_start)?;
        let child = crate::week_math::carry_id_for(&item.block_id, &next);
        let has_child: i64 = carried.query_row(params![child], |r| r.get(0))?;
        if has_child == 0 {
            latest.push(item);
        }
    }
    Ok(latest)
}

pub fn close_day(
    conn: &mut Connection,
    week_start: &str,
    from_day: DayKey,
    to_day: DayKey,
    confirm_ids: Option<&[String]>,
    actor: &str,
) -> Result<CloseDayPlan, CoreError> {
    if from_day == to_day {
        return Err(CoreError::Validation(
            "source and destination day must differ".to_string(),
        ));
    }
    let normalized = normalize_week_start(week_start)?;
    let confirmed = confirm_ids.is_some();
    // A preview only reads, so it never creates the week row; confirming takes the write lock
    // up front and rechecks candidates inside it.
    let tx = if confirmed {
        conn.transaction_with_behavior(TransactionBehavior::Immediate)?
    } else {
        if normalized == ICEBOX_START_DATE {
            return Err(CoreError::InvalidDate(format!(
                "{week_start} is reserved for the icebox"
            )));
        }
        conn.transaction_with_behavior(TransactionBehavior::Deferred)?
    };
    let week_id = if confirmed {
        Some(ensure_week_tx(&tx, &normalized)?.0)
    } else {
        tx.query_row(
            "SELECT id FROM weeks WHERE start_date = ?1 AND deleted_at IS NULL",
            params![normalized],
            |r| r.get::<_, String>(0),
        )
        .optional()?
    };
    let Some(week_id) = week_id else {
        return Ok(CloseDayPlan {
            week_start: normalized,
            from_day,
            to_day,
            open_block_ids: Vec::new(),
            open_titles: Vec::new(),
            applied: false,
        });
    };

    let candidates: Vec<(String, String)> = {
        let mut stmt = tx.prepare(
            "SELECT id, text_md
             FROM blocks
             WHERE week_id = ?1
               AND day_key = ?2
               AND kind = 'todo'
               AND done = 0
               AND deleted_at IS NULL
             ORDER BY sort_key ASC",
        )?;
        let rows = stmt.query_map(params![week_id, from_day.as_str()], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;
        rows.collect::<Result<_, _>>()?
    };

    // Confirming moves only the previewed ids that are still open on the source day, so items
    // added after the preview never move unseen.
    let candidates: Vec<(String, String)> = match confirm_ids {
        Some(ids) => candidates
            .into_iter()
            .filter(|(id, _)| ids.contains(id))
            .collect(),
        None => candidates,
    };
    let open_block_ids: Vec<String> = candidates.iter().map(|(id, _)| id.clone()).collect();
    let open_titles: Vec<String> = candidates.iter().map(|(_, t)| t.clone()).collect();

    if !confirmed || open_block_ids.is_empty() {
        tx.commit()?;
        return Ok(CloseDayPlan {
            week_start: normalized,
            from_day,
            to_day,
            open_block_ids,
            open_titles,
            applied: confirmed && candidates.is_empty(),
        });
    }

    let mut before_snaps = Vec::with_capacity(open_block_ids.len());
    let mut after_snaps = Vec::with_capacity(open_block_ids.len());
    let mut last_key = last_sort_key(&tx, &week_id, to_day)?;

    for id in &open_block_ids {
        let before = capture_block_snapshot(&tx, id)?;
        let next_key = sort_key_between(last_key.as_deref(), None);
        let hlc = next_hlc_after(Some(&before.updated_at));
        let clocks = merge_field_clocks(
            &before.field_clocks,
            &[("day_key", &hlc), ("sort_key", &hlc)],
        );
        tx.execute(
            "UPDATE blocks SET day_key = ?1, sort_key = ?2, updated_at = ?3, field_clocks = ?4 WHERE id = ?5",
            params![to_day.as_str(), next_key, hlc, clocks, id],
        )?;
        last_key = Some(next_key);
        after_snaps.push(capture_block_snapshot(&tx, id)?);
        before_snaps.push(before);
    }

    let before_json = serialize_many_snapshots(&before_snaps)?;
    let after_json = serialize_many_snapshots(&after_snaps)?;
    record_block_change(&tx, "Close day", &before_json, &after_json, actor)?;
    tx.commit()?;

    Ok(CloseDayPlan {
        week_start: normalized,
        from_day,
        to_day,
        open_block_ids,
        open_titles,
        applied: true,
    })
}

pub fn mine_week_digest(conn: &mut Connection, week_start: &str) -> Result<String, CoreError> {
    let view = load_week_view(conn, week_start)?;
    let goal_names: BTreeMap<&str, &str> = view
        .goals
        .iter()
        .map(|g| (g.id.as_str(), g.name.as_str()))
        .collect();

    let mut by_goal: BTreeMap<String, Vec<(String, i64)>> = BTreeMap::new();
    let mut total_done_mins = 0_i64;
    let mut stale_open = Vec::new();

    for bucket in &view.days {
        for b in &bucket.blocks {
            if b.kind == BlockKind::Todo && b.done {
                let mins = b.minutes.unwrap_or(0);
                total_done_mins += mins;
                let group = b
                    .goal_id
                    .as_deref()
                    .and_then(|gid| goal_names.get(gid).copied())
                    .unwrap_or("General Wins")
                    .to_string();
                by_goal
                    .entry(group)
                    .or_default()
                    .push((b.text_md.clone(), mins));
            } else if b.kind == BlockKind::Todo && !b.done && b.carries >= 2 {
                stale_open.push((b.text_md.clone(), b.carries));
            }
        }
    }

    let mut out = format!("# Kuro Fetch Ship Log — {}\n\n", view.start_date);
    if !view.intention.trim().is_empty() {
        out.push_str(&format!("**Objective:** {}\n\n", view.intention.trim()));
    }
    let done_hours = total_done_mins as f64 / 60.0;
    let done_noun = if view.total_done == 1 {
        "task"
    } else {
        "tasks"
    };
    let open_noun = if view.total_open == 1 {
        "task"
    } else {
        "tasks"
    };
    out.push_str(&format!(
        "- **Shipped:** {} {done_noun} ({done_hours:.1}h completed)\n- **Still open:** {} {open_noun}\n\n",
        view.total_done, view.total_open
    ));

    if by_goal.is_empty() {
        out.push_str("_No completed todos recorded this week yet._\n");
    } else {
        out.push_str("## Highlights by Goal\n");
        for (goal, items) in by_goal {
            let group_mins: i64 = items.iter().map(|(_, m)| *m).sum();
            out.push_str(&format!("### {goal} ({:.1}h)\n", group_mins as f64 / 60.0));
            for (text, mins) in items {
                if mins > 0 {
                    out.push_str(&format!("- {text} ({mins}m)\n"));
                } else {
                    out.push_str(&format!("- {text}\n"));
                }
            }
            out.push('\n');
        }
    }

    if !stale_open.is_empty() {
        out.push_str("## Repeated Carries to Triage\n");
        for (text, carries) in stale_open {
            out.push_str(&format!("- {text} (carried x{carries})\n"));
        }
    }

    Ok(out)
}
