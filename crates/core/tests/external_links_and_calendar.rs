use std::path::Path;
use std::process::Command;

use kuro_fetch_core::{
    AddBlockInput, BlockKind, CalendarEventInput, CoreError, DayKey, ExternalImportItem,
    ExternalLinkState, Store, validate_connector_actor, validate_connector_id,
};
use rusqlite::{Connection, TransactionBehavior};
use tempfile::tempdir;

const WEEK: &str = "2030-01-07";
const NEXT_WEEK: &str = "2030-01-14";
const CONNECTOR: &str = "mcp:tracker-123";

fn item(id: &str) -> ExternalImportItem {
    ExternalImportItem {
        connector_id: CONNECTOR.into(),
        source_kind: "mcp".into(),
        source_label: "Tracker".into(),
        external_id: id.into(),
        external_url: Some("https://example.com/task?id=1&token=synthetic".into()),
        text_md: format!("Track compass {id}"),
        target_day: DayKey::Mon,
        target_backlog: false,
        minutes: Some(25),
        due_date: None,
        goal_id: None,
        force_revive: false,
    }
}

#[test]
fn db_file_uri_does_not_create_a_working_directory_tree() {
    const CHILD: &str = "KURO_C1_URI_TEST_CHILD";
    if std::env::var_os(CHILD).is_some() {
        let db = std::env::current_dir().unwrap().join("kuro.db");
        let uri = format!("file:{}?cache=shared", db.display());
        Store::open(Path::new(&uri)).unwrap();
        assert!(db.is_file());
        assert!(!Path::new("file:").exists());
        return;
    }
    let cwd = tempdir().unwrap();
    let output = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "db_file_uri_does_not_create_a_working_directory_tree",
        ])
        .env(CHILD, "1")
        .current_dir(cwd.path())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
}

#[test]
fn migration_five_applies_to_fresh_v2_and_v4_databases() {
    let dir = tempdir().unwrap();
    for version in [0, 2, 4] {
        let path = dir.path().join(format!("v{version}.db"));
        if version == 4 {
            let mut store = Store::open(&path).unwrap();
            store
                .quick_capture("Legacy compass", WEEK, DayKey::Mon)
                .unwrap();
        }
        if version != 0 {
            let mut conn = Connection::open(&path).unwrap();
            kuro_fetch_core::schema::apply_pragmas(&conn).unwrap();
            let tx = conn
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .unwrap();
            if version == 2 {
                tx.execute_batch(include_str!("fixtures/schema_v2.sql"))
                    .unwrap();
                tx.execute_batch(
                    "INSERT INTO weeks (id, start_date, intention, updated_at)
                     VALUES ('v2-week', '2030-01-07', 'Legacy intention', '2030-01-01');
                     INSERT INTO blocks (id, week_id, day_key, kind, text_md, sort_key, updated_at)
                     VALUES ('v2-block', 'v2-week', 'mon', 'todo', 'Legacy compass', 'n', '2030-01-01');",
                ).unwrap();
            } else {
                tx.execute_batch(
                    "DROP TABLE external_links; DELETE FROM schema_migrations WHERE version = 5;",
                )
                .unwrap();
            }
            tx.commit().unwrap();
        }
        let mut store = Store::open(&path).unwrap();
        let week = store.get_week(WEEK).unwrap();
        if version != 0 {
            assert_eq!(week.days[0].blocks[0].text_md, "Legacy compass");
        }
        store
            .import_external_items(WEEK, "Pull", "", &[item("new")])
            .unwrap();
        let conn = Connection::open(&path).unwrap();
        let applied: (String, String) = conn
            .query_row(
                "SELECT name, checksum FROM schema_migrations WHERE version = 5",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(
            applied,
            (
                "0005_external_links".into(),
                "v5-external-links-strict".into()
            )
        );
        let max_ver: i64 = conn
            .query_row("SELECT MAX(version) FROM schema_migrations", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert!(max_ver >= 5);
        let strict: bool = conn
            .query_row(
                "SELECT strict FROM pragma_table_list('external_links')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(strict);
        assert_eq!(store.list_external_links_for_week(WEEK).unwrap().len(), 1);
    }
}

fn event(prefix: &str) -> CalendarEventInput {
    CalendarEventInput {
        source_prefix: prefix.into(),
        event_id: "cal-id".into(),
        occurrence_start: "2030-01-07T18:00:00Z".into(),
        local_date: WEEK.into(),
        start_time_label: None,
        title: "Calendar compass".into(),
        minutes: Some(45),
        all_day: false,
        busy: true,
        cancelled: false,
        declined: false,
    }
}

#[test]
fn calendar_allowlist_preserves_ids_and_rejects_every_invalid_prefix() {
    let mut store = Store::open_in_memory().unwrap();
    let manual = store
        .add_block(AddBlockInput {
            week_start: WEEK.into(),
            day_key: DayKey::Mon,
            kind: BlockKind::Event,
            text_md: "Manual compass".into(),
            minutes: None,
            goal_id: None,
        })
        .unwrap();
    let uuid_prefix = manual.id.split('-').next().unwrap();
    let invalid = ["", "%", "_", "EK", "unknown", uuid_prefix];
    let valid = [event(" ek "), event("ics")];
    assert_eq!(
        store
            .import_calendar_events(WEEK, &valid, None)
            .unwrap()
            .added,
        2
    );
    for prefix in invalid {
        assert!(matches!(
            store.import_calendar_events(WEEK, &[], Some(prefix)),
            Err(CoreError::Validation(_))
        ));
        let mut hidden = event(prefix);
        hidden.all_day = true;
        hidden.local_date = NEXT_WEEK.into();
        assert!(matches!(
            store.import_calendar_events(WEEK, &[hidden], None),
            Err(CoreError::Validation(_))
        ));
    }
    let hits = store.search_blocks("calendar compass", 10).unwrap();
    let mut ids: Vec<_> = hits.into_iter().map(|hit| hit.block_id).collect();
    ids.sort();
    assert_eq!(ids, ["ek-658b83c62e6cd029", "ics-cce39d527339c7ce"]);
    assert_eq!(
        store
            .import_calendar_events(WEEK, &[], Some(" ek "))
            .unwrap()
            .removed_stale,
        1
    );
    assert_eq!(
        store.search_blocks("calendar compass", 10).unwrap()[0].block_id,
        ids[1]
    );
    assert_eq!(
        store.search_blocks("manual compass", 10).unwrap()[0].block_id,
        manual.id
    );
}

#[test]
fn connector_id_and_actor_validation_enforces_namespaces() {
    assert_eq!(validate_connector_id(CONNECTOR).unwrap(), CONNECTOR);
    for raw in [
        "mcp",
        "obsidian",
        "mcp:",
        ":tracker",
        "MCP:tracker",
        "mcp:tracker:extra",
    ] {
        assert!(validate_connector_id(raw).is_err());
    }
    assert_eq!(
        validate_connector_actor(" mcp:Tracker "),
        "connector:tracker"
    );
    assert_eq!(validate_connector_actor(""), "connector:external");
}

#[test]
fn imported_batch_undo_redo_and_repull_keep_one_link_per_source_item() {
    let mut store = Store::open_in_memory().unwrap();
    let mut backlog = item("backlog");
    backlog.connector_id = "mcp:other".into();
    backlog.external_id = "delivery".into();
    backlog.target_backlog = true;
    let item = item("delivery");
    let batch = [item.clone(), backlog, item.clone()];
    let result = store
        .import_external_items(WEEK, "Pull tasks", "connector:tracker", &batch)
        .unwrap();
    assert_eq!((result.added, result.skipped_existing), (2, 1));
    assert_eq!(store.list_icebox().unwrap()[0].day_key, DayKey::Notes);
    let links = store.list_external_links_for_week("2030-01-09").unwrap();
    assert_eq!(links.len(), 2);
    assert_eq!(
        store.list_external_links_for_week(NEXT_WEEK).unwrap().len(),
        1
    );
    assert_eq!(
        links[0].external_url.as_deref(),
        Some("https://example.com/task?id=1")
    );
    let activity = store
        .list_activity_filtered(10, Some("connectors"), None)
        .unwrap();
    assert_eq!(activity.len(), 1);
    assert_eq!(activity[0].block_count, 2);
    assert_eq!(store.undo_last().unwrap().as_deref(), Some("Pull tasks"));
    assert!(store.list_external_links_for_week(WEEK).unwrap().is_empty());
    let ids = ["delivery".into(), "missing".into()];
    let statuses = store
        .lookup_external_link_statuses(CONNECTOR, &ids)
        .unwrap();
    assert_eq!(statuses[0].state, ExternalLinkState::Undone);
    assert_eq!(statuses[1].state, ExternalLinkState::New);
    assert_eq!(store.redo_last().unwrap().as_deref(), Some("Pull tasks"));
    assert_eq!(store.list_external_links_for_week(WEEK).unwrap(), links);
    store.undo_last().unwrap();
    let revived = store
        .import_external_items(NEXT_WEEK, "Re-pull", "", &[item])
        .unwrap();
    assert_eq!(revived.revived, 1);
    let id = &result.created_block_ids[0];
    assert_eq!(&revived.created_block_ids, std::slice::from_ref(id));
    assert!(!store.undo_status().unwrap().can_redo);
    let links = store.list_external_links_for_week(NEXT_WEEK).unwrap();
    assert_eq!(links.len(), 1);
    assert_eq!(links[0].block_id, *id);
    assert_eq!(store.undo_last().unwrap().as_deref(), Some("Re-pull"));
    assert_eq!(store.redo_last().unwrap().as_deref(), Some("Re-pull"));
    assert_eq!(
        store.list_external_links_for_week(NEXT_WEEK).unwrap(),
        links
    );
    let snapshot: serde_json::Value =
        serde_json::from_str(&store.export_json_snapshot().unwrap()).unwrap();
    assert_eq!(snapshot["schemaVersion"], 4);
    assert_eq!(snapshot["externalLinks"].as_array().unwrap().len(), 2);
}

#[test]
fn source_refresh_updates_fts_and_metadata_but_respects_a_user_edit() {
    let mut store = Store::open_in_memory().unwrap();
    let mut item = item("update");
    let id = store
        .import_external_items(WEEK, "Pull", "", &[item.clone()])
        .unwrap()
        .created_block_ids
        .remove(0);
    item.text_md = "Updated telescope".into();
    item.minutes = Some(40);
    assert_eq!(
        store
            .import_external_items(WEEK, "Refresh", "", &[item.clone()])
            .unwrap()
            .updated,
        1
    );
    assert_eq!(
        store.search_blocks("telescope", 10).unwrap()[0].block_id,
        id
    );
    store.set_block_minutes(&id, Some(50)).unwrap();
    item.source_label = "Renamed tracker".into();
    item.text_md = "Changed again".into();
    item.minutes = Some(55);
    assert_eq!(
        store
            .import_external_items(NEXT_WEEK, "Refresh", "", &[item])
            .unwrap()
            .skipped_existing,
        1
    );
    let week = store.get_week(WEEK).unwrap();
    assert_eq!(week.days[0].blocks[0].text_md, "Updated telescope");
    assert_eq!(week.days[0].blocks[0].minutes, Some(50));
    assert_eq!(
        store.list_external_links_for_week(WEEK).unwrap()[0].source_label,
        "Renamed tracker"
    );
}

#[test]
fn due_date_lands_in_text_once_and_rejects_bad_dates() {
    let mut store = Store::open_in_memory().unwrap();
    let mut item = item("due");
    item.due_date = Some("2026-12-11".into());
    let first = store.import_external_items(WEEK, "Pull", "", &[item.clone()]);
    assert_eq!(first.unwrap().added, 1);
    let text = &store.get_week(WEEK).unwrap().days[0].blocks[0].text_md;
    assert_eq!(text, "Track compass due 📅 2026-12-11");
    let again = store
        .import_external_items(WEEK, "Pull", "", &[item.clone()])
        .unwrap();
    assert_eq!((again.updated, again.skipped_existing), (0, 1));
    item.due_date = Some("12/11/2026".into());
    assert!(
        store
            .import_external_items(WEEK, "Pull", "", &[item])
            .is_err()
    );
}

#[test]
fn rollover_moves_link_and_user_deletion_blocks_repeat_pull_until_forced() {
    let mut store = Store::open_in_memory().unwrap();
    let mut item = item("carry");
    let initial = store
        .import_external_items(WEEK, "Pull", "", &[item.clone()])
        .unwrap();
    store
        .update_block_text(&initial.created_block_ids[0], "Human carry text")
        .unwrap();
    assert_eq!(store.trigger_rollover(NEXT_WEEK).unwrap().carried_count, 1);
    assert!(store.list_external_links_for_week(WEEK).unwrap().is_empty());
    let carried = store
        .list_external_links_for_week(NEXT_WEEK)
        .unwrap()
        .remove(0);
    assert_ne!(carried.block_id, initial.created_block_ids[0]);
    assert_eq!(
        store.trigger_rollover(NEXT_WEEK).unwrap().skipped_existing,
        1
    );
    assert_eq!(
        store
            .list_external_links_for_week(NEXT_WEEK)
            .unwrap()
            .as_slice(),
        std::slice::from_ref(&carried)
    );
    assert_eq!(
        store
            .import_external_items(NEXT_WEEK, "Re-pull", "", &[item.clone()])
            .unwrap()
            .skipped_existing,
        1
    );
    assert_eq!(
        store.search_blocks("human carry", 10).unwrap()[0].block_id,
        carried.block_id
    );
    store.delete_block(&carried.block_id).unwrap();
    let status = store
        .lookup_external_link_statuses(CONNECTOR, &["carry".into()])
        .unwrap()
        .remove(0);
    assert_eq!(
        (status.state, status.day_key, status.week_start.as_deref()),
        (
            ExternalLinkState::UserDeleted,
            Some(DayKey::Notes),
            Some(NEXT_WEEK)
        )
    );
    assert_eq!(
        store
            .import_external_items(NEXT_WEEK, "Re-pull", "", &[item.clone()])
            .unwrap()
            .skipped_tombstoned,
        1
    );
    assert!(
        store
            .list_external_links_for_week(NEXT_WEEK)
            .unwrap()
            .is_empty()
    );
    item.force_revive = true;
    assert_eq!(
        store
            .import_external_items(NEXT_WEEK, "Re-pull", "", &[item])
            .unwrap()
            .revived,
        1
    );
    let link = store
        .list_external_links_for_week(NEXT_WEEK)
        .unwrap()
        .remove(0);
    assert_eq!((link.id, link.block_id), (carried.id, carried.block_id));
}

#[test]
fn undoing_forced_revive_restores_linked_tombstone_and_then_original_task() {
    let mut store = Store::open_in_memory().unwrap();
    let pull = |store: &mut Store, text: &str, force_revive| {
        let mut next = item("undo-revive");
        next.text_md = text.into();
        next.force_revive = force_revive;
        store
            .import_external_items(WEEK, "Pull", "", &[next])
            .unwrap()
    };
    let id = pull(&mut store, "Track compass undo-revive", false)
        .created_block_ids
        .remove(0);
    let original_links = store.list_external_links_for_week(WEEK).unwrap();
    store.update_block_text(&id, "Human edit").unwrap();
    store.delete_block(&id).unwrap();
    assert_eq!(pull(&mut store, "Source v2", true).revived, 1);
    assert_eq!(store.undo_last().unwrap().as_deref(), Some("Pull"));
    let r1 = pull(&mut store, "Source v2", false);
    assert_eq!((r1.skipped_tombstoned, r1.revived), (1, 0));
    assert_eq!(store.undo_last().unwrap().as_deref(), Some("Delete item"));
    let r2 = pull(&mut store, "Source v2", false);
    assert_eq!((r2.skipped_existing, r2.revived), (1, 0));
    let links = store.list_external_links_for_week(WEEK).unwrap();
    assert_eq!(
        (
            links.len(),
            links[0].id.as_str(),
            links[0].block_id.as_str()
        ),
        (1, original_links[0].id.as_str(), id.as_str())
    );
    store.delete_block(&id).unwrap();
    assert_eq!(pull(&mut store, "Source v2", true).revived, 1);
    assert_eq!(pull(&mut store, "Source v3", false).updated, 1);
    assert!(store.search_blocks("Human edit", 10).unwrap().is_empty());
    assert_eq!(store.search_blocks("Source v3", 10).unwrap().len(), 1);
}

#[test]
fn invalid_url_rolls_back_the_entire_import() {
    let mut store = Store::open_in_memory().unwrap();
    let mut bad = item("invalid");
    bad.external_url = Some("https://user:pass@example.com".into());
    assert!(matches!(
        store.import_external_items(WEEK, "Pull", "", &[item("valid"), bad]),
        Err(CoreError::Validation(_))
    ));
    assert!(store.list_external_links_for_week(WEEK).unwrap().is_empty());
    assert!(store.search_blocks("compass", 10).unwrap().is_empty());
    assert!(store.list_activity(10).unwrap().is_empty());
}
