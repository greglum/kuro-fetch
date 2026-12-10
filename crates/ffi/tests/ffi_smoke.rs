use kuro_fetch_core::Store;
use kuro_fetch_ffi::{
    FfiAddBlockInput, FfiBlockKind, FfiDayKey, FfiExternalImportItem, FfiExternalLinkState,
    FfiUpdateSettingsInput, KuroEngine, KuroFfiError, validate_external_url,
};
use tempfile::tempdir;

#[test]
fn ffi_engine_roundtrips_crud_data_version_and_lock_free_cancel() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("ffi-test.db");
    let engine = KuroEngine::open(db.to_string_lossy().into_owned()).unwrap();

    let v0 = engine.get_data_version().unwrap();
    let week = engine.get_week("2026-12-07".into()).unwrap();
    assert_eq!(week.start_date, "2026-12-07");

    let blk = engine
        .add_block(FfiAddBlockInput {
            week_start: "2026-12-07".into(),
            day_key: FfiDayKey::Mon,
            kind: FfiBlockKind::Todo,
            text_md: "UniFFI check 30m".into(),
            minutes: None,
            goal_id: None,
        })
        .unwrap();
    assert_eq!(blk.minutes, Some(30));

    // Separate Store connection simulates external MCP writer.
    let mut external = Store::open(&db).unwrap();
    external.set_actor("mcp:codex");
    external
        .quick_capture(
            "External MCP item 15m",
            "2026-12-07",
            kuro_fetch_core::DayKey::Tue,
        )
        .unwrap();
    drop(external);

    let v1 = engine.get_data_version().unwrap();
    assert_ne!(v0, v1);

    let activity = engine.list_activity(5).unwrap();
    assert_eq!(activity[0].actor, "mcp:codex");

    // Pre-pagination activity filter still finds mcp entries after many desktop edits, and settings persist calendar_auto_sync.
    for idx in 0..6 {
        engine
            .quick_capture(
                format!("Desktop note {idx}"),
                "2026-12-07".into(),
                FfiDayKey::Thu,
            )
            .unwrap();
    }
    let mcp_only = engine
        .list_activity_filtered(5, Some("mcp".into()), Some(0))
        .unwrap();
    assert_eq!(mcp_only.len(), 1);
    assert_eq!(mcp_only[0].actor, "mcp:codex");

    let initial_settings = engine.read_settings().unwrap();
    assert!(!initial_settings.calendar_auto_sync);
    let updated_settings = engine
        .update_settings(FfiUpdateSettingsInput {
            calendar_auto_sync: Some(true),
            ..Default::default()
        })
        .unwrap();
    assert!(updated_settings.calendar_auto_sync);

    // Lock-free reserve + cancel + terminal shutdown work without touching Store lock.
    let seq = engine.reserve_ai_run().unwrap();
    engine.cancel_ai_plan();
    assert!(matches!(
        engine.run_ai_plan(
            seq,
            "2026-12-07".into(),
            "ollama".into(),
            None,
            "rebalance".into(),
            String::new(),
        ),
        Err(KuroFfiError::Cancelled)
    ));
    engine.shutdown_ai();
    assert!(matches!(
        engine.reserve_ai_run(),
        Err(KuroFfiError::Cancelled)
    ));
    assert!(validate_external_url("javascript:alert(1)".to_string()).is_err());
    assert!(matches!(
        engine.export_week_markdown("bad-date".into(), "/tmp/x.md".into()),
        Err(KuroFfiError::InvalidDate { .. })
    ));
}

#[test]
fn ffi_connector_roundtrip_obsidian_import_links_and_cancel() {
    let vault = tempdir().unwrap();
    std::fs::write(
        vault.path().join("Inbox.md"),
        "- [ ] Review connector bridge 25m ^conn-1\n",
    )
    .unwrap();
    std::fs::write(
        vault.path().join("Outline.md"),
        "# Phase 1\n- [ ] Wire Swift models 2h\n",
    )
    .unwrap();

    let engine = KuroEngine::open_in_memory().unwrap();
    let vault_path = vault.path().to_string_lossy().into_owned();
    let scan = engine
        .scan_obsidian_drafts(Some(vault_path.clone()))
        .unwrap();
    assert_eq!(scan.drafts.len(), 2);
    let inbox_draft = scan
        .drafts
        .iter()
        .find(|d| d.external_id.contains("^conn-1"))
        .expect("Inbox draft present");
    assert_eq!(inbox_draft.status, FfiExternalLinkState::New);
    assert_eq!(inbox_draft.minutes, Some(25));
    assert_eq!(inbox_draft.note_name.as_deref(), Some("Inbox"));
    assert_eq!(scan.note_limit, 2_000);

    // Unconfigured vault error is plain English with no raw Rust prefix.
    let empty_err = engine.scan_obsidian_drafts(None).unwrap_err();
    assert_eq!(
        empty_err.to_string(),
        "Choose your Obsidian vault to bring in open tasks"
    );

    let outline = engine
        .scan_obsidian_outline("Outline.md".into(), Some(vault_path.clone()))
        .unwrap();
    assert_eq!(outline.len(), 2);

    let import = engine
        .import_external_items(
            "2026-12-07".into(),
            "Pull Obsidian".into(),
            "connector:obsidian".into(),
            vec![FfiExternalImportItem {
                connector_id: scan.connector_id.clone(),
                source_kind: inbox_draft.source_kind.clone(),
                source_label: inbox_draft.source_label.clone(),
                external_id: inbox_draft.external_id.clone(),
                external_url: inbox_draft.external_url.clone(),
                text_md: inbox_draft.text_md.clone(),
                target_day: FfiDayKey::Tue,
                target_backlog: false,
                minutes: inbox_draft.minutes,
                due_date: None,
                goal_id: None,
                force_revive: false,
            }],
        )
        .unwrap();
    assert_eq!(import.added, 1);
    assert_eq!(import.created_block_ids.len(), 1);

    let links = engine
        .list_external_links_for_week("2026-12-07".into())
        .unwrap();
    assert_eq!(links.len(), 1);
    assert_eq!(links[0].block_id, import.created_block_ids[0]);

    let rescan = engine
        .scan_obsidian_drafts(Some(vault_path.clone()))
        .unwrap();
    let inbox_rescan = rescan
        .drafts
        .iter()
        .find(|d| d.external_id.contains("^conn-1"))
        .unwrap();
    assert_eq!(inbox_rescan.status, FfiExternalLinkState::Active);

    // One-click export into default "Kuro Fetch" subfolder inside configured vault.
    let updated = engine
        .update_settings(FfiUpdateSettingsInput {
            obsidian_dir: Some(vault_path),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(updated.obsidian_export_subdir, "Kuro Fetch");
    let exported = engine.export_week_to_obsidian("2026-12-07".into()).unwrap();
    assert!(
        exported
            .path
            .ends_with("Kuro Fetch/2026-12-07 Week Review.md")
    );

    let conn_seq = engine.reserve_connector_run().unwrap();
    assert!(conn_seq >= 1);
    engine.cancel_connector_run();
    assert!(matches!(
        engine.inspect_mcp_server_tools(
            conn_seq,
            "claude-code".into(),
            "missing-server".into(),
            "mcp:missing-000000000000".into(),
        ),
        Err(KuroFfiError::Cancelled)
    ));
    assert_eq!(
        validate_external_url("https://example.com/?q=ok&token=secret".into()).unwrap(),
        "https://example.com/?q=ok"
    );
}
