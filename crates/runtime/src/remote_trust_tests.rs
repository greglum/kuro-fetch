//! Trust-boundary checks for hosted sign-in: untrusted or mismatched discovery metadata is
//! refused before anything is registered or stored, a grant that arrives after Disconnect is
//! revoked and dropped, and a failed revocation is reported rather than hidden.

use serde_json::{Value, json};

use super::{harness, sign_in};
use crate::{RemoteConnectionState, RemoteRevokeOutcome, RuntimeError};

#[test]
fn discovery_refuses_untrusted_or_mismatched_metadata() {
    let evil = "https://evil.example";
    type Patch = fn(&str, &str) -> (Option<String>, Value, Value);
    let cases: [(&str, Patch); 7] = [
        ("metadata URL off the allowlist", |_, evil| {
            let url = format!("{evil}/.well-known/oauth-protected-resource/mcp");
            (Some(url), Value::Null, Value::Null)
        }),
        ("issuer off the allowlist", |_, evil| {
            let prm = json!({ "authorization_servers": [evil] });
            (None, prm, Value::Null)
        }),
        ("token endpoint off the allowlist", |_, evil| {
            let meta = json!({ "token_endpoint": format!("{evil}/token") });
            (None, Value::Null, meta)
        }),
        ("revocation endpoint off the allowlist", |_, evil| {
            let meta = json!({ "revocation_endpoint": format!("{evil}/revoke") });
            (None, Value::Null, meta)
        }),
        ("resource missing", |_, _| {
            (None, json!({ "resource": null }), Value::Null)
        }),
        ("resource for another endpoint", |base, _| {
            (
                None,
                json!({ "resource": format!("{base}/mcp/") }),
                Value::Null,
            )
        }),
        (
            "issuer differs from the one the resource named",
            |base, _| {
                (
                    None,
                    Value::Null,
                    json!({ "issuer": format!("{base}/other") }),
                )
            },
        ),
    ];
    for (name, patch) in cases {
        let h = harness();
        let (challenge, prm, meta) = patch(&h.mock.base(), evil);
        {
            let mut s = h.mock.state.lock().unwrap();
            s.challenge_metadata = challenge;
            s.prm_patch = prm;
            s.as_patch = meta;
        }
        let seq = h.rt.reserve_connector_run().unwrap();
        let err = h.rt.begin_remote_sign_in(seq, "linear").unwrap_err();
        assert!(matches!(err, RuntimeError::Provider(_)), "{name}: {err}");
        assert!(!err.to_string().contains("evil"), "{name}: echoed a URL");
        assert_eq!(h.mock.state.lock().unwrap().registrations, 0, "{name}");
        assert!(h.vault.values().is_empty(), "{name}: stored something");
    }
}

#[test]
fn a_grant_arriving_after_disconnect_is_revoked_and_not_stored() {
    let h = harness();
    let rt = std::sync::Arc::clone(&h.rt);
    // Disconnect lands while the code is being exchanged for tokens.
    h.mock.state.lock().unwrap().on_token = Some(Box::new(move || {
        rt.disconnect_remote("linear").unwrap();
    }));
    let err = sign_in(&h, false).unwrap_err();
    assert!(matches!(err, RuntimeError::Cancelled), "{err}");
    let late_refresh = h.mock.state.lock().unwrap().refresh.clone();
    assert!(!late_refresh.is_empty());
    assert!(
        h.mock.state.lock().unwrap().revoked.contains(&late_refresh),
        "late grant revoked"
    );
    assert!(h.vault.values().is_empty(), "late grant not stored");
    let statuses = h.rt.remote_connector_statuses().unwrap();
    assert_eq!(statuses[0].state, RemoteConnectionState::NotConnected);
}

#[test]
fn a_failed_revocation_is_reported_and_the_mac_copy_still_removed() {
    let h = harness();
    sign_in(&h, false).unwrap();
    h.mock.state.lock().unwrap().revoke_status = Some("503 Service Unavailable");
    let result = h.rt.disconnect_remote("linear").unwrap();
    assert_eq!(result.revoke, RemoteRevokeOutcome::Failed);
    assert_eq!(result.status.state, RemoteConnectionState::NotConnected);
    assert!(h.vault.values().is_empty(), "removed from this Mac");
}
