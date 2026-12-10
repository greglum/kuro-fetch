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

fn validate_calendar_prefix(raw: &str) -> Result<&'static str, CoreError> {
    match raw.trim() {
        "ek" => Ok("ek"),
        "ics" => Ok("ics"),
        _ => Err(CoreError::Validation(
            "calendar prefix must be ek or ics".into(),
        )),
    }
}

fn event_block_id(
    source_prefix: &str,
    event_id: &str,
    occurrence_start: &str,
) -> Result<String, CoreError> {
    let prefix = validate_calendar_prefix(source_prefix)?;
    let hash = stable_id(&format!("{prefix}:{event_id}:{occurrence_start}"));
    Ok(format!("{prefix}-{}", hash.trim_start_matches("wm-")))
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
    let reconcile_prefix = reconcile_source_prefix
        .map(validate_calendar_prefix)
        .transpose()?;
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
        validate_calendar_prefix(&ev.source_prefix)?;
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

        let block_id = event_block_id(&ev.source_prefix, &ev.event_id, &ev.occurrence_start)?;
        seen_ids.insert(block_id.clone());
        let formatted_text = format_event_text(ev);
        let minutes = ev.minutes.filter(|m| *m > 0);

        struct ExistingRow {
            text_md: String,
            minutes: Option<i64>,
            field_clocks: String,
            deleted_at: Option<String>,
            updated_at: String,
            day_key: String,
            sort_key: String,
            event_day: Option<String>,
        }

        let existing: Option<ExistingRow> = tx
            .query_row(
                "SELECT text_md, minutes, field_clocks, deleted_at, updated_at, day_key, sort_key, event_day FROM blocks WHERE id = ?1",
                params![block_id],
                |r| {
                    Ok(ExistingRow {
                        text_md: r.get(0)?,
                        minutes: r.get(1)?,
                        field_clocks: r.get(2)?,
                        deleted_at: r.get(3)?,
                        updated_at: r.get(4)?,
                        day_key: r.get(5)?,
                        sort_key: r.get(6)?,
                        event_day: r.get(7)?,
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
                        (id, week_id, day_key, kind, text_md, done, minutes, carries, goal_id, sort_key, updated_at, field_clocks, deleted_at, event_day)
                     VALUES (?1, ?2, ?3, 'event', ?4, 0, ?5, 0, NULL, ?6, ?7, ?8, NULL, ?3)",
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
                let allow_day_move = !clocks_map.contains_key("user_moved_day")
                    && (row.event_day.is_none()
                        || row.event_day.as_deref() == Some(row.day_key.as_str()));
                if row.deleted_at.is_some() {
                    if clocks_map.contains_key("user_deleted") {
                        summary.skipped += 1;
                        continue;
                    }
                    // Restore sync-removed tombstone when the occurrence returns.
                    let hlc = next_hlc_after(Some(&row.updated_at));
                    clocks_map.remove("sync_removed");
                    clocks_map.insert("deleted_at".into(), hlc.clone());
                    let next_day = if allow_day_move && row.day_key != day_key.as_str() {
                        clocks_map.insert("day_key".into(), hlc.clone());
                        day_key.as_str().to_string()
                    } else {
                        row.day_key.clone()
                    };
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
                         SET deleted_at = NULL, day_key = ?1, event_day = ?2, text_md = ?3, minutes = ?4, updated_at = ?5, field_clocks = ?6
                         WHERE id = ?7",
                        params![next_day, day_key.as_str(), next_text, next_mins, hlc, clocks_json, block_id],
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
                let day_moved = allow_day_move && row.day_key != day_key.as_str();
                let next_day = if day_moved {
                    day_key.as_str().to_string()
                } else {
                    row.day_key.clone()
                };
                let visible_change =
                    day_moved || next_text != row.text_md || next_mins != row.minutes;
                let event_day_changed = row.event_day.as_deref() != Some(day_key.as_str());

                if visible_change || event_day_changed {
                    let hlc = next_hlc_after(Some(&row.updated_at));
                    let next_sort_key = if day_moved {
                        clocks_map.insert("day_key".into(), hlc.clone());
                        clocks_map.insert("sort_key".into(), hlc.clone());
                        let last = last_sort_key(&tx, &week_id, day_key)?;
                        sort_key_between(last.as_deref(), None)
                    } else {
                        row.sort_key.clone()
                    };
                    if next_text != row.text_md {
                        clocks_map.insert("text_md".into(), hlc.clone());
                    }
                    if next_mins != row.minutes {
                        clocks_map.insert("minutes".into(), hlc.clone());
                    }
                    let clocks_json =
                        serde_json::to_string(&clocks_map).unwrap_or_else(|_| "{}".into());
                    tx.execute(
                        "UPDATE blocks
                         SET day_key = ?1, sort_key = ?2, event_day = ?3, text_md = ?4, minutes = ?5, updated_at = ?6, field_clocks = ?7
                         WHERE id = ?8",
                        params![
                            next_day,
                            next_sort_key,
                            day_key.as_str(),
                            next_text,
                            next_mins,
                            hlc,
                            clocks_json,
                            block_id
                        ],
                    )?;
                    upsert_fts(&tx, &block_id, &next_text)?;
                    if visible_change {
                        summary.updated += 1;
                    } else {
                        summary.skipped += 1;
                    }
                } else {
                    summary.skipped += 1;
                }
            }
        }
    }

    if let Some(prefix) = reconcile_prefix {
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
                || clocks_map.contains_key("user_moved_day")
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

impl crate::Store {
    pub fn import_calendar_events(
        &mut self,
        week_start: &str,
        events: &[CalendarEventInput],
        reconcile_source_prefix: Option<&str>,
    ) -> Result<CalendarImportSummary, CoreError> {
        import_week_events(&mut self.conn, week_start, events, reconcile_source_prefix)
    }

    pub fn import_ics(
        &mut self,
        week_start: &str,
        ics_text: &str,
    ) -> Result<CalendarImportSummary, CoreError> {
        let events = crate::ics::parse_ics_for_week(ics_text, week_start)?;
        import_week_events(&mut self.conn, week_start, &events, None)
    }
}
