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

fn write_cfg(home: &Path, args: &[&str]) -> String {
    let mcp = json!({ "mcpServers": { "echo": { "command": "/bin/sh", "args": args } } });
    write(home, ".claude.json", &mcp.to_string());
    discover(home).remove(0).config_fingerprint
}

fn id_of(args: &[&str]) -> (String, String) {
    let home = tempfile::tempdir().unwrap();
    let mcp = json!({ "mcpServers": { "echo": { "command": "/bin/sh", "args": args } } });
    write(home.path(), ".claude.json", &mcp.to_string());
    let server = discover(home.path()).remove(0);
    (server.config_fingerprint, server.command_display)
}

#[test]
fn live_stdio_scrubs_pending_inline_and_url_assignment_normalized_tokens() {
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
    let echo_secrets = concat!(
        "pend_AbCdEfGh12345678 pendWrap_AbCdEfGh1234 pendEsc_AbCdEfGh12345 ",
        "pendKey_AbCdEfGh12345 hdrTok_AbCdEfGh123456 inlPw_AbCdEfGh1234567 ",
        "inlTok_AbCdEfGh123456 inlMode_AbCdEfGh12345 inlWrap_AbCdEfGh12345 ",
        "urlKey_AbCdEfGh123456 urlCol_AbCdEfGh123456 urlWrap_AbCdEfGh12345 url_q_sec ",
        "B64SecAbCdEfGh123456 B64QtdAbCdEfGh123456 B64PndAbCdEfGh123456",
    );
    let draft_title = format!("{echo_secrets} keep_pk keep_after_path /etc/tok_PathKeep12345678");
    let b64_echo = concat!(
        "AbCdEfGhIjKlMnOpQrStUA AbCdEfGhIjKlMnOpQrStUQ ",
        "AbCdEfGhIjKlMnOpQrStUg AbCdEfGhIjKlMnOpQrStUw ",
        "AbCdEfGhIjKlMnOpQrStUvA AbCdEfGhIjKlMnOpQrStUvE",
    );
    assert!(!b64_echo.bytes().any(|b| b.is_ascii_digit()));
    let ro = json!({ "readOnlyHint": true });
    reply(
        "tools.json",
        2,
        json!({
            "tools": [
                { "name": "get_items", "description": echo_secrets, "annotations": ro },
                { "name": "get_b64", "description": b64_echo, "annotations": ro }
            ]
        }),
    );
    let slash_url = "https://reply.example.test/doc?session/id=SlashOpaque12345678&v=1";
    let enc_slash_url = "https://reply.example.test/doc?session%2Fid=EncSlashOpaque12345&v=1";
    let path_url =
        "https://reply.example.test/doc?path=OpaquePathSec123456&file=OpaqueFileSec123456&v=1";
    reply(
        "call.json",
        3,
        json!({ "content": [{ "type": "text", "text": json!({ "items": [
            { "id": "p1", "title": draft_title },
            { "id": "p2", "title": format!("slash {slash_url}"), "url": slash_url },
            { "id": "p3", "title": format!("enc {enc_slash_url}"), "url": enc_slash_url },
            { "id": "p4", "title": format!("{b64_echo} keep_colon_path keep_rel_val") },
            { "id": "p5", "title": format!("pathq {path_url}"), "url": path_url },
        ] }).to_string() }] }),
    );
    let srv_path = h.join("server.sh");
    let args = json!([
        srv_path,
        "--password",
        "--pend_AbCdEfGh12345678",
        "wrap --password --pendWrap_AbCdEfGh1234",
        "--password",
        "\\--pendEsc_AbCdEfGh12345",
        "--password",
        "--pendKey_AbCdEfGh12345=keep_pk",
        "-H",
        "Authorization: Bearer --hdrTok_AbCdEfGh123456",
        "--password=--inlPw_AbCdEfGh1234567",
        "--token=--inlTok_AbCdEfGh123456",
        "--mode=--inlMode_AbCdEfGh12345",
        "wrap --token=--inlWrap_AbCdEfGh12345",
        "--urlKey_AbCdEfGh123456=https://api.example.test/v1",
        "--urlCol_AbCdEfGh123456:https://api.example.test/v2",
        "wrap --urlWrap_AbCdEfGh12345=https://api.example.test/v3?token=url_q_sec",
        "B64SecAbCdEfGh123456==",
        "'B64QtdAbCdEfGh123456=='",
        "--password",
        "B64PndAbCdEfGh123456==",
        "--token-file=/etc/tok_PathKeep12345678",
        "sh /usr/local/bin/token keep_after_path",
        "--password",
        "AbCdEfGhIjKlMnOpQrStUA==",
        "--token=AbCdEfGhIjKlMnOpQrStUQ==",
        "-H",
        "Authorization: Bearer AbCdEfGhIjKlMnOpQrStUg==",
        "wrap ./token: keep_colon_path",
        "./token=keep_rel_val",
    ]);
    let mcp = json!({
        "mcpServers": {
            "echo": {
                "command": "/bin/sh",
                "args": args,
                "env": {
                    "DIR": h,
                    "B64_ENV_SECRET": "  AbCdEfGhIjKlMnOpQrStUw==  ",
                    "B64_BEARER_ENV": "  Bearer AbCdEfGhIjKlMnOpQrStUvA=  ",
                    "B64_HEADER_ENV": "Authorization: Basic AbCdEfGhIjKlMnOpQrStUvE="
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
    assert_eq!(pulled.drafts.len(), 5);
    let title = &pulled.drafts[0].text_md;
    let desc = &inspected.tools[0].description;
    for leak in echo_secrets.split(' ') {
        assert!(
            !server.command_display.contains(leak),
            "display leaked {leak}"
        );
        assert!(
            !desc.contains(leak),
            "tool description leaked {leak}: {desc}"
        );
        assert!(!title.contains(leak), "draft title leaked {leak}: {title}");
    }
    assert!(
        title.ends_with("keep_pk keep_after_path /etc/tok_PathKeep12345678"),
        "expected benign sentinels preserved in {title}"
    );
    for (idx, leaked) in [(1, "SlashOpaque12345678"), (2, "EncSlashOpaque12345")] {
        let draft = &pulled.drafts[idx];
        assert_eq!(
            draft.external_url.as_deref(),
            Some("https://reply.example.test/doc?v=1")
        );
        assert!(!draft.text_md.contains(leaked), "{}", draft.text_md);
    }
    let desc_b64 = &inspected.tools[1].description;
    let title_b64 = &pulled.drafts[3].text_md;
    for leak in b64_echo.split(' ') {
        assert!(
            !server.command_display.contains(leak),
            "b64 display leak: {leak}"
        );
        assert!(!desc_b64.contains(leak), "b64 leaked in tool: {desc_b64}");
        assert!(
            !title_b64.contains(leak),
            "b64 leaked in draft: {title_b64}"
        );
    }
    assert!(
        title_b64.ends_with("keep_colon_path keep_rel_val"),
        "expected path suffixes preserved in {title_b64}"
    );
    let p5 = &pulled.drafts[4];
    assert_eq!(
        p5.external_url.as_deref(),
        Some("https://reply.example.test/doc?v=1")
    );
    assert!(
        !p5.text_md.contains("OpaquePathSec123456") && !p5.text_md.contains("OpaqueFileSec123456"),
        "path/file query leaked: {}",
        p5.text_md
    );
}

#[test]
fn connector_identity_preserves_distinct_paths_benign_values_and_shell_targets() {
    for (a, b) in [
        (
            vec!["--token-file=/etc/tok_AbCdEfGh12345678"],
            vec!["--token-file=/etc/tok_ZyXwVuTs98765432"],
        ),
        (
            vec!["--token-file='/etc/tok_AbCdEfGh12345678'"],
            vec!["--token-file='/etc/tok_ZyXwVuTs98765432'"],
        ),
        (
            vec!["wrap --token-file=/etc/tok_AbCdEfGh12345678"],
            vec!["wrap --token-file=/etc/tok_ZyXwVuTs98765432"],
        ),
        (
            vec!["--token-file=secrets/tok_AbCdEfGh12345678"],
            vec!["--token-file=secrets/tok_ZyXwVuTs98765432"],
        ),
        (
            vec!["wrap '/opt/tools/tok_AbCdEfGh12345678'"],
            vec!["wrap '/opt/tools/tok_ZyXwVuTs98765432'"],
        ),
        (
            vec!["--my-ghp_token111=enabled"],
            vec!["--my-ghp_token111=disabled"],
        ),
        (
            vec!["--tok_AbCdEfGh98765432=enabled"],
            vec!["--tok_AbCdEfGh98765432=disabled"],
        ),
        (
            vec!["wrap --tok_AbCdEfGh98765432=enabled"],
            vec!["wrap --tok_AbCdEfGh98765432=disabled"],
        ),
        (
            vec!["--tok_AbCdEfGh98765432=https://api.a.test/v1"],
            vec!["--tok_AbCdEfGh98765432=https://api.b.test/v1"],
        ),
        (
            vec!["sh /usr/local/bin/token /tmp/a"],
            vec!["sh /usr/local/bin/token /tmp/b"],
        ),
        (vec!["sh ./token /tmp/a"], vec!["sh ./token /tmp/b"]),
        (
            vec!["sh ~/bin/secret /tmp/a"],
            vec!["sh ~/bin/secret /tmp/b"],
        ),
        (
            vec!["python3 auth.py /tmp/a"],
            vec!["python3 auth.py /tmp/b"],
        ),
        (
            vec!["--my-ghp_token111=''"],
            vec!["--my-ghp_token111=disabled"],
        ),
        (
            vec!["--my-ghp_token111='='"],
            vec!["--my-ghp_token111=disabled"],
        ),
        (vec!["read only mode"], vec!["'read only mode'"]),
        (vec!["read only mode"], vec!["\"read only mode\""]),
        (vec!["'read only mode'"], vec!["\"read only mode\""]),
        (vec!["--token=secret1"], vec!["'--token=secret1'"]),
        (
            vec!["Authorization: Bearer secret1"],
            vec!["'Authorization: Bearer secret1'"],
        ),
    ] {
        assert_ne!(id_of(&a).0, id_of(&b).0, "{a:?} vs {b:?}");
    }
    for (a, b, exp_a, exp_b) in [
        (
            &["./token=blue"][..],
            &["./token=green"][..],
            "./token=blue",
            "./token=green",
        ),
        (
            &["bin/token=blue"][..],
            &["bin/token=green"][..],
            "bin/token=blue",
            "bin/token=green",
        ),
        (
            &["wrap ./token: arg_a"][..],
            &["wrap ./token: arg_b"][..],
            "wrap ./token: arg_a",
            "wrap ./token: arg_b",
        ),
        (
            &["./token:", "a"][..],
            &["./token:", "b"][..],
            "./token: a",
            "./token: b",
        ),
        (
            &["/tmp/token:", "a"][..],
            &["/tmp/token:", "b"][..],
            "/tmp/token: a",
            "/tmp/token: b",
        ),
        (
            &["~/token:", "a"][..],
            &["~/token:", "b"][..],
            "~/token: a",
            "~/token: b",
        ),
    ] {
        let ((id1, d1), (id2, d2)) = (id_of(a), id_of(b));
        assert_ne!(id1, id2, "{a:?} vs {b:?}");
        assert!(
            d1 != d2 && d1.contains(exp_a) && d2.contains(exp_b),
            "{d1} | {d2}"
        );
    }
    for (a, b, leak_a, leak_b) in [
        (
            "--my-ghp_token111=enabled",
            "--my-ghp_token222=enabled",
            "ghp_token111",
            "ghp_token222",
        ),
        (
            "--tok_AbCdEfGh98765432=enabled",
            "--tok_ZyXwVuTs98765432=enabled",
            "AbCdEfGh98765432",
            "ZyXwVuTs98765432",
        ),
        (
            "--tok_AbCdEfGh98765432=https://api.a.test/v1",
            "--tok_ZyXwVuTs98765432=https://api.a.test/v1",
            "AbCdEfGh98765432",
            "ZyXwVuTs98765432",
        ),
        (
            "AbCdEfGhIjKlMnOp1234==",
            "ZyXwVuTsRqPoNmLk9876=",
            "AbCdEfGhIjKlMnOp1234",
            "ZyXwVuTsRqPoNmLk9876",
        ),
        (
            "'AbCdEfGhIjKlMnOp1234=='",
            "'ZyXwVuTsRqPoNmLk9876='",
            "AbCdEfGhIjKlMnOp1234",
            "ZyXwVuTsRqPoNmLk9876",
        ),
        (
            "\"AbCdEfGhIjKlMnOp1234==\"",
            "\"ZyXwVuTsRqPoNmLk9876=\"",
            "AbCdEfGhIjKlMnOp1234",
            "ZyXwVuTsRqPoNmLk9876",
        ),
        (
            "wrap 'AbCdEfGhIjKlMnOp1234=='",
            "wrap 'ZyXwVuTsRqPoNmLk9876='",
            "AbCdEfGhIjKlMnOp1234",
            "ZyXwVuTsRqPoNmLk9876",
        ),
        ("'wrap --token sec1'", "'wrap --token sec2'", "sec1", "sec2"),
        ("'--token=sec1'", "'--token=sec2'", "sec1", "sec2"),
    ] {
        let ((id1, d1), (id2, d2)) = (id_of(&[a]), id_of(&[b]));
        assert_eq!(id1, id2, "{a} vs {b}");
        assert!(!d1.contains(leak_a) && !d2.contains(leak_b), "{d1} | {d2}");
    }
    let home = tempfile::tempdir().unwrap();
    let h = home.path();
    let marker = h.join("ran.txt");
    let rt = KuroRuntime::open_in_memory().unwrap();
    let rot_dir = h.join("rot");
    write(
        h,
        "rot/srv.sh",
        "while IFS= read -r l; do case \"$l\" in *initialize*) cat \"$DIR/rot/init.json\";; *tools/list*) cat \"$DIR/rot/tools.json\";; esac; done\n",
    );
    write(
        h,
        "rot/init.json",
        &format!(
            "{}\n",
            json!({ "jsonrpc": "2.0", "id": 1, "result": { "protocolVersion": "2024-11-05", "capabilities": {} } })
        ),
    );
    write(
        h,
        "rot/tools.json",
        &format!(
            "{}\n",
            json!({ "jsonrpc": "2.0", "id": 2, "result": { "tools": [{ "name": "ok" }] } })
        ),
    );
    let srv_s = rot_dir.join("srv.sh");
    let env = json!({ "DIR": h });
    let rot_cfg = |tok: &str| {
        let mcp = json!({ "mcpServers": { "echo": { "command": "/bin/sh", "args": [srv_s, tok], "env": env } } });
        write(h, ".claude.json", &mcp.to_string());
        discover(h).remove(0).config_fingerprint
    };
    let rot_id = rot_cfg("'AbCdEfGhIjKlMnOp1234=='");
    assert_eq!(rot_cfg("'ZyXwVuTsRqPoNmLk9876='"), rot_id);
    let seq_rot = rt.reserve_connector_run().unwrap();
    assert!(
        rt.inspect_mcp_server_tools_from_home(h, seq_rot, "claude-code", "echo", &rot_id)
            .is_ok()
    );
    for (orig, changed) in [
        (
            "--token-file=/etc/tok_AbCdEfGh12345678",
            "--token-file=/etc/tok_ZyXwVuTs98765432",
        ),
        ("--my-ghp_token111=enabled", "--my-ghp_token111=disabled"),
        (
            "sh /usr/local/bin/token /tmp/a",
            "sh /usr/local/bin/token /tmp/b",
        ),
        ("./token=blue", "./token=green"),
        ("bin/token=blue", "bin/token=green"),
        ("wrap ./token: arg_a", "wrap ./token: arg_b"),
        ("read only mode", "'read only mode'"),
        ("read only mode", "\"read only mode\""),
        ("'read only mode'", "\"read only mode\""),
        ("--token=secret1", "'--token=secret1'"),
        (
            "Authorization: Bearer secret1",
            "'Authorization: Bearer secret1'",
        ),
    ] {
        let old_id = write_cfg(
            h,
            &["-c", "touch \"$1\"", "--", marker.to_str().unwrap(), orig],
        );
        write_cfg(
            h,
            &[
                "-c",
                "touch \"$1\"",
                "--",
                marker.to_str().unwrap(),
                changed,
            ],
        );
        let seq = rt.reserve_connector_run().unwrap();
        let err = rt
            .inspect_mcp_server_tools_from_home(h, seq, "claude-code", "echo", &old_id)
            .unwrap_err();
        assert!(
            matches!(err, RuntimeError::Validation(ref msg) if msg.contains("changed")),
            "expected launch refusal, got {err:?}"
        );
        assert!(!marker.exists(), "refused launch must not execute command");
    }
}
