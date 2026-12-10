use super::scrub::scrub_urls;
use super::*;
use serde_json::json;

fn config(root: &Path, relative: &str, servers: Value) {
    let path = root.join(relative);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, json!({ "mcpServers": servers }).to_string()).unwrap();
}

fn only(home: &Path) -> DiscoveredMcpServer {
    let mut found = discover_stdio_mcp_servers_from_home(home);
    assert_eq!(found.len(), 1, "{found:?}");
    found.remove(0)
}

fn launch(home: &Path, client: &str, name: &str, fp: &str) -> Result<McpLaunchSpec, RuntimeError> {
    resolve_launch_spec(home, client, name, fp).map(|(_, spec)| spec)
}

fn refusal(home: &Path, client: &str, id: &str) -> String {
    launch(home, client, "s", id).unwrap_err().to_string()
}

#[cfg(unix)]
#[test]
fn symlinks_below_home_are_never_followed() {
    use std::os::unix::fs::symlink;
    let servers = json!({ "s": { "command": "/bin/sh" } });
    for linked in [".cursor/mcp.json", ".cursor"] {
        let home = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        config(home.path(), ".cursor/mcp.json", servers.clone());
        let id = only(home.path()).config_fingerprint;
        assert!(launch(home.path(), "cursor", "s", &id).is_ok());

        // The same bytes, now reached through a link that leaves home.
        config(outside.path(), ".cursor/mcp.json", servers.clone());
        let path = home.path().join(linked);
        if path.is_dir() {
            std::fs::remove_dir_all(&path).unwrap();
        } else {
            std::fs::remove_file(&path).unwrap();
        }
        symlink(outside.path().join(linked), &path).unwrap();
        assert!(std::fs::read(home.path().join(".cursor/mcp.json")).is_ok());
        assert!(discover_stdio_mcp_servers_from_home(home.path()).is_empty());
        let error = refusal(home.path(), "cursor", &id);
        assert!(error.contains("no longer configured"), "{error}");
    }
}

#[test]
fn identity_follows_the_source_command_path_and_plain_arguments() {
    let home = tempfile::tempdir().unwrap();
    let entry = |dir: &str, args: &[&str]| json!({ "s": { "command": format!("{dir}/server"), "args": args } });
    config(home.path(), ".claude.json", entry("/a", &["foo=bar"]));
    let id = only(home.path()).config_fingerprint;
    config(home.path(), ".cursor/mcp.json", entry("/a", &["foo=bar"]));
    let found = discover_stdio_mcp_servers_from_home(home.path());
    assert_ne!(found[0].config_fingerprint, found[1].config_fingerprint);

    for changed in [entry("/b", &["foo=bar"]), entry("/a", &["foo=baz"])] {
        config(home.path(), ".claude.json", changed);
        let error = refusal(home.path(), "claude-code", &id);
        assert!(error.contains("configuration changed"), "{error}");
    }

    let id_for = |args: &[&str]| {
        config(home.path(), ".claude.json", entry("/a", args));
        discover_stdio_mcp_servers_from_home(home.path())[0]
            .config_fingerprint
            .clone()
    };
    for (one, two) in [
        (&["--token-file=/a"][..], &["--token-file=/b"][..]),
        (&["--auth-url", "https://a"], &["--auth-url", "https://b"]),
        (&["db://u:pass1@h/one"], &["db://u:pass1@h/two"]),
    ] {
        assert_ne!(id_for(one), id_for(two), "{one:?} {two:?}");
    }
    assert_eq!(id_for(&["db://u:pass1@h/x"]), id_for(&["db://u:pass2@h/x"]));
}

#[test]
fn quoted_flags_and_unknown_tokens_are_redacted() {
    let home = tempfile::tempdir().unwrap();
    let args = json!([
        "-y",
        "\"--token\"",
        "my-secret-value",
        "'--api-key'",
        "plainvalue",
        "\"-H\"",
        "hdrvalue",
        "'Authorization: Bearer quoted1'",
        "\"--token=quoted2\"",
        "AbCdEfGhIjKlMnOpQrSt1234",
        "odd!value",
        "-pattached",
        "c2VjcmV0dmFsdWUxMjM0NTY==",
        "admin:hunter2",
        "admin:123456",
        "@scope/server-files@1.2.0"
    ]);
    config(
        home.path(),
        ".claude.json",
        json!({ "s": { "command": "npx", "args": args } }),
    );
    assert_eq!(
        only(home.path()).command_display,
        "npx -y --token <redacted> --api-key <redacted> -H <redacted> <redacted> \
         --token=<redacted> <redacted> <redacted> <redacted> <redacted> <redacted> <redacted> \
         @scope/server-files@1.2.0"
    );
}

#[test]
fn quoted_wrappers_around_this_server_are_filtered() {
    let home = tempfile::tempdir().unwrap();
    let wrapped = |script: &str| json!({ "command": "sh", "args": ["-c", script] });
    config(
        home.path(),
        ".claude.json",
        json!({
            "a": wrapped("\"/Applications/Kuro Fetch.app/Contents/MacOS/kuro-fetch-mcp\""),
            "b": wrapped("cmd=\"/usr/local/bin/kuro-fetch-mcp\"; exec \"$cmd\""),
            "c": wrapped("exec '/opt/weekmark-mcp';"),
            "d": wrapped("\"/opt/kuro-fetch-mcp\">/dev/null"),
            "e": wrapped("'/opt/weekmark-mcp'2>&1"),
        }),
    );
    assert!(discover_stdio_mcp_servers_from_home(home.path()).is_empty());
}

#[test]
fn free_text_urls_are_sanitized() {
    let cases = [
        (
            "see https://example.com/item?token=SECRET.",
            "see https://example.com/item.",
        ),
        (
            "See <https://example.test/item?view=week)&token=example-secret>",
            "See <https://example.test/item?view=week)>",
        ),
        (
            "See https://example.test/item?view=week)&token=example-secret",
            "See https://example.test/item?view=week)",
        ),
        (
            "[a](https://x.test/1?token=a)[b](https://x.test/2?token=b)",
            "[a](https://x.test/1)[b](https://x.test/2)",
        ),
        (
            "[a](HTTPS://x.test/(y)?X-Amz-Signature=SECRET&v=1) end",
            "[a](HTTPS://x.test/(y)?v=1) end",
        ),
        ("go https://u:SE)CRET@x.test/ now", "go <redacted-url> now"),
        ("é obsidian://adv-uri?token=SECRET", "é <redacted-url>"),
    ];
    for (raw, expected) in cases {
        assert_eq!(scrub_urls(raw), expected);
    }
}

#[cfg(target_os = "macos")]
#[test]
fn server_errors_are_scrubbed_before_truncation() {
    use super::scrub::server_message;
    let secrets = [
        "echoed env value".to_string(),
        "42".to_string(),
        "k9".to_string(),
    ];
    let raw = "echoed env value; Authorization: Bearer abc1 Authorization:Basic abc2 \
        https://u:abc3@x.test/p?sig=abc4 DB_PASSWORD=abc5 {\"token\":\"abc6\"} q1w2e3r4t5y6u7i8o9p0 PIN=42. val=k9! auth failed 42. status 420.";
    let clean = server_message(raw, &secrets);
    for leak in ["echoed", "abc", "q1w2e3", "42.", "PIN=42", "k9"] {
        assert!(!clean.contains(leak), "{clean}");
    }
    assert!(clean.contains("PIN=<redacted>."), "{clean}");
    assert!(
        clean.contains("auth failed <redacted>. status 420."),
        "{clean}"
    );
    assert!(clean.contains("https://x.test"), "{clean}");
    let long = format!("{} echoed env value", "word ".repeat(58));
    assert!(!server_message(&long, &secrets).contains("echoed"));
}

#[cfg(unix)]
#[test]
fn exact_server_names_and_path_resolved_executables_get_distinct_ids() {
    use std::os::unix::fs::PermissionsExt;
    let home = tempfile::tempdir().unwrap();
    let entry = json!({
        "Work Notes": { "command": "notes-mcp", "args": ["--v"], "env": { "API_KEY": "a" } },
        "Work-Notes": { "command": "notes-mcp", "args": ["--v"], "env": { "API_KEY": "b" } },
    });
    config(home.path(), ".claude.json", entry);
    let found = discover_stdio_mcp_servers_from_home(home.path());
    assert_eq!(found.len(), 2);
    assert_ne!(found[0].config_fingerprint, found[1].config_fingerprint);

    let bin_root = tempfile::tempdir().unwrap();
    let make_bin = |dir_name: &str| {
        let dir = bin_root.path().join(dir_name);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("notes-mcp");
        std::fs::write(&file, "#!/bin/sh\nexit 0\n").unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
        (dir, file)
    };
    let (dir1, bin1) = make_bin("bin1");
    let (dir2, bin2) = make_bin("bin2");
    let for_path = |dir: &Path| json!({ "s": { "command": "notes-mcp", "env": { "PATH": dir.to_string_lossy() } } });
    config(home.path(), ".cursor/mcp.json", for_path(&dir1));
    let id1 = discover_stdio_mcp_servers_from_home(home.path())
        .into_iter()
        .find(|s| s.source_client == "cursor")
        .unwrap()
        .config_fingerprint;
    let spec1 = launch(home.path(), "cursor", "s", &id1).unwrap();
    assert_eq!(spec1.command, std::fs::canonicalize(&bin1).unwrap());

    config(home.path(), ".cursor/mcp.json", for_path(&dir2));
    let error = refusal(home.path(), "cursor", &id1);
    assert!(error.contains("configuration changed"), "{error}");
    let id2 = discover_stdio_mcp_servers_from_home(home.path())
        .into_iter()
        .find(|s| s.source_client == "cursor")
        .unwrap()
        .config_fingerprint;
    assert_ne!(id1, id2);
    let spec2 = launch(home.path(), "cursor", "s", &id2).unwrap();
    assert_eq!(spec2.command, std::fs::canonicalize(&bin2).unwrap());
}

#[cfg(unix)]
#[test]
fn unresolved_and_relative_commands_fail_and_symlink_and_path_fallback_bind() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let home = tempfile::tempdir().unwrap();
    config(
        home.path(),
        ".claude.json",
        json!({
            "missing": { "command": "nonexistent-kuro-mcp-xyz" },
            "rel": { "command": "./notes-mcp" },
            "sub": { "command": "bin/notes-mcp" },
            "fallback": { "command": "sh", "env": { "PATH": "/nonexistent-kuro-path" } }
        }),
    );
    let found = discover_stdio_mcp_servers_from_home(home.path());
    for bad in ["missing", "rel", "sub"] {
        let id = &found
            .iter()
            .find(|s| s.server_name == bad)
            .unwrap()
            .config_fingerprint;
        let err = launch(home.path(), "claude-code", bad, id)
            .unwrap_err()
            .to_string();
        assert!(err.contains("could not be resolved"), "{bad}: {err}");
    }
    let fallback_id = &found
        .iter()
        .find(|s| s.server_name == "fallback")
        .unwrap()
        .config_fingerprint;
    let fallback_spec = launch(home.path(), "claude-code", "fallback", fallback_id).unwrap();
    assert_eq!(
        fallback_spec.command,
        std::fs::canonicalize("/bin/sh").unwrap()
    );

    let bin_root = tempfile::tempdir().unwrap();
    let make = |name: &str| {
        let p = bin_root.path().join(name);
        std::fs::write(&p, "#!/bin/sh\nexit 0\n").unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        p
    };
    let t1 = make("target1");
    let t2 = make("target2");
    let link = bin_root.path().join("stable-link");
    symlink(&t1, &link).unwrap();
    config(
        home.path(),
        ".cursor/mcp.json",
        json!({ "linked": { "command": link } }),
    );
    let id1 = discover_stdio_mcp_servers_from_home(home.path())
        .into_iter()
        .find(|s| s.source_client == "cursor")
        .unwrap()
        .config_fingerprint;
    let spec = launch(home.path(), "cursor", "linked", &id1).unwrap();
    assert_eq!(spec.command, std::fs::canonicalize(&t1).unwrap());

    std::fs::remove_file(&link).unwrap();
    symlink(&t2, &link).unwrap();
    let err = launch(home.path(), "cursor", "linked", &id1)
        .unwrap_err()
        .to_string();
    assert!(err.contains("configuration changed"), "{err}");
}

#[test]
fn malformed_tool_result_blocks_are_rejected() {
    use crate::mcp_client::is_tool_result;
    assert!(is_tool_result(
        &json!({ "content": [{ "type": "text", "text": "ok" }] })
    ));
    assert!(is_tool_result(
        &json!({ "content": [{ "type": "image", "data": "YQ==", "mimeType": "image/png" }] })
    ));
    assert!(is_tool_result(
        &json!({ "content": [{ "type": "resource", "resource": { "uri": "file:///a", "text": "hi" } }] })
    ));
    assert!(is_tool_result(
        &json!({ "content": [{ "type": "resource_link", "uri": "https://x.test/1", "name": "Doc" }] })
    ));
    assert!(is_tool_result(&json!({ "structuredContent": { "a": 1 } })));
    for bad in [
        json!({ "content": [{ "type": "image", "text": "bad" }] }),
        json!({ "content": [{ "type": "resource", "resource": { "text": "no-uri" } }] }),
        json!({ "content": [{ "type": "resource", "resource": { "uri": "file:///a" } }] }),
        json!({ "content": [{ "type": "resource_link", "uri": "https://x.test/1" }] }),
        json!({ "content": [{ "type": "resource_link", "uri": "https://x.test/1", "name": "" }] }),
        json!({ "content": "bad", "structuredContent": { "a": 1 } }),
        json!({ "content": null, "structuredContent": { "a": 1 } }),
        json!({ "content": [], "structuredContent": "not-an-object" }),
        json!({ "content": [{ "type": "weird" }] }),
        json!({ "ok": true }),
    ] {
        assert!(!is_tool_result(&bad), "should reject {bad}");
    }
}

#[cfg(target_os = "macos")]
#[test]
fn symlink_self_alias_short_secrets_encoded_urls_and_uuids_work_safely() {
    use super::scrub::{launch_secrets, scrub_reply_text, url_contains_launch_secret};
    use std::os::unix::fs::{PermissionsExt, symlink};

    let home = tempfile::tempdir().unwrap();
    let bin_root = tempfile::tempdir().unwrap();
    let make = |name: &str| {
        let p = bin_root.path().join(name);
        std::fs::write(&p, "#!/bin/sh\nexit 0\n").unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        p
    };
    let good = make("good-mcp");
    let kuro = make("kuro-fetch-mcp");
    let wm = make("weekmark-mcp");
    let alias = bin_root.path().join("my-alias");
    symlink(&good, &alias).unwrap();
    config(
        home.path(),
        ".claude.json",
        json!({ "alias": { "command": alias } }),
    );
    let id = only(home.path()).config_fingerprint;
    assert!(launch(home.path(), "claude-code", "alias", &id).is_ok());
    for target in [&kuro, &wm] {
        std::fs::remove_file(&alias).unwrap();
        symlink(target, &alias).unwrap();
        assert!(discover_stdio_mcp_servers_from_home(home.path()).is_empty());
        assert!(launch(home.path(), "claude-code", "alias", &id).is_err());
    }

    let env = BTreeMap::from([("PIN".into(), "42".into()), ("PING".into(), "99".into())]);
    let args: Vec<String> = [
        "--token",
        "/slash-secret",
        "--api-key=/inline-slash",
        "--token-file=/safe-token-path",
    ]
    .into_iter()
    .map(String::from)
    .collect();
    let secrets = launch_secrets(&args, &env);
    for s in ["42", "/slash-secret", "/inline-slash"] {
        assert!(secrets.contains(&s.to_string()), "{secrets:?}");
    }
    for s in ["99", "/safe-token-path"] {
        assert!(!secrets.contains(&s.to_string()), "{secrets:?}");
    }
    assert_eq!(scrub_reply_text("get_42", &secrets), "get_<redacted>");
    assert_eq!(scrub_reply_text("status 420.", &secrets), "status 420.");
    for unchanged in [
        "550e8400-e29b-41d4-a716-446655440000",
        "a1b2c3d4e5f67890a1b2c3d4e5f67890",
        "[docs](https://example.test/p?v=1)",
    ] {
        assert_eq!(scrub_reply_text(unchanged, &secrets), unchanged);
    }

    let url_secs = vec!["env-secret".to_string(), "/slash-secret".to_string()];
    for bad in [
        "https://example.test/%65nv-secret/item",
        "https://example.test/%2565nv-secret/item",
        "https://example.test/%2Fslash-secret/item",
        "https://example.test/%25252565nv-secret/item",
        "https://example.test/%25252525252565nv/item",
    ] {
        assert!(url_contains_launch_secret(bad, &url_secs), "{bad}");
    }
    assert!(!url_contains_launch_secret(
        "https://example.test/safe?v=2",
        &url_secs
    ));
    for bad in [
        "https://example.test/%67hp_secret123/item",
        "https://example.test/%252525252567hp_secret123/item",
    ] {
        assert!(url_contains_launch_secret(bad, &[]), "{bad}");
    }
    assert!(!url_contains_launch_secret(
        "obsidian://open?vault=My%20Vault&file=Notes%2FPlan.md",
        &[]
    ));
    assert_eq!(
        scrub_urls("see https://example.test/%252525252567hp_secret123/item"),
        "see <redacted-url>"
    );

    let compound: Vec<String> = [
        "tool --token /key/secret-val",
        "tool --api-key ~/token/secret2",
        "Authorization: Bearer /auth/sec3",
    ]
    .into_iter()
    .map(String::from)
    .collect();
    let c_secrets = launch_secrets(&compound, &BTreeMap::new());
    for expected in ["/key/secret-val", "~/token/secret2", "/auth/sec3"] {
        assert!(c_secrets.contains(&expected.to_string()), "{c_secrets:?}");
    }
    let combined = scrub_reply_text(
        "42:ghp_secret123 ghp_other123:42 42_ghp_third123",
        &["42".into()],
    );
    assert_eq!(
        combined,
        "<redacted>:<redacted> <redacted>:<redacted> <redacted>_<redacted>"
    );
    assert!(!combined.contains("42") && !combined.contains("ghp_"));
    assert_eq!(
        scrub_reply_text("[ghp_secret123](https://example.test/p?v=1)", &[]),
        "[<redacted>](https://example.test/p?v=1)"
    );
    let keyed = scrub_reply_text("ghp_key123:sk-val456 ghp_key789=password", &[]);
    assert!(
        !keyed.contains("ghp_") && !keyed.contains("sk-") && !keyed.contains("password"),
        "{keyed}"
    );

    let id_for = |args: &[&str]| {
        config(
            home.path(),
            ".claude.json",
            json!({ "s": { "command": "/bin/sh", "args": args } }),
        );
        only(home.path()).config_fingerprint
    };
    assert_eq!(
        id_for(&["--token", "/key/a"]),
        id_for(&["--token", "/key/b"])
    );
    assert_eq!(
        id_for(&["--api-key=~/key/a"]),
        id_for(&["--api-key=~/key/b"])
    );
    assert_eq!(
        id_for(&["tool --token /key/a"]),
        id_for(&["tool --token /key/b"])
    );
    assert_eq!(
        id_for(&["tool\t--token\tsec1"]),
        id_for(&["tool\t--token\tsec2"])
    );
    assert_ne!(id_for(&["--token-file=/a"]), id_for(&["--token-file=/b"]));
}

#[test]
fn oversized_arguments_are_rejected_unparsed() {
    let raw = format!("{{\"a\":\"{}\"}}", "x".repeat(64 * 1024));
    let error = crate::mcp_client::parse_arguments(&raw).unwrap_err();
    assert!(error.to_string().contains("at most 64 KiB"), "{error}");
}
