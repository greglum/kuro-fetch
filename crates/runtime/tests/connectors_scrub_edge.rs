#![cfg(target_os = "macos")]

use kuro_fetch_runtime::discover_stdio_mcp_servers_from_home as discover;
use kuro_fetch_runtime::{KuroRuntime, RuntimeError};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

fn write(root: &Path, relative: &str, body: &str) {
    let path = root.join(relative);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, body).unwrap();
}

fn disc_with(args: Value, env: Value) -> (String, String) {
    let home = tempfile::tempdir().unwrap();
    let mcp =
        json!({ "mcpServers": { "echo": { "command": "/bin/sh", "args": args, "env": env } } });
    write(home.path(), ".claude.json", &mcp.to_string());
    let server = discover(home.path()).remove(0);
    (server.config_fingerprint, server.command_display)
}

fn disc_for(args: Value) -> (String, String) {
    disc_with(args, json!({}))
}

fn reply(root: &Path, file: &str, id: u8, result: Value) {
    let body = json!({ "jsonrpc": "2.0", "id": id, "result": result });
    write(root, file, &format!("{body}\n"));
}

fn reply_items(h: &Path, items: Value) {
    let c = json!({ "content": [{ "type": "text", "text": items.to_string() }] });
    reply(h, "call.json", 3, c);
}

fn ro_tools(specs: &[(&str, &str)]) -> Value {
    let ro = json!({ "readOnlyHint": true });
    specs
        .iter()
        .map(|(n, d)| json!({ "name": n, "description": d, "annotations": ro }))
        .collect()
}

fn setup_stdio(
    h: &Path,
    custom_script: Option<&str>,
    args: Value,
    env: Value,
    tools: Value,
) -> (KuroRuntime, String) {
    let default_script = "cd \"$DIR\"\nwhile IFS= read -r l; do case \"$l\" in *initialize*) cat init.json;; *tools/list*) cat tools.json;; *tools/call*) cat call.json;; esac; done\n";
    write(h, "server.sh", custom_script.unwrap_or(default_script));
    let mut full_args = vec![json!(h.join("server.sh"))];
    full_args.extend(args.as_array().into_iter().flatten().cloned());
    let mcp = json!({ "mcpServers": { "echo": { "command": "/bin/sh", "args": full_args, "env": env } } });
    write(h, ".claude.json", &mcp.to_string());
    let init = json!({ "protocolVersion": "2024-11-05", "capabilities": {} });
    reply(h, "init.json", 1, init);
    reply(h, "tools.json", 2, json!({ "tools": tools }));
    let rt = KuroRuntime::open_in_memory().unwrap();
    (rt, discover(h).remove(0).config_fingerprint)
}

fn check_disc(args: &[&str], shown: &str, leak: &str) {
    let mut full = args.to_vec();
    full.push("sentinel-end");
    let (_, d) = disc_for(json!(full));
    assert!(d.contains("sentinel-end"), "{args:?} => {d}");
    assert!(shown.is_empty() || d.contains(shown), "{shown}: {d}");
    assert!(leak.is_empty() || !d.contains(leak), "{leak}: {d}");
}

fn run_pull(
    rt: &KuroRuntime,
    h: &Path,
    id: &str,
    tool: &str,
) -> Result<(Vec<kuro_fetch_runtime::ExternalPullDraft>, String), RuntimeError> {
    let seq = rt.reserve_connector_run().unwrap();
    let res = rt.pull_mcp_server_tool_from_home(h, seq, "claude-code", "echo", id, tool, "{}")?;
    let wire = serde_json::to_string(&res).unwrap();
    Ok((res.drafts, wire))
}

fn run_inspect(
    rt: &KuroRuntime,
    h: &Path,
    id: &str,
) -> Result<Vec<kuro_fetch_runtime::McpToolSummary>, RuntimeError> {
    let seq = rt.reserve_connector_run().unwrap();
    rt.inspect_mcp_server_tools_from_home(h, seq, "claude-code", "echo", id)
        .map(|res| res.tools)
}

fn err_pull(rt: &KuroRuntime, h: &Path, id: &str, raw: &str, mark: &str) -> String {
    let body = json!({ "isError": true, "content": [{ "type": "text", "text": format!("{raw} {mark}") }] });
    reply(h, "call.json", 3, body);
    let RuntimeError::Provider(msg) = run_pull(rt, h, id, "get_edge").unwrap_err() else {
        panic!("expected provider error for {mark}");
    };
    let ok = msg.starts_with("MCP tool failed: ") && msg.contains("<redacted>");
    assert!(ok && msg.ends_with(mark) && msg.len() < 260, "{msg}");
    msg
}

#[test]
fn untruncated_discovery_redacts_credentials_and_keeps_endpoint_or_file_flags() {
    for row in [
        "secret_url=https://cred-host.internal/p|cred-host.internal",
        "token_url=https://tok-host.internal/p|tok-host.internal",
        "-HX-Api-Key:c2VjcmV0X2JvZHk==|c2VjcmV0X2JvZHk",
        "-HX-Api-Key:https://attached-secret.internal/p|attached-secret.internal",
        "--token=https://secret-arg.internal/p|secret-arg.internal",
        "--token=paper moon rising|moon rising",
        r"wrap --token my\ esc\ sec|esc sec",
        r#"wrap --token 'adj'" frag"|adj frag"#,
        r#"/bin/tool "--to\nken" plain_path_sec|plain_path_sec"#,
        "/bin/tool \"--to\\\nken\" plain_path_sec|plain_path_sec",
        "/bin/tool '--token' plain_path_sec2|plain_path_sec2",
        "--ghp_token12345|ghp_token12345",
        "--header=Authorization:\x1fBearer\x1fhdr_eq_sec|hdr_eq_sec",
        "--password=Authorization:|--password=<redacted>|Authorization:",
        "--header='X-Api-Key:'|--header=<redacted>|X-Api-Key:",
        "--secret-url\x1fhttps://cred-sep.internal/p|--secret-url <redacted>|cred-sep.internal",
        "--token\x1fhttps://sep-secret.internal/p||sep-secret.internal",
        "-H\x1fX-Api-Key: https://hdr-sep.internal/p||hdr-sep.internal",
        "--password\x1f\\--paperMoon||--paperMoon",
        "--password\x1f'--paperMoon2'||--paperMoon2",
        "--password\x1f--mode-a|--password --mode-a|",
        "--password\x1f--token\x1fflag_follow_sec|--password --token <redacted>|flag_follow_sec",
        "--password\x1f--to\\\nken\x1fflag_cont_sec||flag_cont_sec",
        "--password\x1f--foo=secret_bar|--password <redacted> sentinel-end|secret_bar",
        "--password\x1f--foo://secret-host.internal/p|--password <redacted> sentinel-end|secret-host.internal",
        "--password\x1f--foo=https://secret-host.internal/p|--password <redacted> sentinel-end|secret-host.internal",
        "--password\x1f--ghp_flagsec123|--password <redacted> sentinel-end|ghp_flagsec123",
        "--password\x1f--ghp_token12345|--password <redacted> sentinel-end|ghp_token12345",
        "--password\x1f--github_pat_11ABCDEF123456|--password <redacted> sentinel-end|github_pat_",
        "--password\x1f--token_AbCdEfGh12345678|--password <redacted> sentinel-end|AbCdEfGh",
        "-H\x1fAuthori\\\nzation:\x1fBasic\x1fhdr_cont_sec1||hdr_cont_sec1",
        "Authori\\\nzation:\x1fBearer\x1fhdr_cont_sec2||hdr_cont_sec2",
        "--to\\\nken\x1ftok_cont_sec||tok_cont_sec",
        "--token-file\x1f/etc/tok|--token-file /etc/tok|",
        "/Users/demo/My Server/bin|/Users/demo/My Server/bin|",
        "--auth-url\x1fhttps://auth.example.test/oauth?secret=1|--auth-url https://auth.example.test|secret=1",
        "--microsoft-graph-api-refresh-token\x1fms_refresh_tok_12345|<redacted> <redacted> sentinel-end|ms_refresh_tok_12345",
        "--token_AbCdEfGh12345678\x1fsentinel-h2|<redacted> sentinel-h2|AbCdEfGh",
        "wrap --token_AbCdEfGh12345678 sentinel-h2||AbCdEfGh",
        "wrap token_AbCdEfGh12345678 sentinel-bare||AbCdEfGh",
        "--my-ghp_token123=enabled|<redacted> sentinel-end|ghp_token123",
        "wrap\x1f--my-ghp_token123=enabled|wrap <redacted> sentinel-end|ghp_token123",
        "wrap --my-ghp_token123=enabled||ghp_token123",
        "\"--header\"='X-Api-Key:'\x1fsentinel-h4|<redacted> sentinel-h4|X-Api-Key:",
        r#"wrap "--header"='X-Api-Key:' sentinel-h4||X-Api-Key:"#,
        "--token_AbCdEfGh12345678|<redacted> sentinel-end|AbCdEfGh",
        "'X-Api-Key:'\x1fsentinel-q|<redacted> sentinel-q|X-Api-Key:",
        "\\Authorization:\x1fsentinel-e|<redacted> sentinel-e|Authorization:",
        "my-ghp_abc12345|<redacted> sentinel-end|ghp_abc12345",
        "--token_ColonSec12345678:\x1fsentinel-c|<redacted> sentinel-c|ColonSec",
    ] {
        let (r, p) = row.split_once('|').unwrap();
        let (s, l) = p.split_once('|').unwrap_or(("", p));
        check_disc(&r.split('\x1f').collect::<Vec<_>>(), s, l);
    }
}

fn id_tmpl(tmpl: &[&str], sa: &str, sb: &str) {
    let sub = |s: &str| tmpl.iter().map(|t| t.replace("{S}", s)).collect::<Vec<_>>();
    let ((id1, d1), (id2, d2)) = (disc_for(json!(sub(sa))), disc_for(json!(sub(sb))));
    assert_eq!(id1, id2, "{tmpl:?}");
    assert!(!d1.contains(sa) && !d2.contains(sa) && !d1.contains(sb) && !d2.contains(sb));
}

fn id_ne(a: &[&str], b: &[&str]) {
    assert_ne!(disc_for(json!(a)).0, disc_for(json!(b)).0, "{a:?} vs {b:?}");
}

fn env_eq(k: &str, v1: &str, v2: &str) -> bool {
    disc_with(json!([]), json!({ k: v1 })).0 == disc_with(json!([]), json!({ k: v2 })).0
}

#[test]
fn connector_identity_tracks_endpoints_and_env_while_masking_secrets() {
    for row in [
        "secret_url=https://{S}/p|a.internal|b.internal",
        "wrap --token https://{S}/p|a.internal|b.internal",
        r#"wrap --token "{S}" end|foo\bar|baz\qux"#,
        "wrap --token {S}; echo ok|semi_a|semi_b",
        "wrap --token 2>/tmp/a {S}|redir_a|redir_b",
        "wrap --token 2>&1 {S}|amp_a|amp_b",
        "wrap --token >\\\n  /dev/null {S}|ca|cb",
        "wrap --token 2\\\n>/tmp/a {S}|fa|fb",
        "wrap --token >\\\n&1 {S}|xa|xb",
        "wrap --token \\\r\n  {S}|crlf_a|crlf_b",
        "API_TOKEN=foo\\\n{S} exec /bin/srv|ca|cb",
        "--to\\\nken=foo\\\n{S}|ta|tb",
        "https://api.example.test/v1?x_vendor_sig={S}#sec|AbCdEfGhIjKlMnOp1234|ZyXwVuTsRqPoNmLk9876",
        "https://api.example.test/v1?v=1;x_vendor_sig={S}#sec|AbCdEfGhIjKlMnOp1234|ZyXwVuTsRqPoNmLk9876",
        "https://api.example.test/v1?v=1;{S}|%41bcdefghijklmn12|%42cdefghijklmno34",
        r"wrap --password {S}|\--paperMoonA|\--paperMoonB",
        "wrap --password {S}|'--paperMoonA'|'--paperMoonB'",
        r#"wrap --password {S}|"--paperMoonA"|"--paperMoonB""#,
        "wrap --password --token {S}|embed_a|embed_b",
        "wrap --password {S}|'X-Api-Key:'|'Authorization:'",
        r#"wrap --password {S}|"Authorization:"|"X-Api-Key:""#,
        r"wrap --password {S}|\Authorization:|\X-Api-Key:",
        "wrap --password {S}|X-Api-Key:|my_secret:",
        "wrap --auth {S}|'X-Api-Key:'|'Authorization:'",
        "wrap --password={S}|Authorization:|X-Api-Key:",
        "wrap --header={S}|'X-Api-Key:'|'Authorization:'",
        "wrap -H {S}|'X-Api-Key:'|'Authorization:'",
        "{S}|--ghp_token11111|--ghp_token22222",
        "--password={S}|Authorization:|X-Api-Key:",
        "--token={S}|X-Api-Key:|my_secret:",
        "--header={S}|'X-Api-Key:'|'Authorization:'",
        "--header=Authorization:\x1fBearer\x1f{S}|hdr_eq_a|hdr_eq_b",
        "-H\x1f{S}|'X-Api-Key:'|'Authorization:'",
        "--header\x1f{S}|'X-Api-Key:'|\\Authorization:",
        "--secret-url\x1fhttps://{S}/p|a.internal|b.internal",
        "--token\x1fhttps://{S}/p|a.internal|b.internal",
        "-H\x1fX-Api-Key: https://{S}/p|a.internal|b.internal",
        "--token\x1f{S}|paper moon rising|other words",
        "--token\x1f{S}|sep_a\\\nsep_b|sep_c\\\nsep_d",
        "--password\x1f{S}|\\--paperMoonA|\\--paperMoonB",
        "--password\x1f{S}|'--paperMoonA'|'--paperMoonB'",
        "--password\x1f{S}|--foo=barA|--foo=barB",
        "--password\x1f{S}|--foo://a.internal/p|--foo://b.internal/p",
        "--password\x1f{S}|--ghp_token11111|--github_pat_22222",
        "--password\x1f{S}|'X-Api-Key:'|\\Authorization:",
        "-H\x1fAuthori\\\nzation:\x1fBasic\x1f{S}|hdr_cont_a|hdr_cont_b",
        "Authori\\\nzation:\x1fBearer\x1f{S}|hdr_cont_a|hdr_cont_b",
        "--to\\\nken\x1f{S}|tok_cont_a|tok_cont_b",
        "--microsoft-graph-api-refresh-token\x1f{S}|ms_tok_a|ms_tok_b",
        "wrap --microsoft-graph-api-refresh-token {S}|ms_wrap_a|ms_wrap_b",
        "wrap {S} sentinel-same|--token_AbCdEfGh12345678|--token_ZyXwVuTs98765432",
        "{S}|--my-ghp_token111=enabled|--my-ghp_token222=enabled",
        "wrap {S}=enabled|--my-ghp_token111|--my-ghp_token222",
        r#"wrap "--header"={S} sentinel-h4|'X-Api-Key:'|'Authorization:'"#,
        "{S}|--token_AbCdEfGh12345678|--token_ZyXwVuTs98765432",
        "wrap {S} sentinel-c|--token_ColonSec12345678:|--token_ZyXwVuTs98765432:",
    ] {
        let mut p = row.split('|');
        let args: Vec<&str> = p.next().unwrap().split('\x1f').collect();
        id_tmpl(&args, p.next().unwrap(), p.next().unwrap());
    }
    let (v_a, v_b, v_o, v_p) = (
        "https://api.example.test/v1?x_vendor_sig=AbCdEfGhIjKlMnOp1234#sec",
        "https://api.example.test/v1?x_vendor_sig=ZyXwVuTsRqPoNmLk9876#sec",
        "https://api.example.test/v1?x_vendor_sig=AbCdEfGhIjKlMnOp1234#other",
        "https://api.example.test/v2?x_vendor_sig=AbCdEfGhIjKlMnOp1234#sec",
    );
    for row in [
        "--password\x1f--mode-a|--password\x1f--mode-b",
        "--auth-url\x1fhttps://a|--auth-url\x1fhttps://b",
        "--token-file=/a|--token-file=/b",
        r#"wrap --token "foo\bar" end|wrap --token "foo\bar" other"#,
        "wrap --token semi; echo done|wrap --token semi; echo other",
        "wrap --token 2>/tmp/a sec|wrap --token 2>/tmp/b sec",
        "wrap --token >\\\n  /tmp/a s|wrap --token >\\\n  /tmp/b s",
        "API_TOKEN=foo\\\nbar exec /bin/srv_a|API_TOKEN=foo\\\nbar exec /bin/srv_b",
        "wrap --password --mode-a|wrap --password --mode-b",
        "wrap --token_AbCdEfGh12345678 sentinel-a|wrap --token_AbCdEfGh12345678 sentinel-b",
        "wrap token_AbCdEfGh12345678 sentinel-a|wrap token_AbCdEfGh12345678 sentinel-b",
        r#"wrap "--header"='X-Api-Key:' sentinel-a|wrap "--header"='X-Api-Key:' sentinel-b"#,
        "\"--header\"='X-Api-Key:'\x1fsentinel-a|\"--header\"='X-Api-Key:'\x1fsentinel-b",
        "wrap --token_ColonSec12345678: sentinel-a|wrap --token_ColonSec12345678: sentinel-b",
        "https://api.example.test/v1?v=1;x_vendor_sig=AbCdEfGhIjKlMnOp1234#sec|https://api.example.test/v1?v=2;x_vendor_sig=AbCdEfGhIjKlMnOp1234#sec",
    ] {
        let (a, b) = row.split_once('|').unwrap();
        let (s, o): (Vec<_>, Vec<_>) = (a.split('\x1f').collect(), b.split('\x1f').collect());
        id_ne(&s, &o);
    }
    for b in [v_o, v_p] {
        id_ne(&[v_a], &[b]);
    }
    for row in [
        "LINEAR_API_URL|https://api.a.test|https://api.b.test|0",
        "REGION|us|eu|0",
        "AUTH_URL|https://auth.a.test|https://auth.b.test|0",
        "TOKEN_FILE|/tmp/tok_a|/tmp/tok_b|0",
        "DATABASE_URL|postgres://u:p1@h/db_a|postgres://u:p1@h/db_b|0",
        "LINEAR_API_KEY|sec_1|sec_2|1",
        "SECRET_URL|https://a.test|https://b.test|1",
        "DATABASE_URL|postgres://u:p1@h/db_a|postgres://u:p2@h/db_a|1",
    ] {
        let p: Vec<&str> = row.split('|').collect();
        assert_eq!(env_eq(p[0], p[1], p[2]), p[3] == "1", "{row}");
    }
    for (b, eq) in [(v_b, true), (v_o, false), (v_p, false)] {
        assert_eq!(env_eq("VENDOR_URL", v_a, b), eq);
    }
}

#[test]
fn live_stdio_scrubs_encoded_urls_shell_separators_and_posix_dquote_escapes() {
    let home = tempfile::tempdir().unwrap();
    let h = home.path();
    let echo_b1 = concat!(
        "https://cred-host.internal/p https://cred-sep.internal/p https://sep-secret.internal/p ",
        "https://u:innerpass@sep-user.internal/p innerpass https://hdr-sep.internal/p ",
        "https://wrap-sep.internal/p ",
        r#"foo\bar a"b\c$d p@ss/1 tok+val two space tok env@pass/2 env_tok+2"#,
    );
    let echo_b2 = "semi_secret semi_eq_sec redir_sec kept;semi redir_mid_sec1 redir_mid_sec2 redir_mid_sec3 redir_mid_sec4";
    let echo_new = concat!(
        "cont_redir_sec fd_cont_sec amp_cont_sec crlf_val_sec assign_aassign_b assign_tail_sec ",
        "flag_aflag_b quoted_flag_sec sep_asep_b sep_q\"val AbCdEfGhIjKlMnOp1234 ",
        "SemiSec1234567890AbC Abcdefghijklmn12 https://reply.example.test/doc?x_opaque=XyZ1234567890AbCdEf&v=1#sec ",
        "https://reply.example.test/leak?token=AbCdEfGhIjKlMnOp1234&v=1 https://reply.example.test/leak?token=ghp_replytok123&v=1",
    );
    let echo_b3 = concat!(
        r"\--paperMoon --paperMoon '--paperMoon2' --paperMoon2 \--embedEsc --embedEsc ",
        "--embedSquote --embedDquote flag_follow_sec hdr_cont_sec1 hdr_cont_sec2 tok_cont_sec ",
        "https://reply.example.test/frag?v=1#FragOpaque1234567",
    );
    let echo_b4 = concat!(
        "--foo=assign_pw_sec --foo://pw-url.internal/p https://pw-eq.internal/p inline_after_pw ",
        "my_hdr_pw: my_esc_hdr: auth_hdr_pw: sep_hdr_pw: --ghp_token12345 inline_pw_hdr: ",
        "inline_tok_hdr: inline_q_hdr: inline_eq_sec",
    );
    let echo_b5 = concat!(
        "ms_refresh_wrap_123 ms_refresh_sep_123 token_AbCdEfGh12345678 ",
        "--my-ghp_tok456 tok_AbCdEfGh98765432 token_ColonSec12345678 h4_hdr_k: h4_arg_k:",
    );
    let raw_args: Vec<&str> = concat!(
        "secret_url=https://cred-host.internal/p|--secret-url|https://cred-sep.internal/p|",
        "--token|https://sep-secret.internal/p|--api-key|https://u:innerpass@sep-user.internal/p|",
        "-H|X-Api-Key: https://hdr-sep.internal/p|wrap --token https://wrap-sep.internal/p|",
        r#"wrap --token "foo\bar"|wrap --api-key "a\"b\\c\$d"|"#,
        "https://u:p%40ss%2F1@enc-user.internal/db?token=tok%2Bval%20two#frag|",
        "https://enc-q.internal/p?%74oken=space+tok#tail|wrap --token semi_secret; echo done|",
        "wrap --token=semi_eq_sec;echo ok|wrap --token redir_sec>/dev/null|",
        "wrap --token 'kept;semi'; echo ok|wrap --token >/dev/null redir_mid_sec1|",
        "wrap --token 2>/dev/null redir_mid_sec2|wrap --token 2>&1 redir_mid_sec3|",
        "wrap --token </dev/null &>/dev/null redir_mid_sec4|wrap --token >\\\n  /dev/null cont_redir_sec|",
        "wrap --token 2\\\n>/dev/null fd_cont_sec|wrap --token >\\\n&1 amp_cont_sec|",
        "wrap --token \\\r\n  crlf_val_sec|API_TOKEN=assign_a\\\nassign_b exec /bin/srv --api-key assign_tail_sec|",
        "--to\\\nken=flag_a\\\nflag_b|/bin/tool \"--to\\\nken\" quoted_flag_sec|--token|sep_a\\\nsep_b|",
        "--token|\"sep_q\\\"val\"|--password|\\--paperMoon|--password|'--paperMoon2'|-H|Authori\\\nzation:|",
        "Basic|hdr_cont_sec1|Authori\\\nzation:|Bearer|hdr_cont_sec2|--to\\\nken|tok_cont_sec|",
        r"wrap --password \--embedEsc|wrap --password '--embedSquote'|",
        "wrap --password \"--embedDquote\"|--password|--token|flag_follow_sec|",
        "--password|--foo=assign_pw_sec|--password|--foo://pw-url.internal/p|",
        "--password|--foo=https://pw-eq.internal/p|--password|--token=inline_after_pw|",
        r"wrap --password 'my_hdr_pw:'|wrap --password \my_esc_hdr:|wrap --auth 'auth_hdr_pw:'|--password|",
        "'sep_hdr_pw:'|--password|--ghp_token12345|--password=inline_pw_hdr:|--token=inline_tok_hdr:|",
        "--header='inline_q_hdr:'|--header=Authorization:|Bearer|inline_eq_sec|",
        "https://api.example.test/v1?x_vendor_sig=AbCdEfGhIjKlMnOp1234#sec|",
        "https://api.example.test/v1?v=1;x_semi_sig=SemiSec1234567890AbC#sec|",
        "https://api.example.test/v1?v=1;%41bcdefghijklmn12|wrap --token_AbCdEfGh12345678 keep2|",
        "wrap --microsoft-graph-api-refresh-token ms_refresh_wrap_123|--microsoft-graph-api-refresh-token|",
        "ms_refresh_sep_123|--my-ghp_tok456=enabled|--tok_AbCdEfGh98765432=keep3|",
        r#"wrap "--header"='h4_hdr_k:' keep4|"--header"='h4_arg_k:'|keep4a|wrap --token_ColonSec12345678: keep5"#,
    )
    .split('|')
    .collect();
    let env = json!({ "DIR": h, "DATABASE_URL": "postgres://u:env%40pass%2F2@env-db.internal/app?token=env_tok%2B2#f" });
    let e_b1 = format!("{echo_b1} {echo_b2}");
    let tools = ro_tools(&[
        ("get_edge", &e_b1),
        ("get_edge2", echo_new),
        ("get_edge3", echo_b3),
        ("get_edge4", echo_b4),
        ("get_edge5", echo_b5),
    ]);
    let (rt, id) = setup_stdio(h, None, json!(raw_args), env, tools);
    let doc_ok = "https://reply.example.test/doc?v=1#sec";
    let frag_ok = "https://reply.example.test/frag?v=1";
    let doc_url = "https://reply.example.test/doc?x_opaque=XyZ1234567890AbCdEf&v=1#sec";
    let items = json!({ "items": [
        { "id": "edge-0", "title": echo_b1 },
        { "id": "edge-1", "title": format!("{echo_b2} cont_redir_sec fd_cont_sec amp_cont_sec crlf_val_sec AbCdEfGhIjKlMnOp1234 {doc_url}"), "url": doc_url },
        { "id": "edge-2", "title": "fail1 https://reply.example.test/leak?token=AbCdEfGhIjKlMnOp1234&v=1", "url": "https://reply.example.test/leak?token=AbCdEfGhIjKlMnOp1234&v=1" },
        { "id": "edge-3", "title": "fail2 https://reply.example.test/leak?token=ghp_replytok123&v=1", "url": "https://reply.example.test/leak?token=ghp_replytok123&v=1" },
        { "id": "edge-4", "title": format!("assign_aassign_b assign_tail_sec flag_aflag_b quoted_flag_sec sep_asep_b sep_q\"val SemiSec1234567890AbC Abcdefghijklmn12 {echo_b3}"), "url": "https://reply.example.test/frag?v=1#FragOpaque1234567" },
        { "id": "edge-5", "title": echo_b4 },
        { "id": "edge-6", "title": format!("{echo_b5} enabled keep2 keep3 keep4 keep4a keep5") },
    ] });
    reply_items(h, items);
    let tools = run_inspect(&rt, h, &id).unwrap();
    let (drafts, pw) = run_pull(&rt, h, &id, "get_edge").unwrap();
    assert_eq!(drafts.len(), 7);
    assert!(drafts[0].text_md.contains("<redacted>"));
    let (d1, d4, md6) = (&drafts[1], &drafts[4], &drafts[6].text_md);
    assert!(d1.external_url.as_deref() == Some(doc_ok) && d1.text_md.contains(doc_ok));
    for d in &drafts[2..=3] {
        assert!(d.external_url.is_none() && !d.text_md.contains("reply.example.test/leak"));
    }
    assert!(d4.external_url.as_deref() == Some(frag_ok) && d4.text_md.ends_with(frag_ok));
    assert!(md6.ends_with("enabled keep2 keep3 keep4 keep4a keep5"));
    let errs: Vec<_> = [echo_b1, echo_b2, echo_new, echo_b3, echo_b4, echo_b5]
        .into_iter()
        .enumerate()
        .map(|(i, e)| err_pull(&rt, h, &id, e, &format!("m{}", i + 1)))
        .collect();
    let iw = serde_json::to_string(&tools).unwrap();
    let leaks = concat!(
        "cred-host.internal cred-sep.internal sep-secret.internal sep-user.internal innerpass hdr-sep.internal ",
        "wrap-sep.internal foo\\bar a\"b\\c$d p@ss/1 env@pass/2 env_tok+2 semi_secret semi_eq_sec redir_sec ",
        "kept;semi redir_mid_sec1 redir_mid_sec2 redir_mid_sec3 redir_mid_sec4 cont_redir_sec fd_cont_sec ",
        "amp_cont_sec crlf_val_sec assign_aassign_b assign_tail_sec flag_aflag_b quoted_flag_sec sep_asep_b ",
        "sep_q\"val AbCdEfGhIjKlMnOp1234 SemiSec1234567890AbC Abcdefghijklmn12 XyZ1234567890AbCdEf ",
        "ghp_replytok123 reply.example.test/leak FragOpaque1234567 \\--paperMoon --paperMoon --paperMoon2 ",
        "\\--embedEsc --embedEsc --embedSquote --embedDquote flag_follow_sec hdr_cont_sec1 hdr_cont_sec2 ",
        "tok_cont_sec assign_pw_sec pw-url.internal pw-eq.internal inline_after_pw my_hdr_pw: my_esc_hdr: ",
        "auth_hdr_pw: sep_hdr_pw: ghp_token12345 inline_pw_hdr: inline_tok_hdr: inline_q_hdr: inline_eq_sec ",
        "ms_refresh_wrap_123 ms_refresh_sep_123 AbCdEfGh12345678 ghp_tok456 AbCdEfGh98765432 ColonSec12345678 h4_hdr_k: h4_arg_k:",
    ).split(' ').chain(["tok+val two", "space tok"]);
    let all_text: Vec<&str> = tools
        .iter()
        .map(|t| t.description.as_str())
        .chain(drafts.iter().map(|d| d.text_md.as_str()))
        .chain(errs.iter().map(String::as_str))
        .chain([iw.as_str(), pw.as_str()])
        .collect();
    for leak in leaks {
        assert!(all_text.iter().all(|t| !t.contains(leak)), "{leak}");
        let esc = serde_json::to_string(leak).unwrap();
        let wire = &esc[1..esc.len() - 1];
        assert!(!iw.contains(wire) && !pw.contains(wire), "wire {leak}");
    }
}

struct PidGuard(PathBuf);
impl Drop for PidGuard {
    fn drop(&mut self) {
        let s = std::fs::read_to_string(&self.0).unwrap_or_default();
        if let Ok(p) = s.trim().parse::<i32>()
            && p > 1
        {
            unsafe {
                libc::kill(p, 9);
            }
        }
    }
}

#[test]
fn detached_stdout_holder_fails_closed_and_closes_host_pipe() {
    let home = tempfile::tempdir().unwrap();
    let h = home.path();
    let _guard = PidGuard(h.join("escaped.pid"));
    let script = r#"cd "$DIR"
while IFS= read -r l; do case "$l" in *'"method":"initialize"'*) cat init.json ;; *'"method":"tools/list"'*)
/usr/bin/python3 -c 'import os,sys,time; os.setsid(); os.close(0); os.close(2); p=sys.argv[1]; t=p+".tmp"; open(t,"w").write(str(os.getpid())); os.replace(t,p); d=time.time()+10;
while not os.path.exists(p+".go") and time.time()<d: time.sleep(0.02)
if not os.path.exists(p+".go"): st="timeout"
else:
 try: os.write(1,b"x"); st="still_open"
 except BrokenPipeError: st="closed"
tp=p+".pipe.tmp"; open(tp,"w").write(st); os.replace(tp,p+".pipe")' "$DIR/escaped.pid" </dev/null 2>/dev/null &
while [ ! -s "$DIR/escaped.pid" ]; do sleep 0.02; done; cat tools.json; exit 0 ;; esac; done"#;
    let (env, gx) = (json!({ "DIR": h }), json!([{ "name": "get_x" }]));
    let (rt, id) = setup_stdio(h, Some(script), json!([]), env, gx);
    let err = run_inspect(&rt, h, &id).unwrap_err();
    assert!(matches!(err, RuntimeError::Provider(ref m) if m.contains("left stdout open")));
    write(h, "escaped.pid.go", "go");
    let pf = h.join("escaped.pid.pipe");
    for _ in 0..120 {
        if let Ok(s) = std::fs::read_to_string(&pf) {
            return assert_eq!(s, "closed");
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    panic!("detached child did not observe closed host pipe before deadline");
}

#[test]
fn scrub_reply_is_linear_on_large_adversarial_punctuation() {
    let home = tempfile::tempdir().unwrap();
    let h = home.path();
    let r = str::repeat;
    let (d, e) = (r("-", 65_536), r("eyJ-", 16_384));
    let (c, x) = (r(":", 65_536), r("x.", 16_384));
    let adv = format!("b{d}{e}ghp_tail123 c{c}ghp_colon123 d{x}ghp_dot123");
    let (u, tail) = (r("[a](https://x.test/1)", 8_000), r(")", 120_000));
    let (a16, url_body) = (r("a", 16_384), format!("{u} https://x.test/{tail}a"));
    let ctrl_body = format!("{a16}\x00Z \x00{} ok_tail", r("a", 80_000));
    let spec = ro_tools(&[(&adv, &r("http://a ", 20_000)), ("url_tool", "")]);
    let (tok, env) = (json!(["--token", format!("{a16}Z")]), json!({ "DIR": h }));
    let (rt, id) = setup_stdio(h, None, tok, env, spec);
    let items =
        json!({ "items": [{ "id": "u1", "title": url_body }, { "id": "u2", "title": ctrl_body }] });
    reply_items(h, items);
    let started = Instant::now();
    let tools = run_inspect(&rt, h, &id).unwrap();
    let (drafts, _) = run_pull(&rt, h, &id, "url_tool").unwrap();
    assert!(started.elapsed() < Duration::from_secs(3));
    let name = &tools[0].name;
    assert!(name.starts_with("b---") && name.ends_with("x.x.<redacted>"));
    assert!(name.contains("eyJ-<redacted> c::::") && name.contains(":::<redacted> dx.x."));
    for leak in ["ghp_tail123", "ghp_colon123", "ghp_dot123"] {
        assert!(!name.contains(leak), "{leak}");
    }
    assert!(tools[0].description.starts_with("http://a http://a "));
    let (md0, md1) = (&drafts[0].text_md, &drafts[1].text_md);
    assert!(md0.starts_with("[a](https://x.test/1)[a](https://x.test/1)"));
    assert!(md1.starts_with("<redacted> ") && md1.ends_with("ok_tail") && !md1.contains('Z'));
}
