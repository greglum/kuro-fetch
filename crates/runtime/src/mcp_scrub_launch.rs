//! Launch-secret extraction from configured MCP arguments and environment variables.

use std::collections::BTreeMap;
use std::path::Path;

use super::identity_mask::{has_auth_scheme_with_value, has_header_with_value};
use super::reply::{
    flag_next_secret, has_literal_quoting, header_marker_next, is_secret_like_token,
    pending_header_marker, scrub_known_tokens,
};
use super::shell::{classify_shell_gap, is_redirect_fd, shell_unquote, shell_word_spans};
use super::url::{
    header_kv_secrets, header_url_values, is_bare_padded_b64, is_identity_bare_query,
    is_identity_query_param, is_random_b64_token, looks_random_token,
};
use super::{
    NextSecret, SECRET_FLAGS, is_high_entropy, is_padded_b64, is_path_like_name, is_pending_flag,
    is_secret_bare_query, is_secret_name, is_secret_query_param, is_secret_value,
    is_standalone_padded_b64, percent_decode_once, strip_home, strip_outer_quotes, unquote,
};

const NON_SECRET_ENV_KEYS: &str =
    "PATH HOME TMPDIR LANG LC_ALL TZ NODE_ENV RUST_LOG LOG_LEVEL NO_COLOR DEBUG";

fn is_auth_word(s: &str) -> bool {
    s.eq_ignore_ascii_case("bearer") || s.eq_ignore_ascii_case("basic")
}

fn is_arg_token_secret(raw: &str) -> bool {
    !raw.starts_with(['/', '~']) && is_secret_like_token(raw)
}

fn push_secret(out: &mut Vec<String>, raw: &str) {
    let s = raw.trim();
    if !s.is_empty() {
        out.push(s.to_string());
    }
}

fn push_token_secret(out: &mut Vec<String>, raw: &str) {
    let raw = raw.trim();
    if raw.is_empty() {
        return;
    }
    push_secret(out, raw);
    let inner = raw.trim_start_matches('-');
    let b64_padded = is_padded_b64(inner);
    let unpadded = inner.trim_end_matches('=');
    if inner != raw && ((inner.len() >= 4 && is_secret_like_token(inner)) || b64_padded) {
        push_secret(out, inner);
    }
    if unpadded != inner && ((unpadded.len() >= 4 && is_secret_like_token(unpadded)) || b64_padded)
    {
        push_secret(out, unpadded);
    }
}

pub(super) fn direct_flag_or_header(raw: &str, quoted: bool) -> Option<(&str, &str)> {
    if !quoted && header_marker_next(raw, false, NextSecret::None).is_some() {
        return None;
    }
    if let Some(rest) = raw.strip_prefix("-H")
        && !rest.is_empty()
    {
        return Some(("-H", rest));
    }
    let at = raw.find(['=', ':'])?;
    if raw.find("://").is_some_and(|sp| at >= sp) {
        return None;
    }
    let (name, val) = (&raw[..at], &raw[at + 1..]);
    if name.is_empty()
        || val.is_empty()
        || name.starts_with(['/', '~'])
        || name.contains(char::is_whitespace)
        || name.contains(['\'', '"'])
        || is_secret_like_token(name)
    {
        return None;
    }
    let is_direct = (name.starts_with('-') && SECRET_FLAGS.contains(&name))
        || (is_secret_name(name) && !is_path_like_name(name));
    is_direct.then_some((&raw[..=at], val))
}

fn push_direct_secret(out: &mut Vec<String>, prefix: &str, val: &str) {
    let raw_val = unquote(val);
    let shell_val = shell_unquote(val);
    let (first, second) = if prefix == "-H" {
        (shell_val.as_str(), raw_val)
    } else {
        (raw_val, shell_val.as_str())
    };
    push_secret_value(out, first);
    if second != first {
        push_secret_value(out, second);
    }
}

fn push_url_part(out: &mut Vec<String>, raw: &str, form_plus: bool) {
    let mut forms = vec![raw.to_string()];
    if form_plus && raw.contains('+') {
        forms.push(raw.replace('+', " "));
    }
    for base in forms {
        let mut cur = base;
        for _ in 0..4 {
            push_token_secret(out, &cur);
            let next = percent_decode_once(&cur);
            if next == cur {
                break;
            }
            cur = next;
        }
        push_token_secret(out, &cur);
    }
}

fn scan_url_units(out: &mut Vec<String>, units: &str, confirmed_only: bool) {
    let q = if confirmed_only {
        is_identity_query_param
    } else {
        is_secret_query_param
    };
    let b = if confirmed_only {
        is_identity_bare_query
    } else {
        is_secret_bare_query
    };
    for pair in units.split(['&', ';']) {
        if is_bare_padded_b64(pair) || (!pair.contains('=') && b(pair)) {
            push_url_part(out, pair, true);
        } else if let Some((k, v)) = pair.split_once('=')
            && q(k, v)
        {
            push_url_part(out, v, true);
        }
    }
}

fn push_url_secrets(out: &mut Vec<String>, raw: &str, confirmed_only: bool) {
    let Some((_, rest)) = raw.split_once("://") else {
        return;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if let Some((userinfo, _)) = authority.rsplit_once('@') {
        let secret = userinfo.split_once(':').map_or(userinfo, |(_, s)| s);
        push_url_part(out, secret, false);
    }
    let (before_frag, frag_opt) = rest
        .split_once('#')
        .map_or((rest, None), |(b, f)| (b, Some(f)));
    if let Some((_, query)) = before_frag.split_once('?') {
        scan_url_units(out, query, confirmed_only);
    }
    if let Some(frag) = frag_opt {
        for part in frag.split('?') {
            scan_url_units(out, part, confirmed_only);
        }
    }
}

fn push_secret_value(out: &mut Vec<String>, raw: &str) {
    let raw = unquote(raw.trim());
    let hdr = raw
        .split_once(':')
        .filter(|(k, _)| raw.find("://").is_none_or(|sp| k.len() < sp) && !is_path_like_name(k));
    let inner = match hdr {
        Some((k, v))
            if is_secret_name(k)
                || v.trim_start()
                    .split_once(char::is_whitespace)
                    .is_some_and(|(s, _)| is_auth_word(s)) =>
        {
            unquote(v.trim())
        }
        _ => raw,
    };
    for src in hdr
        .map(|(_, v)| v.trim())
        .into_iter()
        .chain(std::iter::once(inner))
    {
        for sec in header_kv_secrets(src) {
            push_token_secret(out, sec);
            let unq = shell_unquote(sec);
            if unq != sec {
                push_token_secret(out, &unq);
            }
        }
        for u in header_url_values(src) {
            push_url_secrets(out, u, false);
        }
    }
    let cred = inner
        .split_once(char::is_whitespace)
        .filter(|(s, _)| is_auth_word(s))
        .map(|(_, rest)| unquote(rest.trim()));
    push_token_secret(out, cred.unwrap_or(inner));
    if inner != raw {
        push_token_secret(out, raw);
    }
    if let Some((eq_k, eq_v)) = inner.split_once('=')
        && !eq_k.contains("://")
    {
        let (k_unq, v_unq) = (unquote(eq_k), unquote(eq_v));
        if is_arg_token_secret(k_unq) {
            push_token_secret(out, k_unq);
        }
        if eq_v
            .split_once("://")
            .is_some_and(|(s, _)| !s.contains(['=', ' ', '/']))
        {
            push_secret(out, eq_v);
        } else if !v_unq.starts_with(['/', '~'])
            && (is_secret_like_token(v_unq) || is_padded_b64(v_unq))
        {
            push_token_secret(out, v_unq);
        }
    }
    if inner.contains("://") {
        push_url_secrets(out, inner, false);
    }
}

fn push_pending_secret(out: &mut Vec<String>, raw: &str, value: &str) {
    push_secret_value(out, value);
    if let Some((prefix, val)) = direct_flag_or_header(value, has_literal_quoting(raw)) {
        push_direct_secret(out, prefix, val);
    }
    if !value.is_empty() && raw != value {
        push_token_secret(out, raw);
    }
}

fn collect_arg_word(
    raw: &str,
    bare: &str,
    spaced: bool,
    confirmed_only: bool,
    next: &mut NextSecret,
    out: &mut Vec<String>,
) {
    if bare.is_empty() {
        *next = NextSecret::None;
        return;
    }
    if *next == NextSecret::AuthHeader && is_auth_word(bare) {
        *next = NextSecret::Value;
        return;
    }
    if *next != NextSecret::None {
        let prev = *next;
        *next = NextSecret::None;
        if let Some(kind) = pending_header_marker(raw, bare, bare, spaced, prev) {
            *next = kind;
            return;
        }
        if !is_pending_flag(raw, bare) {
            push_pending_secret(out, raw, bare);
            return;
        }
    }
    let quoted = has_literal_quoting(raw);
    if !quoted && let Some(kind) = header_marker_next(bare, spaced, *next) {
        *next = kind;
        return;
    }
    if let Some((prefix, val)) =
        direct_flag_or_header(bare, quoted).or_else(|| direct_flag_or_header(raw, quoted))
    {
        push_direct_secret(out, prefix, val);
        return;
    }
    if !bare.contains(char::is_whitespace)
        && let Some(kind) = flag_next_secret(bare)
    {
        *next = kind;
        return;
    }
    if spaced
        && !bare.starts_with('-')
        && !is_secret_like_token(bare)
        && bare
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_".contains(c))
        && is_secret_name(bare)
        && !is_path_like_name(bare)
    {
        *next = if bare.eq_ignore_ascii_case("header") || bare.eq_ignore_ascii_case("auth") {
            NextSecret::HeaderArg
        } else {
            NextSecret::Value
        };
        return;
    }
    if let Some((prefix, _)) = bare.split_once("://") {
        if let Some((name, _)) = prefix.split_once(['=', ':']) {
            let name = unquote(name);
            if is_arg_token_secret(name) {
                push_token_secret(out, name);
            }
        }
        push_url_secrets(out, bare, confirmed_only);
        return;
    }
    let stripped = strip_outer_quotes(bare);
    if !stripped.starts_with(['/', '~']) && is_standalone_padded_b64(stripped) {
        push_token_secret(out, stripped);
        return;
    }
    if let Some(at) = bare.find(['=', ':']) {
        let (name, value) = (unquote(&bare[..at]), unquote(&bare[at + 1..]));
        let name_tok = is_arg_token_secret(name);
        if name_tok
            && stripped
                .strip_prefix(name)
                .and_then(|r| r.strip_prefix('='))
                .is_some_and(|pad| pad.bytes().all(|b| b == b'='))
        {
            push_token_secret(out, stripped);
            return;
        }
        let named = !name_tok
            && !name.starts_with(['/', '~'])
            && is_secret_name(name)
            && !is_path_like_name(name);
        let path_val = value.starts_with(['/', '~'])
            || (is_path_like_name(name)
                && !is_secret_value(value)
                && scrub_known_tokens(value) == value);
        let val_sec = !value.is_empty()
            && !path_val
            && (is_secret_like_token(value) || is_standalone_padded_b64(value));
        if name_tok {
            push_token_secret(out, name);
        }
        if named || val_sec {
            push_secret_value(out, value);
        }
        return;
    }
    if is_arg_token_secret(bare) || is_secret_value(bare) {
        push_token_secret(out, bare);
    }
}

fn has_explicit_header_or_scheme(raw: &str) -> bool {
    let raw = unquote(raw.trim());
    has_auth_scheme_with_value(raw)
        || has_header_with_value(raw)
        || !header_kv_secrets(raw).is_empty()
}

/// Secrets extracted from launch args and env that the server could echo back.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn launch_secrets(args: &[String], env: &BTreeMap<String, String>) -> Vec<String> {
    extract_secrets(args, env, true)
}

/// Confirmed secrets extracted from launch args and env for `command_display` scrubbing.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn display_secrets(
    args: &[String],
    env: &BTreeMap<String, String>,
    home: &Path,
) -> Vec<String> {
    let mut secrets = extract_secrets(args, env, false);
    let aliases: Vec<String> = secrets
        .iter()
        .flat_map(|s| {
            let st = strip_home(s, home);
            let a = (st != *s && st.len() >= 4).then_some(st);
            let b = s
                .strip_prefix("~/")
                .filter(|r| !r.is_empty())
                .map(|r| home.join(r).to_string_lossy().into_owned());
            a.into_iter().chain(b)
        })
        .collect();
    secrets.extend(aliases);
    secrets.sort_by_key(|s| std::cmp::Reverse(s.len()));
    secrets.dedup();
    secrets
}

fn extract_secrets(
    args: &[String],
    env: &BTreeMap<String, String>,
    include_generic_env: bool,
) -> Vec<String> {
    let mut secrets = Vec::new();
    for (k, v) in env {
        let confirmed = (is_secret_name(k) && !is_path_like_name(k))
            || has_explicit_header_or_scheme(v)
            || is_secret_value(v)
            || scrub_known_tokens(v) != *v
            || is_standalone_padded_b64(v.trim())
            || (!is_path_like_name(k)
                && !v.starts_with(['/', '~'])
                && !v.contains("://")
                && ((is_high_entropy(v) && looks_random_token(v.trim()))
                    || is_random_b64_token(v.trim())));
        let generic = include_generic_env
            && (is_secret_name(k)
                || is_high_entropy(v)
                || (v.len() >= 4 && !NON_SECRET_ENV_KEYS.split(' ').any(|x| x == k)));
        if !v.is_empty() && (confirmed || generic) {
            push_secret_value(&mut secrets, v);
            push_token_secret(&mut secrets, v);
        }
        if v.contains("://") {
            push_url_secrets(&mut secrets, v, !include_generic_env);
        }
    }
    let mut secret_next = NextSecret::None;
    let c = !include_generic_env;
    for raw in args {
        let raw_trim = raw.trim();
        let mut src = raw_trim;
        let mut spans = shell_word_spans(src);
        if spans.len() == 1 {
            let single = unquote(raw_trim);
            if single.contains(char::is_whitespace) {
                src = single;
                spans = shell_word_spans(src);
            }
        }
        let spaced = spans.len() > 1;
        let trimmed = if spaced { src } else { unquote(src) };
        let unescaped = shell_unquote(src);
        if secret_next == NextSecret::AuthHeader
            && (is_auth_word(trimmed) || is_auth_word(&unescaped))
        {
            secret_next = NextSecret::Value;
            continue;
        }
        if secret_next != NextSecret::None {
            let prev = secret_next;
            secret_next = NextSecret::None;
            if !spaced
                && let Some(kind) =
                    pending_header_marker(raw_trim, trimmed, &unescaped, false, prev)
            {
                secret_next = kind;
                continue;
            }
            if !is_pending_flag(raw_trim, &unescaped) {
                push_pending_secret(&mut secrets, raw_trim, trimmed);
                if unescaped != trimmed {
                    push_secret_value(&mut secrets, &unescaped);
                }
                continue;
            }
        }
        let (src_q, trim_q) = (has_literal_quoting(src), has_literal_quoting(raw_trim));
        if let Some((prefix, val)) = direct_flag_or_header(src, src_q).or_else(|| {
            (!spaced)
                .then(|| direct_flag_or_header(trimmed, trim_q))
                .flatten()
        }) {
            push_direct_secret(&mut secrets, prefix, val);
            let meta = src.bytes().any(|b| b";|&<>()\n\r\\'\"`".contains(&b));
            let head = src.split_whitespace().next().unwrap_or("");
            let hdr = header_marker_next(head, false, NextSecret::None).is_some();
            if !spaced || (!meta && (src.starts_with('-') || hdr)) {
                continue;
            }
        }
        if spaced {
            let mut inner_next = NextSecret::None;
            let mut prev_end = 0;
            for (s, e) in spans {
                let (resets_cmd, is_redirect) = classify_shell_gap(&src[prev_end..s]);
                if resets_cmd {
                    inner_next = NextSecret::None;
                }
                if !is_redirect && !is_redirect_fd(src, s, e) {
                    let raw_word = &src[s..e];
                    let word = shell_unquote(raw_word);
                    collect_arg_word(raw_word, &word, true, c, &mut inner_next, &mut secrets);
                }
                prev_end = e;
            }
        } else {
            let prev_next = secret_next;
            collect_arg_word(raw_trim, trimmed, false, c, &mut secret_next, &mut secrets);
            if unescaped != trimmed {
                let mut alt_next = prev_next;
                collect_arg_word(raw_trim, &unescaped, false, c, &mut alt_next, &mut secrets);
                if secret_next == NextSecret::None || alt_next == NextSecret::AuthHeader {
                    secret_next = alt_next;
                }
            }
        }
    }
    secrets.sort_by_key(|s| std::cmp::Reverse(s.len()));
    secrets.dedup();
    secrets
}
