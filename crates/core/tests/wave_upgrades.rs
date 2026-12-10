use kuro_fetch_core::backup_restore::{list_backups, validate_sqlite_backup};
use kuro_fetch_core::{
    AddBlockInput, AddRoutineInput, BlockKind, BulkBlockAction, CalendarEventInput, CoreError,
    DayKey, ExternalImportItem, Store, UpdateRoutineInput,
};
use rusqlite::{Connection, TransactionBehavior};
use tempfile::tempdir;

const WEEK: &str = "2030-01-07";
const NEXT_WEEK: &str = "2030-01-14";

fn ev(
    id: &str,
    occ: &str,
    local_date: &str,
    title: &str,
    start: Option<&str>,
) -> CalendarEventInput {
    CalendarEventInput {
        source_prefix: "ek".into(),
        event_id: id.into(),
        occurrence_start: occ.into(),
        local_date: local_date.into(),
        start_time_label: start.map(str::to_string),
        title: title.into(),
        minutes: Some(45),
        all_day: false,
        busy: true,
        cancelled: false,
        declined: false,
    }
}

#[test]
fn v5_to_v6_migration_preserves_data_and_adds_new_columns() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("v5.db");
    {
        let mut store = Store::open(&path).unwrap();
        store
            .quick_capture("Existing note", WEEK, DayKey::Mon)
            .unwrap();
    }
    {
        let mut conn = Connection::open(&path).unwrap();
        kuro_fetch_core::schema::apply_pragmas(&conn).unwrap();
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .unwrap();
        tx.execute_batch(
            "ALTER TABLE blocks DROP COLUMN prep_for;
             ALTER TABLE blocks DROP COLUMN event_day;
             ALTER TABLE weeks DROP COLUMN reviewed;
             DELETE FROM schema_migrations WHERE version = 6;",
        )
        .unwrap();
        tx.commit().unwrap();
    }

    let mut reopened = Store::open(&path).unwrap();
    let week = reopened.get_week(WEEK).unwrap();
    assert!(!week.reviewed);
    assert_eq!(week.days[0].blocks[0].text_md, "Existing note");

    let conn = Connection::open(&path).unwrap();
    let ver: i64 = conn
        .query_row("SELECT MAX(version) FROM schema_migrations", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(ver, kuro_fetch_core::schema::CURRENT_SCHEMA_VERSION);
    assert!(reopened.mark_week_reviewed(WEEK, true).unwrap());
    assert!(reopened.get_week(WEEK).unwrap().reviewed);
}

#[test]
fn rollover_carries_weekend_and_notes_is_undoable_and_supports_start_next_week() {
    let mut store = Store::open_in_memory().unwrap();
    let fri_id = store
        .quick_capture("Alpha task", WEEK, DayKey::Fri)
        .unwrap()
        .id;
    store
        .quick_capture("Beta task", WEEK, DayKey::Weekend)
        .unwrap();
    store
        .quick_capture("Gamma task", WEEK, DayKey::Notes)
        .unwrap();
    let wknd_done = store
        .quick_capture("Delta done", WEEK, DayKey::Weekend)
        .unwrap();
    store.toggle_todo(&wknd_done.id).unwrap();
    store
        .add_block(AddBlockInput {
            week_start: WEEK.into(),
            day_key: DayKey::Weekend,
            kind: BlockKind::Event,
            text_md: "Weekend flight".into(),
            minutes: Some(60),
            goal_id: None,
        })
        .unwrap();
    store
        .add_routine(AddRoutineInput {
            text_md: "Weekly reset".into(),
            days: vec![DayKey::Weekend],
            minutes: Some(15),
            goal_id: None,
        })
        .unwrap();
    assert_eq!(store.seed_routines_for_week(WEEK).unwrap(), 1);
    let _ = fri_id;

    assert_eq!(store.count_unrolled_previous_todos(NEXT_WEEK).unwrap(), 3);
    let summary = store.trigger_rollover(NEXT_WEEK).unwrap();
    assert_eq!(summary.carried_count, 3);
    assert_eq!(store.count_unrolled_previous_todos(NEXT_WEEK).unwrap(), 0);

    let w2 = store.get_week(NEXT_WEEK).unwrap();
    let notes_titles: Vec<&str> = w2
        .days
        .iter()
        .find(|d| d.day_key == DayKey::Notes)
        .unwrap()
        .blocks
        .iter()
        .map(|b| b.text_md.as_str())
        .collect();
    assert_eq!(notes_titles, vec!["Alpha task", "Beta task", "Gamma task"]);

    assert_eq!(store.undo_last().unwrap().as_deref(), Some("Rollover week"));
    assert_eq!(store.count_unrolled_previous_todos(NEXT_WEEK).unwrap(), 3);

    let next_res = store.start_next_week(WEEK).unwrap();
    assert_eq!(next_res.to_week_start, NEXT_WEEK);
    assert_eq!(next_res.carried_count, 3);
}

#[test]
fn sqlite_and_json_restore_save_safety_backup_and_reject_bad_inputs() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("live.db");
    let backups = dir.path().join("backups");
    let mut store = Store::open(&db_path).unwrap();

    store
        .quick_capture("Live before backup", WEEK, DayKey::Mon)
        .unwrap();
    let ext = store
        .import_external_items(
            WEEK,
            "Pull ext",
            "connector:linear",
            &[
                ExternalImportItem {
                    connector_id: "mcp:linear".into(),
                    source_kind: "mcp".into(),
                    source_label: "ENG-1".into(),
                    external_id: "1".into(),
                    external_url: None,
                    text_md: "Keep linked".into(),
                    target_day: DayKey::Tue,
                    target_backlog: false,
                    minutes: Some(30),
                    due_date: None,
                    goal_id: None,
                    force_revive: false,
                },
                ExternalImportItem {
                    connector_id: "mcp:linear".into(),
                    source_kind: "mcp".into(),
                    source_label: "ENG-2".into(),
                    external_id: "2".into(),
                    external_url: None,
                    text_md: "Delete linked".into(),
                    target_day: DayKey::Tue,
                    target_backlog: false,
                    minutes: Some(30),
                    due_date: None,
                    goal_id: None,
                    force_revive: false,
                },
            ],
        )
        .unwrap();
    store.delete_block(&ext.created_block_ids[1]).unwrap();

    let rotating = store.create_rotating_backup(&backups, 7).unwrap();
    let snapshot_json = store.export_json_snapshot().unwrap();

    let extra = store
        .quick_capture("Ephemeral edit", WEEK, DayKey::Wed)
        .unwrap();
    let safety = store
        .restore_sqlite_backup(std::path::Path::new(&rotating.path), &backups)
        .unwrap();
    assert!(safety.path.contains("kuro-fetch-pre-restore-"));
    assert!(!list_backups(&backups).unwrap().is_empty());
    assert!(store.search_blocks("Ephemeral", 10).unwrap().is_empty());
    assert_eq!(
        store.search_blocks("Live before backup", 10).unwrap().len(),
        1
    );
    let _ = extra;

    store
        .quick_capture("Before json restore", WEEK, DayKey::Thu)
        .unwrap();
    store
        .restore_json_snapshot(&snapshot_json, Some(&backups))
        .unwrap();
    assert!(
        store
            .search_blocks("Before json restore", 10)
            .unwrap()
            .is_empty()
    );
    assert_eq!(store.list_external_links_for_week(WEEK).unwrap().len(), 1);

    assert!(store.restore_json_snapshot("{broken", None).is_err());
    let bad_db = dir.path().join("bad.db");
    std::fs::write(&bad_db, b"not sqlite").unwrap();
    assert!(validate_sqlite_backup(&bad_db).is_err());

    let sym = dir.path().join("sym.db");
    std::os::unix::fs::symlink(std::path::Path::new(&rotating.path), &sym).unwrap();
    assert!(matches!(
        store.restore_sqlite_backup(&sym, &backups),
        Err(CoreError::Validation(_))
    ));
}

#[test]
fn calendar_event_day_and_user_moved_day_protect_manual_moves() {
    let mut store = Store::open_in_memory().unwrap();
    let add = store
        .import_calendar_events(
            WEEK,
            &[ev("e1", "occ1", "2030-01-07", "Standup", Some("09:00"))],
            Some("ek"),
        )
        .unwrap();
    assert_eq!(add.added, 1);

    // Reschedule Mon -> Tue while unmoved: should follow calendar day automatically.
    let resched = store
        .import_calendar_events(
            WEEK,
            &[ev("e1", "occ1", "2030-01-08", "Standup", Some("09:00"))],
            Some("ek"),
        )
        .unwrap();
    assert_eq!(resched.updated, 1);
    let tue_block = &store.get_week(WEEK).unwrap().days[1].blocks[0];
    let block_id = tue_block.id.clone();

    // User drags event to Thu, then calendar reschedules to Wed and later disappears from feed.
    store.move_block(&block_id, DayKey::Thu, None).unwrap();
    store
        .import_calendar_events(
            WEEK,
            &[ev("e1", "occ1", "2030-01-09", "Standup", Some("09:00"))],
            Some("ek"),
        )
        .unwrap();
    let thu_blocks = &store.get_week(WEEK).unwrap().days[3].blocks;
    assert_eq!(thu_blocks.len(), 1);
    assert_eq!(thu_blocks[0].id, block_id);

    let empty_reconcile = store.import_calendar_events(WEEK, &[], Some("ek")).unwrap();
    assert_eq!(empty_reconcile.removed_stale, 0);
    assert_eq!(store.get_week(WEEK).unwrap().days[3].blocks.len(), 1);
}

#[test]
fn prep_meetings_preview_apply_and_undo() {
    let mut store = Store::open_in_memory().unwrap();
    let empty_preview = store.prep_meetings(NEXT_WEEK, None, false).unwrap();
    assert!(empty_preview.items.is_empty());
    // Preview must never create missing week rows.
    assert!(store.list_archived_weeks("2030-02-04").unwrap().is_empty());

    let wed_ev = store
        .add_block(AddBlockInput {
            week_start: WEEK.into(),
            day_key: DayKey::Wed,
            kind: BlockKind::Event,
            text_md: "**10:00** Architecture Review".into(),
            minutes: Some(60),
            goal_id: None,
        })
        .unwrap();
    store
        .add_block(AddBlockInput {
            week_start: WEEK.into(),
            day_key: DayKey::Mon,
            kind: BlockKind::Event,
            text_md: "All-Hands".into(),
            minutes: Some(30),
            goal_id: None,
        })
        .unwrap();

    let preview = store.prep_meetings(WEEK, None, false).unwrap();
    assert_eq!(preview.items.len(), 2);
    assert_eq!(preview.items[0].suggested_prep_day, DayKey::Mon);
    assert_eq!(preview.items[1].suggested_prep_day, DayKey::Tue);
    assert_eq!(preview.items[1].suggested_text, "Prep: Architecture Review");

    let applied = store
        .prep_meetings(WEEK, Some(std::slice::from_ref(&wed_ev.id)), true)
        .unwrap();
    assert_eq!(applied.created_block_ids.len(), 1);
    let after_preview = store.prep_meetings(WEEK, None, false).unwrap();
    assert!(after_preview.items[1].already_has_prep);
    assert!(!after_preview.items[0].already_has_prep);

    assert_eq!(
        store.undo_last().unwrap().as_deref(),
        Some("Add meeting prep")
    );
    assert!(!store.prep_meetings(WEEK, None, false).unwrap().items[1].already_has_prep);
    assert_eq!(
        store.redo_last().unwrap().as_deref(),
        Some("Add meeting prep")
    );
    assert!(store.prep_meetings(WEEK, None, false).unwrap().items[1].already_has_prep);
}

#[test]
fn bulk_update_blocks_is_atomic_and_single_undo() {
    let mut store = Store::open_in_memory().unwrap();
    let goal = store.create_goal("Core", 1).unwrap();
    let b1 = store.quick_capture("One", WEEK, DayKey::Mon).unwrap().id;
    let b2 = store.quick_capture("Two", WEEK, DayKey::Mon).unwrap().id;
    let ids = vec![b1.clone(), b2.clone(), "missing-id".into()];

    let g_res = store
        .bulk_update_blocks(
            &ids,
            BulkBlockAction::SetGoal {
                goal_id: Some(goal.id.clone()),
            },
        )
        .unwrap();
    assert_eq!((g_res.updated_count, g_res.skipped_count), (2, 1));
    assert_eq!(
        store.undo_last().unwrap().as_deref(),
        Some("Bulk assign goal")
    );
    assert_eq!(
        store.get_week(WEEK).unwrap().days[0].blocks[0].goal_id,
        None
    );

    store
        .bulk_update_blocks(
            &ids,
            BulkBlockAction::MoveToDay {
                day_key: DayKey::Fri,
            },
        )
        .unwrap();
    assert_eq!(store.get_week(WEEK).unwrap().days[4].blocks.len(), 2);
    store
        .bulk_update_blocks(
            &[b1.clone(), b2.clone()],
            BulkBlockAction::SetDone { done: true },
        )
        .unwrap();
    assert_eq!(store.get_week(WEEK).unwrap().total_done, 2);
    store
        .bulk_update_blocks(std::slice::from_ref(&b1), BulkBlockAction::MoveToBacklog)
        .unwrap();
    assert_eq!(store.list_icebox().unwrap().len(), 1);
    store
        .bulk_update_blocks(std::slice::from_ref(&b2), BulkBlockAction::Delete)
        .unwrap();
    assert_eq!(
        store.undo_last().unwrap().as_deref(),
        Some("Bulk delete items")
    );
    assert_eq!(
        store.undo_last().unwrap().as_deref(),
        Some("Bulk move to backlog")
    );
    assert_eq!(store.get_week(WEEK).unwrap().days[4].blocks.len(), 2);
}

#[test]
fn entity_undo_covers_intention_goals_routines_and_conflict_guard() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("entity-undo.db");
    let mut desktop = Store::open(&db_path).unwrap();
    let mut mcp = Store::open(&db_path).unwrap();
    mcp.set_actor("mcp:codex");

    desktop.set_intention(WEEK, "Ship v6").unwrap();
    assert_eq!(
        desktop.undo_last().unwrap().as_deref(),
        Some("Set week objective")
    );
    assert_eq!(desktop.get_week(WEEK).unwrap().intention, "");
    assert_eq!(
        desktop.redo_last().unwrap().as_deref(),
        Some("Set week objective")
    );
    assert_eq!(desktop.get_week(WEEK).unwrap().intention, "Ship v6");

    let g = desktop.create_goal("Craft", 2).unwrap();
    desktop
        .update_goal(&g.id, Some("Craftsmanship"), Some(4), None)
        .unwrap();
    desktop.archive_goal(&g.id).unwrap();
    assert_eq!(
        desktop.undo_last().unwrap().as_deref(),
        Some("Archive goal")
    );
    assert!(!desktop.get_week(WEEK).unwrap().goals[0].archived);
    assert_eq!(desktop.undo_last().unwrap().as_deref(), Some("Edit goal"));
    assert_eq!(desktop.get_week(WEEK).unwrap().goals[0].name, "Craft");
    assert_eq!(desktop.undo_last().unwrap().as_deref(), Some("Create goal"));
    assert!(desktop.list_all_goals().unwrap().is_empty());
    assert_eq!(desktop.redo_last().unwrap().as_deref(), Some("Create goal"));
    assert_eq!(desktop.list_all_goals().unwrap().len(), 1);

    let rt = desktop
        .add_routine(AddRoutineInput {
            text_md: "Inbox zero".into(),
            days: vec![DayKey::Mon, DayKey::Fri],
            minutes: Some(15),
            goal_id: Some(g.id.clone()),
        })
        .unwrap();
    desktop
        .update_routine(UpdateRoutineInput {
            id: rt.id.clone(),
            text_md: "Triage notes".into(),
            days: vec![DayKey::Tue],
            minutes: Some(25),
            goal_id: None,
        })
        .unwrap();
    desktop.delete_routine(&rt.id).unwrap();
    assert_eq!(
        desktop.undo_last().unwrap().as_deref(),
        Some("Delete routine")
    );
    assert_eq!(desktop.list_routines().unwrap()[0].text_md, "Triage notes");
    assert_eq!(
        desktop.undo_last().unwrap().as_deref(),
        Some("Edit routine")
    );
    assert_eq!(desktop.list_routines().unwrap()[0].text_md, "Inbox zero");

    let earlier_seq = desktop.list_activity(1).unwrap()[0].seq;
    mcp.update_routine(UpdateRoutineInput {
        id: rt.id.clone(),
        text_md: "Agent override".into(),
        days: vec![DayKey::Wed],
        minutes: Some(10),
        goal_id: None,
    })
    .unwrap();
    assert!(desktop.undo_activity_entry(earlier_seq).is_err());
}
