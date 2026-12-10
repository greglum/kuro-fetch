//! Discovery reach (Claude Code project scopes, Gemini CLI, Codex) and dedup-key stability.

use kuro_fetch_runtime::DiscoveredMcpServer;
use kuro_fetch_runtime::discover_stdio_mcp_servers_from_home as discover;
use serde_json::{Value, json};
use std::path::Path;

fn write(root: &Path, relative: &str, body: &str) {
    let path = root.join(relative);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, body).unwrap();
}

fn found(home: &Path) -> Vec<(String, String)> {
    discover(home)
        .into_iter()
        .map(|s| (s.source_client, s.server_name))
        .collect()
}

#[test]
fn claude_code_project_scopes_are_discovered_once_per_name() {
    let home = tempfile::tempdir().unwrap();
    let server = |arg: &str| json!({ "command": "/bin/sh", "args": [arg] });
    let claude = json!({
        "mcpServers": { "shared": server("user") },
        "projects": {
            "/work/b": { "mcpServers": { "linear": server("b"), "shared": server("b") } },
            "/work/a": { "mcpServers": { "linear": server("a") }, "history": [] },
            "/work/c": { "allowedTools": [] }
        }
    });
    write(home.path(), ".claude.json", &claude.to_string());
    let names: Vec<String> = found(home.path()).into_iter().map(|(_, n)| n).collect();
    assert_eq!(names, ["shared", "linear"]);
    let servers = discover(home.path());
    // User scope wins over a project copy, and projects are read in path order.
    assert!(servers[0].command_display.ends_with("user"), "{servers:?}");
    assert!(servers[1].command_display.ends_with(" a"), "{servers:?}");
}

#[test]
fn gemini_cli_codex_and_antigravity_configs_are_discovered() {
    let home = tempfile::tempdir().unwrap();
    let h = home.path();
    let servers = |name: &str| json!({ "mcpServers": { name: { "command": "/bin/sh" } } });
    write(h, ".gemini/settings.json", &servers("gem").to_string());
    write(
        h,
        ".gemini/config/mcp_config.json",
        &servers("agy").to_string(),
    );
    let codex = r#"
model = "o3"

[mcp_servers.notes]
command = "/bin/sh"
args = ["-c", "notes"]
env = { NOTES_TOKEN = "codex-secret" }

[mcp_servers."My Tracker"]
command = "/bin/sh"

[mcp_servers."My Tracker".env]
REGION = "us"

[mcp_servers.remote]
url = "https://example.com/mcp"
"#;
    write(h, ".codex/config.toml", codex);
    let pairs = |list: &[(&str, &str)]| {
        list.iter()
            .map(|(c, n)| (c.to_string(), n.to_string()))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        found(h),
        pairs(&[
            ("antigravity", "agy"),
            ("gemini", "gem"),
            ("codex", "My Tracker"),
            ("codex", "notes"),
        ])
    );
    let all = discover(h);
    let notes = all.iter().find(|s| s.server_name == "notes").unwrap();
    assert_eq!(notes.env_key_names, ["NOTES_TOKEN"]);
    assert!(notes.has_secret_env);
    let tracker = all.iter().find(|s| s.server_name == "My Tracker").unwrap();
    assert_eq!(tracker.env_key_names, ["REGION"]);
    assert!(
        !serde_json::to_string(&all)
            .unwrap()
            .contains("codex-secret")
    );

    // Malformed TOML is skipped without hiding other apps.
    write(h, ".codex/config.toml", "[mcp_servers.notes\ncommand = ");
    assert_eq!(found(h).len(), 2);
}

#[test]
fn dedup_key_survives_key_rotation_while_fingerprint_tracks_the_launch() {
    let home = tempfile::tempdir().unwrap();
    let one = |args: Value, env: Value| -> DiscoveredMcpServer {
        let cfg = json!({ "mcpServers": { "linear": { "command": "/bin/sh", "args": args, "env": env } } });
        write(home.path(), ".claude.json", &cfg.to_string());
        discover(home.path()).remove(0)
    };
    let base = one(
        json!(["-t", "lin_api_AAAA1111"]),
        json!({ "LINEAR_KEY": "k1" }),
    );
    for (args, env) in [
        // A bare positional token and a `-t` value both rotate.
        (
            json!(["-t", "lin_api_BBBB2222"]),
            json!({ "LINEAR_KEY": "k1" }),
        ),
        (json!(["lin_api_CCCC3333"]), json!({ "LINEAR_KEY": "k2" })),
        (json!(["--workspace", "other"]), json!({})),
    ] {
        let next = one(args, env);
        assert_eq!(next.connector_id, base.connector_id);
        assert_ne!(next.config_fingerprint, base.config_fingerprint);
    }
    let renamed = json!({ "mcpServers": { "linear-2": { "command": "/bin/sh" } } });
    write(home.path(), ".claude.json", &renamed.to_string());
    assert_ne!(discover(home.path())[0].connector_id, base.connector_id);
}
