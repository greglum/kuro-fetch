use kuro_fetch_core::{
    DayKey, SaveWorkbackPlanInput, Store, WorkbackTaskInput, review::ICEBOX_START_DATE,
};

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
