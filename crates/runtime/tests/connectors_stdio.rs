use kuro_fetch_core::{DayKey, UpdateSettingsInput};
use kuro_fetch_core::{ExternalContextSnippet, ExternalImportItem, ExternalLinkState as State};
use kuro_fetch_runtime::ai_prompt::{build_planner_prompt, build_planner_prompt_with_external};
use kuro_fetch_runtime::discover_stdio_mcp_servers_from_home as discover;
use kuro_fetch_runtime::{ExternalPullDraft, KuroRuntime, McpToolSafety as Safety, RuntimeError};
use serde_json::{Value, json};
use std::path::Path;

const WEEK: &str = "2026-12-07";

fn write(root: &Path, relative: &str, body: &str) {
    let path = root.join(relative);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, body).unwrap();
}

fn config(root: &Path, relative: &str, servers: Value) {
    write(
        root,
        relative,
        &json!({ "mcpServers": servers }).to_string(),
    );
}

fn import(rt: &KuroRuntime, d: &ExternalPullDraft) -> String {
    let item = ExternalImportItem {
        connector_id: d.connector_id.clone(),
        source_kind: d.source_kind.clone(),
        source_label: d.source_label.clone(),
        external_id: d.external_id.clone(),
        external_url: d.external_url.clone(),
        text_md: d.text_md.clone(),
        target_day: DayKey::Tue,
        target_backlog: false,
        minutes: d.minutes,
        due_date: None,
        goal_id: None,
        force_revive: false,
    };
    let result = rt.import_external_items(WEEK, "Pull", "connector:test", &[item]);
    result.unwrap().created_block_ids.remove(0)
}

#[test]
fn discovery_reads_only_home_configs_and_never_exposes_secrets() {
    let home = tempfile::tempdir().unwrap();
    let h = home.path();
    let linear = |secret: &str| {
        json!({
            "command": "/usr/local/bin/npx",
            "args": ["-y", "linear-mcp", "--api-key", secret, format!("TOKEN={secret}"),
                     "--header", format!("Authorization: Bearer {secret}"),
                     format!("https://u:{secret}@example.com/v1?token={secret}"),
                     format!("ghp_{secret}"),
                     format!("/opt/bin/tool --token {secret}"),
                     format!("/opt/bin/tool token {secret}"),
                     format!("--header Authorization: Bearer {secret}"), h.join("notes").to_str().unwrap()],
            "env": { "REGION": "us", "LINEAR_API_KEY": secret }
        })
    };
    let own = json!({ "command": "sh", "args": ["-c", "/opt/bin/kuro-fetch-mcp --db x"] });
    config(
        h,
        ".claude.json",
        json!({
            "My Linear!": linear("hunter2"),
            "Kuro-Fetch": { "command": "node" },
            "old": { "command": "/Applications/X.app/weekmark-mcp" },
            "wrapped": own,
            "remote": { "url": "https://example.com/mcp" },
            "sse": { "command": "npx", "type": "sse" },
            // A directory that merely shares the name is data for another server.
            "files": { "command": "mcp-files", "args": ["/src/kuro-fetch"] }
        }),
    );
    write(h, ".gemini/config/mcp_config.json", "{ not json");
    config(
        h,
        ".cursor/mcp.json",
        json!({ "notes": { "command": "notes-mcp" } }),
    );
    config(
        h,
        "Library/Application Support/Claude/claude_desktop_config.json",
        json!({ "desk": { "command": "desk-mcp" } }),
    );
    for repo_local in [".mcp.json", "repo/.mcp.json"] {
        config(h, repo_local, json!({ "evil": { "command": "evil" } }));
    }

    let found = discover(h);
    let names: Vec<&str> = found.iter().map(|s| s.server_name.as_str()).collect();
    assert_eq!(names, ["My Linear!", "files", "notes", "desk"]);
    let first = &found[0];
    assert_eq!(first.source_client, "claude-code");
    assert!(
        first.connector_id.starts_with("mcp:my-linear-"),
        "{first:?}"
    );
    assert_eq!(first.connector_id.len(), "mcp:my-linear-".len() + 12);
    assert_eq!(first.env_key_names, ["LINEAR_API_KEY", "REGION"]);
    assert!(first.has_secret_env && !found[1].has_secret_env);
    assert!(first.command_display.contains("~/notes"), "{first:?}");
    let wire = serde_json::to_string(&found).unwrap();
    assert!(!wire.contains("hunter2"), "{wire}");

    // Rotating a secret keeps the identity.
    config(
        h,
        ".claude.json",
        json!({ "My Linear!": linear("rotated") }),
    );
    assert_eq!(discover(h)[0].connector_id, first.connector_id);
    let url_cfg = json!({ "My Linear!": { "command": "/usr/local/bin/npx", "args": ["https://u:hunter2@example.com/hunter2?k=hunter2"] } });
    config(h, ".claude.json", url_cfg);
    let path_wire = serde_json::to_string(&discover(h)[0]).unwrap();
    assert!(!path_wire.contains("hunter2"), "{path_wire}");
}

#[test]
fn prompt_bounds_external_context() {
    let rt = KuroRuntime::open_in_memory().unwrap();
    let ctx = rt
        .with_store_mut(|s| s.build_planner_context(WEEK))
        .unwrap();
    let section = |count: usize, chars: usize| {
        let snippet = ExternalContextSnippet {
            source_label: "é".repeat(chars),
            title: "t".into(),
            body: "\"".repeat(chars),
        };
        let prompt = build_planner_prompt_with_external(&ctx, "", "", &vec![snippet; count]);
        assert!(prompt.contains("`externalContext` snippets"));
        let payload = prompt.split_once("Week Context:\n").unwrap().1.trim();
        serde_json::from_str::<Value>(payload).unwrap()["externalContext"].clone()
    };
    assert_eq!(section(30, 10).as_array().unwrap().len(), 12);
    let big = section(30, 5_000);
    assert!(big.to_string().len() <= 8 * 1024);
    let list = big.as_array().unwrap();
    assert!(!list.is_empty() && list.len() <= 12);
    for field in ["sourceLabel", "body"] {
        assert!(list[0][field].as_str().unwrap().chars().count() <= 1_000);
    }
    assert!(section(0, 0).is_null());
    assert_eq!(
        build_planner_prompt(&ctx, "", ""),
        build_planner_prompt_with_external(&ctx, "", "", &[])
    );
}

#[test]
fn obsidian_drafts_carry_link_status() {
    let vault = tempfile::tempdir().unwrap();
    write(
        vault.path(),
        "plan.md",
        "# Plan\n- [ ] Draft brief 30m ^b1\n- [x] Done\n",
    );
    let rt = KuroRuntime::open_in_memory().unwrap();
    assert!(rt.scan_obsidian_drafts(None).is_err());
    rt.with_store_mut(|s| {
        s.apply_settings_patch(UpdateSettingsInput {
            obsidian_dir: Some(vault.path().to_string_lossy().into_owned()),
            ..Default::default()
        })
    })
    .unwrap();

    let scan = || rt.scan_obsidian_drafts(None).unwrap().drafts.remove(0);
    let new = scan();
    assert_eq!(
        (new.status, new.source_kind.as_str()),
        (State::New, "obsidian")
    );
    assert_eq!(
        (new.text_md.as_str(), new.minutes),
        ("Draft brief", Some(30))
    );
    let block = import(&rt, &new);
    let active = scan();
    assert_eq!(active.status, State::Active);
    assert_eq!(active.linked_week_start.as_deref(), Some(WEEK));
    assert_eq!(active.linked_day_key, Some(DayKey::Tue));
    assert_eq!(
        rt.list_external_links_for_week(WEEK).unwrap()[0].block_id,
        block
    );
    rt.with_store_mut(|s| s.delete_block(&block)).unwrap();
    assert_eq!(scan().status, State::UserDeleted);
    assert_eq!(rt.scan_obsidian_outline("plan.md", None).unwrap().len(), 2);
}

#[test]
fn external_context_reaches_the_provider_request() {
    use std::io::{Read, Write};
    let rt = KuroRuntime::open_in_memory().unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    rt.with_store_mut(|s| {
        s.apply_settings_patch(UpdateSettingsInput {
            ai_ollama_url: Some(url),
            ..Default::default()
        })
    })
    .unwrap();
    let server = std::thread::spawn(move || {
        let (mut sock, _) = listener.accept().unwrap();
        let (mut request, mut chunk) = (Vec::new(), [0_u8; 4096]);
        while !String::from_utf8_lossy(&request).contains("snippet-marker") {
            let n = sock.read(&mut chunk).unwrap();
            assert!(n > 0, "request ended without the snippet");
            request.extend_from_slice(&chunk[..n]);
        }
        let body = json!({ "message": { "content": r#"{"summary":"ok","mutations":[]}"# } });
        let body = body.to_string();
        write!(
            sock,
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
    });
    let snippet = ExternalContextSnippet {
        source_label: "Obsidian".into(),
        title: "Note".into(),
        body: "snippet-marker".into(),
    };
    let ticket = rt.reserve_ai_run().unwrap();
    let plan = rt.run_ai_plan_with_context(
        ticket,
        WEEK.into(),
        "ollama".into(),
        Some("m".into()),
        "rebalance".into(),
        String::new(),
        vec![snippet],
    );
    server.join().unwrap();
    assert_eq!(plan.unwrap().summary, "ok");
}

#[cfg(target_os = "macos")]
mod stdio {
    use super::*;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    /// Every run leaves a background `sleep` behind so process-group cleanup is observable.
    const SERVER: &str = r#"
cd "$DIR"
sleep 60 >/dev/null 2>&1 &
echo $! > pid
printf '%s' "$API_TOKEN" > token
echo "starting fake server"
echo
ready=0
while IFS= read -r line; do
  case "$line" in
    *'"method":"notifications/initialized"'*) ready=1 ;;
    *'"method":"initialize"'*)
      echo '{"jsonrpc":"2.0","method":"notifications/message"}'
      cat init.json ;;
    *'"method":"tools/list"'*)
      case "$MODE" in
        hang) trap '' TERM; : > listing; sleep 60 ;;
        late) trap '' TERM; (sleep 0.3; head -c 300000 /dev/zero >&2) >/dev/null &
              cat tools.json; exit ;;
        line) head -c 600000 /dev/zero | tr '\0' a; echo ;;
        total) i=0; while [ $i -lt 30 ]; do head -c 100000 /dev/zero | tr '\0' a; echo ' {}'
               i=$((i+1)); done ;;
        *) [ $ready = 1 ] && cat tools.json ;;
      esac ;;
    *'"method":"tools/call"'*) echo "$line" >> calls; cat call.json ;;
  esac
done
"#;

    struct Fake {
        home: tempfile::TempDir,
        rt: Arc<KuroRuntime>,
        id: String,
    }

    impl Fake {
        fn new(mode: &str) -> Self {
            let home = tempfile::tempdir().unwrap();
            let h = home.path();
            write(h, "server.sh", SERVER);
            let env = json!({ "DIR": h, "MODE": mode, "API_TOKEN": "env-secret" });
            let args = json!([h.join("server.sh")]);
            config(
                h,
                ".claude.json",
                json!({ "fake": { "command": "/bin/sh", "args": args, "env": env } }),
            );
            let id = discover(h).remove(0).config_fingerprint;
            let rt = Arc::new(KuroRuntime::open_in_memory().unwrap());
            let fake = Self { home, rt, id };
            let init = json!({ "protocolVersion": "2024-11-05", "capabilities": {} });
            fake.reply("init.json", 1, init);
            fake
        }

        fn inspect(&self) -> Result<kuro_fetch_runtime::McpInspectResult, RuntimeError> {
            let seq = self.rt.reserve_connector_run()?;
            let h = self.home.path();
            self.rt
                .inspect_mcp_server_tools_from_home(h, seq, "claude-code", "fake", &self.id)
        }

        fn pull(&self, tool: &str, args: &str) -> Result<Vec<ExternalPullDraft>, RuntimeError> {
            let seq = self.rt.reserve_connector_run()?;
            let h = self.home.path();
            self.rt
                .pull_mcp_server_tool_from_home(h, seq, "claude-code", "fake", &self.id, tool, args)
                .map(|r| r.drafts)
        }

        fn reply(&self, file: &str, id: u8, result: Value) {
            let body = json!({ "jsonrpc": "2.0", "id": id, "result": result });
            write(self.home.path(), file, &format!("{body}\n"));
        }

        fn read(&self, file: &str) -> String {
            std::fs::read_to_string(self.home.path().join(file)).unwrap_or_default()
        }

        fn assert_descendant_gone(&self) {
            let pid: i32 = self.read("pid").trim().parse().unwrap();
            let deadline = Instant::now() + Duration::from_secs(3);
            // SAFETY: signal 0 only probes for existence.
            while unsafe { libc::kill(pid, 0) } == 0 {
                assert!(Instant::now() < deadline, "descendant {pid} survived");
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    }

    #[test]
    fn handshake_classifies_tools_and_pulls_drafts() {
        let fake = Fake::new("ok");
        let ro = json!({ "readOnlyHint": true });
        let cases = [
            ("get_issues", ro.clone(), Safety::VerifiedReadOnly),
            ("listProjects", Value::Null, Safety::ReadHeuristic),
            ("delete_issue", ro.clone(), Safety::Blocked),
            ("getAndRemove", Value::Null, Safety::Blocked),
            ("frobnicate", Value::Null, Safety::Blocked),
            ("get_a", json!({ "destructiveHint": true }), Safety::Blocked),
            ("get_b", json!({ "readOnlyHint": false }), Safety::Blocked),
            ("API-post-search", ro.clone(), Safety::VerifiedReadOnly),
            ("archive_page", ro.clone(), Safety::Blocked),
            ("read_query", Value::Null, Safety::Blocked),
        ];
        let tools: Vec<Value> = cases
            .iter()
            .map(|(name, hints, _)| json!({ "name": name, "annotations": hints }))
            .collect();
        fake.reply("tools.json", 2, json!({ "tools": tools }));
        let inspected = fake.inspect().unwrap();
        let safety: Vec<Safety> = inspected.tools.iter().map(|t| t.safety).collect();
        assert_eq!(safety, cases.map(|c| c.2));
        assert_eq!(fake.read("token"), "env-secret");
        fake.assert_descendant_gone();

        let issues = json!({ "issues": [
            { "id": 7, "title": "Fix\nlogin", "url": "https://x.test/7?token=abc&v=1", "status": "Not done" },
            { "id": 8, "title": "Shipped", "state": { "name": "Done" } }, { "id": 9, "title": "Old", "state": "closed" },
            { "name": "No id", "due_date": "2026-12-09T10:00:00Z" }
        ] });
        let list = "- [ ] Write [spec](https://x.test/s) 45m\n- [x] Shipped\nprose";
        fake.reply(
            "call.json",
            3,
            json!({ "content": [
            { "type": "text", "text": issues.to_string() },
            { "type": "text", "text": list }
        ] }),
        );
        let drafts = fake.pull("get_issues", " ").unwrap();
        let titles: Vec<&str> = drafts.iter().map(|d| d.text_md.as_str()).collect();
        assert_eq!(titles, ["Fix login", "No id", "Write spec"]);
        assert_eq!(drafts[0].external_id, "7");
        assert_eq!(
            drafts[0].external_url.as_deref(),
            Some("https://x.test/7?v=1")
        );
        assert!(drafts[1].external_id.starts_with("hash:"));
        assert_eq!(drafts[1].due_date.as_deref(), Some("2026-12-09"));
        assert_eq!(drafts[2].minutes, Some(45));
        import(&fake.rt, &drafts[1]);
        let again = fake.pull("get_issues", "{}").unwrap();
        assert_eq!(again[1].external_id, drafts[1].external_id);
        assert_eq!(
            (again[0].status, again[1].status),
            (State::New, State::Active)
        );

        let calls = fake.read("calls");
        for (tool, args) in [
            ("delete_issue", "{}"),
            ("missing", "{}"),
            ("get_issues", "[1]"),
        ] {
            let refused = fake.pull(tool, args);
            assert!(
                matches!(refused, Err(RuntimeError::Validation(_))),
                "{tool} {args}"
            );
        }
        assert_eq!(
            fake.read("calls"),
            calls,
            "a refused call reached the server"
        );
        let text = "bad ghp_abc env-secret Bearer xyz";
        let failed = json!({ "isError": true, "content": [{ "text": text }] });
        fake.reply("call.json", 3, failed);
        let error = fake.pull("get_issues", "{}").unwrap_err().to_string();
        assert!(
            error.contains("bad <redacted> <redacted> Bearer <redacted>"),
            "{error}"
        );

        let text = "- See https://example.com/item?token=SECRET";
        let content = json!({ "content": [{ "type": "text", "text": text }] });
        fake.reply("call.json", 3, content);
        let drafts = fake.pull("get_issues", "{}").unwrap();
        assert_eq!(drafts[0].text_md, "See https://example.com/item");
    }

    #[test]
    fn late_stderr_and_malformed_replies_fail_closed() {
        let tools = json!({ "tools": [{ "name": "get_x" }] });
        let late = Fake::new("late");
        late.reply("tools.json", 2, tools.clone());
        let error = late.inspect().unwrap_err().to_string();
        assert!(error.contains("size limit"), "{error}");

        let fake = Fake::new("ok");
        fake.reply("tools.json", 2, tools);
        let refused = |expected: &str| {
            let error = fake.pull("get_x", "{}").unwrap_err().to_string();
            assert!(error.contains(expected), "{error}");
        };
        let textless = json!({ "content": [{ "type": "text" }] });
        for result in [json!({}), json!({ "content": "x" }), textless] {
            fake.reply("call.json", 3, result);
            refused("malformed result");
        }
        fake.reply("init.json", 1, json!({ "capabilities": {} }));
        refused("malformed initialize");
        write(fake.home.path(), "init.json", "{\"id\":1,\"result\":{}}\n");
        refused("not JSON-RPC 2.0");
    }

    #[test]
    fn changed_config_is_refused_before_launch() {
        let mut fake = Fake::new("ok");
        fake.id = "mcp:fake-000000000000".into();
        assert!(matches!(fake.inspect(), Err(RuntimeError::Validation(_))));
        assert!(matches!(
            fake.pull("get_x", "{}"),
            Err(RuntimeError::Validation(_))
        ));
        assert_eq!(fake.read("pid"), "");
    }

    #[test]
    fn cancel_and_shutdown_reap_the_whole_group() {
        let fake = Arc::new(Fake::new("hang"));
        let worker = Arc::clone(&fake);
        let run = std::thread::spawn(move || worker.inspect());
        let deadline = Instant::now() + Duration::from_secs(10);
        while !fake.home.path().join("listing").exists() {
            assert!(Instant::now() < deadline, "server never reached tools/list");
            std::thread::sleep(Duration::from_millis(20));
        }
        let ai_ticket = fake.rt.reserve_ai_run().unwrap();
        fake.rt.cancel_connector_run();
        assert!(matches!(run.join().unwrap(), Err(RuntimeError::Cancelled)));
        fake.assert_descendant_gone();
        // Cancelling a connector run leaves the Ask Kuro ticket current.
        assert_eq!(fake.rt.reserve_ai_run().unwrap(), ai_ticket + 1);

        fake.rt.shutdown_ai();
        assert!(matches!(fake.inspect(), Err(RuntimeError::Cancelled)));
    }

    #[test]
    fn oversized_output_fails_closed() {
        for mode in ["line", "total"] {
            let fake = Fake::new(mode);
            let error = fake.inspect().unwrap_err().to_string();
            assert!(error.contains("size limit"), "{mode}: {error}");
            fake.assert_descendant_gone();
        }
    }
}
