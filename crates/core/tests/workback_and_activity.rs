use chrono::NaiveDate;
use kuro_fetch_core::{
    BlockKind, CoreError, DayKey, SaveWorkbackPlanInput, Store, WorkbackTaskInput,
    capture::parse_capture_at,
};
use rusqlite::{Connection, TransactionBehavior, params};
use serde_json::{Value, json};
use tempfile::tempdir;

const WEEK: &str = "2030-01-07";

#[test]
fn v2_database_keeps_its_data_and_undo_history_on_v3_upgrade() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("v2.db");
    let mut v2 = Connection::open(&path).unwrap();
    kuro_fetch_core::schema::apply_pragmas(&v2).unwrap();
    let tx = v2
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .unwrap();
    tx.execute_batch(include_str!("fixtures/schema_v2.sql"))
        .unwrap();
    tx.execute_batch(
        "INSERT INTO weeks (id, start_date, intention, updated_at)
         VALUES ('week', '2030-01-07', 'Legacy intention', '2030-01-01');
         INSERT INTO blocks (id, week_id, day_key, kind, text_md, sort_key, updated_at)
         VALUES ('legacy', 'week', 'mon', 'todo', 'Legacy item', 'n', '2030-01-01');
         INSERT INTO block_search (block_id, text_md) VALUES ('legacy', 'Legacy item');
         INSERT INTO routines (id, text_md, days_csv, updated_at)
         VALUES ('routine', 'Legacy routine', 'fri', '2030-01-01');",
    )
    .unwrap();
    let after = json!({
        "id": "legacy", "week_id": "week", "day_key": "mon", "kind": "todo",
        "text_md": "Legacy item", "done": 0, "minutes": null, "carries": 0,
        "goal_id": null, "sort_key": "n", "updated_at": "2030-01-01",
        "field_clocks": "{}", "deleted_at": null
    });
    let mut before = after.clone();
    before["deleted_at"] = json!("2030-01-01");
    tx.execute(
        "INSERT INTO undo_log (label, before_json, after_json, created_at)
         VALUES ('Add item', ?1, ?2, '2030-01-01')",
        params![before.to_string(), after.to_string()],
    )
    .unwrap();
    tx.commit().unwrap();
    drop(v2);

    let mut store = Store::open(&path).unwrap();
    assert_eq!(store.get_week(WEEK).unwrap().intention, "Legacy intention");
    assert_eq!(store.list_routines().unwrap()[0].id, "routine");
    assert_eq!(
        store.search_blocks("legacy item", 10).unwrap()[0].block_id,
        "legacy"
    );
    let activity = store.list_activity(10).unwrap();
    assert_eq!(activity[0].actor, "unknown");
    assert!(activity[0].reversible);
    assert_eq!(
        store.undo_activity_entry(activity[0].seq).unwrap(),
        "Add item"
    );
    assert!(store.search_blocks("legacy item", 10).unwrap().is_empty());
    assert!(store.list_workback_plans().unwrap().is_empty());

    let reader = Connection::open(path).unwrap();
    let migration: (String, String) = reader
        .query_row(
            "SELECT name, checksum FROM schema_migrations WHERE version = 3",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(
        migration,
        (
            "0003_workback_plans_and_activity".into(),
            "v3-workback-plans-actor".into()
        )
    );
    let workback_tables: i64 = reader.query_row(
        "SELECT COUNT(*) FROM sqlite_schema WHERE type = 'table' AND name IN ('workback_plans', 'workback_steps')",
        [], |row| row.get(0),
    ).unwrap();
    assert_eq!(workback_tables, 2);
}

fn release_plan() -> SaveWorkbackPlanInput {
    SaveWorkbackPlanInput {
        id: None,
        name: "Release".into(),
        anchor_date: WEEK.into(),
        mode: "forward".into(),
        holiday_dates: vec!["2030-01-09".into()],
        steps: vec![
            WorkbackTaskInput {
                id: "prep,\"draft\"".into(),
                name: "Release prep".into(),
                estimate_hours: 8,
                depends_on: vec![],
            },
            WorkbackTaskInput {
                id: "ship".into(),
                name: "Release ship".into(),
                estimate_hours: 2,
                depends_on: vec![" prep,\"draft\" ".into()],
            },
        ],
        expected_updated_at: None,
    }
}

#[test]
fn workback_links_track_blocks_and_scheduling_is_one_undoable_batch() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("shared.db");
    let mut store = Store::open(&path).unwrap();
    let mut other = Store::open(&path).unwrap();
    store
        .quick_capture("@ All-day meeting 8h", WEEK, DayKey::Mon)
        .unwrap();
    let mut input = release_plan();
    let created = store.save_workback_plan(input.clone()).unwrap();
    assert_eq!(created.steps[1].depends_on, vec!["prep,\"draft\""]);

    let mut missing_rev = input.clone();
    missing_rev.id = Some(created.id.clone());
    assert!(matches!(
        store.save_workback_plan(missing_rev),
        Err(CoreError::Validation(_))
    ));
    let mut stale = input.clone();
    stale.id = Some(created.id.clone());
    stale.expected_updated_at = Some("stale-hlc".into());
    assert!(matches!(
        store.save_workback_plan(stale),
        Err(CoreError::Validation(_))
    ));

    other.set_actor("mcp");
    let scheduled = other.schedule_workback_plan(&created.id).unwrap();
    let block_ids = scheduled.created_block_ids;
    assert_eq!(block_ids.len(), 2);
    // 8h meeting leaves 0h on Mon -> Release prep goes Tue 2030-01-08; Wed is holiday -> ship goes Thu 2030-01-10.
    assert_eq!(
        scheduled.plan.steps[0].linked_week_start.as_deref(),
        Some(WEEK)
    );
    assert_eq!(scheduled.plan.steps[0].linked_day_key, Some(DayKey::Tue));
    assert_eq!(scheduled.plan.steps[1].linked_day_key, Some(DayKey::Thu));
    assert_eq!(scheduled.computed.tasks[1].end_date, "2030-01-10");
    assert_eq!(
        store.get_week(WEEK).unwrap().days[3].blocks[0].minutes,
        Some(120)
    );
    assert_eq!(store.search_blocks("release", 10).unwrap().len(), 2);

    let repeated = store.schedule_workback_plan(&created.id).unwrap();
    assert!(repeated.created_block_ids.is_empty());
    assert_eq!(repeated.skipped_already_scheduled, 2);
    let batch = store.list_activity(0).unwrap().remove(0);
    assert_eq!(
        (
            batch.label.as_str(),
            batch.actor.as_str(),
            batch.block_count
        ),
        ("Schedule workback plan", "mcp", 2)
    );

    other.toggle_todo(&block_ids[0]).unwrap();
    assert!(store.list_workback_plans().unwrap()[0].steps[0].linked_done);
    assert!(matches!(
        store.undo_activity_entry(batch.seq),
        Err(CoreError::Validation(_))
    ));
    assert_eq!(store.undo_last().unwrap().as_deref(), Some("Complete item"));

    input.id = Some(created.id.clone());
    input.expected_updated_at = Some(scheduled.plan.updated_at.clone());
    input.name = "Updated release".into();
    input.steps.pop();
    input.steps[0].name = "Plan changed".into();
    let updated = store.save_workback_plan(input.clone()).unwrap();
    assert_eq!(
        (
            updated.name.as_str(),
            updated.steps.len(),
            updated.steps[0].id.as_str()
        ),
        ("Updated release", 1, created.steps[0].id.as_str())
    );
    assert_eq!(
        updated.steps[0].linked_block_id.as_ref(),
        Some(&block_ids[0])
    );

    let snapshot: Value = serde_json::from_str(&store.export_json_snapshot().unwrap()).unwrap();
    assert_eq!(snapshot["schemaVersion"], 4);
    assert_eq!(
        snapshot["workbackPlans"][0]["steps"][0]["linkedBlockId"],
        block_ids[0]
    );

    assert_eq!(
        store.undo_activity_entry(batch.seq).unwrap(),
        "Schedule workback plan"
    );
    assert!(other.search_blocks("release", 10).unwrap().is_empty());
    let step = other
        .list_workback_plans()
        .unwrap()
        .remove(0)
        .steps
        .remove(0);
    assert_eq!(
        (
            step.linked_block_id,
            step.linked_week_start,
            step.linked_day_key,
            step.linked_done
        ),
        (None, None, None, false)
    );

    let rescheduled = other.schedule_workback_plan(&created.id).unwrap();
    assert_eq!(rescheduled.created_block_ids.len(), 1);
    assert!(!block_ids.contains(&rescheduled.created_block_ids[0]));

    store.delete_workback_plan(&created.id).unwrap();
    assert!(other.list_workback_plans().unwrap().is_empty());
    assert!(matches!(
        other.schedule_workback_plan(&created.id),
        Err(CoreError::NotFound(_))
    ));
    assert_eq!(store.search_blocks("changed", 10).unwrap().len(), 1);

    let reader = Connection::open(path).unwrap();
    for table in ["workback_plans", "workback_steps"] {
        let unclocked: i64 = reader.query_row(
            &format!("SELECT COUNT(*) FROM {table} WHERE deleted_at IS NULL OR field_clocks NOT LIKE '%deleted_at%'"),
            [], |row| row.get(0),
        ).unwrap();
        assert_eq!(unclocked, 0, "{table} rows must be clocked tombstones");
    }
}

#[test]
fn invalid_workback_plan_inputs_leave_no_rows() {
    let mut store = Store::open_in_memory().unwrap();
    let mut cycle = release_plan();
    cycle.steps[0].depends_on.push("ship".into());
    let mut bad_anchor = release_plan();
    bad_anchor.anchor_date = "2030-02-30".into();
    let mut bad_holiday = release_plan();
    bad_holiday.holiday_dates.push("2030-01-99".into());
    let mut bad_mode = release_plan();
    bad_mode.mode = "reverse".into();
    let mut empty_name = release_plan();
    empty_name.name = " ".into();
    for input in [cycle, bad_anchor, bad_holiday, bad_mode, empty_name] {
        assert!(store.save_workback_plan(input).is_err());
    }
    assert!(store.list_workback_plans().unwrap().is_empty());
}

#[test]
fn activity_tracks_writers_and_cannot_undo_over_a_newer_edit() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("shared.db");
    let mut desktop = Store::open(&path).unwrap();
    let mut mcp = Store::open(&path).unwrap();
    mcp.set_actor(" mcp ");
    let block = desktop
        .quick_capture("Original item", WEEK, DayKey::Mon)
        .unwrap();
    let older = desktop.list_activity(1).unwrap().remove(0);
    mcp.update_block_text(&block.id, "Newer item").unwrap();

    let activity = desktop.list_activity(1000).unwrap();
    assert_eq!(activity.len(), 2);
    assert_eq!(activity[0].actor, "mcp");
    assert_eq!(activity[0].summary, "Newer item");
    assert!(activity[0].reversible);
    assert_eq!(activity[1].seq, older.seq);
    assert_eq!(activity[1].actor, "desktop");
    assert!(!activity[1].reversible);
    assert!(matches!(
        desktop.undo_activity_entry(older.seq),
        Err(CoreError::Validation(_))
    ));
    assert_eq!(desktop.search_blocks("newer", 10).unwrap().len(), 1);

    assert_eq!(
        desktop.undo_activity_entry(activity[0].seq).unwrap(),
        "Edit text"
    );
    let latest = mcp.list_activity(1).unwrap().remove(0);
    assert!(latest.undone);
    assert!(!latest.reversible);
    assert!(matches!(
        mcp.undo_activity_entry(latest.seq),
        Err(CoreError::Validation(_))
    ));
    assert_eq!(mcp.search_blocks("original", 10).unwrap().len(), 1);

    let unrelated = mcp
        .quick_capture("Unrelated item", WEEK, DayKey::Fri)
        .unwrap();
    assert_eq!(desktop.undo_activity_entry(older.seq).unwrap(), "Add item");
    assert!(desktop.search_blocks("original", 10).unwrap().is_empty());
    assert_eq!(
        desktop.search_blocks("unrelated", 10).unwrap()[0].block_id,
        unrelated.id
    );
}

#[test]
fn capture_routes_boundary_tokens_and_keeps_literal_text() {
    let today = NaiveDate::from_ymd_opt(2030, 1, 6).unwrap();
    let mut store = Store::open_in_memory().unwrap();
    let goal = store.create_goal("Client Launch", 2).unwrap();
    let other = store.create_goal("Client Support", 4).unwrap();
    let mut archived = store.create_goal("Client Research", 1).unwrap();
    store.archive_goal(&archived.id).unwrap();
    archived.archived = true;
    let day = DayKey::Notes;
    let goals = [goal.clone(), other, archived];
    let parse = |raw| parse_capture_at(raw, "2030-01-02", day, today, &goals).unwrap();

    let event = parse("@ tomorrow Check Monday notes #Client-Launch #123 1h30");
    assert_eq!(event.kind, BlockKind::Event);
    assert_eq!(event.week_start, WEEK);
    assert_eq!(event.day_key, DayKey::Mon);
    assert_eq!(event.text_md, "Check Monday notes #123");
    assert_eq!(event.minutes, Some(90));
    assert_eq!(event.goal_id.as_ref(), Some(&goal.id));
    assert_eq!(event.goal_name.as_deref(), Some("Client Launch"));

    for (raw, text, minutes, when, day_key, kind) in [
        (
            "[] Build next fri 45m",
            "Build",
            Some(45),
            WEEK,
            DayKey::Fri,
            BlockKind::Todo,
        ),
        (
            "note: Plan 2h next Friday",
            "Plan",
            Some(120),
            WEEK,
            DayKey::Fri,
            BlockKind::Text,
        ),
        (
            "· today Review 1.5h",
            "Review",
            Some(90),
            "2029-12-31",
            DayKey::Weekend,
            BlockKind::Text,
        ),
        (
            "- Read Wednesday notes later",
            "Read Wednesday notes later",
            None,
            "2029-12-31",
            day,
            BlockKind::Todo,
        ),
        (
            "event: Call tmr",
            "Call",
            None,
            WEEK,
            DayKey::Mon,
            BlockKind::Event,
        ),
        (
            "sun Walk",
            "Walk",
            None,
            "2029-12-31",
            DayKey::Weekend,
            BlockKind::Todo,
        ),
        (
            "next fri",
            "next fri",
            None,
            "2029-12-31",
            day,
            BlockKind::Todo,
        ),
        (
            "next weekend Hike",
            "Hike",
            None,
            WEEK,
            DayKey::Weekend,
            BlockKind::Todo,
        ),
        (
            "next notes Hike",
            "next notes Hike",
            None,
            "2029-12-31",
            day,
            BlockKind::Todo,
        ),
    ] {
        let capture = parse(raw);
        assert_eq!(
            (
                capture.text_md.as_str(),
                capture.minutes,
                capture.week_start.as_str(),
                capture.day_key,
                capture.kind
            ),
            (text, minutes, when, day_key, kind),
            "{raw}"
        );
    }
    assert_eq!(parse("Draft #clientl").goal_id.as_ref(), Some(&goal.id));
    assert_eq!(parse("Draft #client").text_md, "Draft #client");
    assert_eq!(parse("Draft #clientresearch").goal_id, None);

    let raw = "@ Fri Launch review #CLIENTLAUNCH #123 1.5h";
    let activity_before_preview = store.list_activity(10).unwrap().len();
    let preview = store.preview_quick_capture(raw, WEEK, day).unwrap();
    assert_eq!(
        store.list_activity(10).unwrap().len(),
        activity_before_preview
    );
    let captured = store.quick_capture(raw, WEEK, day).unwrap();
    assert_eq!(captured.kind, BlockKind::Event);
    assert_eq!(captured.day_key, DayKey::Fri);
    assert_eq!(captured.text_md, "Launch review #123");
    assert_eq!(captured.minutes, Some(90));
    assert_eq!(captured.goal_id, Some(goal.id));
    assert_eq!(captured.text_md, preview.text_md);
    assert_eq!(captured.goal_id, preview.goal_id);
}

#[test]
fn deleting_the_last_slice_keeps_a_split_step_scheduled() {
    let mut store = Store::open_in_memory().unwrap();
    let plan = store
        .save_workback_plan(SaveWorkbackPlanInput {
            id: None,
            name: "Split".into(),
            anchor_date: WEEK.into(),
            mode: "forward".into(),
            holiday_dates: vec![],
            steps: vec![WorkbackTaskInput {
                id: "big".into(),
                name: "Big build".into(),
                estimate_hours: 12,
                depends_on: vec![],
            }],
            expected_updated_at: None,
        })
        .unwrap();
    let slices = store
        .schedule_workback_plan(&plan.id)
        .unwrap()
        .created_block_ids;
    assert_eq!(slices.len(), 2);
    store.delete_block(&slices[1]).unwrap();
    let step = store
        .list_workback_plans()
        .unwrap()
        .remove(0)
        .steps
        .remove(0);
    assert_eq!(step.linked_block_id.as_ref(), Some(&slices[0]));
    assert_eq!(step.linked_day_key, Some(DayKey::Mon));
    let again = store.schedule_workback_plan(&plan.id).unwrap();
    assert!(again.created_block_ids.is_empty());
    assert_eq!(again.skipped_already_scheduled, 1);
}
