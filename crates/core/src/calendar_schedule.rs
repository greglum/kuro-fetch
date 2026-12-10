use chrono::{NaiveTime, Timelike, Weekday};
use rusqlite::{OptionalExtension, Transaction, params};
use std::collections::BTreeMap;

use crate::model::{Block, BlockKind, CoreError, DayKey};
use crate::ops::merge_field_clocks;
use crate::week_math::next_hlc_after;

const ALL_DAY_PREFIX: &str = "All day · ";
const SATURDAY_PREFIX: &str = "Sat · ";
const SUNDAY_PREFIX: &str = "Sun · ";

pub(super) fn read_ek_aliases(tx: &Transaction<'_>) -> Result<BTreeMap<String, String>, CoreError> {
    let mut stmt = tx.prepare(
        "SELECT substr(clock.key, length('ek-identity:') + 1), blocks.id
         FROM blocks, json_each(blocks.field_clocks) AS clock
         WHERE blocks.id LIKE 'ek-%' AND clock.key GLOB 'ek-identity:ek-*'",
    )?;
    Ok(stmt
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<Result<_, _>>()?)
}

pub(super) fn match_ek_alias(
    tx: &Transaction<'_>,
    aliases: &mut BTreeMap<String, String>,
    stable_id: &str,
    legacy_id: &str,
) -> Result<String, CoreError> {
    if let Some(id) = aliases.get(stable_id) {
        return Ok(id.clone());
    }
    let found: Option<(String, String, String)> = tx
        .query_row(
            "SELECT id, field_clocks, updated_at FROM blocks WHERE id IN (?1, ?2)
             ORDER BY id = ?1 DESC LIMIT 1",
            params![stable_id, legacy_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    let Some((id, clocks, hlc)) = found else {
        return Ok(stable_id.to_owned());
    };
    if id == legacy_id {
        // Keep the old block ID so links, edits, and tombstones stay attached.
        let field = format!("ek-identity:{stable_id}");
        let clocks = merge_field_clocks(&clocks, &[(&field, &hlc)]);
        tx.execute(
            "UPDATE blocks SET field_clocks = ?1 WHERE id = ?2",
            params![clocks, id],
        )?;
        aliases.insert(stable_id.to_owned(), id.clone());
    }
    Ok(id)
}

pub(super) fn all_day_text(title: &str) -> String {
    format!("{ALL_DAY_PREFIX}{title}")
}

pub(super) fn day_label(weekday: Weekday, title: &str) -> String {
    match weekday {
        Weekday::Sat => format!("{SATURDAY_PREFIX}{title}"),
        Weekday::Sun => format!("{SUNDAY_PREFIX}{title}"),
        _ => title.to_owned(),
    }
}

fn start_minute(label: &str) -> Option<i64> {
    if label.len() != 5 {
        return None;
    }
    let time = NaiveTime::parse_from_str(label, "%H:%M").ok()?;
    Some(i64::from(time.num_seconds_from_midnight() / 60))
}

fn schedule_time(text: &str, weekend: bool) -> (u8, Option<i64>) {
    let (start, title) = if let Some(title) = text.strip_prefix(ALL_DAY_PREFIX) {
        (None, title)
    } else if let Some((time, title)) = text.strip_prefix("**").and_then(|s| s.split_once("** ")) {
        (start_minute(time), title)
    } else {
        (None, text)
    };
    match weekend {
        true if title.starts_with(SATURDAY_PREFIX) => (0, start),
        true if title.starts_with(SUNDAY_PREFIX) => (1, start),
        true => (2, None),
        false => (0, start),
    }
}

pub(crate) fn planned_minutes(day: DayKey, blocks: &[Block]) -> i64 {
    let mut untimed_minutes = 0_i64;
    let mut intervals = Vec::new();
    for block in blocks {
        let duration = block.minutes.unwrap_or(0).max(0);
        if block.kind == BlockKind::Event {
            if block.text_md.starts_with(ALL_DAY_PREFIX) {
                continue;
            }
            let (calendar_day, start) = schedule_time(&block.text_md, day == DayKey::Weekend);
            if duration > 0
                && let Some(start) = start
            {
                intervals.push((calendar_day, start, duration));
                continue;
            }
        }
        untimed_minutes = untimed_minutes.saturating_add(duration);
    }

    intervals.sort_unstable();
    let mut covered_until = 0_i128;
    let mut current_day = 0;
    for (calendar_day, start, duration) in intervals {
        if calendar_day != current_day {
            current_day = calendar_day;
            covered_until = 0;
        }
        let start = i128::from(start);
        let end = start + i128::from(duration);
        let uncovered = (end - start.max(covered_until)).max(0) as i64;
        untimed_minutes = untimed_minutes.saturating_add(uncovered);
        covered_until = covered_until.max(end);
    }
    untimed_minutes
}

pub(super) fn order_imported_events(tx: &Transaction<'_>, week_id: &str) -> Result<i64, CoreError> {
    struct Event {
        id: String,
        text: String,
        updated_at: String,
        clocks: BTreeMap<String, String>,
    }

    let mut select = tx.prepare(
        "SELECT id, day_key, sort_key, text_md, updated_at, field_clocks
         FROM blocks WHERE week_id = ?1 AND kind = 'event' AND deleted_at IS NULL
           AND (id LIKE 'ek-%' OR id LIKE 'ics-%')
         ORDER BY sort_key",
    )?;
    let mut days: BTreeMap<String, Vec<(String, Event)>> = BTreeMap::new();
    let mut rows = select.query([week_id])?;
    while let Some(row) = rows.next()? {
        let clocks = super::parse_clocks(&row.get::<_, String>(5)?);
        // A user move advances sort_key without advancing the calendar order clock.
        let calendar_order = clocks
            .get("calendar_order")
            .or_else(|| clocks.get("event_day"))
            .or_else(|| clocks.get("kind"));
        if clocks.contains_key("user_moved_day") || clocks.get("sort_key") != calendar_order {
            continue;
        }
        days.entry(row.get(1)?).or_default().push((
            row.get(2)?,
            Event {
                id: row.get(0)?,
                text: row.get(3)?,
                updated_at: row.get(4)?,
                clocks,
            },
        ));
    }
    drop(rows);

    let mut reordered = 0;
    for (day, events) in days {
        let (keys, mut events): (Vec<_>, Vec<_>) = events.into_iter().unzip();
        let current_ids: Vec<_> = events.iter().map(|event| event.id.clone()).collect();
        events.sort_by_key(|event| {
            let (calendar_day, start) = schedule_time(&event.text, day == DayKey::Weekend.as_str());
            (
                calendar_day,
                !event.text.starts_with(ALL_DAY_PREFIX),
                start.unwrap_or(i64::MAX),
            )
        });
        for ((key, original_id), mut event) in keys.into_iter().zip(current_ids).zip(events) {
            if original_id == event.id {
                continue;
            }
            let hlc = next_hlc_after(Some(&event.updated_at));
            event.clocks.insert("sort_key".into(), hlc.clone());
            event.clocks.insert("calendar_order".into(), hlc.clone());
            let clocks = serde_json::to_string(&event.clocks).unwrap_or_else(|_| "{}".into());
            tx.execute(
                "UPDATE blocks SET sort_key = ?1, updated_at = ?2, field_clocks = ?3 WHERE id = ?4",
                params![key, hlc, clocks, event.id],
            )?;
            reordered += 1;
        }
    }
    Ok(reordered)
}

#[cfg(test)]
mod tests {
    use crate::Store;
    use crate::model::{CalendarEventInput, DayKey};

    const WEEK: &str = "2026-12-07";

    fn event(id: &str, title: &str, time: Option<&str>, minutes: i64) -> CalendarEventInput {
        CalendarEventInput {
            source_prefix: "ek".into(),
            event_id: id.into(),
            occurrence_start: String::new(),
            local_date: WEEK.into(),
            start_time_label: time.map(str::to_owned),
            title: title.into(),
            minutes: Some(minutes),
            all_day: time.is_none(),
            busy: time.is_some(),
            cancelled: false,
            declined: false,
        }
    }

    #[test]
    fn imports_schedule_in_time_order_and_counts_overlapping_minutes_once() {
        let mut store = Store::open_in_memory().unwrap();
        let review = event("review", "Project review", Some("13:00"), 60);
        store
            .import_calendar_events(WEEK, std::slice::from_ref(&review), Some("ek"))
            .unwrap();
        let mut saturday = event("sat-1", "Saturday meeting", Some("13:00"), 60);
        saturday.local_date = "2026-12-12".into();
        let mut second_saturday = event("sat-2", "Saturday follow-up", Some("13:30"), 60);
        second_saturday.local_date = saturday.local_date.clone();
        let mut sunday = event("sun-1", "Sunday meeting", Some("13:00"), 60);
        sunday.local_date = "2026-12-13".into();
        let summary = store
            .import_calendar_events(
                WEEK,
                &[
                    review,
                    event("holiday", "Office holiday", None, 1440),
                    event("lunch", "Lunch with Client", Some("12:30"), 60),
                    event("hold", "Lunch", Some("11:30"), 60),
                    sunday,
                    second_saturday,
                    saturday,
                ],
                Some("ek"),
            )
            .unwrap();
        assert_eq!((summary.added, summary.skipped), (5, 2));

        let week = store.get_week(WEEK).unwrap();
        let monday = week
            .days
            .iter()
            .find(|day| day.day_key == DayKey::Mon)
            .unwrap();
        let labels: Vec<_> = monday
            .blocks
            .iter()
            .map(|block| block.text_md.as_str())
            .collect();
        assert_eq!(
            labels,
            [
                "All day · Office holiday",
                "**12:30** Lunch with Client",
                "**13:00** Project review"
            ]
        );
        assert_eq!(monday.planned_minutes, 90);
        assert_eq!(monday.blocks[0].minutes, None);
        assert_eq!(monday.blocks[1].minutes, Some(60));
        assert_eq!(monday.blocks[2].minutes, Some(60));
        let weekend = week
            .days
            .iter()
            .find(|day| day.day_key == DayKey::Weekend)
            .unwrap();
        assert_eq!(weekend.planned_minutes, 150);
        assert_eq!(weekend.blocks[2].text_md, "**13:00** Sun · Sunday meeting");
    }

    #[test]
    fn upgrading_a_legacy_event_preserves_its_deletion_after_rescheduling() {
        let mut store = Store::open_in_memory().unwrap();
        let mut meeting = event("legacy", "Project review", Some("13:00"), 60);
        meeting.occurrence_start = "2026-12-07T13:00".into();
        store
            .import_calendar_events(WEEK, std::slice::from_ref(&meeting), Some("ek"))
            .unwrap();
        let week = store.get_week(WEEK).unwrap();
        let block = week.days.iter().flat_map(|day| &day.blocks).next().unwrap();
        store.delete_block(&block.id).unwrap();

        meeting.occurrence_start.clear();
        let first = store
            .import_calendar_events(WEEK, std::slice::from_ref(&meeting), Some("ek"))
            .unwrap();
        assert_eq!((first.added, first.skipped), (0, 1));

        meeting.local_date = "2026-12-14".into();
        meeting.start_time_label = Some("10:00".into());
        let moved = store
            .import_calendar_events("2026-12-14", &[meeting], Some("ek"))
            .unwrap();
        assert_eq!((moved.added, moved.restored, moved.skipped), (0, 0, 1));
    }
}
