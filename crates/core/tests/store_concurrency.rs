//! A second connection sees desktop writes, and a write waits out another connection's lock.
use kuro_fetch_core::{AddBlockInput, BlockKind, DayKey, Store};
use rusqlite::{Connection, TransactionBehavior};
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::mpsc;
use std::time::Duration;
use tempfile::tempdir;

#[test]
fn persistent_connection_observes_external_writer_via_data_version_and_field_scoped_writes() {
    let dir = tempdir().expect("tempdir");
    let db_path = dir.path().join("kuro-fetch.db");

    let mut desktop = Store::open(&db_path).expect("desktop open");
    let mut mcp = Store::open(&db_path).expect("mcp open");

    let block = desktop
        .add_block(AddBlockInput {
            week_start: "2026-12-07".into(),
            day_key: DayKey::Mon,
            kind: BlockKind::Todo,
            text_md: "Draft Phase 1 spec".into(),
            minutes: Some(60),
            goal_id: None,
        })
        .expect("desktop add");

    let v_before = desktop.data_version().expect("v before");
    mcp.update_block_text(&block.id, "Finalize Phase 1 spec")
        .expect("mcp text update");
    let v_after = desktop.data_version().expect("v after");
    assert!(
        v_after > v_before,
        "PRAGMA data_version must advance on external commit"
    );

    let inspect = Connection::open(&db_path).expect("inspect open");
    let mode: String = inspect
        .query_row("PRAGMA journal_mode", [], |r| r.get(0))
        .expect("journal_mode");
    assert_eq!(mode.to_ascii_lowercase(), "wal");

    let before_clocks_raw: String = inspect
        .query_row(
            "SELECT field_clocks FROM blocks WHERE id = ?1",
            [block.id.as_str()],
            |r| r.get(0),
        )
        .expect("before field_clocks");
    let before_clocks: BTreeMap<String, Value> =
        serde_json::from_str(&before_clocks_raw).expect("parse before field_clocks");
    drop(inspect);

    // Hold an Immediate write lock briefly in another connection to verify Store::open rides out contention under its configured busy_timeout.
    let (locked_tx, locked_rx) = mpsc::sync_channel(0);
    let contender_path = db_path.clone();
    let contender = std::thread::spawn(move || {
        let mut conn = Connection::open(&contender_path).expect("contender open");
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .expect("contender immediate lock");
        locked_tx.send(()).expect("signal locked");
        std::thread::sleep(Duration::from_millis(60));
        tx.commit().expect("contender commit");
    });
    locked_rx.recv().expect("wait locked");

    let toggled = desktop.toggle_todo(&block.id).expect("desktop toggle");
    contender.join().expect("contender join");

    assert!(toggled.done);
    assert_eq!(toggled.text_md, "Finalize Phase 1 spec");
    assert_eq!(toggled.minutes, Some(60));

    let inspect_after = Connection::open(&db_path).expect("inspect after");
    let (db_minutes, after_clocks_raw): (Option<i64>, String) = inspect_after
        .query_row(
            "SELECT minutes, field_clocks FROM blocks WHERE id = ?1",
            [block.id.as_str()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .expect("after field_clocks");
    assert_eq!(db_minutes, Some(60));
    let after_clocks: BTreeMap<String, Value> =
        serde_json::from_str(&after_clocks_raw).expect("parse after field_clocks");
    assert_eq!(
        after_clocks.get("done").and_then(Value::as_str),
        Some(toggled.updated_at.as_str())
    );
    assert_ne!(after_clocks.get("done"), before_clocks.get("done"));
    for key in [
        "day_key",
        "kind",
        "text_md",
        "minutes",
        "goal_id",
        "sort_key",
        "user_edited_text",
    ] {
        assert_eq!(
            after_clocks.get(key),
            before_clocks.get(key),
            "field_clocks[{key}] must stay unchanged on toggle_todo"
        );
    }
}
