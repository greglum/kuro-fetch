use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

use crate::model::{CoreError, DayKey};
use crate::ops::{last_sort_key, merge_field_clocks, upsert_fts};
use crate::undo::{capture_block_snapshot, record_block_batch_tx, snapshot_as_deleted};
use crate::week_math::{new_id, next_hlc, normalize_week_start, sort_key_between};

const DEFAULT_PREP_MINUTES: i64 = 15;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrepMeetingItem {
    pub event_block_id: String,
    pub event_title: String,
    pub day_key: DayKey,
    pub suggested_prep_day: DayKey,
    pub suggested_text: String,
    pub suggested_minutes: i64,
    pub already_has_prep: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrepMeetingsPlan {
    pub week_start: String,
    pub items: Vec<PrepMeetingItem>,
    pub created_block_ids: Vec<String>,
    pub applied: bool,
}

pub fn suggested_prep_day(day: DayKey) -> DayKey {
    match day {
        DayKey::Mon => DayKey::Mon,
        DayKey::Tue => DayKey::Mon,
        DayKey::Wed => DayKey::Tue,
        DayKey::Thu => DayKey::Wed,
        DayKey::Fri => DayKey::Thu,
        DayKey::Weekend => DayKey::Fri,
        DayKey::Notes => DayKey::Notes,
    }
}

pub fn strip_event_time_prefix(text_md: &str) -> &str {
    let trimmed = text_md.trim();
    if let Some(rest) = trimmed.strip_prefix("**")
        && let Some((badge, title)) = rest.split_once("** ")
    {
        let inner = badge.trim();
        let looks_like_time = inner.eq_ignore_ascii_case("all day")
            || inner.eq_ignore_ascii_case("all-day")
            || (inner.bytes().any(|b| b.is_ascii_digit())
                && (inner.contains(':')
                    || inner.to_ascii_lowercase().ends_with("am")
                    || inner.to_ascii_lowercase().ends_with("pm")));
        if looks_like_time && !title.trim().is_empty() {
            return title.trim();
        }
    }
    trimmed
}

/// Preview or create `Prep: <meeting>` todo blocks for meetings in `week_start`.
/// Preview (`apply == false`) is read-only and creates no week or block rows.
pub fn prep_meetings(
    conn: &mut Connection,
    week_start: &str,
    event_block_ids: Option<&[String]>,
    apply: bool,
    actor: &str,
) -> Result<PrepMeetingsPlan, CoreError> {
    let normalized = normalize_week_start(week_start)?;
    let week_id: Option<String> = conn
        .query_row(
            "SELECT id FROM weeks WHERE start_date = ?1 AND id != ?2 AND deleted_at IS NULL",
            params![normalized, crate::review::ICEBOX_WEEK_ID],
            |r| r.get(0),
        )
        .optional()?;
    let Some(week_id) = week_id else {
        return Ok(PrepMeetingsPlan {
            week_start: normalized,
            items: Vec::new(),
            created_block_ids: Vec::new(),
            applied: apply,
        });
    };

    struct EventRow {
        id: String,
        day_key: DayKey,
        text_md: String,
    }

    let events: Vec<EventRow> = {
        let mut stmt = conn.prepare(
            "SELECT id, day_key, text_md
             FROM blocks
             WHERE week_id = ?1
               AND kind = 'event'
               AND deleted_at IS NULL
               AND day_key IN ('mon','tue','wed','thu','fri','weekend')
             ORDER BY
               CASE day_key
                 WHEN 'mon' THEN 1 WHEN 'tue' THEN 2 WHEN 'wed' THEN 3
                 WHEN 'thu' THEN 4 WHEN 'fri' THEN 5 ELSE 6
               END,
               sort_key ASC",
        )?;
        let rows = stmt.query_map(params![week_id], |r| {
            let day_str: String = r.get(1)?;
            Ok((r.get::<_, String>(0)?, day_str, r.get::<_, String>(2)?))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (id, day_str, text_md) = row?;
            out.push(EventRow {
                id,
                day_key: DayKey::parse(&day_str)?,
                text_md,
            });
        }
        out
    };

    let existing_prep: HashSet<String> = {
        let mut stmt = conn.prepare(
            "SELECT prep_for FROM blocks WHERE prep_for IS NOT NULL AND deleted_at IS NULL",
        )?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        rows.collect::<Result<_, _>>()?
    };

    let items: Vec<PrepMeetingItem> = events
        .into_iter()
        .map(|ev| {
            let clean_title = strip_event_time_prefix(&ev.text_md).to_string();
            let prep_day = suggested_prep_day(ev.day_key);
            PrepMeetingItem {
                already_has_prep: existing_prep.contains(&ev.id),
                suggested_text: format!("Prep: {clean_title}"),
                event_block_id: ev.id,
                event_title: clean_title,
                day_key: ev.day_key,
                suggested_prep_day: prep_day,
                suggested_minutes: DEFAULT_PREP_MINUTES,
            }
        })
        .collect();

    if !apply {
        return Ok(PrepMeetingsPlan {
            week_start: normalized,
            items,
            created_block_ids: Vec::new(),
            applied: false,
        });
    }

    let filter: Option<HashSet<&str>> =
        event_block_ids.map(|ids| ids.iter().map(String::as_str).collect());
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;

    // Re-read existing active prep_for links inside the write tx to stay race-safe.
    let active_prep: HashSet<String> = {
        let mut stmt = tx.prepare(
            "SELECT prep_for FROM blocks WHERE prep_for IS NOT NULL AND deleted_at IS NULL",
        )?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        rows.collect::<Result<_, _>>()?
    };

    let mut before_snaps = Vec::new();
    let mut after_snaps = Vec::new();
    let mut created_block_ids = Vec::new();

    for item in &items {
        if let Some(ref allowed) = filter
            && !allowed.contains(item.event_block_id.as_str())
        {
            continue;
        }
        if item.already_has_prep || active_prep.contains(&item.event_block_id) {
            continue;
        }
        let prep_id = new_id();
        let last_key = last_sort_key(&tx, &week_id, item.suggested_prep_day)?;
        let sort_key = sort_key_between(last_key.as_deref(), None);
        let hlc = next_hlc();
        let clocks = merge_field_clocks(
            "{}",
            &[
                ("day_key", &hlc),
                ("kind", &hlc),
                ("text_md", &hlc),
                ("done", &hlc),
                ("minutes", &hlc),
                ("sort_key", &hlc),
            ],
        );
        tx.execute(
            "INSERT INTO blocks
                (id, week_id, day_key, kind, text_md, done, minutes, carries, goal_id, sort_key, updated_at, field_clocks, deleted_at, prep_for)
             VALUES (?1, ?2, ?3, 'todo', ?4, 0, ?5, 0, NULL, ?6, ?7, ?8, NULL, ?9)",
            params![
                prep_id,
                week_id,
                item.suggested_prep_day.as_str(),
                item.suggested_text,
                item.suggested_minutes,
                sort_key,
                hlc,
                clocks,
                item.event_block_id,
            ],
        )?;
        upsert_fts(&tx, &prep_id, &item.suggested_text)?;
        let snap = capture_block_snapshot(&tx, &prep_id)?;
        before_snaps.push(snapshot_as_deleted(&snap));
        after_snaps.push(snap);
        created_block_ids.push(prep_id);
    }

    if !after_snaps.is_empty() {
        record_block_batch_tx(&tx, "Add meeting prep", &before_snaps, &after_snaps, actor)?;
    }
    tx.commit()?;

    Ok(PrepMeetingsPlan {
        week_start: normalized,
        items,
        created_block_ids,
        applied: true,
    })
}

impl crate::Store {
    pub fn prep_meetings(
        &mut self,
        week_start: &str,
        event_block_ids: Option<&[String]>,
        apply: bool,
    ) -> Result<PrepMeetingsPlan, CoreError> {
        prep_meetings(
            &mut self.conn,
            week_start,
            event_block_ids,
            apply,
            &self.actor,
        )
    }
}
