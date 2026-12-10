//! End-to-end hosted-connector checks against a loopback mock: PKCE and state validation, token
//! custody (vault only), refresh on 401, dead grants, and dedup across reconnect.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;

use kuro_fetch_core::week_math::current_week_start;
use kuro_fetch_core::{DayKey, ExternalImportItem, ExternalLinkState};
use serde_json::{Value, json};

#[path = "remote_test_server.rs"]
mod server;
#[path = "remote_trust_tests.rs"]
mod trust;

use crate::mcp_discovery::scrub::percent_decode_once;
use crate::{KuroRuntime, MemoryVault, RemoteConnectionState};
use server::MockServer;

fn issues() -> Value {
    json!({ "issues": [
        { "id": "uuid-1", "identifier": "ENG-1", "title": "Fix login", "url": "https://linear.app/t/issue/ENG-1", "status": "Todo" },
        { "id": "uuid-2", "identifier": "ENG-2", "title": "Done thing", "status": { "name": "Done", "type": "completed" } }
    ]})
}

struct Harness {
    _dir: tempfile::TempDir,
    db: std::path::PathBuf,
    rt: Arc<KuroRuntime>,
    vault: Arc<MemoryVault>,
    mock: MockServer,
}

fn harness() -> Harness {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("kf.db");
    let rt = Arc::new(KuroRuntime::open(&db).unwrap());
    let vault = Arc::new(MemoryVault::new());
    rt.set_secret_vault(vault.clone());
    let mock = MockServer::start(issues());
    rt.override_remote_endpoint("linear", &format!("{}/mcp", mock.base()))
        .unwrap();
    Harness {
        _dir: dir,
        db,
        rt,
        vault,
        mock,
    }
}

fn param(url: &str, key: &str) -> String {
    let query = url.split_once('?').unwrap().1;
    let raw = query
        .split('&')
        .find_map(|p| p.strip_prefix(&format!("{key}=")))
        .unwrap_or_else(|| panic!("missing {key}"));
    percent_decode_once(raw)
}

/// Plays the browser: requests `path_and_query` on the loopback host and returns the reply.
fn browser_get(redirect_uri: &str, path_and_query: &str) -> String {
    let rest = redirect_uri.strip_prefix("http://").unwrap();
    let host = rest.split('/').next().unwrap();
    let mut stream = TcpStream::connect(host).unwrap();
    write!(
        stream,
        "GET {path_and_query} HTTP/1.1\r\nHost: {host}\r\n\r\n"
    )
    .unwrap();
    let mut page = String::new();
    let _ = stream.read_to_string(&mut page);
    page
}

/// Signs in through the mock. With `junk`, the browser first sends a wrong path and a forged
/// state, which must get a 400 without ending the sign-in.
fn sign_in(h: &Harness, junk: bool) -> Result<crate::RemoteConnectorStatus, crate::RuntimeError> {
    let seq = h.rt.reserve_connector_run().unwrap();
    let url = h.rt.begin_remote_sign_in(seq, "linear").unwrap();
    assert_eq!(param(&url, "code_challenge_method"), "S256");
    assert_eq!(param(&url, "resource"), format!("{}/mcp", h.mock.base()));
    assert_eq!(param(&url, "scope"), "read");
    let (state, redirect) = (param(&url, "state"), param(&url, "redirect_uri"));
    {
        let mut s = h.mock.state.lock().unwrap();
        s.challenge = param(&url, "code_challenge");
        s.code = "code-1".into();
    }
    let rt = Arc::clone(&h.rt);
    let waiter = std::thread::spawn(move || rt.finish_remote_sign_in(seq, "linear"));
    let iss = crate::remote_http::form_escape(&h.mock.base());
    if junk {
        for bad in [
            format!("/favicon.ico?code=code-1&state={state}&iss={iss}"),
            format!("/callback?code=code-1&state=forged&iss={iss}"),
            format!("/callback?code=code-1&state={state}&iss=https%3A%2F%2Fevil.example"),
        ] {
            let page = browser_get(&redirect, &bad);
            assert!(page.starts_with("HTTP/1.1 400"), "{page}");
            assert!(!waiter.is_finished(), "an invalid callback ended sign-in");
            assert!(!h.vault.values().join("").contains("access-token"));
        }
    }
    browser_get(
        &redirect,
        &format!("/callback?code=code-1&state={state}&iss={iss}"),
    );
    waiter.join().unwrap()
}

fn assert_no_token_outside_vault(h: &Harness, texts: &[String]) {
    let tokens = h.vault.values().join("\n");
    let secrets = ["access-token-SECRET", "refresh-token-SECRET"];
    assert!(
        secrets.iter().all(|s| tokens.contains(s)),
        "tokens are in the vault"
    );
    let snapshot = h.rt.with_store(|s| s.export_json_snapshot()).unwrap();
    let mut disk = Vec::new();
    for suffix in ["", "-wal"] {
        if let Ok(bytes) = std::fs::read(format!("{}{suffix}", h.db.display())) {
            disk.extend(bytes);
        }
    }
    let disk = String::from_utf8_lossy(&disk);
    for secret in secrets {
        assert!(
            !snapshot.contains(secret),
            "token in SQLite snapshot or activity"
        );
        assert!(!disk.contains(secret), "token in SQLite file");
        for text in texts {
            assert!(!text.contains(secret), "token in visible text: {text}");
        }
    }
}

#[test]
fn invalid_callbacks_get_400_and_sign_in_keeps_waiting() {
    let h = harness();
    let status = sign_in(&h, true).unwrap();
    assert_eq!(status.state, RemoteConnectionState::Connected);
}

#[test]
fn sign_in_pull_and_import_keep_tokens_in_the_vault() {
    let h = harness();
    let status = sign_in(&h, false).unwrap();
    assert_eq!(status.state, RemoteConnectionState::Connected);
    assert_eq!(status.account_label.as_deref(), Some("Mock Workspace"));
    let seq = h.rt.reserve_connector_run().unwrap();
    let pulled = h.rt.pull_remote_tasks(seq, "linear").unwrap();
    assert_eq!(pulled.drafts.len(), 1, "completed issue skipped");
    let d = &pulled.drafts[0];
    let item = ExternalImportItem {
        connector_id: d.connector_id.clone(),
        source_kind: d.source_kind.clone(),
        source_label: d.source_label.clone(),
        external_id: d.external_id.clone(),
        external_url: d.external_url.clone(),
        text_md: d.text_md.clone(),
        target_day: DayKey::Mon,
        target_backlog: false,
        minutes: None,
        due_date: None,
        goal_id: None,
        force_revive: false,
    };
    h.rt.import_external_items(
        &current_week_start(),
        "Import from Linear",
        "connector:linear",
        &[item],
    )
    .unwrap();
    assert_no_token_outside_vault(&h, &[format!("{status:?}"), format!("{pulled:?}")]);
    // A dead grant: the access token expired and the refresh token was revoked.
    {
        let mut s = h.mock.state.lock().unwrap();
        s.access.clear();
        s.refresh.clear();
    }
    let seq = h.rt.reserve_connector_run().unwrap();
    let err =
        h.rt.pull_remote_tasks(seq, "linear")
            .unwrap_err()
            .to_string();
    assert!(err.contains("Sign in to Linear again"), "{err}");
    let statuses = h.rt.remote_connector_statuses().unwrap();
    assert_eq!(statuses[0].state, RemoteConnectionState::NeedsReconnect);
    assert!(!err.contains("token-SECRET") && !format!("{statuses:?}").contains("token-SECRET"));
    assert!(
        !h.vault.values().join("").contains("token-SECRET"),
        "dead tokens cleared"
    );
}

#[test]
fn a_401_refreshes_once_and_saves_the_rotated_pair() {
    let h = harness();
    sign_in(&h, false).unwrap();
    let old_refresh = h.mock.state.lock().unwrap().refresh.clone();
    // The server forgets the access token, as after expiry.
    {
        let mut s = h.mock.state.lock().unwrap();
        s.access = "rotated-away".into();
    }
    let seq = h.rt.reserve_connector_run().unwrap();
    let pulled = h.rt.pull_remote_tasks(seq, "linear").unwrap();
    assert_eq!(pulled.drafts.len(), 1);
    let saved = h.vault.values().join("\n");
    let new_refresh = h.mock.state.lock().unwrap().refresh.clone();
    assert!(saved.contains(&new_refresh));
    assert!(!saved.contains(&old_refresh), "old refresh token replaced");
    assert_no_token_outside_vault(&h, &[format!("{pulled:?}")]);
}

#[test]
fn imports_stay_linked_across_disconnect_and_reconnect() {
    let h = harness();
    sign_in(&h, false).unwrap();
    let seq = h.rt.reserve_connector_run().unwrap();
    let first = h.rt.pull_remote_tasks(seq, "linear").unwrap();
    let d = &first.drafts[0];
    let item = ExternalImportItem {
        connector_id: d.connector_id.clone(),
        source_kind: d.source_kind.clone(),
        source_label: d.source_label.clone(),
        external_id: d.external_id.clone(),
        external_url: d.external_url.clone(),
        text_md: d.text_md.clone(),
        target_day: DayKey::Tue,
        target_backlog: false,
        minutes: None,
        due_date: None,
        goal_id: None,
        force_revive: false,
    };
    h.rt.import_external_items(
        &current_week_start(),
        "Import from Linear",
        "connector:linear",
        &[item],
    )
    .unwrap();
    let revoked_token = h.mock.state.lock().unwrap().refresh.clone();
    let result = h.rt.disconnect_remote("linear").unwrap();
    assert_eq!(result.status.state, RemoteConnectionState::NotConnected);
    assert_eq!(result.revoke, crate::RemoteRevokeOutcome::Revoked);
    assert!(
        h.mock
            .state
            .lock()
            .unwrap()
            .revoked
            .contains(&revoked_token)
    );
    assert!(h.vault.values().is_empty(), "Keychain item deleted");
    // Reconnect with an API key: a different credential, same connector.
    h.mock.state.lock().unwrap().api_key = "lin_api_test_key_0123456789".into();
    let seq = h.rt.reserve_connector_run().unwrap();
    let status =
        h.rt.connect_remote_api_key(seq, "linear", "lin_api_test_key_0123456789")
            .unwrap();
    assert!(status.uses_api_key);
    let seq = h.rt.reserve_connector_run().unwrap();
    let again = h.rt.pull_remote_tasks(seq, "linear").unwrap();
    assert_eq!(again.connector_id, first.connector_id);
    assert_eq!(again.drafts[0].external_id, d.external_id);
    assert_eq!(again.drafts[0].status, ExternalLinkState::Active);
}
