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

fn disc_with(args: &[&str], env: Value) -> (String, String) {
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

fn reply(root: &Path, file: &str, id: u8, result: Value) {
    let body = json!({ "jsonrpc": "2.0", "id": id, "result": result });
    write(root, file, &format!("{body}\n"));
}

fn check_distinct(
    rt: &KuroRuntime,
    h: &Path,
    marker: &Path,
    args_a: &[&str],
    env_a: Value,
    args_b: &[&str],
    env_b: Value,
) {
    assert_ne!(
        disc_with(args_a, env_a.clone()).0,
        disc_with(args_b, env_b.clone()).0,
        "{args_a:?} {env_a} vs {args_b:?} {env_b}"
    );
    let m = marker.to_str().unwrap();
    let mut a = vec!["-c", "touch \"$1\"", "--", m];
    a.extend_from_slice(args_a);
    let mut b = vec!["-c", "touch \"$1\"", "--", m];
    b.extend_from_slice(args_b);
    let old_id = write_cfg(h, &a, env_a);
    write_cfg(h, &b, env_b);
    let seq = rt.reserve_connector_run().unwrap();
    let err = rt
        .inspect_mcp_server_tools_from_home(h, seq, "claude-code", "echo", &old_id)
        .unwrap_err();
    assert!(
        matches!(err, RuntimeError::Validation(ref msg) if msg.contains("changed")),
        "expected changed rejection for {args_a:?}, got {err:?}"
    );
    assert!(!marker.exists(), "refused launch executed script");
}

#[test]
fn identity_keeps_non_secret_headers_and_uppercase_settings_distinct() {
    let rt = KuroRuntime::open_in_memory().unwrap();
    let home = tempfile::tempdir().unwrap();
    let (h, marker) = (home.path(), home.path().join("ran.txt"));

    fn split_args(s: &str) -> Vec<&str> {
        s.split("\\x1f").flat_map(|p| p.split('\x1f')).collect()
    }
    let distinct: &[&str] = &[
        "--header\x1fX-Workspace: staging || --header\x1fX-Workspace: production",
        "--header=X-Workspace: staging || --header=X-Workspace: production",
        "-H\x1fX-Workspace: staging || -H\x1fX-Workspace: production",
        "-c\x1fcmd --header 'X-Workspace: staging' || -c\x1fcmd --header 'X-Workspace: production'",
        "--url\x1fhttps://example.test/?workspace=PRODUCTIONWORKSPACEALPHA || --url\x1fhttps://example.test/?workspace=PRODUCTIONWORKSPACEBRAVO",
        "--url=https://example.test/?workspace=PRODUCTIONWORKSPACEALPHA || --url=https://example.test/?workspace=PRODUCTIONWORKSPACEBRAVO",
        "--url=https://example.test/?PRODUCTIONWORKSPACEALPHA || --url=https://example.test/?PRODUCTIONWORKSPACEBRAVO",
        "--header\x1fX-Callback: https://staging.example.test/?token=secret-one || --header\x1fX-Callback: https://prod.example.test/?token=secret-one",
        "--header\x1fX-Callback: https://staging.example.test/?token=ghp_AlphaToken123456 || --header\x1fX-Callback: https://prod.example.test/?token=ghp_AlphaToken123456",
        "-c\x1fcmd --header 'X-Workspace':staging || -c\x1fcmd --header 'X-Workspace':production",
        "-c\x1fcmd --header='X-Workspace':staging || -c\x1fcmd --header='X-Workspace':production",
        r#"-c\x1fcmd --header 'X-Workspace':'$WS' || -c\x1fcmd --header 'X-Workspace':"$WS""#,
        r#"-c\x1fcmd --header 'Authorization':'$TOK' || -c\x1fcmd --header 'Authorization':"$TOK""#,
        r#"-c\x1fcmd --header 'Authorization':"$TOK" || -c\x1fcmd --header 'Authorization':"\$TOK""#,
        r#"-c\x1fcmd --header "Authorization: $TOK" || -c\x1fcmd --header "Authorization: \$TOK""#,
        r#"-c\x1fcmd --header 'Authorization':'$A'"$B" || -c\x1fcmd --header 'Authorization':'$A''$B'"#,
        r#"-c\x1fcmd --header 'Authorization: '"$TOK" || -c\x1fcmd --header 'Authorization: '"\$TOK""#,
        r#"-c\x1fcmd --header 'Authorization: Bearer '"$TOK" || -c\x1fcmd --header 'Authorization: Basic '"$TOK""#,
        r#"-c\x1fcmd 'Authorization: '"$TOK" || -c\x1fcmd 'Authorization: '"\$TOK""#,
        r#"-c\x1fcmd 'Authorization: Bearer '"$TOK" || -c\x1fcmd 'Authorization: Basic '"$TOK""#,
        r#"-c\x1fcmd "--header=Authorization: '$TOK'" || -c\x1fcmd "--header=Authorization: '\$TOK'""#,
        r#"-c\x1fcmd "--token='$TOK'" || -c\x1fcmd "--token='\$TOK'""#,
        r#"-c\x1fcmd '--header=Authorization: '"$TOK" || -c\x1fcmd '--header=Authorization: '"\$TOK""#,
        r#"-c\x1fcmd --header "X-Callback: https://staging.example.test/#access_token=$TOK" || -c\x1fcmd --header "X-Callback: https://staging.example.test/#access_token=\$TOK""#,
        r#"-c\x1fcmd --header "X-Callback: https://staging.example.test/?token=$TOK" || -c\x1fcmd --header "X-Callback: https://staging.example.test/?token=\$TOK""#,
        r#"-c\x1fcmd "--header=X-Callback: https://staging.example.test/#access_token=$TOK" || -c\x1fcmd "--header=X-Callback: https://staging.example.test/#access_token=\$TOK""#,
        r#"-c\x1fcmd --header "X-Custom: callback=\"https://staging.example.test/#access_token=$TOK\"; mode=fast" || -c\x1fcmd --header "X-Custom: callback=\"https://staging.example.test/#access_token=\$TOK\"; mode=fast""#,
        r#"-c\x1fcmd "https://api.example.test/v1#access_token=$TOK" || -c\x1fcmd "https://api.example.test/v1#access_token=\$TOK""#,
        r#"-c\x1fcmd --url="https://api.example.test/v1?token=$TOK" || -c\x1fcmd --url="https://api.example.test/v1?token=\$TOK""#,
        r#"-c\x1fcmd --url='https://api.example.test/v1#access_token='"$TOK" || -c\x1fcmd --url='https://api.example.test/v1#access_token='"\$TOK""#,
        r#"--header\x1fX-Custom: token="secret-one"; mode=fast || --header\x1fX-Custom: token="secret-one"; mode=slow"#,
        r#"-c\x1fcmd --header "X-Custom: token=\"secret one\"; mode=fast" || -c\x1fcmd --header "X-Custom: token=\"secret one\"; mode=slow""#,
        r#"--header\x1fX-Custom: callback="https://staging.example.test/"; token="neighbor spaced secret" || --header\x1fX-Custom: callback="https://prod.example.test/"; token="neighbor spaced secret""#,
        r#"-c\x1fcmd --header 'X-Callback':'https://staging.example.test/?token=ghp_1' || -c\x1fcmd --header 'X-Callback':"https://staging.example.test/?token=ghp_1""#,
        r#"-c\x1fcmd "https://api.example.test/v1#access_token=$?" || -c\x1fcmd "https://api.example.test/v1#access_token=\$?""#,
        r#"-c\x1fcmd "https://api.example.test/v1#route?access_token=$?" || -c\x1fcmd "https://api.example.test/v1#route?access_token=\$?""#,
        r#"-c\x1fcmd --header "X-Callback: https://staging.example.test/#access_token=$?" || -c\x1fcmd --header "X-Callback: https://staging.example.test/#access_token=\$?""#,
        r#"-c\x1fcmd '--header=X-Callback: https://staging.example.test/#'ghp_AlphaToken123456 || -c\x1fcmd '--header=X-Callback: https://prod.example.test/#'ghp_AlphaToken123456"#,
        r#"-c\x1fcmd '-HX-Callback: https://staging.example.test/#'ghp_AlphaToken123456 || -c\x1fcmd '-HX-Callback: https://prod.example.test/#'ghp_AlphaToken123456"#,
        r#"-c\x1fcmd '--header=X-Callback':'https://staging.example.test/#ghp_AlphaToken123456' || -c\x1fcmd '--header=X-Callback':'https://prod.example.test/#ghp_AlphaToken123456'"#,
        r#"-c\x1fcmd '--header=X-Workspace':'staging' || -c\x1fcmd '--header=X-Workspace':'production'"#,
        "--url=https://example.test/?sort_by= || --url=https://example.test/?view_by=",
        "--url=https://example.test/?sort_by%3D || --url=https://example.test/?view_by%3D",
        "--url=https://api.example.test/v1#section-one || --url=https://api.example.test/v1#section-two",
        r#"--url=https://u:prod@prod.example.test/api || --url=https://u:evil@evil.example.test/api"#,
        r#"--url=https://u:prod@api.example.test/prod || --url=https://u:evil@api.example.test/evil"#,
        r#"--url=https://u:prod%2F1@api.example.test/prod/1 || --url=https://u:evil%2F2@api.example.test/evil/2"#,
        r#"--url=https://fixture.invalid/#/items;view=compact?access_token=s1 || --url=https://fixture.invalid/#/items;view=expanded?access_token=s1"#,
        r#"-c\x1fcmd "https://fixture.invalid/#/items;view=compact?access_token=$?" || -c\x1fcmd "https://fixture.invalid/#/items;view=compact?access_token=\$?""#,
        r#"-c\x1fcmd "https://api.example.test/v1#access_token=$?&x=1" || -c\x1fcmd "https://api.example.test/v1#access_token=\$?&x=1""#,
    ];
    for row in distinct {
        let (a, b) = row.split_once(" || ").unwrap();
        check_distinct(
            &rt,
            h,
            &marker,
            &split_args(a),
            json!({}),
            &split_args(b),
            json!({}),
        );
    }
    check_distinct(
        &rt,
        h,
        &marker,
        &[],
        json!({ "API_URL": "https://example.test/?workspace=PRODUCTIONWORKSPACEALPHA" }),
        &[],
        json!({ "API_URL": "https://example.test/?workspace=PRODUCTIONWORKSPACEBRAVO" }),
    );

    let same: &[&str] = &[
        "--header\x1fAuthorization: secret-one || --header\x1fAuthorization: secret-two",
        "--header\x1fX-Workspace: Bearer secret-one || --header\x1fX-Workspace: Bearer secret-two",
        "--header\x1fX-Workspace: Basic dXNlcjpvbmU= || --header\x1fX-Workspace: Basic dXNlcjp0d28=",
        "--header\x1fX-Workspace: ghp_AlphaSecretToken123456 || --header\x1fX-Workspace: ghp_BravoSecretToken987654",
        "--header\x1fX-Callback: https://staging.example.test/?token=secret-one || --header\x1fX-Callback: https://staging.example.test/?token=secret-two",
        "--header\x1fX-Custom: token=secret-one || --header\x1fX-Custom: token=secret-two",
        r#"--header\x1fX-Custom: token="secret-one"; mode=fast || --header\x1fX-Custom: token="secret-two"; mode=fast"#,
        r#"--header\x1fX-Custom: callback="https://staging.example.test/?token=s1"; token="neighbor spaced secret" || --header\x1fX-Custom: callback="https://staging.example.test/?token=s2"; token="other spaced secret""#,
        "--header\x1fX-Callback: https://staging.example.test/?token=ghp_AlphaToken123456 || --header\x1fX-Callback: https://staging.example.test/?token=ghp_BravoToken987654",
        "--url=https://example.test/?q=Abcdefghijklmn12 || --url=https://example.test/?q=Bcdefghijklmno34",
        "--url=https://example.test/?dGVzdC1zZWNyZXQtMQ== || --url=https://example.test/?dGVzdC1zZWNyZXQtMg==",
        "--url=https://example.test/?YQ== || --url=https://example.test/?Yg==",
        "--url=https://example.test/?YWI= || --url=https://example.test/?YWJ=",
        "--url=https://example.test/?YWI%3D || --url=https://example.test/?YWJ%3D",
        "--url=https://example.test/?c2VjcmV0MDE= || --url=https://example.test/?c2VjcmV0MDI=",
        "--url=https://api.example.test/v1#access_token=frag-one || --url=https://api.example.test/v1#access_token=frag-two",
        "--url=https://api.example.test/v1#YWI= || --url=https://api.example.test/v1#YWJ=",
        "--auth\x1fX-Workspace: secret-one || --auth\x1fX-Workspace: secret-two",
        "--auth=X-Workspace: secret-one || --auth=X-Workspace: secret-two",
        "-c\x1fcmd --header 'Authorization':'secret-one' || -c\x1fcmd --header 'Authorization':'secret-two'",
        r#"-c\x1fcmd --header 'Authorization':'p1'"p2" || -c\x1fcmd --header 'Authorization':'q1'"q2""#,
        r#"-c\x1fcmd "--header=Authorization: 'sec1'" || -c\x1fcmd "--header=Authorization: 'sec2'""#,
        r#"-c\x1fcmd --header "X-Callback: https://staging.example.test/#access_token=frag-one" || -c\x1fcmd --header "X-Callback: https://staging.example.test/#access_token=frag-two""#,
        r#"-c\x1fcmd 'Authorization: '"sec1" || -c\x1fcmd 'Authorization: '"sec2""#,
        r#"-c\x1fcmd '--header=X-Callback: https://staging.example.test/#access_token='s1 || -c\x1fcmd '--header=X-Callback: https://staging.example.test/#access_token='s2"#,
        r#"-c\x1fcmd '--header=X-Callback':'https://staging.example.test/#access_token=s1' || -c\x1fcmd '--header=X-Callback':'https://staging.example.test/#access_token=s2'"#,
        r#"-c\x1fcmd '--header=X-Callback: https://staging.example.test/#'ghp_AlphaToken123456 || -c\x1fcmd '--header=X-Callback: https://staging.example.test/#'ghp_BravoToken987654"#,
        r#"-c\x1fcmd 'https://example.test/?'YWI= || -c\x1fcmd 'https://example.test/?'YWJ="#,
        r#"-c\x1fcmd 'https://example.test/?YWI'=' || -c\x1fcmd 'https://example.test/?YWJ'='"#,
        r#"-c\x1fcmd 'https://example.test/?q=''YWI=' || -c\x1fcmd 'https://example.test/?q=''YWJ='"#,
        r#"-c\x1fcmd 'https://api.example.test/v1#'YWI= || -c\x1fcmd 'https://api.example.test/v1#'YWJ="#,
        r#"-c\x1fcmd 'https://api.example.test/v1#YWI''=' || -c\x1fcmd 'https://api.example.test/v1#YWJ''='"#,
        r#"-c\x1fcmd https://user:'$PASS1'@api.example.test/ || -c\x1fcmd https://user:'$PASS2'@api.example.test/"#,
        r#"--url=https://fixture.invalid/#/items;view=compact?access_token=s1 || --url=https://fixture.invalid/#/items;view=compact?access_token=s2"#,
        r#"--url=https://fixture.invalid/#items;view=compact?access_token=s1 || --url=https://fixture.invalid/#items;view=compact?access_token=s2"#,
        r#"--url=https://api.example.test/v1#access_token=s1?p1 || --url=https://api.example.test/v1#access_token=s2?p2"#,
    ];
    for row in same {
        let (a, b) = row.split_once(" || ").unwrap();
        assert_eq!(
            disc_with(&split_args(a), json!({})).0,
            disc_with(&split_args(b), json!({})).0,
            "{row}"
        );
    }
    assert_eq!(
        disc_with(
            &[],
            json!({ "API_URL": "https://example.test/?token=PRODUCTIONWORKSPACEALPHA" })
        )
        .0,
        disc_with(
            &[],
            json!({ "API_URL": "https://example.test/?token=PRODUCTIONWORKSPACEBRAVO" })
        )
        .0,
    );
    assert_eq!(
        disc_with(&[], json!({ "TOKEN": "$abc123" })).0,
        disc_with(&[], json!({ "TOKEN": "$def456" })).0,
    );
    assert_eq!(
        disc_with(
            &[],
            json!({ "REQUEST_METADATA": "Authorization: Bearer $tok1" })
        )
        .0,
        disc_with(
            &[],
            json!({ "REQUEST_METADATA": "Authorization: Bearer $tok2" })
        )
        .0,
    );
}

fn pull_echo_items(
    h: &Path,
    extra_args: &[&str],
    items: Value,
) -> Vec<kuro_fetch_runtime::ExternalPullDraft> {
    let script = concat!(
        "cd \"$DIR\"\n",
        "while IFS= read -r l; do case \"$l\" in ",
        "*initialize*) cat init.json;; ",
        "*tools/list*) cat tools.json;; ",
        "*tools/call*) cat call.json;; ",
        "esac; done\n"
    );
    write(h, "server.sh", script);
    reply(
        h,
        "init.json",
        1,
        json!({ "protocolVersion": "2024-11-05", "capabilities": {} }),
    );
    reply(
        h,
        "tools.json",
        2,
        json!({
            "tools": [{
                "name": "get_items",
                "description": "Read items",
                "annotations": { "readOnlyHint": true }
            }]
        }),
    );
    let call = json!({ "content": [{ "type": "text", "text": items.to_string() }] });
    reply(h, "call.json", 3, call);
    let mut args = vec![h.join("server.sh").to_string_lossy().into_owned()];
    args.extend(extra_args.iter().map(|s| (*s).to_string()));
    let mcp = json!({
        "mcpServers": {
            "echo": {
                "command": "/bin/sh",
                "args": args,
                "env": { "DIR": h }
            }
        }
    });
    write(h, ".claude.json", &mcp.to_string());
    let server = discover(h).remove(0);
    let rt = KuroRuntime::open_in_memory().unwrap();
    let seq = rt.reserve_connector_run().unwrap();
    rt.pull_mcp_server_tool_from_home(
        h,
        seq,
        "claude-code",
        "echo",
        &server.config_fingerprint,
        "get_items",
        "{}",
    )
    .unwrap()
    .drafts
}

#[test]
fn reply_obsidian_strips_pct2f_b64_and_keeps_benign_vault_paths() {
    let home = tempfile::tempdir().unwrap();
    let items = json!([
        {
            "title": "Pct2f1 obsidian://open?vault=MainVault&file=AbCdEfGhIj%2FKlMnOpQrStUA",
            "url": "obsidian://open?vault=MainVault&file=AbCdEfGhIj%2FKlMnOpQrStUA"
        },
        {
            "title": "Pct2f2 obsidian://open?vault=MainVault&file=AbCdEfGhIj%2FKlMnOpQrStUA#Notes",
            "url": "obsidian://open?vault=MainVault&file=AbCdEfGhIj%2FKlMnOpQrStUA#Notes"
        },
        {
            "title": "Pct2f3 obsidian://open?vault=MainVault&file=My%20Notes/AbCdEfGhIj%2FKlMnOpQrStUA",
            "url": "obsidian://open?vault=MainVault&file=My%20Notes/AbCdEfGhIj%2FKlMnOpQrStUA"
        },
        {
            "title": "Pct2f4 obsidian://open?vault=MainVault&file=My%20Notes%2FAbCdEfGhIj%2FKlMnOpQrStUA",
            "url": "obsidian://open?vault=MainVault&file=My%20Notes%2FAbCdEfGhIj%2FKlMnOpQrStUA"
        },
        {
            "title": "Open obsidian://open?vault=MainVault&file=Projects/Work/QuarterlyReviewNotes",
            "url": "obsidian://open?vault=MainVault&file=Projects/Work/QuarterlyReviewNotes"
        },
        {
            "title": "Open obsidian://open?vault=MainVault&file=Daily/2026-12-10-Project-Notes.md",
            "url": "obsidian://open?vault=MainVault&file=Daily/2026-12-10-Project-Notes.md"
        },
        {
            "title": "Http slash b64 https://reply.example.test/doc?q=aBcde%2FfgHiJkLmnoPqrstu&v=1",
            "url": "https://reply.example.test/doc?q=aBcde%2FfgHiJkLmnoPqrstu&v=1"
        },
        {
            "title": "Empty setting https://reply.example.test/doc?sort_by=",
            "url": "https://reply.example.test/doc?sort_by="
        },
        {
            "title": "Encoded setting https://reply.example.test/doc?sort_by%3D",
            "url": "https://reply.example.test/doc?sort_by%3D"
        },
        {
            "title": "Short raw b64 https://reply.example.test/doc?YWI=",
            "url": "https://reply.example.test/doc?YWI="
        },
        {
            "title": "Short enc b64 https://reply.example.test/doc?YWI%3D",
            "url": "https://reply.example.test/doc?YWI%3D"
        }
    ]);
    let drafts = pull_echo_items(home.path(), &[], items);
    assert_eq!(drafts.len(), 11);
    for draft in &drafts[..4] {
        assert_eq!(draft.external_url, None, "{draft:?}");
        assert!(!draft.text_md.contains("KlMnOpQrStUA"), "{draft:?}");
        assert!(draft.text_md.contains("<redacted-url>"), "{draft:?}");
    }
    assert_eq!(
        drafts[4].external_url.as_deref(),
        Some("obsidian://open?vault=MainVault&file=Projects/Work/QuarterlyReviewNotes")
    );
    assert!(
        drafts[4]
            .text_md
            .contains("Projects/Work/QuarterlyReviewNotes")
    );
    assert_eq!(
        drafts[5].external_url.as_deref(),
        Some("obsidian://open?vault=MainVault&file=Daily/2026-12-10-Project-Notes.md")
    );
    assert!(
        drafts[5]
            .text_md
            .contains("Daily/2026-12-10-Project-Notes.md")
    );
    assert_eq!(
        drafts[6].external_url.as_deref(),
        Some("https://reply.example.test/doc?v=1")
    );
    assert!(!drafts[6].text_md.contains("fgHiJkLmnoPqrstu"));
    assert_eq!(
        drafts[7].external_url.as_deref(),
        Some("https://reply.example.test/doc?sort_by=")
    );
    assert_eq!(
        drafts[8].external_url.as_deref(),
        Some("https://reply.example.test/doc?sort_by%3D")
    );
    for draft in &drafts[9..11] {
        assert_eq!(
            draft.external_url.as_deref(),
            Some("https://reply.example.test/doc"),
            "{draft:?}"
        );
        assert!(!draft.text_md.contains("YWI"), "{draft:?}");
    }
}

#[test]
fn live_stdio_redacts_nested_header_kv_secret() {
    let home = tempfile::tempdir().unwrap();
    let drafts = pull_echo_items(
        home.path(),
        &[
            "--header",
            "X-Custom: token=nested-header-secret",
            "--header",
            "X-Other: token=\"quoted spaced secret\"; mode=fast",
            "--header",
            "X-Mixed: callback=\"https://staging.example.test/?token=url-sibling-sec\"; token=\"neighbor spaced secret\"",
            "--url",
            "https://api.example.test/v1?YWI=",
            "--url",
            "https://api.example.test/v1#access_token=frag-secret-one",
            "--url",
            "https://api.example.test/v1#aBcde%2FfgHiJkLmnoPqrstu",
        ],
        json!([
            { "title": "H3a nested-header-secret" },
            { "title": "H3b quoted spaced secret" },
            { "title": "H3c neighbor spaced secret" },
            { "title": "H3d url-sibling-sec" },
            { "title": "H5a frag-secret-one" },
            { "title": "H5b aBcde/fgHiJkLmnoPqrstu" },
            { "title": "H2a YWI=" },
            { "title": "H2b https://reply.example.test/doc?YWI=", "url": "https://reply.example.test/doc?YWI=" },
            { "title": "H2c https://reply.example.test/doc?YWI%3D", "url": "https://reply.example.test/doc?YWI%3D" }
        ]),
    );
    assert_eq!(drafts.len(), 9);
    for (draft, leak) in drafts[..7].iter().zip([
        "nested-header-secret",
        "quoted spaced secret",
        "neighbor spaced secret",
        "url-sibling-sec",
        "frag-secret-one",
        "aBcde/fgHiJkLmnoPqrstu",
        "YWI",
    ]) {
        assert!(!draft.text_md.contains(leak), "leaked {leak}: {draft:?}");
        assert!(draft.text_md.contains("<redacted>"), "{draft:?}");
    }
    for draft in &drafts[7..9] {
        assert_eq!(draft.external_url, None, "{draft:?}");
        assert!(!draft.text_md.contains("YWI"), "{draft:?}");
        assert!(draft.text_md.contains("<redacted-url>"), "{draft:?}");
    }
}

#[test]
fn display_keeps_benign_config_file_and_redacts_home_relative_tokens() {
    let home = tempfile::tempdir().unwrap();
    let h = home.path();
    let cfg_path = "/tmp/project-a/config.json";
    let abs_sec = h.join("sample-credential").to_str().unwrap().to_string();
    let tilde_abs = h.join("sample-tilde-cred").to_str().unwrap().to_string();

    let cases = [
        format!("--config\x1f{cfg_path} | CONFIG_FILE | {cfg_path} | {cfg_path} | <redacted>"),
        format!("--config-file={cfg_path} | CONFIG_FILE | {cfg_path} | {cfg_path} | <redacted>"),
        format!("--input\x1f{abs_sec} | API_TOKEN | {abs_sec} | <redacted> | sample-credential"),
        format!("--input-file={abs_sec} | API_TOKEN | {abs_sec} | <redacted> | sample-credential"),
        format!("--input\x1f{tilde_abs} | API_TOKEN | ~/sample-tilde-cred | <redacted> | sample-tilde-cred"),
        "--input\x1f~/sample-tilde-cred | API_TOKEN | ~/sample-tilde-cred | <redacted> | sample-tilde-cred".into(),
        format!("--input\x1f~/sample-credential | API_TOKEN | {abs_sec} | <redacted> | sample-credential"),
        "--workspace\x1fPRODUCTIONWORKSPACEALPHA | API_URL | https://example.test/?workspace=PRODUCTIONWORKSPACEALPHA | PRODUCTIONWORKSPACEALPHA | <redacted>".into(),
        "--dir\x1f/tmp/x9K2mP7qR4tV8wY1zN5b/cache | CUSTOM_VAR | x9K2mP7qR4tV8wY1zN5b | <redacted> | x9K2mP7qR4tV8wY1zN5b".into(),
        "--dir\x1f/tmp/Abcdefghijklmn12/cache | CUSTOM_VAR | Abcdefghijklmn12 | <redacted> | Abcdefghijklmn12".into(),
        "--dir\x1f/tmp/Release2026Candidate/out | APP_MODE | Release2026Candidate | /tmp/Release2026Candidate/out | <redacted>".into(),
    ];
    for row in &cases {
        let p: Vec<&str> = row.split(" | ").collect();
        let args: Vec<&str> = p[0].split('\x1f').collect();
        let mcp = json!({ "mcpServers": { "echo": { "command": "/bin/sh", "args": args, "env": { p[1]: p[2] } } } });
        write(h, ".claude.json", &mcp.to_string());
        let display = discover(h).remove(0).command_display;
        assert!(display.contains(p[3]), "missing {} in {display}", p[3]);
        assert!(!display.contains(p[4]), "unexpected {} in {display}", p[4]);
    }
}
