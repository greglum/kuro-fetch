#![cfg(unix)]

use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;

use kuro_fetch_core::{CoreError, Store, UpdateSettingsInput};
use tempfile::tempdir;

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

    let mut store = Store::open_in_memory().unwrap();
    assert!(matches!(
        store.scan_obsidian_tasks(None),
        Err(CoreError::Validation(_))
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
