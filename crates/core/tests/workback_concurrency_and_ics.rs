use kuro_fetch_core::{
    CoreError, DayKey, SaveWorkbackPlanInput, Store, UpdateSettingsInput, WorkbackTaskInput,
    shift_week_start,
};
use rusqlite::Connection;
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

#[test]
fn wave1_workback_revisions_ics_reimport_and_week_shift() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("concurrent.db");
    let mut store_a = Store::open(&db_path).unwrap();
    let mut store_b = Store::open(&db_path).unwrap();

    // Multi-week shift covers negative, zero, multi-week positive, and overflow deltas.
    assert_eq!(shift_week_start("2030-01-09", -3).unwrap(), "2029-12-17");
    assert_eq!(shift_week_start("2030-01-09", 0).unwrap(), "2030-01-07");
    assert_eq!(shift_week_start("2030-01-07", 4).unwrap(), "2030-02-04");
    assert!(matches!(
        shift_week_start("2030-01-07", i64::MAX / 7),
        Err(CoreError::InvalidDate(_))
    ));
    assert!(matches!(
        shift_week_start("2030-01-07", i64::MIN / 7),
        Err(CoreError::InvalidDate(_))
    ));

    let initial = SaveWorkbackPlanInput {
        id: None,
        name: "Release".into(),
        anchor_date: "2030-01-14".into(),
        mode: "forward".into(),
        holiday_dates: vec![],
        steps: vec![
            WorkbackTaskInput {
                id: "s1".into(),
                name: "Draft".into(),
                estimate_hours: 2,
                depends_on: vec![],
            },
            WorkbackTaskInput {
                id: "s2".into(),
                name: "Review".into(),
                estimate_hours: 3,
                depends_on: vec!["s1".into()],
            },
        ],
        expected_updated_at: None,
    };
    let r0 = store_a.save_workback_plan(initial.clone()).unwrap();
    let _loaded_by_b = store_b.list_workback_plans().unwrap();

    // True no-op save leaves updated_at unchanged.
    let noop_input = SaveWorkbackPlanInput {
        id: Some(r0.id.clone()),
        expected_updated_at: Some(r0.updated_at.clone()),
        ..initial.clone()
    };
    let after_noop = store_a.save_workback_plan(noop_input).unwrap();
    assert_eq!(after_noop.updated_at, r0.updated_at);

    // Step-only edit (plan header unchanged) advances updated_at; stale second writer fails.
    let mut edit_a = SaveWorkbackPlanInput {
        id: Some(r0.id.clone()),
        expected_updated_at: Some(r0.updated_at.clone()),
        ..initial.clone()
    };
    edit_a.steps[1].name = "Review with Team".into();
    let r1 = store_a.save_workback_plan(edit_a).unwrap();
    assert!(r1.updated_at > r0.updated_at);

    let mut stale_b = SaveWorkbackPlanInput {
        id: Some(r0.id.clone()),
        expected_updated_at: Some(r0.updated_at.clone()),
        ..initial
    };
    stale_b.steps[1].name = "Stale overwrite".into();
    assert!(matches!(
        store_b.save_workback_plan(stale_b),
        Err(CoreError::Validation(_))
    ));
    let current = store_b.list_workback_plans().unwrap();
    assert_eq!(current[0].steps[1].name, "Review with Team");

    // Scheduling advances both updated_at and field_clocks['steps'], rejecting stale r1 saves.
    let sched = store_a.schedule_workback_plan(&r0.id).unwrap();
    assert!(sched.plan.updated_at > r1.updated_at);
    let raw = Connection::open(&db_path).unwrap();
    let clocks_raw: String = raw
        .query_row(
            "SELECT field_clocks FROM workback_plans WHERE id = ?1",
            [&r0.id],
            |row| row.get(0),
        )
        .unwrap();
    let clocks: Value = serde_json::from_str(&clocks_raw).unwrap();
    assert_eq!(
        clocks["steps"].as_str(),
        Some(sched.plan.updated_at.as_str())
    );

    let mut stale_after_sched = SaveWorkbackPlanInput {
        id: Some(r0.id.clone()),
        name: "Release".into(),
        anchor_date: "2030-01-14".into(),
        mode: "forward".into(),
        holiday_dates: vec![],
        steps: r1
            .steps
            .iter()
            .map(|s| WorkbackTaskInput {
                id: s.step_key.clone(),
                name: s.name.clone(),
                estimate_hours: s.estimate_hours,
                depends_on: s.depends_on.clone(),
            })
            .collect(),
        expected_updated_at: Some(r1.updated_at),
    };
    assert!(matches!(
        store_b.save_workback_plan(stale_after_sched.clone()),
        Err(CoreError::Validation(_))
    ));
    stale_after_sched.expected_updated_at = Some(sched.plan.updated_at);
    assert!(store_b.save_workback_plan(stale_after_sched).is_ok());

    // ICS re-import preserves block identity and user-edited minutes.
    let ics1 = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:reimport-1\r\nSUMMARY:Sync\r\nDTSTART:20300107T100000Z\r\nDTEND:20300107T103000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
    let imp1 = store_a.import_ics("2030-01-07", ics1).unwrap();
    assert_eq!(imp1.added, 1);
    let wk = store_a.get_week("2030-01-07").unwrap();
    let ev = wk
        .days
        .iter()
        .flat_map(|d| d.blocks.iter())
        .find(|b| b.kind == kuro_fetch_core::BlockKind::Event)
        .unwrap()
        .clone();
    store_a.set_block_minutes(&ev.id, Some(45)).unwrap();

    let ics2 = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:reimport-1\r\nSUMMARY:Sync Extended\r\nDTSTART:20300107T100000Z\r\nDTEND:20300107T110000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
    let imp2 = store_a.import_ics("2030-01-07", ics2).unwrap();
    assert_eq!((imp2.added, imp2.updated), (0, 1));
    let wk2 = store_a.get_week("2030-01-07").unwrap();
    let ev2 = wk2
        .days
        .iter()
        .flat_map(|d| d.blocks.iter())
        .find(|b| b.id == ev.id)
        .unwrap();
    assert_eq!(ev2.minutes, Some(45));
    assert!(ev2.text_md.contains("Sync Extended"));

    // export_week_markdown_in_root blocks file & directory symlinks and preserves human notes.
    let vault = dir.path().join("vault");
    let outside = dir.path().join("outside");
    std::fs::create_dir_all(&vault).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    let secret = outside.join("secret.md");
    std::fs::write(&secret, "SECRET\n").unwrap();
    std::os::unix::fs::symlink(&secret, vault.join("2030-01-07 Week Review.md")).unwrap();
    std::os::unix::fs::symlink(&outside, vault.join("dir_link")).unwrap();
    let vault_str = vault.to_string_lossy().into_owned();
    assert!(matches!(
        store_a.export_week_markdown_in_root(
            "2030-01-07".into(),
            vault_str.clone(),
            vault_str.clone()
        ),
        Err(CoreError::Validation(_))
    ));
    let nested_symlink_target = vault
        .join("dir_link")
        .join("sub")
        .join("2030-01-07 Week Review.md")
        .to_string_lossy()
        .into_owned();
    assert!(matches!(
        store_a.export_week_markdown_in_root(
            "2030-01-07".into(),
            vault_str.clone(),
            nested_symlink_target,
        ),
        Err(CoreError::Validation(_))
    ));
    assert!(!outside.join("sub").exists());
    let safe_dir = vault.join("sub").to_string_lossy().into_owned();
    let first = store_a
        .export_week_markdown_in_root("2030-01-07".into(), vault_str.clone(), safe_dir.clone())
        .unwrap();
    let out_path = std::path::PathBuf::from(&first.path);
    std::fs::write(
        &out_path,
        format!(
            "{}Kept reflection.\n",
            std::fs::read_to_string(&out_path).unwrap()
        ),
    )
    .unwrap();
    let second = store_a
        .export_week_markdown_in_root("2030-01-07".into(), vault_str, safe_dir)
        .unwrap();
    assert!(second.preserved_notes);
    assert!(
        std::fs::read_to_string(&out_path)
            .unwrap()
            .contains("Kept reflection.")
    );
}
