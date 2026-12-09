use kuro_fetch_core::{
    CoreError, DayKey, SaveWorkbackPlanInput, Store, UpdateSettingsInput, WorkbackTaskInput,
};
use serde_json::{Value, json};
use tempfile::tempdir;

const WEEK: &str = "2030-01-07";

#[test]
fn round4_workback_links_splits_and_backlog_remap() {
    let dir = tempdir().unwrap();
    let store_path = dir.path().join("wb.db");
    let mut store = Store::open(&store_path).unwrap();
    let other = Store::open(&store_path).unwrap();
    store
        .quick_capture("@ Morning block 7h", "2030-01-14", DayKey::Mon)
        .unwrap();

    let mut plan = SaveWorkbackPlanInput {
        id: None,
        name: "Launch".into(),
        anchor_date: "2030-01-14".into(),
        mode: "forward".into(),
        holiday_dates: vec![],
        steps: vec![
            WorkbackTaskInput {
                id: "prep".into(),
                name: "Prep".into(),
                estimate_hours: 1,
                depends_on: vec![],
            },
            WorkbackTaskInput {
                id: "ship".into(),
                name: "Ship release".into(),
                estimate_hours: 4,
                depends_on: vec!["prep".into()],
            },
        ],
        expected_updated_at: None,
    };
    let created = store.save_workback_plan(plan.clone()).unwrap();
    let sched = store.schedule_workback_plan(&created.id).unwrap();
    // 7h booked Monday leaves 1h -> Prep takes Mon (1h), Ship takes Tue (4h) = 2 blocks total.
    assert_eq!(sched.created_block_ids.len(), 2);

    // Move Prep to Backlog and re-check backlog sentinel remap ('backlog', never '1970-01-05').
    let prep_block = sched.created_block_ids[0].clone();
    store
        .move_block_to_week(&prep_block, "backlog", DayKey::Notes)
        .unwrap();
    let plans = other.list_workback_plans().unwrap();
    assert_eq!(
        plans[0].steps[0].linked_week_start.as_deref(),
        Some("backlog")
    );

    // Updating existing plan without expectedUpdatedAt fails; supplying current succeeds.
    plan.id = Some(created.id.clone());
    assert!(matches!(
        store.save_workback_plan(plan.clone()),
        Err(CoreError::Validation(_))
    ));
    plan.expected_updated_at = Some(plans[0].updated_at.clone());
    assert!(store.save_workback_plan(plan).is_ok());

    // Partial-day multi-day split test with a single 4h step on Monday with 7h booked.
    let mut split_input = SaveWorkbackPlanInput {
        id: None,
        name: "Split".into(),
        anchor_date: "2030-01-14".into(),
        mode: "forward".into(),
        holiday_dates: vec![],
        steps: vec![WorkbackTaskInput {
            id: "s1".into(),
            name: "Split step".into(),
            estimate_hours: 4,
            depends_on: vec![],
        }],
        expected_updated_at: None,
    };
    let split_saved = store.save_workback_plan(split_input.clone()).unwrap();
    let split_res = store.schedule_workback_plan(&split_saved.id).unwrap();
    assert_eq!(split_res.created_block_ids.len(), 2);
    let wk = store.get_week("2030-01-14").unwrap();
    let b1 = wk.days[0]
        .blocks
        .iter()
        .find(|b| b.id == split_res.created_block_ids[0])
        .unwrap();
    let b2 = wk.days[1]
        .blocks
        .iter()
        .find(|b| b.id == split_res.created_block_ids[1])
        .unwrap();
    assert_eq!(
        (b1.text_md.as_str(), b1.minutes),
        ("Split step (1/2)", Some(60))
    );
    assert_eq!(
        (b2.text_md.as_str(), b2.minutes),
        ("Split step (2/2)", Some(180))
    );
    split_input.id = Some(split_saved.id.clone());
    split_input.expected_updated_at = Some(split_res.plan.updated_at);
    assert!(store.save_workback_plan(split_input).is_ok());
}

#[test]
fn round4_pinned_dep_milestone_and_undo_hardening() {
    let dir = tempdir().unwrap();
    let mut desktop = Store::open(&dir.path().join("u.db")).unwrap();
    let mut mcp = Store::open(&dir.path().join("u.db")).unwrap();
    mcp.set_actor("mcp");

    // Scheduling a 0h milestone whose name ends in 15m preserves title and minutes=None.
    let milestone = desktop
        .save_workback_plan(SaveWorkbackPlanInput {
            id: None,
            name: "Milestone".into(),
            anchor_date: WEEK.into(),
            mode: "forward".into(),
            holiday_dates: vec![],
            steps: vec![
                WorkbackTaskInput {
                    id: "prep".into(),
                    name: "Prep".into(),
                    estimate_hours: 1,
                    depends_on: vec![],
                },
                WorkbackTaskInput {
                    id: "tag".into(),
                    name: "Cut tag 15m".into(),
                    estimate_hours: 0,
                    depends_on: vec!["prep".into()],
                },
            ],
            expected_updated_at: None,
        })
        .unwrap();
    let sched = desktop.schedule_workback_plan(&milestone.id).unwrap();
    let prep_id = sched.created_block_ids[0].clone();
    // Add unlinked dependent AFTER moving Prep to next Monday (2030-01-14).
    desktop
        .move_block_to_week(&prep_id, "2030-01-14", DayKey::Mon)
        .unwrap();
    let mut with_ship = SaveWorkbackPlanInput {
        id: Some(milestone.id.clone()),
        name: "Milestone".into(),
        anchor_date: WEEK.into(),
        mode: "forward".into(),
        holiday_dates: vec![],
        steps: vec![
            WorkbackTaskInput {
                id: "prep".into(),
                name: "Prep".into(),
                estimate_hours: 1,
                depends_on: vec![],
            },
            WorkbackTaskInput {
                id: "tag".into(),
                name: "Cut tag 15m".into(),
                estimate_hours: 0,
                depends_on: vec!["prep".into()],
            },
            WorkbackTaskInput {
                id: "ship".into(),
                name: "Follow-up".into(),
                estimate_hours: 1,
                depends_on: vec!["prep".into()],
            },
        ],
        expected_updated_at: Some(sched.plan.updated_at.clone()),
    };
    let updated = desktop.save_workback_plan(with_ship.clone()).unwrap();
    let res2 = desktop.schedule_workback_plan(&updated.id).unwrap();
    assert_eq!(
        res2.plan.steps[2].linked_week_start.as_deref(),
        Some("2030-01-14")
    );
    let tag_blk = desktop.get_week(WEEK).unwrap().days[0]
        .blocks
        .iter()
        .find(|b| b.id == sched.created_block_ids[1])
        .unwrap()
        .clone();
    assert_eq!(
        (tag_blk.text_md.as_str(), tag_blk.minutes),
        ("Cut tag 15m", None)
    );
    with_ship.expected_updated_at = Some(res2.plan.updated_at);
    desktop.delete_workback_plan(&milestone.id).unwrap();

    // Add -> Edit -> Restore keeps Add non-reversible until later edits undo; out-of-order undo leaves redo clean.
    let blk = desktop.quick_capture("Alpha", WEEK, DayKey::Mon).unwrap();
    let add_seq = desktop.list_activity(1).unwrap()[0].seq;
    mcp.update_block_text(&blk.id, "Beta").unwrap();
    let dur = desktop.set_block_minutes(&blk.id, Some(30)).unwrap();
    assert_eq!((dur.text_md.as_str(), dur.minutes), ("Beta", Some(30)));
    mcp.update_block_text(&blk.id, "Alpha").unwrap();
    assert!(
        !desktop
            .list_activity(10)
            .unwrap()
            .into_iter()
            .find(|e| e.seq == add_seq)
            .unwrap()
            .reversible
    );
    assert!(desktop.undo_activity_entry(add_seq).is_err());
    for _ in 0..3 {
        desktop.undo_last().unwrap();
    }
    assert_eq!(desktop.undo_activity_entry(add_seq).unwrap(), "Add item");
    assert!(desktop.undo_status().unwrap().can_redo);

    // Out-of-order revert of an older unrelated entry must not pollute can_redo.
    let a = desktop.quick_capture("First", WEEK, DayKey::Tue).unwrap();
    let a_seq = desktop.list_activity(1).unwrap()[0].seq;
    let _b = desktop.quick_capture("Second", WEEK, DayKey::Wed).unwrap();
    assert_eq!(desktop.undo_activity_entry(a_seq).unwrap(), "Add item");
    assert!(!desktop.undo_status().unwrap().can_redo);
    assert_eq!(desktop.redo_last().unwrap(), None);
    let _ = a;

    // Legacy look='modern' settings compatibility, surface persistence, & schemaVersion 3 snapshot check.
    let s = desktop
        .update_settings(None, Some("modern"), None, None, None, None)
        .unwrap();
    assert_eq!(
        (s.density.as_str(), s.surface.as_str()),
        ("compact", "slate")
    );
    let ocean = desktop
        .apply_settings_patch(UpdateSettingsInput {
            surface: Some("oceanic".into()),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(ocean.surface, "oceanic");
    assert_eq!(desktop.get_week(WEEK).unwrap().settings.surface, "oceanic");
    assert!(matches!(
        desktop.apply_settings_patch(UpdateSettingsInput {
            surface: Some("neon".into()),
            ..Default::default()
        }),
        Err(CoreError::Validation(_))
    ));
    let snap: Value = serde_json::from_str(&desktop.export_json_snapshot().unwrap()).unwrap();
    assert_eq!(json!(snap["schemaVersion"]), json!(3));
}
