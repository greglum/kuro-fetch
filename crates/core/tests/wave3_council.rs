use kuro_fetch_core::export::SUMMARY_END_SENTINEL;
use kuro_fetch_core::{AddRoutineInput, CoreError, DayKey, Store, UpdateSettingsInput};
use rusqlite::{Connection, TransactionBehavior};
use serde_json::Value;
use tempfile::tempdir;

const WEEK: &str = "2030-01-07";
const LEGACY_SENTINEL: &str = "<!-- weekmark:summary:end -->";

fn week_clocks(path: &std::path::Path, start: &str) -> Value {
    let conn = Connection::open(path).unwrap();
    let raw: String = conn
        .query_row(
            "SELECT field_clocks FROM weeks WHERE start_date = ?1",
            [start],
            |r| r.get(0),
        )
        .unwrap();
    serde_json::from_str(&raw).unwrap()
}

#[test]
fn v6_to_v7_migration_preserves_data_and_adds_reflection() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("v6.db");
    {
        let mut store = Store::open(&path).unwrap();
        store.set_intention(WEEK, "Keep focus").unwrap();
        store
            .quick_capture("Existing note", WEEK, DayKey::Mon)
            .unwrap();
    }
    {
        let mut conn = Connection::open(&path).unwrap();
        kuro_fetch_core::schema::apply_pragmas(&conn).unwrap();
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .unwrap();
        tx.execute_batch(
            "ALTER TABLE weeks DROP COLUMN reflection_md;
             DELETE FROM schema_migrations WHERE version = 7;",
        )
        .unwrap();
        tx.commit().unwrap();
    }

    let mut reopened = Store::open(&path).unwrap();
    let week = reopened.get_week(WEEK).unwrap();
    assert_eq!(week.intention, "Keep focus");
    assert_eq!(week.reflection_md, "");
    assert_eq!(week.days[0].blocks[0].text_md, "Existing note");
    let ver: i64 = Connection::open(&path)
        .unwrap()
        .query_row("SELECT MAX(version) FROM schema_migrations", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(ver, 7);
    reopened.set_week_reflection(WEEK, "Calm week").unwrap();
    assert_eq!(reopened.get_week(WEEK).unwrap().reflection_md, "Calm week");
}

#[test]
fn snapshot_v4_round_trips_reflection_surfaces_and_sound_and_v3_still_restores() {
    let dir = tempdir().unwrap();
    let src_path = dir.path().join("src.db");
    let mut src = Store::open(&src_path).unwrap();
    src.apply_settings_patch(UpdateSettingsInput {
        surface: Some("cedar".into()),
        sound_effects: Some(true),
        ..Default::default()
    })
    .unwrap();
    src.set_week_reflection(WEEK, "Wins:\n- shipped v7")
        .unwrap();
    let json = src.export_json_snapshot().unwrap();
    let snap: Value = serde_json::from_str(&json).unwrap();
    assert_eq!(snap["schemaVersion"], 4);
    assert_eq!(snap["settings"]["soundEffects"], true);
    assert_eq!(snap["settings"]["surface"], "cedar");
    let week = snap["weeks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|w| w["startDate"] == WEEK)
        .unwrap();
    assert_eq!(week["reflectionMd"], "Wins:\n- shipped v7");

    let dst_path = dir.path().join("dst.db");
    let mut dst = Store::open(&dst_path).unwrap();
    dst.restore_json_snapshot(&json, None).unwrap();
    let settings = dst.read_settings().unwrap();
    assert_eq!(settings.surface, "cedar");
    assert!(settings.sound_effects);
    assert_eq!(
        dst.get_week(WEEK).unwrap().reflection_md,
        "Wins:\n- shipped v7"
    );
    assert!(week_clocks(&dst_path, WEEK).get("reflection_md").is_some());

    let v3 = r#"{
        "schemaVersion": 3,
        "settings": { "theme": "dark", "surface": "linen", "dayHours": 6 },
        "weeks": [{ "id": "w1", "startDate": "2030-01-07", "intention": "Old", "updatedAt": "2030-01-07T00:00:00Z" }]
    }"#;
    dst.restore_json_snapshot(v3, None).unwrap();
    let settings = dst.read_settings().unwrap();
    assert_eq!(settings.surface, "linen");
    assert!(!settings.sound_effects);
    let restored = dst.get_week(WEEK).unwrap();
    assert_eq!(restored.intention, "Old");
    assert_eq!(restored.reflection_md, "");

    for bad in [
        v3.replace("\"linen\"", "\"neon\""),
        v3.replace("\"schemaVersion\": 3", "\"schemaVersion\": 5"),
    ] {
        assert!(matches!(
            dst.restore_json_snapshot(&bad, None),
            Err(CoreError::Validation(_))
        ));
    }
    let settings = dst.read_settings().unwrap();
    assert_eq!(settings.surface, "linen");
}

#[test]
fn reflection_undo_is_independent_of_intention_and_guards_conflicts() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("reflect.db");
    let mut desktop = Store::open(&path).unwrap();
    let mut mcp = Store::open(&path).unwrap();
    mcp.set_actor("mcp:codex");

    assert_eq!(
        desktop
            .set_week_reflection(WEEK, "\r\n  \nWin one  \r\n  - nested\r\n\n")
            .unwrap(),
        "Win one  \n  - nested"
    );
    let reflection_seq = desktop.list_activity(1).unwrap()[0].seq;
    assert_eq!(
        desktop.list_activity(1).unwrap()[0].label,
        "Set weekly reflection"
    );
    desktop.set_intention(WEEK, "Ship v7").unwrap();

    // Undoing the older reflection entry works because intention edits touch another key.
    assert_eq!(
        desktop.undo_activity_entry(reflection_seq).unwrap(),
        "Set weekly reflection"
    );
    let week = desktop.get_week(WEEK).unwrap();
    assert_eq!(week.reflection_md, "");
    assert_eq!(week.intention, "Ship v7");

    assert_eq!(
        desktop.undo_last().unwrap().as_deref(),
        Some("Set week objective")
    );
    let week = desktop.get_week(WEEK).unwrap();
    assert_eq!(week.intention, "");
    assert_eq!(week.reflection_md, "");
    // Each redo restores only its own field.
    assert_eq!(
        desktop.redo_last().unwrap().as_deref(),
        Some("Set weekly reflection")
    );
    let week = desktop.get_week(WEEK).unwrap();
    assert_eq!(week.reflection_md, "Win one  \n  - nested");
    assert_eq!(week.intention, "");
    assert_eq!(
        desktop.redo_last().unwrap().as_deref(),
        Some("Set week objective")
    );
    let week = desktop.get_week(WEEK).unwrap();
    assert_eq!(week.reflection_md, "Win one  \n  - nested");
    assert_eq!(week.intention, "Ship v7");

    desktop.set_week_reflection(WEEK, "Second pass").unwrap();
    let seq = desktop.list_activity(1).unwrap()[0].seq;
    let before = desktop.list_activity(50).unwrap().len();
    desktop
        .set_week_reflection(WEEK, "Second pass  \n")
        .unwrap();
    assert_eq!(desktop.list_activity(50).unwrap().len(), before);

    mcp.set_week_reflection(WEEK, "Agent rewrite").unwrap();
    assert!(desktop.undo_activity_entry(seq).is_err());
    assert_eq!(
        desktop.get_week(WEEK).unwrap().reflection_md,
        "Agent rewrite"
    );
    assert_eq!(desktop.get_week(WEEK).unwrap().intention, "Ship v7");
}

#[test]
fn reflection_exports_above_sentinel_with_forged_markers_escaped() {
    let dir = tempdir().unwrap();
    let mut store = Store::open_in_memory().unwrap();
    store
        .quick_capture("Plan launch", WEEK, DayKey::Mon)
        .unwrap();
    store
        .set_week_reflection(
            WEEK,
            &format!("Big win\n{SUMMARY_END_SENTINEL}\n  {LEGACY_SENTINEL}\nLast line"),
        )
        .unwrap();

    let md = store.render_week_markdown(WEEK).unwrap();
    let heading = md.find("## Weekly Wins & Highlights").unwrap();
    let sentinel_lines: Vec<_> = md
        .lines()
        .filter(|l| matches!(l.trim(), SUMMARY_END_SENTINEL | LEGACY_SENTINEL))
        .collect();
    assert_eq!(sentinel_lines, vec![SUMMARY_END_SENTINEL]);
    assert!(heading < md.rfind(SUMMARY_END_SENTINEL).unwrap());
    assert!(md.contains("Big win\n\\<!-- kuro-fetch:summary:end -->\n"));
    assert!(md.contains("  \\<!-- weekmark:summary:end -->\nLast line\n"));

    let first = store.export_week_markdown(WEEK, dir.path()).unwrap();
    assert!(!first.preserved_notes);
    let body = std::fs::read_to_string(&first.path).unwrap();
    let marker = format!("\n{SUMMARY_END_SENTINEL}\n");
    let (summary, tail) = body.split_once(&marker).unwrap();
    assert!(summary.contains("## Weekly Wins & Highlights"));
    assert!(tail.contains("## Reflections"));

    std::fs::write(&first.path, format!("{body}My private notes\n")).unwrap();
    store.set_week_reflection(WEEK, "Fresh highlight").unwrap();
    let second = store.export_week_markdown(WEEK, dir.path()).unwrap();
    assert!(second.preserved_notes);
    let body = std::fs::read_to_string(&second.path).unwrap();
    let (summary, tail) = body.split_once(&marker).unwrap();
    assert!(summary.contains("Fresh highlight"));
    assert!(!body.contains("Big win"));
    assert!(tail.contains("## Reflections") && tail.contains("My private notes"));

    store.set_week_reflection(WEEK, "  \n ").unwrap();
    let cleared = store.render_week_markdown(WEEK).unwrap();
    assert!(!cleared.contains("## Weekly Wins & Highlights"));
}

#[test]
fn peek_week_reads_without_creating_rows_or_seeding_routines() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("peek.db");
    let mut store = Store::open(&path).unwrap();
    store
        .add_routine(AddRoutineInput {
            text_md: "Standup".into(),
            days: vec![DayKey::Mon],
            minutes: Some(15),
            goal_id: None,
        })
        .unwrap();
    let counts = || -> (i64, i64) {
        let conn = Connection::open(&path).unwrap();
        let weeks = conn
            .query_row("SELECT COUNT(*) FROM weeks", [], |r| r.get(0))
            .unwrap();
        let blocks = conn
            .query_row("SELECT COUNT(*) FROM blocks", [], |r| r.get(0))
            .unwrap();
        (weeks, blocks)
    };

    let before = counts();
    let undo_before = store.undo_status().unwrap();
    assert!(store.peek_week("2030-01-09").unwrap().is_none());
    assert_eq!(counts(), before);
    assert_eq!(store.undo_status().unwrap(), undo_before);
    assert!(matches!(
        store.peek_week("1970-01-05"),
        Err(CoreError::InvalidDate(_))
    ));

    let created = store.get_week(WEEK).unwrap();
    assert_eq!(created.days[0].blocks[0].text_md, "Standup");
    let peeked = store.peek_week("2030-01-10").unwrap().unwrap();
    assert_eq!(peeked.id, created.id);
    assert_eq!(peeked.days, created.days);

    // A writer holding the lock does not block a peek, because peek never asks for it.
    let mut writer = Connection::open(&path).unwrap();
    kuro_fetch_core::schema::apply_pragmas(&writer).unwrap();
    let held = writer
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .unwrap();
    assert!(store.peek_week(WEEK).unwrap().is_some());
    drop(held);
}

#[test]
fn sqlite_restore_stages_and_rejects_corrupted_migration_without_touching_live_db() {
    let dir = tempdir().unwrap();
    let live_path = dir.path().join("live.db");
    let bad_path = dir.path().join("bad-backup.db");
    let backup_dir = dir.path().join("backups");

    let mut live = Store::open(&live_path).unwrap();
    live.quick_capture("Keep live task", WEEK, DayKey::Mon)
        .unwrap();

    {
        let mut src = Store::open(&bad_path).unwrap();
        src.quick_capture("Should never overwrite", WEEK, DayKey::Mon)
            .unwrap();
    }
    {
        let conn = Connection::open(&bad_path).unwrap();
        conn.execute(
            "UPDATE schema_migrations SET checksum = 'corrupted' WHERE version = 7",
            [],
        )
        .unwrap();
    }

    let err = live
        .restore_sqlite_backup(&bad_path, &backup_dir)
        .unwrap_err();
    assert!(!err.to_string().is_empty());

    let texts: Vec<String> = live.get_week(WEEK).unwrap().days[0]
        .blocks
        .iter()
        .map(|b| b.text_md.clone())
        .collect();
    assert_eq!(texts, ["Keep live task"]);

    if backup_dir.exists() {
        let entries: Vec<_> = std::fs::read_dir(&backup_dir)
            .unwrap()
            .filter_map(Result::ok)
            .collect();
        assert!(
            entries.is_empty(),
            "failed staged restore must not leave safety or stage files: {entries:?}"
        );
    }
}
