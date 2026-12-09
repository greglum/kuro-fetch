use kuro_fetch_core::{
    AddBlockInput, AddRoutineInput, BlockKind, DayKey, Store, WorkbackTaskInput,
    workback::{plan_forward, plan_workback},
};
use rusqlite::{Connection, TransactionBehavior, params};
use std::collections::{HashMap, HashSet};
use std::time::Instant;
use tempfile::tempdir;

#[test]
fn undo_and_redo_sync_fts_and_respect_50_entry_cap() {
    let mut store = Store::open_in_memory().expect("open");

    let added = store
        .add_block(AddBlockInput {
            week_start: "2026-12-07".into(),
            day_key: DayKey::Mon,
            kind: BlockKind::Todo,
            text_md: "Initial alpha spec".into(),
            minutes: Some(45),
            goal_id: None,
        })
        .expect("add");
    let edited = store
        .update_block_text(&added.id, "Updated beta milestone 2h")
        .expect("edit");
    // A trailing duration on edit updates minutes and leaves the text clean, like add_block.
    assert_eq!(edited.text_md, "Updated beta milestone");
    assert_eq!(edited.minutes, Some(120));
    store.toggle_todo(&added.id).expect("toggle");
    store
        .move_block(&added.id, DayKey::Wed, None)
        .expect("move");
    store.delete_block(&added.id).expect("delete");

    assert!(store.search_blocks("milestone", 10).unwrap().is_empty());

    assert_eq!(store.undo_last().unwrap().as_deref(), Some("Delete item"));
    assert_eq!(store.search_blocks("milestone", 10).unwrap().len(), 1);

    assert_eq!(store.undo_last().unwrap().as_deref(), Some("Move item"));
    assert_eq!(
        store.get_week("2026-12-07").unwrap().days[0].blocks[0].day_key,
        DayKey::Mon
    );

    assert_eq!(store.undo_last().unwrap().as_deref(), Some("Complete item"));
    assert!(!store.get_week("2026-12-07").unwrap().days[0].blocks[0].done);

    assert_eq!(store.undo_last().unwrap().as_deref(), Some("Edit text"));
    assert_eq!(
        store.search_blocks("alpha", 10).unwrap().len(),
        1,
        "FTS5 should reflect restored alpha text"
    );

    assert_eq!(store.undo_last().unwrap().as_deref(), Some("Add item"));
    assert_eq!(store.get_week("2026-12-07").unwrap().total_open, 0);

    assert_eq!(store.redo_last().unwrap().as_deref(), Some("Add item"));
    assert_eq!(store.redo_last().unwrap().as_deref(), Some("Edit text"));
    assert_eq!(store.search_blocks("milestone", 10).unwrap().len(), 1);

    // Push 55 mutations to verify the 50-entry cap on undo_log.
    for i in 0..55 {
        store
            .update_block_text(&added.id, &format!("Revision {i}"))
            .expect("rev");
    }
    let mut count = 0;
    while store.undo_last().unwrap().is_some() {
        count += 1;
    }
    assert_eq!(count, 50);
}

#[test]
fn routines_seed_deterministically_and_respect_user_deleted_tombstones() {
    let mut store = Store::open_in_memory().expect("open");
    let routine = store
        .add_routine(AddRoutineInput {
            text_md: "Inbox zero & plan 30m".into(),
            days: vec![DayKey::Mon, DayKey::Thu],
            minutes: None,
            goal_id: None,
        })
        .expect("add routine");
    assert_eq!(routine.text_md, "Inbox zero & plan");
    assert_eq!(routine.minutes, Some(30));

    let week = store.get_week("2099-01-05").expect("get_week auto seeds");
    assert_eq!(week.days[0].blocks.len(), 1);
    assert_eq!(week.days[3].blocks.len(), 1);
    let mon_id = week.days[0].blocks[0].id.clone();
    assert!(mon_id.starts_with("rt-"));

    // Seeding again adds zero duplicates; deleting Monday instance keeps it deleted.
    assert_eq!(store.seed_routines_for_week("2099-01-05").unwrap(), 0);
    store.delete_block(&mon_id).expect("delete mon instance");
    assert_eq!(store.seed_routines_for_week("2099-01-05").unwrap(), 0);
    let reloaded = store.get_week("2099-01-05").expect("reload");
    assert!(reloaded.days[0].blocks.is_empty());
    assert_eq!(reloaded.days[3].blocks.len(), 1);

    // Closed weeks never get routines seeded back into them.
    let past = store.get_week("2000-01-03").expect("past week");
    assert!(past.days.iter().all(|d| d.blocks.is_empty()));

    // Rollover leaves open routine instances behind; the next week seeds its own copy once.
    let roll = store.trigger_rollover("2099-01-12").expect("rollover");
    assert_eq!(roll.carried_count, 0);
    let next = store.get_week("2099-01-12").expect("next week");
    let total: usize = next.days.iter().map(|d| d.blocks.len()).sum();
    assert_eq!(total, 2);
}

#[test]
fn capacity_aware_workback_and_forward_subtract_meetings_and_detect_cycles() {
    let mut store = Store::open_in_memory().expect("open");
    store
        .add_block(AddBlockInput {
            week_start: "2026-12-07".into(),
            day_key: DayKey::Fri,
            kind: BlockKind::Event,
            text_md: "All-hands & reviews".into(),
            minutes: Some(360), // Leaves 2h (120m) on Friday 2026-12-11
            goal_id: None,
        })
        .expect("add event");

    let tasks = vec![
        WorkbackTaskInput {
            id: "spec".into(),
            name: "Write spec".into(),
            estimate_hours: 4,
            depends_on: vec![],
        },
        WorkbackTaskInput {
            id: "impl".into(),
            name: "Implement core".into(),
            estimate_hours: 4, // 2h fits Friday + 2h spills onto Thursday!
            depends_on: vec!["spec".into()],
        },
    ];

    let wb = store
        .plan_workback(
            &tasks,
            "2026-12-11",
            "workback",
            &["2026-12-10".into()],
            None,
        )
        .expect("workback");
    // Friday 2026-12-11 has 2h left, Thursday 2026-12-10 is a holiday, so `impl` spans Wed Dec 09 .. Fri Dec 11.
    let impl_task = &wb.tasks[1];
    assert_eq!(impl_task.id, "impl");
    assert_eq!(impl_task.end_date, "2026-12-11");
    assert_eq!(impl_task.start_date, "2026-12-09");
    assert_eq!(impl_task.working_days_used, 2);
    assert!(wb.tasks[0].end_date <= wb.tasks[1].start_date);

    // Late flag check when due is yesterday relative to today.
    let late = plan_workback(
        &tasks,
        "2026-12-08",
        "2026-12-10",
        8,
        &HashMap::new(),
        &HashSet::new(),
    )
    .expect("late check");
    assert!(!late.late_tasks.is_empty());

    // Forward scheduling keeps dep.end_date <= task.start_date.
    let fwd =
        plan_forward(&tasks, "2026-12-07", 8, &HashMap::new(), &HashSet::new()).expect("forward");
    assert_eq!(fwd.tasks[0].start_date, "2026-12-07");
    assert!(fwd.tasks[0].end_date <= fwd.tasks[1].start_date);

    // Cycle detection returns explicit validation error.
    let cyclic = vec![
        WorkbackTaskInput {
            id: "a".into(),
            name: "A".into(),
            estimate_hours: 2,
            depends_on: vec!["b".into()],
        },
        WorkbackTaskInput {
            id: "b".into(),
            name: "B".into(),
            estimate_hours: 2,
            depends_on: vec!["a".into()],
        },
    ];
    let err = plan_workback(
        &cyclic,
        "2026-12-11",
        "2026-12-07",
        8,
        &HashMap::new(),
        &HashSet::new(),
    )
    .expect_err("must detect cycle");
    assert!(err.to_string().contains("dependency cycle detected"));
}

#[test]
fn review_icebox_archive_close_day_and_backup_work_end_to_end() {
    let dir = tempdir().expect("tempdir");
    let db_path = dir.path().join("kuro-fetch.db");
    let mut store = Store::open(&db_path).expect("open");

    let g1 = store.create_goal("Core Reliability", 0).expect("g1");
    let _g2 = store.create_goal("Neglected Goal", 2).expect("g2");

    let t1 = store
        .add_block(AddBlockInput {
            week_start: "2026-11-30".into(),
            day_key: DayKey::Mon,
            kind: BlockKind::Todo,
            text_md: "Ship v1".into(),
            minutes: Some(90),
            goal_id: Some(g1.id.clone()),
        })
        .expect("t1");
    store.toggle_todo(&t1.id).expect("done");

    let t2 = store
        .add_block(AddBlockInput {
            week_start: "2026-11-30".into(),
            day_key: DayKey::Tue,
            kind: BlockKind::Todo,
            text_md: "Carry candidate".into(),
            minutes: Some(30),
            goal_id: Some(g1.id.clone()),
        })
        .expect("t2");

    store.trigger_rollover("2026-12-07").expect("roll 1");
    let stale = store.get_stale_items(1).expect("stale");
    assert_eq!(stale.len(), 1);
    assert_ne!(stale[0].block_id, t2.id);

    // Icebox roundtrip & archive excludes Icebox and current week.
    let ice = store
        .add_icebox_item("Someday redesign 2h", None, Some(&g1.id))
        .expect("ice");
    assert_eq!(store.list_icebox().unwrap().len(), 1);
    store
        .move_block_to_week(&ice.id, "2026-12-07", DayKey::Fri)
        .expect("schedule");
    assert!(store.list_icebox().unwrap().is_empty());

    let archived = store.list_archived_weeks("2026-12-07").expect("archive");
    assert_eq!(archived.len(), 1);
    assert_eq!(archived[0].start_date, "2026-11-30");

    // Goal balance surfaces 0m neglected goal alongside active goal.
    let balance = store.goal_balance("2026-11-30").expect("balance");
    assert_eq!(balance.len(), 2);
    assert!(
        balance
            .iter()
            .any(|r| r.goal_name == "Neglected Goal" && r.done_minutes == 0)
    );

    // Close day dry-run then confirm.
    let dry = store
        .close_day("2026-12-07", DayKey::Notes, DayKey::Mon, None)
        .expect("dry");
    assert!(!dry.applied);
    assert_eq!(dry.open_block_ids.len(), 1);
    // A todo added after the preview must not move unseen.
    store
        .add_block(AddBlockInput {
            week_start: "2026-12-07".into(),
            day_key: DayKey::Notes,
            kind: BlockKind::Todo,
            text_md: "Added after preview".into(),
            minutes: None,
            goal_id: None,
        })
        .expect("late add");
    let applied = store
        .close_day(
            "2026-12-07",
            DayKey::Notes,
            DayKey::Mon,
            Some(&dry.open_block_ids),
        )
        .expect("confirm");
    assert!(applied.applied);
    assert_eq!(applied.open_block_ids, dry.open_block_ids);
    let week = store.get_week("2026-12-07").unwrap();
    assert_eq!(week.days[0].blocks.len(), 1);
    assert!(
        week.days[6]
            .blocks
            .iter()
            .any(|b| b.text_md == "Added after preview")
    );

    let digest = store.mine_week_digest("2026-11-30").expect("digest");
    assert!(digest.contains("Core Reliability"));
    assert!(digest.contains("Ship v1"));

    // Rotating backup + JSON snapshot.
    let bdir = dir.path().join("backups");
    std::fs::write(bdir_file(&bdir, "kuro-fetch-2026-12-01.db"), b"old1").unwrap();
    std::fs::write(bdir_file(&bdir, "kuro-fetch-2026-12-02.db"), b"old2").unwrap();
    let info = store.create_rotating_backup(&bdir, 2).expect("backup");
    assert!(info.bytes > 0);
    assert_eq!(info.pruned_count, 1);

    let snap = store.export_json_snapshot().expect("json");
    assert!(snap.contains("Neglected Goal"));
}

fn bdir_file(dir: &std::path::Path, name: &str) -> std::path::PathBuf {
    std::fs::create_dir_all(dir).unwrap();
    dir.join(name)
}

#[test]
fn fts5_search_over_10000_blocks_completes_under_50ms() {
    let dir = tempdir().expect("tempdir");
    let db_path = dir.path().join("bench.db");
    let mut store = Store::open(&db_path).expect("open");
    store.get_week("2026-12-07").expect("ensure week");

    {
        let mut raw = Connection::open(&db_path).expect("raw conn");
        let tx = raw
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .expect("tx");
        let week_id: String = tx
            .query_row(
                "SELECT id FROM weeks WHERE start_date = '2026-12-07'",
                [],
                |r| r.get(0),
            )
            .expect("wid");
        let mut b_stmt = tx
            .prepare(
                "INSERT INTO blocks (id, week_id, day_key, kind, text_md, done, minutes, carries, goal_id, sort_key, updated_at, field_clocks, deleted_at)
                 VALUES (?1, ?2, 'mon', 'todo', ?3, 0, 30, 0, NULL, ?4, '2026-12-07T00:00:00Z', '{}', NULL)",
            )
            .expect("prep block");
        let mut f_stmt = tx
            .prepare("INSERT INTO block_search (block_id, text_md) VALUES (?1, ?2)")
            .expect("prep fts");

        for i in 0..10_000_usize {
            let id = format!("bench-{i:05}");
            let text = if i == 9_420 {
                "Ship architecture milestone review 90m".to_string()
            } else {
                format!("Routine backlog task #{i} for weekly triage")
            };
            let sort_key = format!("m{i:05}");
            b_stmt
                .execute(params![id, week_id, text, sort_key])
                .expect("ins block");
            f_stmt.execute(params![id, text]).expect("ins fts");
        }
        drop(b_stmt);
        drop(f_stmt);
        tx.commit().expect("commit 10k");
    }

    // Best of 5 runs: the budget is about the query plan, not scheduler noise on a busy machine.
    let mut elapsed_ms = f64::MAX;
    let mut hits = Vec::new();
    for _ in 0..5 {
        let t0 = Instant::now();
        hits = store
            .search_blocks("architecture milestone", 20)
            .expect("search");
        elapsed_ms = elapsed_ms.min(t0.elapsed().as_secs_f64() * 1000.0);
    }
    assert_eq!(hits.len(), 1);
    assert!(
        elapsed_ms < 50.0,
        "10,000-block FTS5 search took {elapsed_ms:.2} ms (budget < 50 ms)"
    );
}
