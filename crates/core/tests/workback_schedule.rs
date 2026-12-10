use kuro_fetch_core::{
    AddBlockInput, BlockKind, CoreError, DayKey, SaveWorkbackPlanInput, Store, WorkbackTaskInput,
    export::render_week_markdown, ops::merge_field_clocks, review::ICEBOX_START_DATE,
    week_math::next_hlc,
};
use rusqlite::{Connection, TransactionBehavior, params};

const WEEK: &str = "2030-01-07";

fn forward_input(
    id: Option<String>,
    expected_updated_at: Option<String>,
    steps: &[(&str, i64)],
) -> SaveWorkbackPlanInput {
    SaveWorkbackPlanInput {
        id,
        name: "Release".into(),
        anchor_date: WEEK.into(),
        mode: "forward".into(),
        holiday_dates: Vec::new(),
        steps: steps
            .iter()
            .map(|(key, hours)| WorkbackTaskInput {
                id: (*key).to_string(),
                name: format!("Step {key}"),
                estimate_hours: *hours,
                depends_on: Vec::new(),
            })
            .collect(),
        expected_updated_at,
    }
}

#[test]
fn oversized_stored_event_saturates_totals_and_blocks_workback_for_the_day() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workback.db");
    let mut store = Store::open(&path).unwrap();
    let add = |store: &mut Store, day_key, kind, text: &str, minutes| {
        store
            .add_block(AddBlockInput {
                week_start: WEEK.into(),
                day_key,
                kind,
                text_md: text.into(),
                minutes: Some(minutes),
                goal_id: None,
            })
            .unwrap()
    };
    let oversized = add(&mut store, DayKey::Mon, BlockKind::Event, "Long meeting", 1);
    let positive = add(
        &mut store,
        DayKey::Mon,
        BlockKind::Event,
        "Team meeting",
        60,
    );
    add(&mut store, DayKey::Tue, BlockKind::Todo, "Review", 30);

    let mut conn = Connection::open(&path).unwrap();
    conn.execute_batch("PRAGMA journal_mode = WAL; PRAGMA busy_timeout = 5000;")
        .unwrap();
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .unwrap();
    let previous_clocks: String = tx
        .query_row(
            "SELECT field_clocks FROM blocks WHERE id = ?1",
            [&oversized.id],
            |row| row.get(0),
        )
        .unwrap();
    let hlc = next_hlc();
    let clocks = merge_field_clocks(&previous_clocks, &[("minutes", &hlc)]);
    tx.execute(
        "UPDATE blocks SET minutes = ?1, updated_at = ?2, field_clocks = ?3 WHERE id = ?4",
        params![i64::MAX, hlc, clocks, oversized.id],
    )
    .unwrap();
    tx.commit().unwrap();

    let week = store.get_week(WEEK).unwrap();
    assert_eq!(week.days[0].day_key, DayKey::Mon);
    assert_eq!(week.days[0].planned_minutes, i64::MAX);
    assert_eq!(week.total_planned_minutes, i64::MAX);
    let input = forward_input(None, None, &[("release", 1)]);
    let plan = store
        .plan_workback(&input.steps, WEEK, "forward", &[], None)
        .unwrap();
    assert_eq!(plan.tasks[0].start_date, "2030-01-08");

    let goal = store.create_goal("Focus", 0).unwrap();
    for event in [oversized, positive] {
        store.set_block_goal(&event.id, Some(&goal.id)).unwrap();
    }
    let exact_week = "2029-12-31";
    for (week_start, large, expected, digest_hours, markdown_time) in [
        (
            exact_week,
            1_i64 << 53,
            (1_i64 << 53) + 1,
            "150119987579016.5",
            "150119987579016h33m",
        ),
        (
            WEEK,
            i64::MAX,
            i64::MAX,
            "153722867280912928.0",
            "153722867280912930h7m",
        ),
    ] {
        for minutes in [large, 1] {
            let task = store
                .add_block(AddBlockInput {
                    week_start: week_start.into(),
                    day_key: DayKey::Mon,
                    kind: BlockKind::Todo,
                    text_md: format!("Completed task ({minutes})"),
                    minutes: Some(minutes),
                    goal_id: Some(goal.id.clone()),
                })
                .unwrap();
            store.toggle_todo(&task.id).unwrap();
        }
        let balance = store.goal_balance(week_start).unwrap();
        assert_eq!(
            (balance[0].done_minutes, balance[0].done_count),
            (expected, 2)
        );
        let open = if week_start == WEEK { i64::MAX } else { 0 };
        assert_eq!((balance[0].open_minutes, balance[0].open_count), (open, 0));
        let digest = store.mine_week_digest(week_start).unwrap();
        assert!(digest.contains(&format!("2 tasks ({digest_hours}h completed)")));
        assert!(digest.contains(&format!("### Focus ({digest_hours}h)")));
        let markdown = render_week_markdown(&store.get_week(week_start).unwrap()).unwrap();
        assert!(markdown.contains(&format!("- **Focus:** {markdown_time}\n")));
        assert!(markdown.contains(&format!("**Planned:** {markdown_time} /")));
    }
    let archived = store.list_archived_weeks("2030-01-14").unwrap();
    assert_eq!(archived.len(), 2);
    assert_eq!(archived[0].start_date, WEEK);
    assert_eq!(archived[0].planned_minutes, i64::MAX);
    assert_eq!((archived[0].done_count, archived[0].open_count), (2, 1));
    assert_eq!(archived[1].start_date, exact_week);
    assert_eq!(archived[1].planned_minutes, (1_i64 << 53) + 1);
}

#[test]
fn partial_backlog_move_preserves_remaining_day_and_does_not_reallocate_linked_step() {
    let mut store = Store::open_in_memory().unwrap();
    let plan = store
        .save_workback_plan(forward_input(None, None, &[("big", 12)]))
        .unwrap();
    let first = store.schedule_workback_plan(&plan.id).unwrap();
    assert_eq!(first.created_block_ids.len(), 2);

    // Park the Tuesday 4h tail in backlog; Monday 8h remains held and the step stays linked.
    store
        .move_block_to_week(
            &first.created_block_ids[1],
            ICEBOX_START_DATE,
            DayKey::Notes,
        )
        .unwrap();

    let latest = store.list_workback_plans().unwrap().remove(0);
    store
        .save_workback_plan(forward_input(
            Some(plan.id.clone()),
            Some(latest.updated_at),
            &[("big", 12), ("extra", 4)],
        ))
        .unwrap();

    let second = store.schedule_workback_plan(&plan.id).unwrap();
    assert_eq!(second.skipped_already_scheduled, 1);
    assert_eq!(second.created_block_ids.len(), 1);
    let extra = second
        .computed
        .tasks
        .iter()
        .find(|t| t.id == "extra")
        .unwrap();
    assert_eq!(extra.start_date, "2030-01-08");
}

#[test]
fn all_backlog_linked_step_skips_capacity_allocation_for_dependents_and_siblings() {
    let mut store = Store::open_in_memory().unwrap();
    let plan = store
        .save_workback_plan(forward_input(None, None, &[("big", 12)]))
        .unwrap();
    let first = store.schedule_workback_plan(&plan.id).unwrap();
    for id in &first.created_block_ids {
        store
            .move_block_to_week(id, ICEBOX_START_DATE, DayKey::Notes)
            .unwrap();
    }

    let latest = store.list_workback_plans().unwrap().remove(0);
    store
        .save_workback_plan(forward_input(
            Some(plan.id.clone()),
            Some(latest.updated_at),
            &[("big", 12), ("extra", 4)],
        ))
        .unwrap();

    let second = store.schedule_workback_plan(&plan.id).unwrap();
    assert_eq!(second.skipped_already_scheduled, 1);
    assert_eq!(
        second
            .computed
            .tasks
            .iter()
            .find(|t| t.id == "extra")
            .unwrap()
            .start_date,
        WEEK
    );
}

#[test]
fn preview_and_schedule_share_workback_capacity_reservations() {
    let mut store = Store::open_in_memory().unwrap();
    let plan_a = store
        .save_workback_plan(forward_input(None, None, &[("a", 8)]))
        .unwrap();
    store.schedule_workback_plan(&plan_a.id).unwrap();

    let tasks_b = vec![WorkbackTaskInput {
        id: "b".into(),
        name: "Step b".into(),
        estimate_hours: 8,
        depends_on: Vec::new(),
    }];
    let preview_unsaved = store
        .plan_workback(&tasks_b, WEEK, "forward", &[], None)
        .unwrap();
    assert_eq!(preview_unsaved.tasks[0].start_date, "2030-01-08");

    let plan_b = store
        .save_workback_plan(forward_input(None, None, &[("b", 8)]))
        .unwrap();
    let scheduled_b = store.schedule_workback_plan(&plan_b.id).unwrap();
    assert_eq!(scheduled_b.computed.tasks[0].start_date, "2030-01-08");

    // Re-previewing saved plan B with its own plan_id must keep it on Tuesday without double-counting.
    let preview_saved = store
        .plan_workback_for_plan(Some(&plan_b.id), &tasks_b, WEEK, "forward", &[], None)
        .unwrap();
    assert_eq!(preview_saved.tasks[0].start_date, "2030-01-08");
}

#[test]
fn forward_schedule_rejects_unlinked_prereq_past_pinned_dependent_without_writes() {
    let mut store = Store::open_in_memory().unwrap();
    let plan = store
        .save_workback_plan(forward_input(None, None, &[("ship", 8)]))
        .unwrap();
    let first = store.schedule_workback_plan(&plan.id).unwrap();

    let blocks_before: Vec<String> = store
        .get_week(WEEK)
        .unwrap()
        .days
        .into_iter()
        .flat_map(|d| d.blocks.into_iter().map(|b| b.id))
        .collect();
    let activity_before = store.list_activity(50).unwrap().len();

    let edit_steps = vec![
        WorkbackTaskInput {
            id: "prep".into(),
            name: "Prep Step".into(),
            estimate_hours: 8,
            depends_on: Vec::new(),
        },
        WorkbackTaskInput {
            id: "ship".into(),
            name: "Step ship".into(),
            estimate_hours: 8,
            depends_on: vec!["prep".into()],
        },
    ];
    store
        .save_workback_plan(SaveWorkbackPlanInput {
            id: Some(plan.id.clone()),
            name: "Release".into(),
            anchor_date: WEEK.into(),
            mode: "forward".into(),
            holiday_dates: Vec::new(),
            steps: edit_steps.clone(),
            expected_updated_at: Some(first.plan.updated_at),
        })
        .unwrap();

    let Err(CoreError::Validation(preview_msg)) =
        store.plan_workback_for_plan(Some(&plan.id), &edit_steps, WEEK, "forward", &[], None)
    else {
        panic!("expected saved-plan preview validation error");
    };
    assert!(
        preview_msg.contains("Prep Step")
            && preview_msg.contains("Step ship")
            && preview_msg.contains("2030-01-08")
            && preview_msg.contains(WEEK)
    );

    let Err(CoreError::Validation(_)) = store.schedule_workback_plan(&plan.id) else {
        panic!("expected schedule_workback_plan validation error");
    };

    let blocks_after: Vec<String> = store
        .get_week(WEEK)
        .unwrap()
        .days
        .into_iter()
        .flat_map(|d| d.blocks.into_iter().map(|b| b.id))
        .collect();
    assert_eq!(blocks_after, blocks_before);
    assert_eq!(store.list_activity(50).unwrap().len(), activity_before);
    let saved = store.list_workback_plans().unwrap().remove(0);
    let prep = saved.steps.iter().find(|s| s.step_key == "prep").unwrap();
    assert!(prep.linked_block_id.is_none());
}
