//! Secret redaction for discovery output, the launch identity, server errors, and pulled text.

use std::path::Path;

#[path = "mcp_scrub_identity.rs"]
mod identity;
#[path = "mcp_scrub_identity_mask.rs"]
mod identity_mask;
#[path = "mcp_scrub_launch.rs"]
mod launch;
#[path = "mcp_scrub_reply.rs"]
mod reply;
#[path = "mcp_scrub_shell.rs"]
mod shell;
#[path = "mcp_scrub_url.rs"]
mod url;

pub(super) use identity::{identity_args, identity_env};
pub(super) use launch::display_secrets;
pub(crate) use launch::launch_secrets;
pub(super) use reply::scrub_display_text;
pub(crate) use reply::{contains_launch_secret, scrub_reply_text, server_message};
pub(crate) use url::percent_decode_once;
pub(super) use url::{is_secret_bare_query, is_secret_query_param};
pub(crate) use url::{
    sanitize_reply_url, scrub_urls, scrub_urls_with_secrets, url_contains_launch_secret,
};

const REDACTED: &str = "<redacted>";
const REDACTED_URL: &str = "<redacted-url>";
const SECRET_FLAGS: [&str; 10] = [
    "--token",
    "--api-key",
    "--key",
    "--secret",
    "--password",
    "--auth",
    "-k",
    "-t",
    "-H",
    "--header",
];
const SECRET_NAMES: [&str; 11] = [
    "token", "key", "secret", "password", "passwd", "auth", "cred", "cookie", "bearer", "header",
    "pat",
];
const EXACT_SECRET_WORDS: [&str; 4] = ["pin", "pass", "jwt", "otp"];
const SECRET_PREFIXES: [&str; 9] = [
    "ghp_",
    "gho_",
    "github_pat_",
    "glpat-",
    "xoxb-",
    "xoxp-",
    "sk-",
    "AIza",
    "AKIA",
];
const URL_SCHEMES: [&str; 3] = ["http://", "https://", "obsidian://"];
const PATH_LIKE_WORDS: [&str; 4] = ["file", "path", "dir", "socket"];
const ENDPOINT_WORDS: [&str; 4] = ["url", "uri", "endpoint", "host"];

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum NextSecret {
    None,
    HeaderArg,
    AuthHeader,
    Value,
}

fn matches_credential(word: &str, include_auth: bool) -> bool {
    SECRET_NAMES.iter().any(|secret| {
        (include_auth || *secret != "auth")
            && (word == *secret || (secret.len() > 3 && word.contains(secret)))
    }) || EXACT_SECRET_WORDS.contains(&word)
        || word.ends_with("apikey")
}

fn is_path_like_name(name: &str) -> bool {
    if name.contains('/') || name.starts_with('~') {
        return true;
    }
    let lower = name.to_ascii_lowercase();
    let mut words = lower.split(|c: char| !c.is_ascii_alphanumeric());
    words.clone().any(|w| PATH_LIKE_WORDS.contains(&w))
        || (words.clone().any(|w| ENDPOINT_WORDS.contains(&w))
            && !words.any(|w| matches_credential(w, false)))
}

fn unquote(raw: &str) -> &str {
    raw.trim_matches(['"', '\'', '`'])
}

pub(super) fn strip_outer_quotes(s: &str) -> &str {
    ['"', '\'', '`']
        .into_iter()
        .find_map(|q| s.strip_prefix(q)?.strip_suffix(q))
        .unwrap_or(s)
}

fn is_secret_value(value: &str) -> bool {
    let value = value.trim_start_matches(['"', '\'']);
    SECRET_PREFIXES.iter().any(|p| value.starts_with(p))
        || (value.starts_with("eyJ") && value.matches('.').count() >= 2)
}

/// Names are split into words so `GITHUB_PAT` and `PIN` are secret while `PATH` and `PING` are not.
pub(crate) fn is_secret_name(name: &str) -> bool {
    name.to_ascii_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|word| matches_credential(word, true))
}

fn has_digit_and_letter(raw: &str) -> bool {
    raw.bytes().any(|b| b.is_ascii_digit()) && raw.bytes().any(|b| b.is_ascii_alphabetic())
}

/// Long mixed runs read as keys rather than names.
fn is_high_entropy(token: &str) -> bool {
    (token.len() >= 16
        && token.bytes().any(|b| b.is_ascii_uppercase())
        && token.bytes().any(|b| b.is_ascii_digit()))
        || token
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|run| run.len() >= 20 && has_digit_and_letter(run))
}

fn is_b64_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'-' | b'_')
}

/// True for RFC 4648 standard or URL-safe Base64 strings ending with 1 or 2 `=` pad bytes
/// (including short 4-char credentials such as `YQ==` and `YWI=`).
pub(super) fn is_padded_b64(raw: &str) -> bool {
    let unpadded = raw.trim_end_matches('=');
    let pad = raw.len() - unpadded.len();
    ((pad == 2 && unpadded.len() >= 2) || (pad == 1 && unpadded.len() >= 3))
        && unpadded.bytes().all(is_b64_byte)
}

/// True for unlabeled standalone padded Base64 tokens (canonical `len % 4 == 0` with `==`,
/// canonical `len >= 8` with `=`, 4-char `pad == 1` with uppercase/digit/`+`/`/`, or high-entropy
/// padded tokens), while rejecting empty CLI assignments such as `dir=` or `mode=`.
pub(super) fn is_standalone_padded_b64(raw: &str) -> bool {
    if raw.starts_with(['/', '~']) || !is_padded_b64(raw) {
        return false;
    }
    let unpadded = raw.trim_end_matches('=');
    let pad = raw.len() - unpadded.len();
    let canonical = raw.len().is_multiple_of(4)
        && !raw.starts_with('-')
        && (pad == 2
            || raw.len() >= 8
            || unpadded
                .bytes()
                .any(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || matches!(b, b'+' | b'/')));
    canonical || reply::is_secret_like_token(unpadded)
}

fn max_ascii_alpha_run(raw: &str) -> usize {
    let (mut best, mut run) = (0_usize, 0_usize);
    for b in raw.bytes() {
        if b.is_ascii_alphabetic() {
            run += 1;
            best = best.max(run);
        } else {
            run = 0;
        }
    }
    best
}

/// True for padded Base64 query values (4+ chars, excluding lowercase-only `foo=`) or
/// unpadded 20+ char Base64 values (high alternation or long unbroken uniform-case runs).
pub(super) fn is_opaque_b64_query(raw: &str) -> bool {
    if is_padded_b64(raw) {
        return raw.len() >= 8
            || raw.ends_with("==")
            || raw
                .trim_end_matches('=')
                .bytes()
                .any(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || matches!(b, b'+' | b'/'));
    }
    if raw.len() < 20 || !raw.bytes().all(is_b64_byte) {
        return false;
    }
    let has_upper = raw.bytes().any(|b| b.is_ascii_uppercase());
    let has_lower = raw.bytes().any(|b| b.is_ascii_lowercase());
    if has_upper
        && !has_lower
        && (raw
            .bytes()
            .all(|b| b.is_ascii_uppercase() || matches!(b, b'+' | b'/'))
            || max_ascii_alpha_run(raw) >= 16)
    {
        return true;
    }
    if raw.len() >= 22
        && has_lower
        && !has_upper
        && (raw.bytes().all(|b| b.is_ascii_lowercase() || b == b'+')
            || max_ascii_alpha_run(raw) >= 18)
    {
        return true;
    }
    let mut transitions = 0_usize;
    let mut prev_upper: Option<bool> = None;
    for b in raw.bytes() {
        if b.is_ascii_alphabetic() {
            let upper = b.is_ascii_uppercase();
            if prev_upper.is_some_and(|p| p != upper) {
                transitions += 1;
            }
            prev_upper = Some(upper);
        }
    }
    transitions >= 6
}

pub(super) fn is_non_ws_ctrl(c: char) -> bool {
    c.is_control() && !c.is_whitespace()
}

pub(super) fn replace_secret_ignoring_ctrl(text: &str, secret: &str) -> String {
    if secret.is_empty() || !text.chars().any(is_non_ws_ctrl) {
        return text.replace(secret, REDACTED);
    }
    let target: String = secret.chars().filter(|&c| !is_non_ws_ctrl(c)).collect();
    if target.is_empty() {
        return text.to_string();
    }
    let mut clean = String::with_capacity(text.len());
    let mut map = Vec::with_capacity(text.len());
    for (orig_idx, ch) in text.char_indices() {
        if !is_non_ws_ctrl(ch) {
            map.extend(std::iter::repeat_n(orig_idx, ch.len_utf8()));
            clean.push(ch);
        }
    }
    let mut out = String::new();
    let mut byte_pos = 0;
    for (m_start, m_str) in clean.match_indices(&target) {
        let orig_start = map[m_start];
        let last_len = m_str.chars().next_back().map_or(0, char::len_utf8);
        let orig_end = map[m_start + m_str.len() - last_len] + last_len;
        out.push_str(&text[byte_pos..orig_start]);
        out.push_str(REDACTED);
        byte_pos = orig_end;
    }
    if byte_pos == 0 {
        return text.to_string();
    }
    out.push_str(&text[byte_pos..]);
    out
}

pub(super) fn strip_home(arg: &str, home: &Path) -> String {
    let home = home.to_string_lossy();
    match arg.strip_prefix(home.trim_end_matches('/')) {
        Some(rest) if !home.is_empty() && (rest.is_empty() || rest.starts_with('/')) => {
            format!("~{rest}")
        }
        _ => arg.to_string(),
    }
}

/// A spaced argument is shown only when it reads as a filesystem path, not a command line.
fn is_plain_path(arg: &str) -> bool {
    arg.starts_with(['/', '~'])
        && !arg
            .chars()
            .any(|c| c.is_control() || r#"\'"`;|&<>()$"#.contains(c))
        && reply::scrub_known_tokens(arg) == arg
        && arg.split_whitespace().skip(1).all(|word| {
            !word.starts_with('-')
                && !word.contains('=')
                && !word.contains("://")
                && !reply::is_secret_like_token(word)
                && !is_secret_name(word)
        })
}

fn is_safe_rel_path(arg: &str) -> bool {
    let base = arg.strip_suffix(':').unwrap_or(arg);
    base.contains('/')
        && !base.contains("://")
        && base.len() <= 48
        && !is_secret_value(base)
        && !reply::is_secret_like_token(base)
        && reply::scrub_known_tokens(base) == base
        && base
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "._/-@".contains(c))
}

fn is_benign_spaced_arg(raw_trimmed: &str, arg: &str) -> bool {
    arg.len() <= 96
        && !raw_trimmed
            .chars()
            .any(|c| c.is_control() || r#"\'"`;|&<>()$"#.contains(c))
        && arg
            .split_whitespace()
            .any(|w| w.contains('/') || w.starts_with('~'))
        && arg.split_whitespace().all(|w| {
            !w.contains('=')
                && !w.contains("://")
                && !is_auth_scheme(w)
                && reply::flag_next_secret(w).is_none()
                && reply::header_marker_next(w, true, NextSecret::None).is_none()
                && !(w.len() > 2 && w.starts_with("-H"))
                && is_displayable(w)
        })
}

/// An allowlist: short or long option names, paths, and package or subcommand identifiers.
fn is_displayable(arg: &str) -> bool {
    if is_secret_value(arg) {
        false
    } else if let Some(name) = arg.strip_prefix("--") {
        name.len() <= 32
            && !reply::is_secret_like_token(name)
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "-_".contains(c))
    } else if arg.starts_with('-') {
        // Longer single-dash tokens can carry an attached value such as `-pSECRET`.
        arg.len() == 2
    } else if arg.starts_with(['/', '~']) {
        is_plain_path(arg)
    } else if is_safe_rel_path(arg) {
        true
    } else {
        arg.len() <= 48
            && !reply::is_secret_like_token(arg)
            && !is_secret_name(arg)
            && arg
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "._/-@".contains(c))
    }
}

fn redact_assignment(name: &str) -> String {
    // The "name" of a base64 token or colon-bearing prefix is redacted as a whole.
    if reply::is_secret_like_token(name)
        || reply::has_literal_quoting(name)
        || name.contains(':')
        || name.len() > 48
    {
        REDACTED.into()
    } else {
        format!("{name}={REDACTED}")
    }
}

/// True only when a token following a secret flag is itself a standalone `--` option flag.
pub(super) fn is_pending_flag(raw: &str, unescaped: &str) -> bool {
    raw.starts_with("--")
        && !raw.contains(['=', ':'])
        && !unescaped.contains(['=', ':'])
        && !reply::is_secret_like_token(raw)
        && !reply::is_secret_like_token(unescaped)
        && (is_displayable(raw)
            || (!unescaped.contains(char::is_whitespace)
                && reply::flag_next_secret(unescaped).is_some()))
}

fn is_auth_scheme(word: &str) -> bool {
    word.eq_ignore_ascii_case("bearer") || word.eq_ignore_ascii_case("basic")
}

fn unescaped_marker(raw: &str, unescaped: &str) -> NextSecret {
    if unescaped.contains(char::is_whitespace) {
        return NextSecret::None;
    }
    (!reply::has_literal_quoting(raw))
        .then(|| reply::header_marker_next(unescaped, false, NextSecret::None))
        .flatten()
        .or_else(|| reply::flag_next_secret(unescaped))
        .unwrap_or(NextSecret::None)
}

/// Arguments as shown to the user. Every `name=value` keeps just its name.
fn strip_home_scrubbed(arg: &str, home: &Path, secrets: &[String]) -> String {
    let scrubbed = scrub_display_text(arg, secrets);
    strip_home(&scrubbed, home)
}

pub(super) fn safe_args(args: &[String], home: &Path, secrets: &[String]) -> Vec<String> {
    let mut out = Vec::with_capacity(args.len());
    let mut next = NextSecret::None;
    for raw in args {
        let trimmed = raw.trim();
        let arg = unquote(trimmed);
        let unescaped = shell::shell_unquote(trimmed);
        if next == NextSecret::AuthHeader && (is_auth_scheme(arg) || is_auth_scheme(&unescaped)) {
            next = NextSecret::Value;
            out.push(REDACTED.into());
            continue;
        }
        if next != NextSecret::None {
            let prev = next;
            next = NextSecret::None;
            if let Some(kind) = reply::pending_header_marker(trimmed, arg, &unescaped, false, prev)
            {
                next = kind;
                out.push(REDACTED.into());
                continue;
            }
            if !is_pending_flag(trimmed, &unescaped) {
                out.push(REDACTED.into());
                continue;
            }
        }
        // Checked first: a quoted command or header can carry a secret past every other rule.
        out.push(if arg.contains(char::is_whitespace) {
            if !unescaped.contains(char::is_whitespace) {
                next = unescaped_marker(trimmed, &unescaped);
                REDACTED.into()
            } else if is_plain_path(arg) {
                strip_home_scrubbed(arg, home, secrets)
            } else if is_benign_spaced_arg(trimmed, arg) {
                arg.split_whitespace()
                    .map(|w| strip_home_scrubbed(w, home, secrets))
                    .collect::<Vec<_>>()
                    .join(" ")
            } else {
                REDACTED.into()
            }
        } else if let Some(kind) = reply::flag_next_secret(arg) {
            next = kind;
            if is_displayable(arg) { arg } else { REDACTED }.to_string()
        } else if !reply::has_literal_quoting(trimmed)
            && let Some(kind) = reply::header_marker_next(arg, false, NextSecret::None)
        {
            next = kind;
            REDACTED.into()
        } else if arg.len() > 2 && arg.starts_with("-H") {
            REDACTED.into()
        } else if let Some((name, _)) = arg.split_once('=')
            && arg.find("://").is_none_or(|sp| name.len() < sp)
            && (name.contains(':') || (is_secret_name(name) && !is_path_like_name(name)))
        {
            redact_assignment(name)
        } else if let Some((scheme, rest)) = arg.split_once("://") {
            // URLs may hide credentials in userinfo, the path, or the query: keep the host.
            let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
            let host = authority.rsplit('@').next().unwrap_or("");
            let scheme = scheme.rsplit_once(['=', ':']).map_or(scheme, |(_, s)| s);
            format!("{scheme}://{host}")
        } else if is_standalone_padded_b64(arg) {
            REDACTED.into()
        } else if let Some((name, val)) = arg.split_once('=') {
            if is_path_like_name(name)
                && !reply::has_literal_quoting(trimmed)
                && !name.contains(':')
                && name.len() <= 48
                && !is_secret_value(name)
                && !reply::is_secret_like_token(name)
                && reply::scrub_known_tokens(name) == name
                && name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "._/-@~".contains(c))
                && !val.is_empty()
                && is_displayable(val)
            {
                format!("{name}={}", strip_home_scrubbed(val, home, secrets))
            } else {
                redact_assignment(name)
            }
        } else if is_displayable(arg) {
            strip_home_scrubbed(arg, home, secrets)
        } else {
            next = unescaped_marker(trimmed, &unescaped);
            REDACTED.into()
        });
    }
    out
}
