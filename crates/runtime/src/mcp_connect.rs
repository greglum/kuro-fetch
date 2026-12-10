use serde::{Deserialize, Serialize};
use serde_json::json;
use std::path::{Component, Path, PathBuf};

use crate::ai_providers::resolve_binary;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpClientCommand {
    pub id: String,
    pub label: String,
    pub command: String,
    pub note: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptRecipe {
    pub id: String,
    pub title: String,
    pub prompt: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpConnectInfo {
    pub mcp_bin_path: String,
    pub mcp_bin_exists: bool,
    pub translocated: bool,
    pub db_path: String,
    pub custom_db_env: bool,
    pub clients: Vec<McpClientCommand>,
    pub desktop_config_json: String,
    pub prompt_recipes: Vec<PromptRecipe>,
}

pub(crate) fn resolve_mcp_binary() -> (String, bool) {
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let sibling = dir.join("kuro-fetch-mcp");
        if sibling.is_file() {
            return (sibling.to_string_lossy().to_string(), true);
        }
    }
    if let Some(found) = resolve_binary("kuro-fetch-mcp") {
        return (found.to_string_lossy().to_string(), true);
    }
    ("kuro-fetch-mcp".to_string(), false)
}

fn shell_quote(raw: &str) -> String {
    if !raw.is_empty()
        && raw
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '-' | '_' | '.' | ':'))
    {
        return raw.to_string();
    }
    format!("'{}'", raw.replace('\'', "'\\''"))
}

fn parse_hex_pair(bytes: &[u8], i: usize) -> Option<u8> {
    let hi = char::from(*bytes.get(i + 1)?).to_digit(16)?;
    let lo = char::from(*bytes.get(i + 2)?).to_digit(16)?;
    Some(((hi << 4) | lo) as u8)
}

fn decode_uri_segment(b: &[u8], i: &mut usize, stops: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    while *i < b.len() && !stops.contains(&b[*i]) {
        if b[*i] == b'%'
            && let Some(oct) = parse_hex_pair(b, *i)
        {
            *i += 3;
            if oct == 0 {
                while *i < b.len() && !stops.contains(&b[*i]) {
                    *i += 1;
                }
                break;
            }
            out.push(oct);
        } else {
            out.push(b[*i]);
            *i += 1;
        }
    }
    out
}

type ParsedSqliteUri = (String, Vec<(Vec<u8>, Vec<u8>)>);

/// Match SQLite's `sqlite3ParseUri` percent-decoding, `%00` truncation, authority check, and `&`/`=` rules.
fn parse_sqlite_uri(raw: &str) -> Option<ParsedSqliteUri> {
    let rest = raw.strip_prefix("file:")?;
    let after_auth = if let Some(after_slashes) = rest.strip_prefix("//") {
        let slash_idx = after_slashes.find('/').unwrap_or(after_slashes.len());
        let auth = &after_slashes[..slash_idx];
        if !auth.is_empty() && auth != "localhost" {
            return None;
        }
        &after_slashes[slash_idx..]
    } else {
        rest
    };
    let b = after_auth
        .split('#')
        .next()
        .unwrap_or(after_auth)
        .as_bytes();
    let mut i = 0;
    let path_bytes = decode_uri_segment(b, &mut i, b"?");
    let mut params_bytes = Vec::new();
    if i < b.len() && b[i] == b'?' {
        i += 1;
        while i < b.len() {
            let key = decode_uri_segment(b, &mut i, b"=&");
            if key.is_empty() {
                while i < b.len() && b[i] != b'&' {
                    i += 1;
                }
                if i < b.len() {
                    i += 1;
                }
                continue;
            }
            let val = if i < b.len() && b[i] == b'=' {
                i += 1;
                decode_uri_segment(b, &mut i, b"&")
            } else {
                Vec::new()
            };
            params_bytes.push((key, val));
            if i < b.len() && b[i] == b'&' {
                i += 1;
            }
        }
    }
    Some((String::from_utf8(path_bytes).ok()?, params_bytes))
}

fn encode_uri_path(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '%' => out.push_str("%25"),
            '?' => out.push_str("%3F"),
            '#' => out.push_str("%23"),
            _ => out.push(ch),
        }
    }
    out
}

fn encode_uri_query_bytes(raw: &[u8]) -> String {
    let mut out = String::with_capacity(raw.len());
    for &b in raw {
        if b.is_ascii_graphic() && !matches!(b, b'%' | b'?' | b'#' | b'&' | b'=') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn resolve_abs_db_path(db_path: &Path) -> PathBuf {
    let joined = if db_path.is_absolute() {
        db_path.to_path_buf()
    } else if let Ok(cwd) = std::env::current_dir() {
        cwd.join(db_path)
    } else {
        db_path.to_path_buf()
    };
    let mut out = PathBuf::new();
    for comp in joined.components() {
        if !matches!(comp, Component::CurDir) {
            out.push(comp);
        }
    }
    out
}

enum ResolvedDbSpec {
    Unshareable(String),
    Shareable(String),
}

fn uri_params_are_shareable(params: &[(Vec<u8>, Vec<u8>)]) -> bool {
    const RO: u32 = 0x01;
    const RW: u32 = 0x02;
    const RWC: u32 = 0x06;
    const MEMORY: u32 = 0x80;

    let mut access_flags = RWC;
    let mut effective_vfs: Option<&[u8]> = None;

    for (k, v) in params {
        match k.as_slice() {
            b"vfs" => effective_vfs = Some(v.as_slice()),
            b"cache" => {
                if !matches!(v.as_slice(), b"shared" | b"private") {
                    return false;
                }
            }
            b"mode" => {
                let mode = match v.as_slice() {
                    b"ro" => RO,
                    b"rw" => RW,
                    b"rwc" => RWC,
                    b"memory" => MEMORY,
                    _ => return false,
                };
                if (mode & !MEMORY) > access_flags {
                    return false;
                }
                access_flags = mode;
            }
            _ => {}
        }
    }

    access_flags != MEMORY && !matches!(effective_vfs, Some(b"" | b"memdb"))
}

fn classify_and_resolve_db(db_path: &Path) -> ResolvedDbSpec {
    let raw = db_path.to_string_lossy();
    if !raw.starts_with("file:") {
        if raw.is_empty() || raw == ":memory:" {
            return ResolvedDbSpec::Unshareable(raw.into_owned());
        }
        return ResolvedDbSpec::Shareable(
            resolve_abs_db_path(db_path).to_string_lossy().into_owned(),
        );
    }

    let Some((decoded_path, params)) = parse_sqlite_uri(&raw) else {
        return ResolvedDbSpec::Unshareable(raw.into_owned());
    };
    if decoded_path.is_empty() || decoded_path == ":memory:" || !uri_params_are_shareable(&params) {
        return ResolvedDbSpec::Unshareable(raw.into_owned());
    }

    let abs = resolve_abs_db_path(Path::new(&decoded_path));
    let abs_str = abs.to_string_lossy().into_owned();
    if params.is_empty() {
        return ResolvedDbSpec::Shareable(abs_str);
    }

    let enc_path = encode_uri_path(&abs_str);
    let enc_query = params
        .iter()
        .map(|(k, v)| {
            format!(
                "{}={}",
                encode_uri_query_bytes(k),
                encode_uri_query_bytes(v)
            )
        })
        .collect::<Vec<_>>()
        .join("&");
    ResolvedDbSpec::Shareable(format!("file:{enc_path}?{enc_query}"))
}

pub fn build_mcp_connect_info(db_path: &Path) -> McpConnectInfo {
    let custom_db_env = std::env::var_os("KURO_FETCH_DB").is_some();
    connect_info(db_path, custom_db_env)
}

fn connect_info(db_path: &Path, custom_db_env: bool) -> McpConnectInfo {
    let (mcp_bin_path, mcp_bin_exists) = resolve_mcp_binary();
    let translocated = mcp_bin_path.contains("/AppTranslocation/");
    let (unshareable, db_str) = match classify_and_resolve_db(db_path) {
        ResolvedDbSpec::Unshareable(s) => (true, s),
        ResolvedDbSpec::Shareable(s) => (false, s),
    };
    let q_bin = shell_quote(&mcp_bin_path);
    let args: Vec<String> = if unshareable {
        vec![]
    } else {
        vec!["--db".into(), db_str.clone()]
    };
    let extra_db_flag: String = args
        .iter()
        .map(|a| format!(" {}", shell_quote(a)))
        .collect();

    let clients = if unshareable {
        vec![]
    } else {
        vec![
            McpClientCommand {
                id: "claude".into(),
                label: "Claude Code".into(),
                command: format!(
                    "claude mcp add --scope user kuro-fetch -- {q_bin}{extra_db_flag}"
                ),
                note: "Uses --scope user so external sessions work in any folder.".into(),
            },
            McpClientCommand {
                id: "codex".into(),
                label: "Codex".into(),
                command: format!("codex mcp add kuro-fetch -- {q_bin}{extra_db_flag}"),
                note: "Registers kuro-fetch cleanly in ~/.codex/config.toml.".into(),
            },
            McpClientCommand {
                id: "agy".into(),
                label: "Antigravity".into(),
                command: format!("agy mcp add kuro-fetch -- {q_bin}{extra_db_flag}"),
                note: "Adds kuro-fetch as a stdio MCP tool server for `agy`.".into(),
            },
            McpClientCommand {
                id: "grok".into(),
                label: "Grok Build".into(),
                command: format!("grok mcp add kuro-fetch -- {q_bin}{extra_db_flag}"),
                note: "Adds kuro-fetch to `~/.grok` / Cursor MCP config.".into(),
            },
        ]
    };

    let desktop_config_json = if unshareable {
        String::new()
    } else {
        serde_json::to_string_pretty(&json!({
            "mcpServers": {
                "kuro-fetch": {
                    "command": mcp_bin_path,
                    "args": args
                }
            }
        }))
        .unwrap_or_default()
    };

    let prompt_recipes = vec![
        PromptRecipe {
            id: "rebalance".into(),
            title: "Plan this week around meetings".into(),
            prompt: "Inspect my current week via `get_week`, respect every fixed `event`, check daily hours capacity, and rebalance overloaded days or carry-ins across Monday through Friday.".into(),
        },
        PromptRecipe {
            id: "triage".into(),
            title: "Triage stale & carried tasks".into(),
            prompt: "Call `get_stale_items` and `list_icebox`. Suggest which carried tasks to schedule into open capacity, which to move back to backlog, and apply the confirmed plan.".into(),
        },
        PromptRecipe {
            id: "close-day".into(),
            title: "End-of-day close & digest".into(),
            prompt: "Preview `close_day` for today, show me unfinished tasks to carry forward, and summarize shipped work with `mine_week_digest`.".into(),
        },
    ];

    McpConnectInfo {
        mcp_bin_path,
        mcp_bin_exists,
        translocated,
        db_path: db_str,
        custom_db_env,
        clients,
        desktop_config_json,
        prompt_recipes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mcp_connect_commands_include_required_cli_flags() {
        let info = build_mcp_connect_info(Path::new("/tmp/test-kuro.db"));
        let by_id = |id: &str| {
            info.clients
                .iter()
                .find(|c| c.id == id)
                .map(|c| c.command.clone())
                .unwrap()
        };
        assert!(by_id("claude").starts_with("claude mcp add --scope user kuro-fetch -- "));
        assert!(by_id("codex").starts_with("codex mcp add kuro-fetch -- "));
        assert!(by_id("agy").starts_with("agy mcp add kuro-fetch -- "));
        assert!(by_id("grok").starts_with("grok mcp add kuro-fetch -- "));
    }

    #[test]
    fn every_setup_output_names_the_engine_database() {
        let db = "/tmp/kuro fetch/o'brien.db";
        let flag = r#" --db '/tmp/kuro fetch/o'\''brien.db'"#;
        for custom_db_env in [false, true] {
            let info = connect_info(Path::new(db), custom_db_env);
            assert_eq!(info.custom_db_env, custom_db_env);
            assert_eq!(info.clients.len(), 4);
            for client in &info.clients {
                assert!(client.command.ends_with(flag), "{}", client.command);
            }
            let config: serde_json::Value =
                serde_json::from_str(&info.desktop_config_json).unwrap();
            let args = &config["mcpServers"]["kuro-fetch"]["args"];
            assert_eq!(args, &json!(["--db", db]));
        }

        for unshareable in [
            "",
            ":memory:",
            "file:",
            "file::memory:?cache=shared",
            "file:temp.db?mode=memory",
            "file:%3Amemory%3A",
            "file:temp.db?mode=%6Demory",
            "file:temp.db?%6Dode=memory",
            "file:%00foo",
            "file://evilhost/tmp/kuro.db",
            "file:temp.db?vfs=memdb",
            "file:temp.db?vfs=%6Demdb",
            "file:/tmp/kuro.db?vfs=memdb&cache=shared",
            "file:kuro.db?vfs=unix&vfs=memdb",
            "file:kuro.db?vfs=memdb&vfs=",
            "file:kuro.db?mode=rwc&mode=memory",
            "file:kuro.db?mode=ro&mode=rwc",
            "file:kuro.db?mode=bogus",
            "file:kuro.db?cache=bogus",
        ] {
            let mem = connect_info(Path::new(unshareable), true);
            assert_eq!(mem.db_path, unshareable);
            assert!(mem.clients.is_empty(), "{unshareable}");
            assert!(mem.desktop_config_json.is_empty(), "{unshareable}");
            assert_eq!(mem.prompt_recipes.len(), 3);
        }
    }

    #[test]
    fn relative_db_paths_and_file_uris_resolve_accurately() {
        let abs = resolve_abs_db_path(Path::new("./data/kuro.db"));
        assert!(abs.is_absolute(), "expected absolute path, got {abs:?}");
        assert!(abs.ends_with("data/kuro.db"), "{abs:?}");
        assert_eq!(
            resolve_abs_db_path(Path::new("/tmp/test-kuro.db")),
            PathBuf::from("/tmp/test-kuro.db")
        );

        let resolve_spec = |s: &str| match classify_and_resolve_db(Path::new(s)) {
            ResolvedDbSpec::Shareable(out) => out,
            ResolvedDbSpec::Unshareable(out) => panic!("unexpected unshareable {out} for {s}"),
        };
        let cwd = std::env::current_dir().unwrap();
        let plain_uri = resolve_spec("file:kuro.db");
        assert_eq!(plain_uri, cwd.join("kuro.db").to_string_lossy());
        assert!(!plain_uri.contains("file:"));

        let shared_uri = resolve_spec("file:kuro.db?cache=shared");
        let cwd_enc = encode_uri_path(&cwd.to_string_lossy());
        let expected_shared = format!("file:{cwd_enc}/kuro.db?cache=shared");
        assert_eq!(shared_uri, expected_shared);

        assert_eq!(
            resolve_spec("file:kuro.db?tag=%FF"),
            format!("file:{cwd_enc}/kuro.db?tag=%FF")
        );
        assert_eq!(
            resolve_spec("file:kuro.db?vfs=memdb&vfs=unix"),
            format!("file:{cwd_enc}/kuro.db?vfs=memdb&vfs=unix")
        );
        assert_eq!(
            resolve_spec("file:kuro.db?mode=memory&mode=rwc"),
            format!("file:{cwd_enc}/kuro.db?mode=memory&mode=rwc")
        );

        assert_eq!(
            resolve_spec("file:%2Ftmp%2Fkuro.db?cache=shared"),
            "file:/tmp/kuro.db?cache=shared"
        );
        assert_eq!(
            resolve_spec("file:///tmp/kuro.db?cache=shared"),
            "file:/tmp/kuro.db?cache=shared"
        );
        assert_eq!(
            resolve_spec("file:///tmp/kuro%20fetch/kuro.db"),
            "/tmp/kuro fetch/kuro.db"
        );
    }
}
