use kuro_fetch_core::Store;
use kuro_fetch_ffi::{
    FfiAddBlockInput, FfiBlockKind, FfiDayKey, KuroEngine, KuroFfiError, validate_external_url,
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
