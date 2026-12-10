use kuro_fetch_core::{
    AddBlockInput, BlockKind, CoreError, DayKey, PlanMutation, SaveWorkbackPlanInput, Store,
    WorkbackTaskInput,
};

const WEEK: &str = "2026-12-07";

#[test]
fn planner_context_keeps_week_and_backlog_in_the_same_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("planner.db");
    let mut writer = Store::open(&path).unwrap();
    let (mon, notes) = (DayKey::Mon, DayKey::Notes);
    let prior = "2026-11-30";
    for _ in 0..1024 {
        writer.quick_capture("Carry", "2026-11-23", mon).unwrap();
    }
    writer.trigger_rollover(prior).unwrap();
    let plan = writer.close_day(prior, notes, mon, None).unwrap();
    let confirmed = Some(plan.open_block_ids.as_slice());
    writer.close_day(prior, notes, mon, confirmed).unwrap();
    writer.trigger_rollover(WEEK).unwrap();
    let task = writer.get_stale_items(2).unwrap().pop().unwrap();
    let mut reader = Store::open(&path).unwrap();
    std::thread::scope(|scope| {
        scope.spawn(|| {
            for target in ["backlog", WEEK].into_iter().cycle().take(128) {
                writer
                    .move_block_to_week(&task.block_id, target, notes)
                    .unwrap();
                std::thread::sleep(std::time::Duration::from_micros(100));
            }
        });
        for _ in 0..32 {
            let context = reader.build_planner_context(WEEK).unwrap();
            let open = context.week.total_open as usize;
            let backlog = context.backlog.len();
            assert!(matches!((open, backlog), (1024, 0) | (1023, 1)));
            assert_eq!(context.stale_items.len(), open);
            assert_eq!(context.data_version, context.week.data_version);
        }
    });
}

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
fn plan_batch_applies_minutes_and_goal_after_move_to_backlog() {
    let mut store = Store::open_in_memory().expect("open");
    let goal = store.create_goal("Focus", 1).expect("goal");
    let block = store
        .add_block(AddBlockInput {
            week_start: WEEK.into(),
            day_key: DayKey::Mon,
            kind: BlockKind::Todo,
            text_md: "Park and size".into(),
            minutes: Some(30),
            goal_id: None,
        })
        .expect("block");

    let batch = vec![
        PlanMutation {
            op: "move_to_backlog".into(),
            block_id: Some(block.id.clone()),
            target_day: None,
            text_md: None,
            minutes: None,
            goal_id: None,
            expected_updated_at: Some(block.updated_at.clone()),
            reason: "Defer".into(),
        },
        PlanMutation {
            op: "set_minutes".into(),
            block_id: Some(block.id.clone()),
            target_day: None,
            text_md: None,
            minutes: Some(75),
            goal_id: None,
            expected_updated_at: Some(block.updated_at.clone()),
            reason: "Adjust estimate".into(),
        },
        PlanMutation {
            op: "set_goal".into(),
            block_id: Some(block.id.clone()),
            target_day: None,
            text_md: None,
            minutes: None,
            goal_id: Some(goal.id.clone()),
            expected_updated_at: Some(block.updated_at.clone()),
            reason: "Keep goal".into(),
        },
    ];

    let res = store
        .apply_plan_batch(WEEK, "Backlog and resize", "ai:codex", &batch)
        .expect("apply");
    assert_eq!(res.applied, 3);
    assert_eq!(res.skipped, 0, "{:?}", res.skipped_reasons);
    let parked = store.list_icebox().unwrap();
    assert_eq!(parked.len(), 1);
    assert_eq!(parked[0].id, block.id);
    assert_eq!(parked[0].minutes, Some(75));
    assert_eq!(parked[0].goal_id.as_deref(), Some(goal.id.as_str()));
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

// Workback scheduling writes one batch of slices; these cover capacity and undo across passes.
const WB_MONDAY: &str = "2030-01-07";

fn wb_input(
    id: Option<String>,
    expected: Option<String>,
    steps: &[(&str, i64)],
) -> SaveWorkbackPlanInput {
    SaveWorkbackPlanInput {
        id,
        name: "Capacity".into(),
        anchor_date: WB_MONDAY.into(),
        mode: "forward".into(),
        holiday_dates: vec![],
        steps: steps
            .iter()
            .map(|(key, hours)| WorkbackTaskInput {
                id: (*key).into(),
                name: format!("Step {key}"),
                estimate_hours: *hours,
                depends_on: vec![],
            })
            .collect(),
        expected_updated_at: expected,
    }
}

fn start_of(result: &kuro_fetch_core::SchedulePlanResult, key: &str) -> String {
    let task = result.computed.tasks.iter().find(|t| t.id == key).unwrap();
    task.start_date.clone()
}

#[test]
fn scheduled_slices_hold_capacity_on_later_passes_without_double_counting() {
    let mut store = Store::open_in_memory().unwrap();
    let plan = store
        .save_workback_plan(wb_input(None, None, &[("a", 8)]))
        .unwrap();
    let first = store.schedule_workback_plan(&plan.id).unwrap();
    assert_eq!(start_of(&first, "a"), WB_MONDAY);

    let updated = Some(first.plan.updated_at.clone());
    let input = wb_input(Some(plan.id.clone()), updated, &[("a", 8), ("b", 8)]);
    store.save_workback_plan(input).unwrap();
    let second = store.schedule_workback_plan(&plan.id).unwrap();
    assert_eq!(second.created_block_ids.len(), 1);
    assert_eq!(
        start_of(&second, "b"),
        "2030-01-08",
        "b must not share Monday with a"
    );

    // Another plan sees both days as full; a pinned step's own slice is counted exactly once.
    let other = store
        .save_workback_plan(wb_input(None, None, &[("c", 8)]))
        .unwrap();
    let third = store.schedule_workback_plan(&other.id).unwrap();
    assert_eq!(start_of(&third, "c"), "2030-01-09");
}

#[test]
fn undo_refuses_to_revive_a_slice_replaced_by_a_newer_schedule() {
    let mut store = Store::open_in_memory().unwrap();
    let plan = store
        .save_workback_plan(wb_input(None, None, &[("big", 12)]))
        .unwrap();
    let old = store
        .schedule_workback_plan(&plan.id)
        .unwrap()
        .created_block_ids;
    assert_eq!(old.len(), 2);
    store.delete_block(&old[0]).unwrap();
    store.delete_block(&old[1]).unwrap();
    // Sibling slices from the same pass may come back together.
    assert!(store.list_activity(10).unwrap()[0].reversible);

    let fresh = store.schedule_workback_plan(&plan.id).unwrap();
    assert_eq!(fresh.created_block_ids.len(), 2);
    let activity = store.list_activity(10).unwrap();
    let (schedule, del_second, del_first) = (&activity[0], &activity[1], &activity[2]);
    assert!(schedule.reversible);
    assert!(!del_second.reversible && !del_first.reversible);
    let err = store.undo_activity_entry(del_first.seq).unwrap_err();
    assert!(
        matches!(&err, CoreError::Validation(m) if m.contains("another live schedule")),
        "{err:?}"
    );

    // Undo the replacement schedule and slice A alone: slice B stays deleted, and linear
    // redo of the replacement schedule must refuse to run while slice A from pass 1 is live.
    store.undo_activity_entry(schedule.seq).unwrap();
    store.undo_activity_entry(del_first.seq).unwrap();
    let redo_err = store.redo_last().unwrap_err();
    assert!(
        matches!(&redo_err, CoreError::Validation(m) if m.contains("another live schedule")),
        "{redo_err:?}"
    );
    assert!(store.list_activity(10).unwrap()[0].reversible);
    store.undo_activity_entry(del_second.seq).unwrap();
    let step = store
        .list_workback_plans()
        .unwrap()
        .remove(0)
        .steps
        .remove(0);
    assert_eq!(step.linked_block_id.as_ref(), Some(&old[1]));
}
