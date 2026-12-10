use super::*;

#[test]
fn mcp_round3_tools_save_schedule_capture_and_list_activity() {
    let defs = tool_definitions();
    let mut store = Store::open_in_memory().unwrap();
    store.set_actor("mcp");
    let mut call = |name, args| {
        assert!(
            defs.as_array()
                .unwrap()
                .iter()
                .any(|tool| tool["name"] == name)
        );
        call_tool(&mut store, name, &args).unwrap()
    };
    let saved = call(
        "save_workback_plan",
        json!({
            "name": "Release", "anchorDate": "2030-01-07", "mode": "forward",
            "steps": [{ "id": "prep", "name": "Prepare release", "estimateHours": 1 }]
        }),
    );
    let id = &saved["id"];
    let scheduled = call("schedule_workback_plan", json!({ "planId": id }));
    let block_id = &scheduled["createdBlockIds"][0];
    assert!(block_id.is_string());
    let plans = call("list_workback_plans", json!({}));
    assert_eq!(&plans[0]["steps"][0]["linkedBlockId"], block_id);
    let captured = call(
        "quick_capture",
        json!({
            "raw": "@ Client review #123 45m",
            "referenceWeekStart": "2030-01-07", "defaultDay": "thu"
        }),
    );
    assert_eq!(captured["kind"], "event");
    assert_eq!(captured["dayKey"], "thu");
    assert_eq!(captured["textMd"], "Client review #123");
    assert_eq!(captured["minutes"], 45);
    let activity = call("list_activity", json!({ "limit": 2 }));
    assert_eq!(activity[0]["actor"], "mcp");
    assert_eq!(activity[0]["summary"], "Client review #123");
    assert_eq!(activity[1]["label"], "Schedule workback plan");
    assert_eq!(activity[1]["reversible"], true);
    assert_eq!(
        &call("delete_workback_plan", json!({ "planId": id }))["deleted"],
        id
    );
    assert_eq!(call("list_workback_plans", json!({})), json!([]));
}

#[test]
fn mcp_exposes_exact_44_unique_tools_and_supports_undo_close_day_and_workback() {
    let defs = tool_definitions();
    let arr = defs.as_array().expect("tools array");
    assert_eq!(arr.len(), 44, "expected 44 tools, got {}", arr.len());
    let names: std::collections::HashSet<&str> =
        arr.iter().filter_map(|t| t["name"].as_str()).collect();
    assert_eq!(names.len(), 44, "tool names must be unique");

    let mut store = Store::open_in_memory().expect("open");
    let added = call_tool(
        &mut store,
        "add_block",
        &json!({ "weekStart": "2026-12-07", "day": "mon", "text": "Draft spec 1h" }),
    )
    .expect("add");
    let block_id = added["id"].as_str().expect("id").to_string();

    let preview = call_tool(
        &mut store,
        "close_day",
        &json!({ "weekStart": "2026-12-07", "fromDay": "mon", "toDay": "tue", "confirmed": false }),
    )
    .expect("dry run");
    assert_eq!(preview["applied"], false);
    assert_eq!(preview["openBlockIds"].as_array().unwrap().len(), 1);

    let applied = call_tool(
        &mut store,
        "close_day",
        &json!({
            "weekStart": "2026-12-07", "fromDay": "mon", "toDay": "tue",
            "confirmed": true, "blockIds": preview["openBlockIds"].clone()
        }),
    )
    .expect("confirmed");
    assert_eq!(applied["applied"], true);

    let undone = call_tool(&mut store, "undo_last", &json!({})).expect("undo");
    assert_eq!(undone["undone"], "Close day");
    assert_eq!(undone["status"]["canRedo"], true);

    let redone = call_tool(&mut store, "redo_last", &json!({})).expect("redo");
    assert_eq!(redone["redone"], "Close day");

    let week = call_tool(
        &mut store,
        "get_week",
        &json!({ "weekStart": "2026-12-07" }),
    )
    .expect("week");
    let tue_blocks = week["days"][1]["blocks"].as_array().unwrap();
    assert_eq!(tue_blocks[0]["id"], block_id);

    let plan = call_tool(
        &mut store,
        "plan_workback",
        &json!({
            "anchorDate": "2026-12-11",
            "mode": "workback",
            "tasks": [
                { "id": "t1", "name": "Design", "estimateHours": 6, "dependsOn": [] },
                { "id": "t2", "name": "Build", "estimateHours": 8, "dependsOn": ["t1"] }
            ]
        }),
    )
    .expect("workback");
    assert_eq!(plan["tasks"].as_array().unwrap().len(), 2);
    for bad in [
        json!({ "anchorDate": "2026-12-11", "mode": "backward", "tasks": [] }),
        json!({ "anchorDate": "2026-12-11", "holidayDates": ["2026-12-10", 7], "tasks": [] }),
    ] {
        assert!(call_tool(&mut store, "plan_workback", &bad).is_err());
    }

    let goal = call_tool(
        &mut store,
        "create_goal",
        &json!({ "name": "AI Providers", "hue": 2 }),
    )
    .expect("create_goal");
    let goal_id = goal["id"].as_str().expect("goal id");
    let with_goal = call_tool(
        &mut store,
        "set_block_goal",
        &json!({ "blockId": block_id, "goalId": goal_id }),
    )
    .expect("set_block_goal");
    assert_eq!(with_goal["goalId"], goal_id);

    let with_mins = call_tool(
        &mut store,
        "set_block_minutes",
        &json!({ "blockId": block_id, "minutes": 75 }),
    )
    .expect("set_block_minutes");
    assert_eq!(with_mins["minutes"], 75);

    let activity = call_tool(&mut store, "list_activity", &json!({ "limit": 5 })).expect("list");
    let seq = activity[0]["seq"].as_i64().expect("seq");
    let reverted =
        call_tool(&mut store, "undo_activity_entry", &json!({ "seq": seq })).expect("undo entry");
    assert_eq!(reverted["seq"], seq);
}

#[test]
fn export_target_refuses_symlinks_including_directory_final_file() {
    let dir = tempfile::tempdir().unwrap();
    let (vault, outside) = (dir.path().join("vault"), dir.path().join("outside"));
    std::fs::create_dir_all(&vault).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    let secret = outside.join("secret.md");
    std::fs::write(&secret, "PRIVATE SECRET\n").unwrap();
    std::os::unix::fs::symlink(&outside, vault.join("link")).unwrap();
    std::os::unix::fs::symlink(&secret, vault.join("2030-01-07 Week Review.md")).unwrap();

    let mut store = Store::open_in_memory().expect("open");
    let obs = vault.to_str().unwrap();
    store
        .update_settings(None, None, None, None, Some(obs))
        .unwrap();
    assert!(export_target_in_vault(&store, &vault.join("weeks").join("w.json")).is_ok());
    assert!(export_target_in_vault(&store, &vault.join("link").join("w.json")).is_err());

    let reviews = vault.join("reviews");
    let exp = |s: &mut Store, p: &str| {
        let arg = json!({ "weekStart": "2030-01-07", "targetPath": p });
        call_tool(s, "export_week_markdown", &arg)
    };
    assert!(exp(&mut store, obs).is_err());
    assert_eq!(
        std::fs::read_to_string(&secret).unwrap(),
        "PRIVATE SECRET\n"
    );

    let first = exp(&mut store, reviews.to_str().unwrap()).unwrap();
    let out_file = std::path::PathBuf::from(first["path"].as_str().unwrap());
    std::fs::write(
        &out_file,
        format!(
            "{}Human reflection note.\n",
            std::fs::read_to_string(&out_file).unwrap()
        ),
    )
    .unwrap();
    let second = exp(&mut store, reviews.to_str().unwrap()).unwrap();
    assert_eq!(second["preservedNotes"], true);
    assert!(
        std::fs::read_to_string(&out_file)
            .unwrap()
            .contains("Human reflection note.")
    );
}

#[test]
fn wave_added_mcp_tools_roundtrip_and_settings_reject_restricted_keys() {
    let mut store = Store::open_in_memory().expect("open");
    store.set_actor("mcp:wave-test");

    let g = call_tool(
        &mut store,
        "create_goal",
        &json!({ "name": "Ops", "hue": 1 }),
    )
    .unwrap();
    let gid = g["id"].as_str().unwrap();
    let updated_g = call_tool(
        &mut store,
        "update_goal",
        &json!({ "goalId": gid, "name": "Platform", "hue": 3 }),
    )
    .unwrap();
    assert_eq!(updated_g["name"], "Platform");
    assert_eq!(updated_g["hue"], 3);
    call_tool(&mut store, "archive_goal", &json!({ "goalId": gid })).unwrap();
    let restored_g = call_tool(
        &mut store,
        "update_goal",
        &json!({ "goalId": gid, "archived": false }),
    )
    .unwrap();
    assert_eq!(restored_g["archived"], false);

    let rt = call_tool(
        &mut store,
        "add_routine",
        &json!({ "text": "Standup prep", "days": ["mon"], "minutes": 10 }),
    )
    .unwrap();
    let rid = rt["id"].as_str().unwrap();
    let rt2 = call_tool(
        &mut store,
        "update_routine",
        &json!({ "routineId": rid, "text": "Deep prep", "days": ["mon", "thu"], "minutes": 20, "goalId": gid }),
    )
    .unwrap();
    assert_eq!(rt2["textMd"], "Deep prep");
    assert_eq!(rt2["minutes"], 20);

    let w1 = "2030-01-07";
    call_tool(
        &mut store,
        "add_block",
        &json!({ "weekStart": w1, "day": "notes", "kind": "todo", "text": "Unfinished note todo" }),
    )
    .unwrap();
    let next_res = call_tool(
        &mut store,
        "start_next_week",
        &json!({ "currentWeekStart": w1 }),
    )
    .unwrap();
    assert_eq!(next_res["toWeekStart"], "2030-01-14");
    assert_eq!(next_res["carriedCount"], 1);

    let rev = call_tool(
        &mut store,
        "mark_week_reviewed",
        &json!({ "weekStart": w1, "reviewed": true }),
    )
    .unwrap();
    assert_eq!(rev["reviewed"], true);

    let ev = call_tool(
        &mut store,
        "add_block",
        &json!({ "weekStart": w1, "day": "wed", "kind": "event", "text": "**10:00** Design Sync" }),
    )
    .unwrap();
    let ev_id = ev["id"].as_str().unwrap();
    let preview = call_tool(
        &mut store,
        "prep_meetings",
        &json!({ "weekStart": w1, "apply": false }),
    )
    .unwrap();
    assert_eq!(preview["applied"], false);
    assert_eq!(preview["items"][0]["suggestedPrepDay"], "tue");
    let applied = call_tool(
        &mut store,
        "prep_meetings",
        &json!({ "weekStart": w1, "eventBlockIds": [ev_id], "apply": true }),
    )
    .unwrap();
    assert_eq!(applied["applied"], true);
    assert_eq!(applied["createdBlockIds"].as_array().unwrap().len(), 1);

    let safe_settings = call_tool(
        &mut store,
        "update_settings",
        &json!({ "theme": "dark", "dayHours": 7, "hideMeetingTimes": true }),
    )
    .unwrap();
    assert_eq!(safe_settings["theme"], "dark");
    assert_eq!(safe_settings["dayHours"], 7);
    assert_eq!(safe_settings["hideMeetingTimes"], true);

    for bad in [
        json!({ "obsidianDir": "/tmp/evil" }),
        json!({ "aiProvider": "claude" }),
        json!({ "aiOllamaUrl": "http://127.0.0.1:11434" }),
        json!({ "captureShortcut": "Cmd+K" }),
        json!({ "unknownKey": 1 }),
    ] {
        assert!(call_tool(&mut store, "update_settings", &bad).is_err());
    }
}

#[test]
fn mcp_set_week_reflection_and_new_settings_round_trip() {
    let mut store = Store::open_in_memory().unwrap();
    store.set_actor("mcp");
    let week = "2030-01-07";
    let saved = call_tool(
        &mut store,
        "set_week_reflection",
        &json!({ "weekStart": week, "reflection": "Shipped v7\r\n- calm week  \n\n" }),
    )
    .unwrap();
    assert_eq!(saved["reflectionMd"], "Shipped v7\n- calm week");
    let view = call_tool(&mut store, "get_week", &json!({ "weekStart": week })).unwrap();
    assert_eq!(view["reflectionMd"], "Shipped v7\n- calm week");
    let activity = call_tool(&mut store, "list_activity", &json!({ "limit": 1 })).unwrap();
    assert_eq!(activity[0]["label"], "Set weekly reflection");
    assert!(
        call_tool(
            &mut store,
            "set_week_reflection",
            &json!({ "weekStart": week })
        )
        .is_err()
    );

    for surface in ["linen", "cedar"] {
        let s = call_tool(
            &mut store,
            "update_settings",
            &json!({ "surface": surface, "soundEffects": surface == "linen" }),
        )
        .unwrap();
        assert_eq!(s["surface"], surface);
        assert_eq!(s["soundEffects"], surface == "linen");
    }
    for bad in [
        json!({ "surface": "neon" }),
        json!({ "soundEffects": "yes" }),
    ] {
        assert!(call_tool(&mut store, "update_settings", &bad).is_err());
    }
}
