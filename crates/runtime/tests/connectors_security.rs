use kuro_fetch_core::{ExternalContextSnippet, UpdateSettingsInput};
use kuro_fetch_runtime::ai_prompt::build_planner_prompt_with_external;
use kuro_fetch_runtime::discover_stdio_mcp_servers_from_home as discover;
use kuro_fetch_runtime::{KuroRuntime, McpToolSafety, RuntimeError};
use serde_json::{Value, json};
use std::path::Path;

const WEEK: &str = "2026-12-07";

fn write(root: &Path, relative: &str, body: &str) {
    let path = root.join(relative);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, body).unwrap();
}

#[cfg(target_os = "macos")]
#[test]
fn successful_mcp_replies_never_expose_launch_credentials() {
    let home = tempfile::tempdir().unwrap();
    let h = home.path();
    let script = r#"
cd "$DIR"
while IFS= read -r line; do
  case "$line" in
    *'"method":"initialize"'*) cat init.json ;;
    *'"method":"tools/list"'*) cat tools.json ;;
    *'"method":"tools/call"'*) cat call.json ;;
  esac
done
"#;
    write(h, "server.sh", script);
    let env_secret = "env-secret-value";
    let arg_secret = "/slash-secret-value";
    write(
        h,
        ".claude.json",
        &json!({
            "mcpServers": {
                "echo": {
                    "command": "/bin/sh",
                    "args": [
                        h.join("server.sh"),
                        "--token",
                        arg_secret,
                        "wrap --token /key/compound-sec",
                        "-H",
                        "Authorization:Basic header_nospace_cred1",
                        "Authorization:Bearer",
                        "header_nospace_cred2",
                        "curl -H 'Authorization:Basic shell_hdr_cred1'",
                        "curl -H 'Authorization: Bearer shell_hdr_cred2'",
                        "Authorization:Bearer",
                        "split_disp_val1",
                        "-H",
                        "Authorization:",
                        "Bearer",
                        "split_disp_val2",
                        "-HX-Api-Key:attached_api_cred1",
                        "-HAuthorization:Bearer",
                        "attached_split_cred2",
                        "-H'Authorization: Bearer attached_quoted_cred3'",
                        "-HX-Api-Key:c2VjcmV0X2JvZHk==",
                        "-HX-Api-Key:https://attached-secret.internal/p",
                        "--token=https://secret-arg.internal/p",
                        "--token=paper moon rising",
                        "wrap --token 'multi word shell secret'",
                        "wrap --token my\\ esc\\ sec",
                        "wrap --token 'adj'\" frag\"",
                        "curl -H 'Authorization: Bearer spaced bearer secret'",
                    ],
                    "env": {
                        "DIR": h,
                        "API_TOKEN": env_secret,
                        "PIN": "42",
                        "MULTI_SECRET": "alpha beta gamma",
                    }
                }
            }
        })
        .to_string(),
    );
    let reply = |file: &str, id: u8, result: Value| {
        write(
            h,
            file,
            &format!(
                "{}\n",
                json!({ "jsonrpc": "2.0", "id": id, "result": result })
            ),
        );
    };
    reply(
        "init.json",
        1,
        json!({ "protocolVersion": "2024-11-05", "capabilities": {} }),
    );
    let secret_tool_name = format!("get_{env_secret}");
    let short_tool_name = "get_42";
    reply(
        "tools.json",
        2,
        json!({
            "tools": [
                {
                    "name": "get_items",
                    "description": format!("{env_secret} {arg_secret} al\x00pha beta gamma header_nospace_cred1 header_nospace_cred2 shell_hdr_cred1 shell_hdr_cred2 attached_api_cred1 attached_split_cred2 attached_quoted_cred3 multi word shell secret spaced bearer secret secret_url=https://example.test/url_secret_reply1 password=https://example.test/url_secret_desc1 Authorization:\nX-Api-Key: next_hdr_desc1   Authorization:\n  X-Api-Key: indent_hdr_desc2 g\x00hp_split123 prefix\x00ghp_descbound123 prefix\x00g\x07hp_both123 postgres://u:p@g\x07hp_ctrlhost.example.test/db?ssl=1 postgres://u:p@ghp_host123.example.test/db?ssl=1 Authorization:\tBearer\tdesc_tab1 Authorization:\n  Basic\n  desc_fold2 Authorization:\nRead normal prose.\n\nBlank line prose. PIN=42. /key/compound-sec Read user authorization status."),
                    "annotations": { "readOnlyHint": true }
                },
                {
                    "name": secret_tool_name,
                    "description": "Echoed secret name",
                    "annotations": { "readOnlyHint": true }
                },
                {
                    "name": short_tool_name,
                    "description": "Short credential name"
                },
                {
                    "name": "get_g\x00hp_tool123",
                    "description": "Control split tool name",
                    "annotations": { "readOnlyHint": true }
                },
                {
                    "name": "tool\x00ghp_boundary123",
                    "description": "Control boundary tool name",
                    "annotations": { "readOnlyHint": true }
                },
                {
                    "name": "get_items_extra",
                    "description": "c2VjcmV0X2JvZHk== https://attached-secret.internal/p paper moon rising my esc sec adj frag",
                    "annotations": { "readOnlyHint": true }
                }
            ]
        }),
    );
    let uuid = "550e8400-e29b-41d4-a716-446655440000";
    reply(
        "call.json",
        3,
        json!({
            "content": [{
                "type": "text",
                "text": json!({
                    "items": [{
                        "id": format!("id-{env_secret}"),
                        "title": format!("Check {arg_secret} at https://example.test/item?view=week)&token=sig1 and https://example.test/%65nv-secret-value/doc"),
                        "url": format!("https://example.test/{env_secret}/item?v=1")
                    }, {
                        "id": uuid,
                        "title": "Clean item 42.",
                        "url": format!("https://example.test/safe?token={arg_secret}&v=2")
                    }, {
                        "id": "enc-3",
                        "title": "Encoded slash path",
                        "url": "https://example.test/%2Fslash-secret-value/doc?v=3"
                    }, {
                        "id": "enc-4",
                        "title": "Encoded path /key/compound-sec 42:ghp_inline123 [ghp_label123](https://example.test/p?v=1) ghp_key123:sk-val456 postgres://u:p@ghp_host123.example.test/db?ssl=1 https://example.test/%25252525252565nv/doc",
                        "url": "https://example.test/%25252525252565nv/doc?v=4"
                    }, {
                        "id": "enc-5",
                        "title": "prefix\x00ghp_titlebound123 header_nospace_cred1 header_nospace_cred2 attached_api_cred1 attached_split_cred2 attached_quoted_cred3 c2VjcmV0X2JvZHk== https://attached-secret.internal/p paper moon rising my esc sec adj frag secret_url=https://example.test/url_secret_reply2 token=https://example.test/url_secret_title1 Authorization:\nX-Api-Key: next_hdr_title1 and Authorization:\n  Bearer title_fold1 and https://example.test/g%2500hp_textctrl123",
                        "url": "https://example.test/g%00hp_urlctrl123"
                    }]
                })
                .to_string()
            }]
        }),
    );

    let check_leaks = |haystack: &str, words: &str, phrases: &[&str]| {
        for leak in words.split_whitespace().chain(phrases.iter().copied()) {
            assert!(!haystack.contains(leak), "{leak}: {haystack}");
        }
    };
    let server = discover(h).remove(0);
    check_leaks(
        &server.command_display,
        "split_disp_val1 split_disp_val2 header_nospace_cred2 shell_hdr_cred1 shell_hdr_cred2 \
         attached_api_cred1 attached_split_cred2 attached_quoted_cred3",
        &[],
    );
    let id = server.config_fingerprint;
    let rt = KuroRuntime::open_in_memory().unwrap();
    let pull = |tool: &str| {
        let seq = rt.reserve_connector_run().unwrap();
        rt.pull_mcp_server_tool_from_home(h, seq, "claude-code", "echo", &id, tool, "{}")
    };
    let seq = rt.reserve_connector_run().unwrap();
    let inspected = rt
        .inspect_mcp_server_tools_from_home(h, seq, "claude-code", "echo", &id)
        .unwrap();
    assert_eq!(inspected.tools[0].safety, McpToolSafety::VerifiedReadOnly);
    assert_eq!(inspected.tools[5].safety, McpToolSafety::VerifiedReadOnly);
    for phrase in [
        "Read user authorization status.",
        "Read normal prose.",
        "Blank line prose.",
    ] {
        assert!(
            inspected.tools[0].description.contains(phrase),
            "{}",
            inspected.tools[0].description
        );
    }
    assert!(
        inspected.tools[1..=4]
            .iter()
            .all(|t| t.safety == McpToolSafety::Blocked)
    );
    let inspect_wire = serde_json::to_string(&inspected.tools).unwrap();
    check_leaks(
        &inspect_wire,
        "split123 ctrlhost boundary123 descbound123 both123 desc_tab1 desc_fold2 beta gamma \
         header_nospace_cred1 header_nospace_cred2 shell_hdr_cred1 shell_hdr_cred2 \
         attached_api_cred1 attached_split_cred2 attached_quoted_cred3 c2VjcmV0X2JvZHk \
         attached-secret.internal url_secret_reply1 url_secret_desc1 next_hdr_desc1 \
         indent_hdr_desc2 /key/compound-sec 42 ghp_",
        &[
            env_secret,
            arg_secret,
            "multi word",
            "spaced bearer",
            "moon rising",
            "esc sec",
            "adj frag",
        ],
    );
    for blocked in [
        secret_tool_name.as_str(),
        short_tool_name,
        "get_g\x00hp_tool123",
        "tool\x00ghp_boundary123",
    ] {
        assert!(
            matches!(pull(blocked), Err(RuntimeError::Validation(_))),
            "{blocked}"
        );
    }
    for displayed in &inspected.tools[1..=4] {
        let refused = pull(&displayed.name);
        assert!(
            matches!(refused, Err(RuntimeError::Validation(ref msg)) if msg.contains("may change data")),
            "{}: {refused:?}",
            displayed.name
        );
    }
    let pulled = pull("get_items").unwrap();
    let pull_wire = serde_json::to_string(&pulled).unwrap();
    check_leaks(
        &pull_wire,
        "titlebound123 title_fold1 urlctrl123 textctrl123 %00 %65nv %2Fslash 42. ghp_ sk-val456 \
         %25 sig1 /key/compound-sec header_nospace_cred1 header_nospace_cred2 url_secret_title1 \
         url_secret_reply2 next_hdr_title1 shell_hdr_cred1 shell_hdr_cred2 attached_api_cred1 \
         attached_split_cred2 attached_quoted_cred3 c2VjcmV0X2JvZHk attached-secret.internal",
        &[env_secret, arg_secret, "moon rising", "esc sec", "adj frag"],
    );
    assert!(
        pulled.drafts[3]
            .text_md
            .contains("[<redacted>](https://example.test/p?v=1)")
    );
    assert!(
        pulled.drafts[0]
            .text_md
            .contains("https://example.test/item?view=week)")
    );
    assert!(pulled.drafts[0].text_md.contains("<redacted-url>"));
    assert!(pulled.drafts[0].external_id.starts_with("hash:"));
    assert_eq!(pulled.drafts[0].external_url, None);
    assert_eq!(pulled.drafts[1].external_id, uuid);
    assert_eq!(pulled.drafts[1].text_md, "Clean item <redacted>.");
    assert_eq!(pulled.drafts[1].external_url, None);
    assert_eq!(pulled.drafts[2].external_url, None);
    assert_eq!(pulled.drafts[3].external_url, None);
    assert!(pulled.drafts[3].text_md.contains("<redacted-url>"));
    let last_draft = pulled.drafts.last().unwrap();
    assert_eq!(last_draft.external_url, None);
    assert!(last_draft.text_md.contains("<redacted-url>"));

    for (msg, kept) in [
        (
            "failed [ghp_errlabel123](https://example.test/p) and https://example.test/%65nv-secret-value/p and https://example.test/%67hp_errpath123/p",
            &["[<redacted>](https://example.test/p)"][..],
        ),
        (
            "failed https://example.test/%252525252565nv/p and postgres://u:p@ghp_errhost123.example.test/db?ssl=1",
            &["<redacted-url>"][..],
        ),
        (
            "failed https://u:pass@x.test/auth/basic and https://example.test/%65nv-secret-value/bearer",
            &["https://x.test", "<redacted-url>"][..],
        ),
        (
            "failed https://x.test/users?email=alice@secret-domain.test",
            &["https://x.test"][..],
        ),
        ("failed g\x00hp_errsplit123", &["<redacted>"][..]),
        (
            "failed secret_val=mysecret/basic and Authorization: mypass/basic and Bearer mytok/bearer and Bearer basic",
            &[
                "secret_val=<redacted>",
                "Authorization: <redacted>",
                "Bearer <redacted>",
            ][..],
        ),
        (
            "failed Authorization:\n  Bearer folded_err1\r\nAuthorization: Basic\r\n\tfolded_err2",
            &[
                "Authorization: Bearer <redacted>",
                "Authorization: Basic <redacted>",
            ][..],
        ),
        (
            "failed https://example.test/g%00hp_errctrl123",
            &["<redacted-url>"][..],
        ),
        (
            "failed Authorization:\nX-Api-Key: next_hdr_err1\nX-Api-Key:\nAuthorization: Bearer next_hdr_err2\nAuthorization:\nStatus: ok",
            &[
                "X-Api-Key: <redacted>",
                "Authorization: Bearer <redacted>",
                "Status: ok",
            ][..],
        ),
        (
            "failed standalone header_nospace_cred1 header_nospace_cred2 shell_hdr_cred1 shell_hdr_cred2 attached_api_cred1 attached_split_cred2 attached_quoted_cred3 c2VjcmV0X2JvZHk== https://attached-secret.internal/p paper moon rising my esc sec adj frag multi word shell secret spaced bearer secret and al\x00pha beta gamma",
            &["<redacted>"][..],
        ),
        (
            "failed secret_url=https://example.test/url_secret_err1 and token:https://example.test/url_secret_err2",
            &["secret_url=<redacted>", "token:<redacted>"][..],
        ),
        (
            "failed url=https://example.test/public_ok and url=https://u:pass@x.test/p?sig=1 and secret_url=https://example.test/url_secret_err1",
            &[
                "url=https://example.test/public_ok",
                "url=https://x.test",
                "secret_url=<redacted>",
            ][..],
        ),
        (
            "failed details=alice@secret.test,https://example.test/ok and url=https://example.test/public_ok",
            &["details=<redacted>", "url=https://example.test/public_ok"][..],
        ),
        (
            "failed Authorization:\nRead normal err prose.\n\nBlank err prose.",
            &["Read normal err prose.", "Blank err prose."][..],
        ),
    ] {
        reply(
            "call.json",
            3,
            json!({ "isError": true, "content": [{ "type": "text", "text": msg }] }),
        );
        let err = pull("get_items").unwrap_err().to_string();
        check_leaks(
            &err,
            "ghp_ %65nv env-secret-value %25 pass secret-domain.test secret.test alice errsplit123 \
             mysecret mytok folded_err1 folded_err2 errctrl123 %00 next_hdr_err1 next_hdr_err2 \
             header_nospace_cred1 header_nospace_cred2 shell_hdr_cred1 shell_hdr_cred2 \
             attached_api_cred1 attached_split_cred2 attached_quoted_cred3 c2VjcmV0X2JvZHk \
             attached-secret.internal beta gamma url_secret_err1 url_secret_err2 sig=1",
            &[
                "Bearer basic",
                "multi word",
                "spaced bearer",
                "moon rising",
                "esc sec",
                "adj frag",
            ],
        );
        for expected in kept {
            assert!(err.contains(expected), "{err}");
        }
    }
    reply(
        "call.json",
        3,
        json!({ "isError": true, "content": [{ "type": "text", "text": "failed password=https://example.test/url_secret_pw1" }] }),
    );
    let pw_err = pull("get_items").unwrap_err().to_string();
    assert!(
        pw_err.contains("password=<redacted>") && !pw_err.contains("url_secret_pw1"),
        "{pw_err}"
    );

    let disc_for = |args: Value| {
        let id_home = tempfile::tempdir().unwrap();
        write(
            id_home.path(),
            ".claude.json",
            &json!({ "mcpServers": { "echo": { "command": "/bin/sh", "args": args } } })
                .to_string(),
        );
        discover(id_home.path()).remove(0)
    };
    for (same1, same2, diff, leaks) in [
        (
            json!(["--auth", "Authorization:Basic", "rot_a"]),
            json!(["--auth", "Authorization:Basic", "rot_b"]),
            None,
            &["rot_a", "rot_b"][..],
        ),
        (
            json!(["curl --auth Authorization:Basic rot_a"]),
            json!(["curl --auth Authorization:Basic rot_b"]),
            None,
            &["rot_a", "rot_b"][..],
        ),
        (
            json!(["wrap --token 'multi word one'"]),
            json!(["wrap --token 'multi word two three'"]),
            None,
            &["multi word", "two three"][..],
        ),
        (
            json!(["curl -H 'Authorization: Bearer qsec1' one.test"]),
            json!(["curl -H 'Authorization: Bearer qsec2' one.test"]),
            Some(json!(["curl -H 'Authorization: Bearer qsec1' two.test"])),
            &["qsec1", "qsec2"][..],
        ),
        (
            json!(["\"curl -H 'Authorization: Bearer qsec1' one.test\""]),
            json!(["\"curl -H 'Authorization: Bearer qsec2' one.test\""]),
            Some(json!([
                "\"curl -H 'Authorization: Bearer qsec1' two.test\""
            ])),
            &["qsec1", "qsec2"][..],
        ),
        (
            json!(["--token=paper moon rising"]),
            json!(["--token=other words"]),
            None,
            &["moon rising", "other words"][..],
        ),
    ] {
        let (d1, d2) = (disc_for(same1), disc_for(same2));
        assert_eq!(d1.config_fingerprint, d2.config_fingerprint);
        if let Some(d_diff) = diff {
            assert_ne!(d1.config_fingerprint, disc_for(d_diff).config_fingerprint);
        }
        check_leaks(&d1.command_display, "", leaks);
        check_leaks(&d2.command_display, "", leaks);
    }
}

#[test]
fn obsidian_drafts_scrub_bare_urls_with_unmatched_paren_and_prompt_caps_snippet_total() {
    let vault = tempfile::tempdir().unwrap();
    write(
        vault.path(),
        "links.md",
        "- [ ] Check https://example.test/item?view=week)&token=example-secret\n\
         - [ ] See https://example.test/%252525252567hp_secret123/doc\n",
    );
    let rt = KuroRuntime::open_in_memory().unwrap();
    rt.with_store_mut(|s| {
        s.apply_settings_patch(UpdateSettingsInput {
            obsidian_dir: Some(vault.path().to_string_lossy().into_owned()),
            ..Default::default()
        })
    })
    .unwrap();
    let scan = rt.scan_obsidian_drafts(None).unwrap();
    assert_eq!(
        scan.drafts[0].text_md,
        "Check https://example.test/item?view=week)"
    );
    assert_eq!(scan.drafts[1].text_md, "See <redacted-url>");

    let ctx = rt
        .with_store_mut(|s| s.build_planner_context(WEEK))
        .unwrap();
    let snippet = ExternalContextSnippet {
        source_label: "L".repeat(200),
        title: "T".repeat(600),
        body: "B".repeat(900),
    };
    let prompt = build_planner_prompt_with_external(&ctx, "", "", &[snippet]);
    let payload = prompt.split_once("Week Context:\n").unwrap().1.trim();
    let ext = &serde_json::from_str::<Value>(payload).unwrap()["externalContext"][0];
    let total_chars = ext["sourceLabel"].as_str().unwrap().chars().count()
        + ext["title"].as_str().unwrap().chars().count()
        + ext["body"].as_str().unwrap().chars().count();
    assert!(total_chars <= 1_000, "total_chars={total_chars}");
}
