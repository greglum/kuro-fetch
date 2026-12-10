use chrono::Datelike;
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use std::collections::{BTreeMap, HashSet};

use crate::model::{CalendarEventInput, CalendarImportSummary, CoreError, DayKey};
use crate::ops::{ensure_week_tx, last_sort_key, merge_field_clocks, remove_fts, upsert_fts};
use crate::week_math::{
    monday_of, next_hlc, next_hlc_after, normalize_week_start, parse_iso_date, sort_key_between,
    stable_id,
};

/// Whole-word held-time patterns that should not clutter the week as meetings.
pub fn is_held_time(title: &str) -> bool {
    let lower = title.to_ascii_lowercase();
    let padded = format!(
        " {} ",
        lower
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { ' ' })
            .collect::<String>()
    );
    [
        " dns ",
        " ooo ",
        " out of office ",
        " out of the office ",
        " focus time ",
        " focus block ",
        " lunch ",
        " do not schedule ",
    ]
    .iter()
    .any(|needle| padded.contains(needle))
}

fn event_block_id(source_prefix: &str, event_id: &str, occurrence_start: &str) -> String {
    let prefix = if source_prefix == "ek" { "ek" } else { "ics" };
    let hash = stable_id(&format!("{prefix}:{event_id}:{occurrence_start}"));
    format!("{prefix}-{}", hash.trim_start_matches("wm-"))
}

fn day_key_for_date(week_start: &str, local_date: &str) -> Result<Option<DayKey>, CoreError> {
    let monday = monday_of(parse_iso_date(week_start)?);
    let date = parse_iso_date(local_date)?;
    let diff = (date - monday).num_days();
    Ok(match diff {
        0 => Some(DayKey::Mon),
        1 => Some(DayKey::Tue),
        2 => Some(DayKey::Wed),
        3 => Some(DayKey::Thu),
        4 => Some(DayKey::Fri),
        5 | 6 => Some(DayKey::Weekend),
        _ => None,
    })
}

fn format_event_text(ev: &CalendarEventInput) -> String {
    let title = ev.title.trim();
    match ev.start_time_label.as_deref().map(str::trim) {
        Some(t) if !t.is_empty() => format!("**{t}** {title}"),
        _ => title.to_string(),
    }
}

fn parse_clocks(json: &str) -> BTreeMap<String, String> {
    serde_json::from_str(json).unwrap_or_default()
}

/// Import calendar events into `week_start` inside one `BEGIN IMMEDIATE` transaction.
///
/// Safety guarantees (Jedi Council Wave 2):
/// - User-deleted tombstones (`field_clocks.user_deleted`) are NEVER resurrected.
/// - Sync-removed tombstones (`field_clocks.sync_removed`) ARE restored if the occurrence returns.
/// - User-edited `text_md` or `minutes` (`user_edited_text` / `user_edited_minutes`) are preserved.
/// - Stale reconciliation only runs when `reconcile_source_prefix` is `Some(prefix)` after a
///   confirmed non-error full-week fetch, and skips `done = 1` or user-edited event blocks.
pub fn import_week_events(
    conn: &mut Connection,
    week_start: &str,
    events: &[CalendarEventInput],
    reconcile_source_prefix: Option<&str>,
) -> Result<CalendarImportSummary, CoreError> {
    let normalized = normalize_week_start(week_start)?;
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let (week_id, _) = ensure_week_tx(&tx, &normalized)?;

    let mut summary = CalendarImportSummary {
        week_start: normalized.clone(),
        added: 0,
        updated: 0,
        restored: 0,
        skipped: 0,
        removed_stale: 0,
    };

    let mut seen_ids = HashSet::new();

    for ev in events {
        if ev.all_day
            || ev.cancelled
            || ev.declined
            || !ev.busy
            || ev.title.trim().is_empty()
            || is_held_time(&ev.title)
        {
            summary.skipped += 1;
            continue;
        }
        let Some(day_key) = day_key_for_date(&normalized, &ev.local_date)? else {
            summary.skipped += 1;
            continue;
        };

        let block_id = event_block_id(&ev.source_prefix, &ev.event_id, &ev.occurrence_start);
        seen_ids.insert(block_id.clone());
        let formatted_text = format_event_text(ev);
        let minutes = ev.minutes.filter(|m| *m > 0);

        struct ExistingRow {
            text_md: String,
            minutes: Option<i64>,
            field_clocks: String,
            deleted_at: Option<String>,
            updated_at: String,
        }

        let existing: Option<ExistingRow> = tx
            .query_row(
                "SELECT text_md, minutes, field_clocks, deleted_at, updated_at FROM blocks WHERE id = ?1",
                params![block_id],
                |r| {
                    Ok(ExistingRow {
                        text_md: r.get(0)?,
                        minutes: r.get(1)?,
                        field_clocks: r.get(2)?,
                        deleted_at: r.get(3)?,
                        updated_at: r.get(4)?,
                    })
                },
            )
            .optional()?;

        match existing {
            None => {
                let last_key = last_sort_key(&tx, &week_id, day_key)?;
                let sort_key = sort_key_between(last_key.as_deref(), None);
                let hlc = next_hlc();
                let clocks = merge_field_clocks(
                    "{}",
                    &[
                        ("day_key", &hlc),
                        ("kind", &hlc),
                        ("text_md", &hlc),
                        ("minutes", &hlc),
                        ("sort_key", &hlc),
                    ],
                );
                tx.execute(
                    "INSERT INTO blocks
                        (id, week_id, day_key, kind, text_md, done, minutes, carries, goal_id, sort_key, updated_at, field_clocks, deleted_at)
                     VALUES (?1, ?2, ?3, 'event', ?4, 0, ?5, 0, NULL, ?6, ?7, ?8, NULL)",
                    params![
                        block_id,
                        week_id,
                        day_key.as_str(),
                        formatted_text,
                        minutes,
                        sort_key,
                        hlc,
                        clocks
                    ],
                )?;
                upsert_fts(&tx, &block_id, &formatted_text)?;
                summary.added += 1;
            }
            Some(row) => {
                let mut clocks_map = parse_clocks(&row.field_clocks);
                if row.deleted_at.is_some() {
                    if clocks_map.contains_key("user_deleted") {
                        summary.skipped += 1;
                        continue;
                    }
                    // Restore sync-removed tombstone when the occurrence returns.
                    let hlc = next_hlc_after(Some(&row.updated_at));
                    clocks_map.remove("sync_removed");
                    clocks_map.insert("deleted_at".into(), hlc.clone());
                    let next_text = if clocks_map.contains_key("user_edited_text") {
                        row.text_md.clone()
                    } else {
                        clocks_map.insert("text_md".into(), hlc.clone());
                        formatted_text
                    };
                    let next_mins = if clocks_map.contains_key("user_edited_minutes") {
                        row.minutes
                    } else {
                        clocks_map.insert("minutes".into(), hlc.clone());
                        minutes
                    };
                    let clocks_json =
                        serde_json::to_string(&clocks_map).unwrap_or_else(|_| "{}".into());
                    tx.execute(
                        "UPDATE blocks
                         SET deleted_at = NULL, text_md = ?1, minutes = ?2, updated_at = ?3, field_clocks = ?4
                         WHERE id = ?5",
                        params![next_text, next_mins, hlc, clocks_json, block_id],
                    )?;
                    upsert_fts(&tx, &block_id, &next_text)?;
                    summary.restored += 1;
                    continue;
                }

                let text_locked = clocks_map.contains_key("user_edited_text");
                let mins_locked = clocks_map.contains_key("user_edited_minutes");
                let next_text = if text_locked {
                    row.text_md.clone()
                } else {
                    formatted_text
                };
                let next_mins = if mins_locked { row.minutes } else { minutes };

                if next_text != row.text_md || next_mins != row.minutes {
                    let hlc = next_hlc_after(Some(&row.updated_at));
                    if next_text != row.text_md {
                        clocks_map.insert("text_md".into(), hlc.clone());
                    }
                    if next_mins != row.minutes {
                        clocks_map.insert("minutes".into(), hlc.clone());
                    }
                    let clocks_json =
                        serde_json::to_string(&clocks_map).unwrap_or_else(|_| "{}".into());
                    tx.execute(
                        "UPDATE blocks SET text_md = ?1, minutes = ?2, updated_at = ?3, field_clocks = ?4 WHERE id = ?5",
                        params![next_text, next_mins, hlc, clocks_json, block_id],
                    )?;
                    upsert_fts(&tx, &block_id, &next_text)?;
                    summary.updated += 1;
                } else {
                    summary.skipped += 1;
                }
            }
        }
    }

    if let Some(prefix) = reconcile_source_prefix {
        let like_pattern = format!("{prefix}-%");
        struct ActiveEventRow {
            id: String,
            done: i64,
            field_clocks: String,
            updated_at: String,
        }
        let active_rows: Vec<ActiveEventRow> = {
            let mut stmt = tx.prepare(
                "SELECT id, done, field_clocks, updated_at FROM blocks
                 WHERE week_id = ?1 AND kind = 'event' AND deleted_at IS NULL AND id LIKE ?2",
            )?;
            let mapped = stmt.query_map(params![week_id, like_pattern], |r| {
                Ok(ActiveEventRow {
                    id: r.get(0)?,
                    done: r.get(1)?,
                    field_clocks: r.get(2)?,
                    updated_at: r.get(3)?,
                })
            })?;
            mapped.collect::<Result<_, _>>()?
        };

        for row in active_rows {
            if seen_ids.contains(&row.id) || row.done != 0 {
                continue;
            }
            let clocks_map = parse_clocks(&row.field_clocks);
            if clocks_map.contains_key("user_edited_text")
                || clocks_map.contains_key("user_edited_minutes")
            {
                continue;
            }
            let hlc = next_hlc_after(Some(&row.updated_at));
            let clocks = merge_field_clocks(
                &row.field_clocks,
                &[("deleted_at", &hlc), ("sync_removed", &hlc)],
            );
            tx.execute(
                "UPDATE blocks SET deleted_at = ?1, updated_at = ?1, field_clocks = ?2 WHERE id = ?3",
                params![hlc, clocks, row.id],
            )?;
            remove_fts(&tx, &row.id)?;
            summary.removed_stale += 1;
        }
    }

    tx.commit()?;
    Ok(summary)
}

/// ISO-8601 week label helper (`2026-W50`) shared by export and callers.
pub fn iso_week_label(week_start: &str) -> Result<String, CoreError> {
    let d = parse_iso_date(week_start)?;
    let iso = d.iso_week();
    Ok(format!("{}-W{:02}", iso.year(), iso.week()))
}
