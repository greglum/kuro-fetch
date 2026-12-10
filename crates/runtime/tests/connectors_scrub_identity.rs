#![cfg(target_os = "macos")]

use kuro_fetch_runtime::discover_stdio_mcp_servers_from_home as discover;
use kuro_fetch_runtime::{KuroRuntime, RuntimeError};
use serde_json::{Value, json};
use std::path::Path;

fn write(root: &Path, relative: &str, body: &str) {
    let path = root.join(relative);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, body).unwrap();
}

fn id_with(args: &[&str], env: Value) -> (String, String) {
    let home = tempfile::tempdir().unwrap();
    let mcp =
        json!({ "mcpServers": { "echo": { "command": "/bin/sh", "args": args, "env": env } } });
    write(home.path(), ".claude.json", &mcp.to_string());
    let server = discover(home.path()).remove(0);
    (server.config_fingerprint, server.command_display)
}

fn write_cfg(root: &Path, args: &[&str], env: Value) -> String {
    let mcp =
        json!({ "mcpServers": { "echo": { "command": "/bin/sh", "args": args, "env": env } } });
    write(root, ".claude.json", &mcp.to_string());
    discover(root).remove(0).config_fingerprint
}

#[test]
fn identity_preserves_settings_auth_schemes_and_inline_quotes() {
    let rt = KuroRuntime::open_in_memory().unwrap();
    let home = tempfile::tempdir().unwrap();
    let h = home.path();
    let marker = h.join("ran.txt");

    let pairs: &[(&[&str], Value, &[&str], Value)] = &[
        (
            &["--mode=Release2026Candidate"],
            json!({}),
            &["--mode=Release2027Candidate"],
            json!({}),
        ),
        (
            &["Release2026Candidate"],
            json!({}),
            &["Release2027Candidate"],
            json!({}),
        ),
        (
            &[],
            json!({ "APP_MODE": "Release2026Candidate" }),
            &[],
            json!({ "APP_MODE": "Release2027Candidate" }),
        ),
        (
            &["Authorization: Bearer sec1"],
            json!({}),
            &["Authorization: Basic sec1"],
            json!({}),
        ),
        (
            &["-H", "Authorization: Bearer sec1"],
            json!({}),
            &["-H", "Authorization: Basic sec1"],
            json!({}),
        ),
        (
            &["--header=Authorization: Bearer sec1"],
            json!({}),
            &["--header=Authorization: Basic sec1"],
            json!({}),
        ),
        (
            &["-HAuthorization: Bearer sec1"],
            json!({}),
            &["-HAuthorization: Basic sec1"],
            json!({}),
        ),
        (
            &["'Authorization: Bearer sec1'"],
            json!({}),
            &["'Authorization: Basic sec1'"],
            json!({}),
        ),
        (
            &[],
            json!({ "AUTHORIZATION": "Bearer sec1" }),
            &[],
            json!({ "AUTHORIZATION": "Basic sec1" }),
        ),
        (
            &[],
            json!({ "API_HEADER": "Authorization: Bearer sec1" }),
            &[],
            json!({ "API_HEADER": "Authorization: Basic sec1" }),
        ),
        (
            &["--token=secret1"],
            json!({}),
            &["--token='secret1'"],
            json!({}),
        ),
        (
            &["--token=secret1"],
            json!({}),
            &["--token=\"secret1\""],
            json!({}),
        ),
        (
            &["--token='secret1'"],
            json!({}),
            &["--token=\"secret1\""],
            json!({}),
        ),
        (
            &["--url=https://example.test/?mode=Release2026Candidate"],
            json!({}),
            &["--url=https://example.test/?mode=Release2027Candidate"],
            json!({}),
        ),
        (
            &[],
            json!({ "API_URL": "https://example.test/?mode=Release2026Candidate" }),
            &[],
            json!({ "API_URL": "https://example.test/?mode=Release2027Candidate" }),
        ),
        (
            &[],
            json!({ "REQUEST_METADATA": "Authorization: Basic YQ==" }),
            &[],
            json!({ "REQUEST_METADATA": "Authorization: Bearer YQ==" }),
        ),
        (
            &[],
            json!({ "REQUEST_METADATA": "Bearer YQ==" }),
            &[],
            json!({ "REQUEST_METADATA": "Basic YQ==" }),
        ),
    ];

    for (args_a, env_a, args_b, env_b) in pairs {
        assert_ne!(
            id_with(args_a, env_a.clone()).0,
            id_with(args_b, env_b.clone()).0,
            "{args_a:?} {env_a} vs {args_b:?} {env_b}"
        );
        let m = marker.to_str().unwrap();
        let mut a = vec!["-c", "touch \"$1\"", "--", m];
        a.extend_from_slice(args_a);
        let mut b = vec!["-c", "touch \"$1\"", "--", m];
        b.extend_from_slice(args_b);
        let old_id = write_cfg(h, &a, env_a.clone());
        write_cfg(h, &b, env_b.clone());
        let seq = rt.reserve_connector_run().unwrap();
        let err = rt
            .inspect_mcp_server_tools_from_home(h, seq, "claude-code", "echo", &old_id)
            .unwrap_err();
        assert!(
            matches!(err, RuntimeError::Validation(ref msg) if msg.contains("changed")),
            "{err:?}"
        );
        assert!(!marker.exists(), "refused launch must not execute command");
    }

    for (args_a, env_a, args_b, env_b) in [
        (
            &["Authorization: Bearer sec1"][..],
            json!({}),
            &["Authorization: Bearer sec2"][..],
            json!({}),
        ),
        (
            &["--token='sec1'"],
            json!({}),
            &["--token='sec2'"],
            json!({}),
        ),
        (
            &["AbCdEfGhIjKlMnOpQrStUA=="],
            json!({}),
            &["ZyXwVuTsRqPoNmLkJiHgFA=="],
            json!({}),
        ),
        (
            &[],
            json!({ "AUTHORIZATION": "Bearer sec1" }),
            &[],
            json!({ "AUTHORIZATION": "Bearer sec2" }),
        ),
        (
            &["--url=https://example.test/?token=sec1&mode=Release2026Candidate"],
            json!({}),
            &["--url=https://example.test/?token=sec2&mode=Release2026Candidate"],
            json!({}),
        ),
        (
            &[],
            json!({ "REQUEST_METADATA": "Authorization: Basic YQ==" }),
            &[],
            json!({ "REQUEST_METADATA": "Authorization: Basic Yg==" }),
        ),
        (
            &[],
            json!({ "REQUEST_METADATA": "Bearer YQ==" }),
            &[],
            json!({ "REQUEST_METADATA": "Bearer Yg==" }),
        ),
    ] {
        let ((id1, d1), (id2, d2)) = (id_with(args_a, env_a), id_with(args_b, env_b));
        assert_eq!(id1, id2, "{args_a:?} vs {args_b:?}");
        assert!(
            !d1.contains("sec1") && !d2.contains("sec2") && !d1.contains("AbCdEfGh"),
            "{d1} | {d2}"
        );
    }

    let deep_d = format!("{}sec1{}", "\"".repeat(40_000), "\"".repeat(40_000));
    let deep_d2 = format!("{}sec2{}", "\"".repeat(40_000), "\"".repeat(40_000));
    let deep_s = format!("--token={}sec1{}", "'".repeat(40_000), "'".repeat(40_000));
    let deep_s2 = format!("--token={}sec2{}", "'".repeat(40_000), "'".repeat(40_000));
    let (id_dd1, disp_dd) = id_with(&[], json!({ "API_KEY": deep_d }));
    let (id_dd2, _) = id_with(&[], json!({ "API_KEY": deep_d2 }));
    assert_eq!(id_dd1, id_dd2);
    assert!(!disp_dd.contains("sec1"));
    let (id_ds1, disp_ds) = id_with(&[&deep_s], json!({}));
    let (id_ds2, _) = id_with(&[&deep_s2], json!({}));
    assert_eq!(id_ds1, id_ds2);
    assert!(!disp_ds.contains("sec1"));
}

#[test]
fn live_stdio_scrubs_digit_free_b64_queries_standalone_tokens_and_short_basic_envs() {
    let home = tempfile::tempdir().unwrap();
    let h = home.path();
    let script = concat!(
        "cd \"$DIR\"\n",
        "while IFS= read -r l; do case \"$l\" in ",
        "*initialize*) cat init.json;; ",
        "*tools/list*) cat tools.json;; ",
        "*tools/call*) cat call.json;; ",
        "esac; done\n",
    );
    write(h, "server.sh", script);
    let reply = |file: &str, id: u8, result: Value| {
        let body = json!({ "jsonrpc": "2.0", "id": id, "result": result });
        write(h, file, &format!("{body}\n"));
    };
    reply(
        "init.json",
        1,
        json!({ "protocolVersion": "2024-11-05", "capabilities": {} }),
    );

    let standalone_echo =
        "AbCdEfGhIjKlMnOpQrStUA AbCdEfGhIjKlMnOpQrStUQ AbCdEfGhIjKlMnOpQrStUvA abcdefghijk";
    let short_echo = "YQ== YWI= YQ YWI get_YQ get_YWI";
    let tool_desc = format!("{standalone_echo} {short_echo}");
    let ro = json!({ "readOnlyHint": true });
    reply(
        "tools.json",
        2,
        json!({ "tools": [{ "name": "get_items", "description": tool_desc, "annotations": ro }] }),
    );

    let keys = [
        "path",
        "file",
        "dir",
        "socket",
        "url",
        "uri",
        "endpoint",
        "host",
        "session/id",
        "session%2Fid",
    ];
    let values = [
        "ZyXwVuTsRqPoNmLkJiHgFA==",
        "ZyXwVuTsRqPoNmLkJiHgFA%3D%3D",
        "ZyXwVuTsRqPoNmLkJiHgFA",
        "QUFBQUFBQUFBQUFBQUFBQQ==",
    ];
    let mut items = vec![
        json!({ "id": "creds", "title": tool_desc }),
        json!({ "id": "obs", "title": "note", "url": "obsidian://open?vault=My%20Vault&file=Daily%2F2026-12-10-Project-Notes.md" }),
    ];
    for (ki, key) in keys.iter().enumerate() {
        for (vi, val) in values.iter().enumerate() {
            let u = format!("https://reply.example.test/doc?{key}={val}&v=1");
            items
                .push(json!({ "id": format!("q-{ki}-{vi}"), "title": format!("q {u}"), "url": u }));
        }
    }
    let uni_items = [
        (
            "uni-1",
            "https://reply.example.test/doc?path=QUFBQUFBQUFBQUFBQUFBQQ&v=1",
            "QUFBQUFBQUFBQUFBQUFBQQ",
        ),
        (
            "uni-2",
            "https://reply.example.test/doc?file=mnopqrstuvwxyzzzzzzzzz&v=1",
            "mnopqrstuvwxyzzzzzzzzz",
        ),
    ];
    for (id, u, _) in uni_items {
        items.push(json!({ "id": id, "title": format!("u {u}"), "url": u }));
    }
    let bad_obs = [
        (
            "obs-bad-1",
            "obsidian://open?vault=My%20Vault&file=ZxCvBnMaSdFgHjKlQwErTg==",
            "ZxCvBnMaSdFgHjKlQwErTg",
        ),
        (
            "obs-bad-2",
            "obsidian://open?vault=My%20Vault&file=Notes%2FQUFBQUFBQUFBQUFBQUFBQQ",
            "QUFBQUFBQUFBQUFBQUFBQQ",
        ),
        (
            "obs-bad-3",
            "obsidian://open?vault=ZyXwVuTsRqPoNmLkJiHgFA==&file=Notes%2FPlan.md",
            "ZyXwVuTsRqPoNmLkJiHgFA",
        ),
    ];
    for (id, u, _) in bad_obs {
        items.push(json!({ "id": id, "title": format!("o {u}"), "url": u }));
    }
    reply(
        "call.json",
        3,
        json!({ "content": [{ "type": "text", "text": json!({ "items": items }).to_string() }] }),
    );

    let srv_path = h.join("server.sh");
    let args = json!([
        srv_path,
        "AbCdEfGhIjKlMnOpQrStUA==",
        "'AbCdEfGhIjKlMnOpQrStUQ=='",
        "AbCdEfGhIjKlMnOpQrStUvA=",
        "abcdefghijk=",
        "YWI",
        "./token=YWI"
    ]);
    let mcp = json!({
        "mcpServers": {
            "echo": {
                "command": "/bin/sh",
                "args": args,
                "env": {
                    "DIR": h,
                    "B64_HEADER_ENV": "Authorization: Basic YQ==",
                    "B64_HEADER_ENV_3": "Authorization: Basic YWI="
                }
            }
        }
    });
    write(h, ".claude.json", &mcp.to_string());
    let server = discover(h).remove(0);
    let rt = KuroRuntime::open_in_memory().unwrap();
    let seq1 = rt.reserve_connector_run().unwrap();
    let inspected = rt
        .inspect_mcp_server_tools_from_home(
            h,
            seq1,
            "claude-code",
            "echo",
            &server.config_fingerprint,
        )
        .unwrap();
    let seq2 = rt.reserve_connector_run().unwrap();
    let pulled = rt
        .pull_mcp_server_tool_from_home(
            h,
            seq2,
            "claude-code",
            "echo",
            &server.config_fingerprint,
            "get_items",
            "{}",
        )
        .unwrap();

    let n_q = keys.len() * values.len();
    assert_eq!(
        pulled.drafts.len(),
        2 + n_q + uni_items.len() + bad_obs.len()
    );
    let desc = &inspected.tools[0].description;
    let cred_text = &pulled.drafts[0].text_md;
    for leak in [
        "AbCdEfGhIjKlMnOpQrStUA",
        "AbCdEfGhIjKlMnOpQrStUQ",
        "AbCdEfGhIjKlMnOpQrStUvA",
        "abcdefghijk",
        "YQ",
        "YWI",
    ] {
        assert!(
            !server.command_display.contains(leak),
            "display leaked {leak}: {}",
            server.command_display
        );
        assert!(
            !desc.contains(leak),
            "tool description leaked {leak}: {desc}"
        );
        assert!(
            !cred_text.contains(leak),
            "draft leaked {leak}: {cred_text}"
        );
    }
    assert!(desc.contains("get_<redacted>") && cred_text.contains("get_<redacted>"));
    assert_eq!(
        pulled.drafts[1].external_url.as_deref(),
        Some("obsidian://open?vault=My%20Vault&file=Daily%2F2026-12-10-Project-Notes.md")
    );

    for draft in &pulled.drafts[2..2 + n_q] {
        assert_eq!(
            draft.external_url.as_deref(),
            Some("https://reply.example.test/doc?v=1"),
            "{draft:?}"
        );
        for leak in ["ZyXwVuTsRqPoNmLkJiHgFA", "QUFBQUFBQUFBQUFBQUFBQQ"] {
            assert!(
                !draft.text_md.contains(leak),
                "query leak {leak}: {}",
                draft.text_md
            );
        }
    }
    for (draft, (_, _, leak)) in pulled.drafts[2 + n_q..2 + n_q + uni_items.len()]
        .iter()
        .zip(uni_items)
    {
        assert_eq!(
            draft.external_url.as_deref(),
            Some("https://reply.example.test/doc?v=1"),
            "{draft:?}"
        );
        assert!(
            !draft.text_md.contains(leak),
            "uniform b64 leak {leak}: {}",
            draft.text_md
        );
    }
    for (draft, (_, _, leak)) in pulled.drafts[2 + n_q + uni_items.len()..]
        .iter()
        .zip(bad_obs)
    {
        assert_eq!(
            draft.external_url, None,
            "unsafe obsidian url survived: {draft:?}"
        );
        assert!(
            !draft.text_md.contains(leak),
            "unsafe obsidian leak {leak}: {}",
            draft.text_md
        );
    }
}
