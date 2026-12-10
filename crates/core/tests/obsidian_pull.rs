#![cfg(unix)]

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::Path;
use std::time::{Duration, SystemTime};

use kuro_fetch_core::settings::expand_tilde_path;
use kuro_fetch_core::{CoreError, OBSIDIAN_NOTE_SCAN_LIMIT, Store, UpdateSettingsInput};
use tempfile::tempdir;

fn set_mtime_secs_ago(path: &Path, secs_ago: u64) {
    let ts = SystemTime::now() - Duration::from_secs(secs_ago);
    let file = fs::OpenOptions::new().write(true).open(path).unwrap();
    file.set_modified(ts).unwrap();
}

fn root_str(root: &Path) -> &str {
    root.to_str().unwrap()
}

#[test]
fn scan_keeps_human_tasks_below_both_sentinels_and_skips_generated_notes() {
    let dir = tempdir().unwrap();
    let vault = dir.path().join("Vault & Home");
    fs::create_dir_all(vault.join("Daily")).unwrap();
    fs::write(vault.join(".kuro-fetch-vault-id"), "Home_Vault.1\n").unwrap();
    fs::write(
        vault.join("Daily/Note #1.md"),
        "---\nsource: \"kuro-fetch\"\n---\n- [ ] Generated row\n<!-- kuro-fetch:summary:end -->\n        # Release preparation\n  - [ ] Pack compass 45m 📅 2030-01-11 ^keep-1\n        * [ ] Repeat   text\n- [ ] repeat text\n- [ ] Duplicate anchor ^keep-1\n        - [x] Completed\n- [X] Also completed\n- [-] Cancelled\n        ````markdown\n- [ ] In a fence\n```\n- [ ] Still in a fence\n````\n        ~~~markdown\n* [ ] In a tilde fence\n~~~\n",
    ).unwrap();
    fs::write(
        vault.join("legacy.md"),
        "- [ ] Legacy generated\n <!-- weekmark:summary:end -->\n* [ ] Legacy human\n",
    )
    .unwrap();
    for (filename, marker) in [
        ("current-export.md", "source: kuro-fetch"),
        ("legacy-export.md", "source: weekmark"),
        ("generated.md", "generated_summary: true"),
    ] {
        fs::write(
            vault.join(filename),
            format!("---\n{marker}\n---\n- [ ] Generated only\n"),
        )
        .unwrap();
    }
    fs::write(
        vault.join("example.md"),
        "- [ ] Real example\n```\n<!-- kuro-fetch:summary:end -->\n- [ ] Fake example\n```\n",
    )
    .unwrap();
    set_mtime_secs_ago(&vault.join("Daily/Note #1.md"), 10);
    set_mtime_secs_ago(&vault.join("example.md"), 20);
    set_mtime_secs_ago(&vault.join("legacy.md"), 30);

    let mut store = Store::open_in_memory().unwrap();
    assert!(matches!(
        store.scan_obsidian_tasks(None),
        Err(CoreError::Validation(msg)) if msg == "Choose your Obsidian vault to bring in open tasks"
    ));
    store
        .apply_settings_patch(UpdateSettingsInput {
            obsidian_dir: Some(root_str(&vault).into()),
            ..Default::default()
        })
        .unwrap();
    let scan = store.scan_obsidian_tasks(None).unwrap();
    assert_eq!(scan.connector_id, "obsidian:home_vault.1");
    assert_eq!(scan.vault_name, "Vault & Home");
    assert_eq!(scan.scanned_files, 6);
    assert_eq!(scan.note_limit, OBSIDIAN_NOTE_SCAN_LIMIT);
    assert!(!scan.truncated);
    assert_eq!(
        scan.candidates
            .iter()
            .map(|task| task.text_md.as_str())
            .collect::<Vec<_>>(),
        [
            "Pack compass",
            "Repeat   text",
            "repeat text",
            "Duplicate anchor",
            "Real example",
            "Legacy human"
        ],
    );
    let tasks = &scan.candidates;
    assert_eq!(tasks[0].rel_path, "Daily/Note #1.md");
    assert_eq!(tasks[0].note_name, "Note #1");
    assert_eq!(tasks[0].external_id, "block:Daily/Note #1.md#^keep-1");
    assert_eq!(
        tasks[0].external_url,
        "obsidian://open?vault=Vault%20%26%20Home&file=Daily%2FNote%20%231%23%5Ekeep-1"
    );
    assert_eq!(tasks[0].due_date.as_deref(), Some("2030-01-11"));
    assert_eq!(tasks[0].minutes, Some(45));
    let normalized_id = tasks[1].external_id.strip_suffix(":0").unwrap();
    assert!(normalized_id.starts_with("task:Daily/Note #1.md#"));
    assert_eq!(tasks[2].external_id, format!("{normalized_id}:1"));
    assert_eq!(tasks[3].external_id, "block:Daily/Note #1.md#^keep-1:1");
    assert_eq!(
        scan,
        store.scan_obsidian_tasks(Some(root_str(&vault))).unwrap()
    );

    let outline = store
        .scan_obsidian_outline("Daily/Note #1.md", None)
        .unwrap();
    assert_eq!(
        outline
            .iter()
            .map(|step| step.name.as_str())
            .collect::<Vec<_>>(),
        [
            "Release preparation",
            "Pack compass",
            "Repeat   text",
            "repeat text",
            "Duplicate anchor"
        ]
    );
    assert_eq!(outline[1].estimate_hours, 1);
    assert!(
        store
            .scan_obsidian_outline("legacy-export.md", None)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn descriptor_walk_refuses_symlink_escapes_and_outline_traversal() {
    let dir = tempdir().unwrap();
    let root = dir.path().join("vault");
    let outside = dir.path().join("outside");
    fs::create_dir(&root).unwrap();
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("hidden.md"), "- [ ] Outside").unwrap();
    fs::write(outside.join("marker"), "outside-identity").unwrap();
    symlink(outside.join("marker"), root.join(".kuro-fetch-vault-id")).unwrap();
    symlink(&outside, root.join("dir-escape")).unwrap();
    symlink(outside.join("hidden.md"), root.join("file-escape.md")).unwrap();
    for subdir in [".obsidian", ".git", "node_modules"] {
        fs::create_dir(root.join(subdir)).unwrap();
        fs::write(root.join(subdir).join("hidden.md"), "- [ ] Hidden").unwrap();
    }
    fs::write(root.join("real.md"), "- [ ] Inside").unwrap();
    let store = Store::open_in_memory().unwrap();
    let root_str = Some(root_str(&root));
    let scan = store.scan_obsidian_tasks(root_str).unwrap();
    assert_eq!(scan.skipped_symlinks, 3);
    assert_eq!(scan.scanned_files, 1);
    assert_eq!(scan.candidates[0].text_md, "Inside");
    assert!(scan.connector_id.starts_with("obsidian:vault-"));
    assert_eq!(scan.connector_id.len(), "obsidian:vault-".len() + 16);
    assert_ne!(
        scan.connector_id,
        store
            .scan_obsidian_tasks(Some(self::root_str(&outside)))
            .unwrap()
            .connector_id
    );
    let absolute = outside.join("hidden.md");
    for path in [
        "dir-escape/hidden.md",
        "file-escape.md",
        "../outside/hidden.md",
        self::root_str(&absolute),
    ] {
        assert!(
            store.scan_obsidian_outline(path, root_str).is_err(),
            "{path}"
        );
    }
    assert_eq!(
        store.scan_obsidian_outline("real.md", root_str).unwrap()[0].name,
        "Inside"
    );
}

#[test]
fn reader_bounds_depth_note_size_and_task_count() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let mut deep = root.to_owned();
    for _ in 0..13 {
        deep.push("nested");
    }
    fs::create_dir_all(&deep).unwrap();
    fs::write(deep.join("too-deep.md"), "- [ ] Too deep").unwrap();
    let large = fs::File::create(root.join("too-large.md")).unwrap();
    large.set_len(512 * 1024 + 1).unwrap();
    fs::write(root.join("tasks.md"), "- [ ] Pick a task\n".repeat(501)).unwrap();

    let store = Store::open_in_memory().unwrap();
    let scan = store.scan_obsidian_tasks(Some(root_str(root))).unwrap();
    assert!(scan.truncated);
    assert_eq!(scan.scanned_files, 2);
    assert_eq!(scan.candidates.len(), 500);
    assert!(
        scan.candidates
            .iter()
            .all(|task| task.rel_path == "tasks.md")
    );
    for path in [deep.join("too-deep.md"), root.join("too-large.md")] {
        assert!(
            store
                .scan_obsidian_outline(
                    root_str(path.strip_prefix(root).unwrap()),
                    Some(root_str(root))
                )
                .is_err()
        );
    }
}

#[test]
fn reader_caps_markdown_files_and_aggregate_bytes() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let store = Store::open_in_memory().unwrap();
    for i in 0..2001 {
        fs::File::create(root.join(format!("empty-{i}.md"))).unwrap();
    }
    let scan = store.scan_obsidian_tasks(Some(root_str(root))).unwrap();
    assert!(scan.truncated);
    assert_eq!(scan.scanned_files, 2000);

    let dir = tempdir().unwrap();
    let root = dir.path();
    for i in 0..33 {
        let mut contents = format!("- [ ] Item {i}\n").into_bytes();
        contents.resize(512 * 1024, b' ');
        fs::write(root.join(format!("sized-{i}.md")), &contents).unwrap();
    }
    let scan = store.scan_obsidian_tasks(Some(root_str(root))).unwrap();
    assert!(scan.truncated);
    assert_eq!(scan.candidates.len(), 32);
}

#[test]
fn parses_emoji_and_due_field_dates_with_note_names() {
    let dir = tempdir().unwrap();
    let vault = dir.path().join("Vault");
    fs::create_dir_all(vault.join("Projects")).unwrap();
    fs::write(
        vault.join("Projects/Release Plan.md"),
        concat!(
            "- [ ] Tasks plugin date 📅 2026-12-15 30m\n",
            "- [ ] Colon space due: 2026-12-16 45m\n",
            "- [ ] Colon tight due:2026-12-17\n",
            "- [ ] Dataview bracket [due:: 2026-12-18] 1h\n",
            "- [ ] Paren style (DUE: 2026-12-19)\n",
            "- [ ] Ignore partial word overdue:2026-12-20\n",
        ),
    )
    .unwrap();

    let store = Store::open_in_memory().unwrap();
    let scan = store.scan_obsidian_tasks(Some(root_str(&vault))).unwrap();
    assert_eq!(scan.candidates.len(), 6);
    assert!(
        scan.candidates
            .iter()
            .all(|c| c.note_name == "Release Plan")
    );
    assert_eq!(scan.candidates[0].text_md, "Tasks plugin date");
    assert_eq!(scan.candidates[0].due_date.as_deref(), Some("2026-12-15"));
    assert_eq!(scan.candidates[0].minutes, Some(30));

    assert_eq!(scan.candidates[1].text_md, "Colon space");
    assert_eq!(scan.candidates[1].due_date.as_deref(), Some("2026-12-16"));
    assert_eq!(scan.candidates[1].minutes, Some(45));

    assert_eq!(scan.candidates[2].text_md, "Colon tight");
    assert_eq!(scan.candidates[2].due_date.as_deref(), Some("2026-12-17"));

    assert_eq!(scan.candidates[3].text_md, "Dataview bracket");
    assert_eq!(scan.candidates[3].due_date.as_deref(), Some("2026-12-18"));
    assert_eq!(scan.candidates[3].minutes, Some(60));

    assert_eq!(scan.candidates[4].text_md, "Paren style");
    assert_eq!(scan.candidates[4].due_date.as_deref(), Some("2026-12-19"));

    assert_eq!(
        scan.candidates[5].text_md,
        "Ignore partial word overdue:2026-12-20"
    );
    assert_eq!(scan.candidates[5].due_date, None);
}

#[test]
fn recent_first_truncation_keeps_newest_notes_and_flags_limit() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    for i in 0..2002 {
        let p = root.join(format!("note-{i:04}.md"));
        fs::write(&p, format!("- [ ] Older task {i}\n")).unwrap();
        set_mtime_secs_ago(&p, 3_600 + i as u64);
    }
    let newest = root.join("zzz-brand-new.md");
    fs::write(&newest, "- [ ] Most recent task\n").unwrap();
    set_mtime_secs_ago(&newest, 5);

    let store = Store::open_in_memory().unwrap();
    let scan = store.scan_obsidian_tasks(Some(root_str(root))).unwrap();
    assert!(scan.truncated);
    assert_eq!(scan.scanned_files, OBSIDIAN_NOTE_SCAN_LIMIT);
    assert_eq!(scan.note_limit, OBSIDIAN_NOTE_SCAN_LIMIT);
    assert_eq!(scan.candidates[0].text_md, "Most recent task");
    assert_eq!(scan.candidates[0].note_name, "zzz-brand-new");
}

#[test]
fn tilde_expansion_legacy_migration_plain_errors_and_one_click_export() {
    if let Some(home) = std::env::var_os("HOME").filter(|h| !h.is_empty()) {
        let home_path = Path::new(&home);
        assert_eq!(expand_tilde_path("~").unwrap(), home_path);
        assert_eq!(
            expand_tilde_path("  ~/Documents/My Vault  ").unwrap(),
            home_path.join("Documents/My Vault")
        );
    }
    assert_eq!(
        expand_tilde_path("/tmp/plain-vault").unwrap(),
        Path::new("/tmp/plain-vault")
    );

    let dir = tempdir().unwrap();
    let missing = dir.path().join("does-not-exist");
    let store = Store::open_in_memory().unwrap();
    let err = store
        .scan_obsidian_tasks(Some(root_str(&missing)))
        .unwrap_err();
    assert!(matches!(err, CoreError::NotFound(msg) if msg.contains("could not be found")));

    let locked = dir.path().join("locked-vault");
    fs::create_dir(&locked).unwrap();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    let perm_err = store
        .scan_obsidian_tasks(Some(root_str(&locked)))
        .unwrap_err();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(matches!(perm_err, CoreError::Io(msg) if msg.contains("permission")));

    // Legacy obsidian_dir pointing at a subfolder inside a real vault migrates cleanly.
    let vault = dir.path().join("Second Brain");
    let legacy_export = vault.join("Weekly Reviews");
    fs::create_dir_all(vault.join(".obsidian")).unwrap();
    fs::create_dir_all(&legacy_export).unwrap();

    let db_path = dir.path().join("migrate.db");
    {
        let mut s = Store::open(&db_path).unwrap();
        s.apply_settings_patch(UpdateSettingsInput {
            obsidian_dir: Some(root_str(&legacy_export).into()),
            ..Default::default()
        })
        .unwrap();
    }
    let mut reopened = Store::open(&db_path).unwrap();
    let settings = reopened.read_settings().unwrap();
    assert_eq!(settings.obsidian_dir.as_deref(), Some(root_str(&vault)));
    assert_eq!(settings.obsidian_export_subdir, "Weekly Reviews");

    // One-click export writes into subfolder, creates nested folder if edited, and overwrites same week.
    reopened
        .apply_settings_patch(UpdateSettingsInput {
            obsidian_export_subdir: Some("Kuro Fetch/Weekly".into()),
            ..Default::default()
        })
        .unwrap();
    let first = reopened.export_week_to_obsidian("2026-12-07").unwrap();
    assert!(
        first
            .path
            .ends_with("Kuro Fetch/Weekly/2026-12-07 Week Review.md")
    );
    assert!(!first.preserved_notes);

    let mut content = fs::read_to_string(&first.path).unwrap();
    content.push_str("\nMy own weekly note.\n");
    fs::write(&first.path, content).unwrap();

    let second = reopened.export_week_to_obsidian("2026-12-07").unwrap();
    assert_eq!(second.path, first.path);
    assert!(second.preserved_notes);
    assert!(
        fs::read_to_string(&second.path)
            .unwrap()
            .contains("My own weekly note.")
    );
}
