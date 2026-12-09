use kuro_fetch_core::{AddBlockInput, BlockKind, DayKey, PlanMutation, Store};

const WEEK: &str = "2026-12-07";

#[test]
fn plan_batch_applies_atomically_respects_conflicts_and_reverts_in_one_undo() {
    let mut store = Store::open_in_memory().expect("open");
    let goal = store.create_goal("Focus", 1).expect("goal");
    let task_move = store
        .add_block(AddBlockInput {
            week_start: WEEK.into(),
            day_key: DayKey::Mon,
            kind: BlockKind::Todo,
            text_md: "Draft weekly spec 60m".into(),
            minutes: Some(60),
            goal_id: None,
        })
        .expect("task_move");
    let task_del = store
        .add_block(AddBlockInput {
            week_start: WEEK.into(),
            day_key: DayKey::Tue,
            kind: BlockKind::Todo,
            text_md: "Obsolete chore".into(),
            minutes: Some(15),
            goal_id: None,
        })
        .expect("task_del");
    let meeting = store
        .add_block(AddBlockInput {
            week_start: WEEK.into(),
            day_key: DayKey::Mon,
            kind: BlockKind::Event,
            text_md: "Team sync 30m".into(),
            minutes: Some(30),
            goal_id: None,
        })
        .expect("meeting");
    let ice = store
        .add_icebox_item("Pull from backlog", Some(45), None)
        .expect("ice");

    let ctx = store.build_planner_context(WEEK).expect("ctx");
    assert_eq!(ctx.week_start, WEEK);
    assert_eq!(ctx.backlog.len(), 1);

    let batch = vec![
        // Two edits on task_move sharing initial expected_updated_at must both succeed.
        PlanMutation {
            op: "move".into(),
            block_id: Some(task_move.id.clone()),
            target_day: Some(DayKey::Thu),
            text_md: None,
            minutes: None,
            goal_id: None,
            expected_updated_at: Some(task_move.updated_at.clone()),
            reason: "Balance Thursday".into(),
        },
        PlanMutation {
            op: "set_minutes".into(),
            block_id: Some(task_move.id.clone()),
            target_day: None,
            text_md: None,
            minutes: Some(90),
            goal_id: None,
            expected_updated_at: Some(task_move.updated_at.clone()),
            reason: "Expand block".into(),
        },
        PlanMutation {
            op: "set_goal".into(),
            block_id: Some(task_move.id.clone()),
            target_day: None,
            text_md: None,
            minutes: None,
            goal_id: Some(goal.id.clone()),
            expected_updated_at: None,
            reason: "Tag focus".into(),
        },
        PlanMutation {
            op: "add".into(),
            block_id: None,
            target_day: Some(DayKey::Fri),
            text_md: Some("AI buffer block 30m".into()),
            minutes: None,
            goal_id: Some(goal.id.clone()),
            expected_updated_at: None,
            reason: "Reserve wrap-up".into(),
        },
        PlanMutation {
            op: "pull_from_backlog".into(),
            block_id: Some(ice.id.clone()),
            target_day: Some(DayKey::Wed),
            text_md: None,
            minutes: None,
            goal_id: None,
            expected_updated_at: Some(ice.updated_at.clone()),
            reason: "Schedule backlog".into(),
        },
        PlanMutation {
            op: "delete".into(),
            block_id: Some(task_del.id.clone()),
            target_day: None,
            text_md: None,
            minutes: None,
            goal_id: None,
            expected_updated_at: Some(task_del.updated_at.clone()),
            reason: "Drop chore".into(),
        },
        // Stale conflict must skip cleanly without aborting valid items.
        PlanMutation {
            op: "move".into(),
            block_id: Some(task_move.id.clone()),
            target_day: Some(DayKey::Fri),
            text_md: None,
            minutes: None,
            goal_id: None,
            expected_updated_at: Some("stale-hlc".into()),
            reason: "Should skip".into(),
        },
        // Fixed calendar events cannot be moved or deleted by AI batches.
        PlanMutation {
            op: "move".into(),
            block_id: Some(meeting.id.clone()),
            target_day: Some(DayKey::Tue),
            text_md: None,
            minutes: None,
            goal_id: None,
            expected_updated_at: None,
            reason: "Must skip meeting".into(),
        },
    ];

    let res = store
        .apply_plan_batch(WEEK, "Rebalance Week", "ai:codex", &batch)
        .expect("apply");
    assert_eq!(res.applied, 6);
    assert_eq!(res.skipped, 2);

    // Search reflects add and delete.
    assert!(!store.search_blocks("buffer block", 10).unwrap().is_empty());
    assert!(
        store
            .search_blocks("Obsolete chore", 10)
            .unwrap()
            .is_empty()
    );

    let act = store.list_activity(5).expect("activity");
    assert_eq!(act[0].actor, "ai:codex");
    assert_eq!(act[0].label, "Rebalance Week");
    assert_eq!(act[0].block_count, 4);
    assert!(act[0].reversible);

    // One undo reverts all touched blocks cleanly.
    store.undo_activity_entry(act[0].seq).expect("undo");
    assert!(store.search_blocks("buffer block", 10).unwrap().is_empty());
    assert!(
        !store
            .search_blocks("Obsolete chore", 10)
            .unwrap()
            .is_empty()
    );
    assert_eq!(store.list_icebox().unwrap().len(), 1);
}

#[test]
fn plan_batch_rejects_out_of_week_event_minutes_and_completed_deletes() {
    let mut store = Store::open_in_memory().expect("open");
    let goal = store.create_goal("Deep Work", 2).expect("goal");
    let other_week = "2026-12-14";
    let outside = store
        .add_block(AddBlockInput {
            week_start: other_week.into(),
            day_key: DayKey::Mon,
            kind: BlockKind::Todo,
            text_md: "Next week task".into(),
            minutes: Some(25),
            goal_id: None,
        })
        .expect("outside");
    let meeting = store
        .add_block(AddBlockInput {
            week_start: WEEK.into(),
            day_key: DayKey::Tue,
            kind: BlockKind::Event,
            text_md: "Standup".into(),
            minutes: Some(30),
            goal_id: None,
        })
        .expect("meeting");
    let done_todo = store
        .add_block(AddBlockInput {
            week_start: WEEK.into(),
            day_key: DayKey::Wed,
            kind: BlockKind::Todo,
            text_md: "Shipped PR".into(),
            minutes: Some(20),
            goal_id: None,
        })
        .expect("done_todo");
    store.toggle_todo(&done_todo.id).expect("toggle done");

    let mk = |op: &str, block_id: &str| PlanMutation {
        op: op.into(),
        block_id: Some(block_id.into()),
        target_day: None,
        text_md: None,
        minutes: Some(45),
        goal_id: Some(goal.id.clone()),
        expected_updated_at: None,
        reason: "Should skip".into(),
    };

    let batch = vec![
        mk("set_minutes", &outside.id),
        mk("set_goal", &outside.id),
        mk("move_to_backlog", &outside.id),
        mk("delete", &outside.id),
        mk("set_minutes", &meeting.id),
        mk("delete", &done_todo.id),
    ];

    let res = store
        .apply_plan_batch(WEEK, "Rejected batch", "ai:claude", &batch)
        .expect("apply");
    assert_eq!(res.applied, 0);
    assert_eq!(res.skipped, 6);

    let next_view = store.get_week(other_week).expect("next week");
    let outside_after = next_view.days[0]
        .blocks
        .iter()
        .find(|b| b.id == outside.id)
        .expect("outside intact");
    assert_eq!(outside_after.minutes, Some(25));
    assert_eq!(outside_after.goal_id, None);

    let this_view = store.get_week(WEEK).expect("this week");
    let meeting_after = this_view.days[1]
        .blocks
        .iter()
        .find(|b| b.id == meeting.id)
        .expect("meeting intact");
    assert_eq!(meeting_after.minutes, Some(30));

    let done_after = this_view.days[2]
        .blocks
        .iter()
        .find(|b| b.id == done_todo.id)
        .expect("completed todo intact");
    assert!(done_after.done);
    assert!(store.list_icebox().unwrap().is_empty());
}

#[test]
fn skipped_batches_and_close_day_previews_create_no_week_and_twin_goal_tags_stay_literal() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("reads.db");
    let mut store = Store::open(&path).expect("open");
    let quiet_week = "2031-03-03";
    let missing = PlanMutation {
        op: "delete".into(),
        block_id: Some("missing".into()),
        target_day: None,
        text_md: None,
        minutes: None,
        goal_id: None,
        expected_updated_at: None,
        reason: "cleanup".into(),
    };
    let result = store
        .apply_plan_batch(quiet_week, "Plan", "ai", &[missing])
        .expect("batch");
    assert_eq!((result.applied, result.skipped), (0, 1));
    let preview = store
        .close_day(quiet_week, DayKey::Mon, DayKey::Tue, None)
        .expect("preview");
    assert!(preview.open_block_ids.is_empty() && !preview.applied);
    let weeks: i64 = rusqlite::Connection::open(&path)
        .expect("reader")
        .query_row("SELECT COUNT(*) FROM weeks", [], |r| r.get(0))
        .expect("count");
    assert_eq!(weeks, 0);

    store.create_goal("Launch", 1).expect("goal");
    store.create_goal("launch", 2).expect("twin goal");
    let parsed = store
        .preview_quick_capture("Ship it #launch", WEEK, DayKey::Mon)
        .expect("capture");
    assert_eq!(parsed.text_md, "Ship it #launch");
    assert!(parsed.goal_id.is_none());
}
