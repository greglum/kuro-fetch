use kuro_fetch_core::{
    AddBlockInput, BlockKind, CalendarEventInput, DayKey, Store, normalize_week_start,
};
use rusqlite::{Connection, TransactionBehavior};
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::mpsc;
use std::time::Duration;
use tempfile::tempdir;

#[test]
fn rollover_is_idempotent_drops_done_and_increments_carries() {
    let mut store = Store::open_in_memory().expect("open");
    let open_item = store
        .add_block(AddBlockInput {
            week_start: "2026-11-30".into(),
            day_key: DayKey::Tue,
            kind: BlockKind::Todo,
            text_md: "Ship SQLite core 2h".into(),
            minutes: None,
            goal_id: None,
        })
        .expect("add open");
    assert_eq!(open_item.minutes, Some(120));
    assert_eq!(open_item.text_md, "Ship SQLite core");

    let done_item = store
        .add_block(AddBlockInput {
            week_start: "2026-11-30".into(),
            day_key: DayKey::Wed,
            kind: BlockKind::Todo,
            text_md: "Finished item".into(),
            minutes: Some(30),
            goal_id: None,
        })
        .expect("add done");
    store.toggle_todo(&done_item.id).expect("toggle done");

    let first = store.trigger_rollover("2026-12-07").expect("rollover 1");
    assert_eq!(first.carried_count, 1);
    assert_eq!(first.skipped_existing, 0);

    let second = store.trigger_rollover("2026-12-07").expect("rollover 2");
    assert_eq!(second.carried_count, 0);
    assert_eq!(second.skipped_existing, 1);

    let next_week = store.get_week("2026-12-07").expect("next week");
    let notes = next_week
        .days
        .iter()
        .find(|d| d.day_key == DayKey::Notes)
        .expect("notes bucket");
    assert_eq!(notes.blocks.len(), 1);
    assert_eq!(notes.blocks[0].text_md, "Ship SQLite core");
    assert_eq!(notes.blocks[0].carries, 1);
}

#[test]
fn tombstoned_blocks_stay_out_of_reads_and_fts_search() {
    let mut store = Store::open_in_memory().expect("open");
    let b = store
        .add_block(AddBlockInput {
            week_start: "2026-12-07".into(),
            day_key: DayKey::Mon,
            kind: BlockKind::Todo,
            text_md: "Review **architecture** doc".into(),
            minutes: Some(45),
            goal_id: None,
        })
        .expect("add");
    assert_eq!(
        store
            .search_blocks("architecture", 10)
            .expect("search")
            .len(),
        1
    );

    store.delete_block(&b.id).expect("delete");
    assert!(
        store
            .search_blocks("architecture", 10)
            .expect("search")
            .is_empty()
    );
    let week = store.get_week("2026-12-07").expect("week");
    assert_eq!(week.total_open, 0);
}

#[test]
fn persistent_connection_observes_external_writer_via_data_version_and_field_scoped_writes() {
    let dir = tempdir().expect("tempdir");
    let db_path = dir.path().join("kuro-fetch.db");

    let mut desktop = Store::open(&db_path).expect("desktop open");
    let mut mcp = Store::open(&db_path).expect("mcp open");

    let block = desktop
        .add_block(AddBlockInput {
            week_start: "2026-12-07".into(),
            day_key: DayKey::Mon,
            kind: BlockKind::Todo,
            text_md: "Draft Phase 1 spec".into(),
            minutes: Some(60),
            goal_id: None,
        })
        .expect("desktop add");

    let v_before = desktop.data_version().expect("v before");
    mcp.update_block_text(&block.id, "Finalize Phase 1 spec")
        .expect("mcp text update");
    let v_after = desktop.data_version().expect("v after");
    assert!(
        v_after > v_before,
        "PRAGMA data_version must advance on external commit"
    );

    let inspect = Connection::open(&db_path).expect("inspect open");
    let mode: String = inspect
        .query_row("PRAGMA journal_mode", [], |r| r.get(0))
        .expect("journal_mode");
    assert_eq!(mode.to_ascii_lowercase(), "wal");

    let before_clocks_raw: String = inspect
        .query_row(
            "SELECT field_clocks FROM blocks WHERE id = ?1",
            [block.id.as_str()],
            |r| r.get(0),
        )
        .expect("before field_clocks");
    let before_clocks: BTreeMap<String, Value> =
        serde_json::from_str(&before_clocks_raw).expect("parse before field_clocks");
    drop(inspect);

    // Hold an Immediate write lock briefly in another connection to verify Store::open rides out contention under its configured busy_timeout.
    let (locked_tx, locked_rx) = mpsc::sync_channel(0);
    let contender_path = db_path.clone();
    let contender = std::thread::spawn(move || {
        let mut conn = Connection::open(&contender_path).expect("contender open");
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .expect("contender immediate lock");
        locked_tx.send(()).expect("signal locked");
        std::thread::sleep(Duration::from_millis(60));
        tx.commit().expect("contender commit");
    });
    locked_rx.recv().expect("wait locked");

    let toggled = desktop.toggle_todo(&block.id).expect("desktop toggle");
    contender.join().expect("contender join");

    assert!(toggled.done);
    assert_eq!(toggled.text_md, "Finalize Phase 1 spec");
    assert_eq!(toggled.minutes, Some(60));

    let inspect_after = Connection::open(&db_path).expect("inspect after");
    let (db_minutes, after_clocks_raw): (Option<i64>, String) = inspect_after
        .query_row(
            "SELECT minutes, field_clocks FROM blocks WHERE id = ?1",
            [block.id.as_str()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .expect("after field_clocks");
    assert_eq!(db_minutes, Some(60));
    let after_clocks: BTreeMap<String, Value> =
        serde_json::from_str(&after_clocks_raw).expect("parse after field_clocks");
    assert_eq!(
        after_clocks.get("done").and_then(Value::as_str),
        Some(toggled.updated_at.as_str())
    );
    assert_ne!(after_clocks.get("done"), before_clocks.get("done"));
    for key in [
        "day_key",
        "kind",
        "text_md",
        "minutes",
        "goal_id",
        "sort_key",
        "user_edited_text",
    ] {
        assert_eq!(
            after_clocks.get(key),
            before_clocks.get(key),
            "field_clocks[{key}] must stay unchanged on toggle_todo"
        );
    }
}

#[test]
fn edits_and_undo_stamp_after_a_newer_clock_from_another_process() {
    let dir = tempdir().expect("tempdir");
    let path = dir.path().join("hlc.db");
    let mut store = Store::open(&path).expect("open");
    let block = store
        .add_block(AddBlockInput {
            week_start: "2026-12-07".into(),
            day_key: DayKey::Mon,
            kind: BlockKind::Todo,
            text_md: "Clock skew".into(),
            minutes: None,
            goal_id: None,
        })
        .expect("add");
    // Another process with a fast clock wrote this stamp.
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute(
            "UPDATE blocks SET updated_at = '9999999999998-9999' WHERE id = ?1",
            [&block.id],
        )
        .unwrap();
    let toggled = store.toggle_todo(&block.id).expect("toggle");
    assert_eq!(toggled.updated_at, "9999999999999-0000");
    store.undo_last().expect("undo");
    let week = store.get_week("2026-12-07").expect("week");
    assert_eq!(week.days[0].blocks[0].updated_at, "9999999999999-0001");
}

#[test]
fn dst_boundary_dates_normalize_to_correct_monday() {
    assert_eq!(normalize_week_start("2026-03-08").unwrap(), "2026-03-02");
    assert_eq!(normalize_week_start("2026-03-09").unwrap(), "2026-03-09");
    assert_eq!(normalize_week_start("2026-11-01").unwrap(), "2026-10-26");
    assert_eq!(normalize_week_start("2026-11-02").unwrap(), "2026-11-02");
}

#[test]
fn calendar_import_distinguishes_user_deletes_from_sync_removals_and_preserves_edits() {
    let mut store = Store::open_in_memory().expect("open");
    let standup = CalendarEventInput {
        source_prefix: "ek".into(),
        event_id: "evt-1".into(),
        occurrence_start: "2026-12-07T09:30".into(),
        local_date: "2026-12-07".into(),
        start_time_label: Some("09:30".into()),
        title: "Design sync".into(),
        minutes: Some(30),
        all_day: false,
        busy: true,
        cancelled: false,
        declined: false,
    };
    let lunch = CalendarEventInput {
        source_prefix: "ek".into(),
        event_id: "evt-lunch".into(),
        occurrence_start: "2026-12-07T12:00".into(),
        local_date: "2026-12-07".into(),
        start_time_label: Some("12:00".into()),
        title: "Lunch".into(),
        minutes: Some(60),
        all_day: false,
        busy: true,
        cancelled: false,
        declined: false,
    };
    let first = store
        .import_calendar_events("2026-12-07", &[standup.clone(), lunch], Some("ek"))
        .expect("import 1");
    assert_eq!(first.added, 1);
    assert_eq!(first.skipped, 1);

    let gone = store
        .import_calendar_events("2026-12-07", &[], Some("ek"))
        .expect("sync empty");
    assert_eq!(gone.removed_stale, 1);
    let back = store
        .import_calendar_events("2026-12-07", std::slice::from_ref(&standup), Some("ek"))
        .expect("sync restore");
    assert_eq!(back.restored, 1);

    let week = store.get_week("2026-12-07").expect("week");
    let id = week.days[0].blocks[0].id.clone();

    // Undo must not resurrect an event that a sync removed after the user's logged edit.
    let goal = store.create_goal("Focus", 210).expect("goal");
    store.set_block_goal(&id, Some(&goal.id)).expect("set goal");
    store
        .import_calendar_events("2026-12-07", &[], Some("ek"))
        .expect("sync removes event");
    let skipped = store.undo_last().expect_err("stale undo is skipped");
    assert!(skipped.to_string().contains("changed elsewhere"));
    let still_gone = store.get_week("2026-12-07").expect("week");
    assert!(still_gone.days[0].blocks.is_empty());
    store
        .import_calendar_events("2026-12-07", std::slice::from_ref(&standup), Some("ek"))
        .expect("sync restores event");
    store
        .update_block_text(&id, "**09:30** Design sync (bring deck)")
        .expect("user edit");
    let mut renamed = standup.clone();
    renamed.title = "Design sync updated".into();
    store
        .import_calendar_events("2026-12-07", &[renamed], Some("ek"))
        .expect("sync preserve");
    let after_edit = store.get_week("2026-12-07").expect("week");
    assert_eq!(
        after_edit.days[0].blocks[0].text_md,
        "**09:30** Design sync (bring deck)"
    );

    store.delete_block(&id).expect("user delete");
    let after_del = store
        .import_calendar_events("2026-12-07", &[standup], Some("ek"))
        .expect("sync after user delete");
    assert_eq!(after_del.restored, 0);
    assert_eq!(after_del.added, 0);
}

#[test]
fn ics_parser_and_obsidian_export_preserve_human_notes() {
    let mut store = Store::open_in_memory().expect("open");
    let ics = "\
BEGIN:VCALENDAR\r\n\
BEGIN:VEVENT\r\n\
UID:standup-weekly\r\n\
SUMMARY:Team Standup\r\n\
DTSTART:20261201T100000\r\n\
DTEND:20261201T103000\r\n\
RRULE:FREQ=WEEKLY;BYDAY=MO,WE\r\n\
END:VEVENT\r\n\
BEGIN:VEVENT\r\n\
UID:cancelled-1\r\n\
SUMMARY:Skip Me\r\n\
DTSTART:20261208T110000\r\n\
DTEND:20261208T113000\r\n\
STATUS:CANCELLED\r\n\
END:VEVENT\r\n\
BEGIN:VEVENT\r\n\
UID:ended-series\r\n\
SUMMARY:Old Sync\r\n\
DTSTART:20250106T090000\r\n\
RRULE:FREQ=WEEKLY;UNTIL=20251231T000000Z\r\n\
END:VEVENT\r\n\
BEGIN:VEVENT\r\n\
UID:colleague-declined\r\n\
SUMMARY:Design Review\r\n\
DTSTART:20261209T140000\r\n\
ATTENDEE;PARTSTAT=ACCEPTED:mailto:me@example.com\r\n\
ATTENDEE;PARTSTAT=DECLINED:mailto:them@example.com\r\n\
END:VEVENT\r\n\
BEGIN:VEVENT\r\n\
UID:alarm-declined\r\n\
SUMMARY:Planning Sync\r\n\
DTSTART:20261210T150000\r\n\
BEGIN:VALARM\r\n\
SUMMARY:Alarm text\r\n\
ATTENDEE;PARTSTAT=DECLINED:mailto:alarm@example.com\r\n\
END:VALARM\r\n\
END:VEVENT\r\n\
BEGIN:VEVENT\r\n\
UID:daily-three\r\n\
SUMMARY:Sprint Check\r\n\
DTSTART:20261206T080000\r\n\
RRULE:FREQ=DAILY;COUNT=3\r\n\
END:VEVENT\r\n\
BEGIN:VEVENT\r\n\
UID:weekday-daily\r\n\
SUMMARY:Weekday Huddle\r\n\
DTSTART:20261207T090000\r\n\
RRULE:FREQ=DAILY;BYDAY=MO,TU,WE,TH,FR\r\n\
END:VEVENT\r\n\
BEGIN:VEVENT\r\n\
UID:until-before-start\r\n\
SUMMARY:Never Happens\r\n\
DTSTART:20261207T180000\r\n\
RRULE:FREQ=DAILY;UNTIL=20261207T170000\r\n\
END:VEVENT\r\n\
BEGIN:VEVENT\r\n\
UID:ordinal-byday\r\n\
SUMMARY:Monday Sync\r\n\
DTSTART:20261202T100000\r\n\
RRULE:FREQ=WEEKLY;BYDAY=1MO\r\n\
END:VEVENT\r\n\
END:VCALENDAR\r\n";
    let imp = store.import_ics("2026-12-07", ics).expect("ics import");
    // Standup Mon+Wed, the partly declined review, two of the three daily checks, five weekday
    // huddles (no weekend), nothing after UNTIL, the 1MO rule on Monday only, and the sync whose
    // only declined attendee sits inside its VALARM.
    assert_eq!(imp.added, 12);
    assert_eq!(store.search_blocks("Planning Sync", 5).unwrap().len(), 1);
    assert!(store.search_blocks("Alarm text", 5).unwrap().is_empty());

    let dir = tempdir().expect("tempdir");
    let first = store
        .export_week_markdown("2026-12-07", dir.path())
        .expect("export 1");
    assert!(!first.preserved_notes);

    let mut content = std::fs::read_to_string(&first.path).expect("read");
    content.push_str("My hand-written reflection line.\n");
    std::fs::write(&first.path, content).expect("write");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let private = std::fs::Permissions::from_mode(0o600);
        std::fs::set_permissions(&first.path, private).expect("chmod");
    }

    let second = store
        .export_week_markdown("2026-12-07", dir.path())
        .expect("export 2");
    assert!(second.preserved_notes);
    let updated = std::fs::read_to_string(&second.path).expect("read 2");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&second.path)
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(
            mode & 0o777,
            0o600,
            "re-export must keep a private note private"
        );
    }
    assert!(updated.contains("My hand-written reflection line."));

    // Notes exported before the Weekmark -> Kuro Fetch rename keep their human prose too.
    let legacy = "# Old summary\n<!-- weekmark:summary:end -->\nKept reflection.\n";
    let (merged, preserved) =
        kuro_fetch_core::export::merge_review_markdown(legacy, "# New summary\n");
    assert!(preserved);
    assert!(merged.starts_with("# New summary"));
    assert!(merged.contains("Kept reflection.") && !merged.contains("Old summary"));
}

#[test]
fn v4_backfills_slice_links_for_v3_and_prerelease_v4_databases() {
    use kuro_fetch_core::{SaveWorkbackPlanInput, WorkbackTaskInput};
    use rusqlite::Connection;
    let dir = tempdir().unwrap();
    let path = dir.path().join("upgrade.db");
    let mut store = Store::open(&path).unwrap();
    let plan = store
        .save_workback_plan(SaveWorkbackPlanInput {
            id: None,
            name: "Legacy".into(),
            anchor_date: "2030-01-07".into(),
            mode: "forward".into(),
            holiday_dates: vec![],
            steps: vec![WorkbackTaskInput {
                id: "a".into(),
                name: "Legacy step".into(),
                estimate_hours: 2,
                depends_on: vec![],
            }],
            expected_updated_at: None,
        })
        .unwrap();
    let block = store
        .schedule_workback_plan(&plan.id)
        .unwrap()
        .created_block_ids[0]
        .clone();
    drop(store);

    let links = |conn: &Connection| -> Vec<(String, i64, bool)> {
        let mut stmt = conn
            .prepare(
                "SELECT sb.block_id, sb.slice_index, sb.schedule_hlc = s.updated_at
                 FROM workback_step_blocks sb JOIN workback_steps s ON s.id = sb.step_id",
            )
            .unwrap();
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)));
        rows.unwrap().collect::<Result<_, _>>().unwrap()
    };
    let downgrades = [
        // A v3 database has no slice table and no v4 row.
        "DROP TABLE workback_step_blocks; DELETE FROM schema_migrations WHERE version = 4;",
        // A pre-release v4 database has the table, and its rows, without `schedule_hlc`.
        "ALTER TABLE workback_step_blocks DROP COLUMN schedule_hlc;
         UPDATE schema_migrations SET checksum = 'v4-workback-step-blocks' WHERE version = 4;",
    ];
    // v3 rows are backfilled from the step clock; pre-release rows keep their unstamped pass.
    for (sql, stamped) in downgrades.into_iter().zip([true, false]) {
        Connection::open(&path).unwrap().execute_batch(sql).unwrap();
        let store = Store::open(&path).unwrap();
        let step = &store.list_workback_plans().unwrap()[0].steps[0];
        assert_eq!(step.linked_block_id.as_ref(), Some(&block));
        drop(store);
        let conn = Connection::open(&path).unwrap();
        assert_eq!(links(&conn), vec![(block.clone(), 0, stamped)]);
        let checksum: String = conn
            .query_row(
                "SELECT checksum FROM schema_migrations WHERE version = 4",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(checksum, "v4-workback-step-blocks-hlc");
    }
}
