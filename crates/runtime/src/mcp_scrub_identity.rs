//! Connector-identity normalization for MCP launch arguments and environment variables.

use std::borrow::Cow;
use std::collections::BTreeMap;

use super::identity_mask::{
    advance_quote_at, find_closing_quote, has_active_shell_expansion, has_any_header_with_value,
    has_auth_scheme_with_value, has_header_with_value, mask_open_header, mask_open_quote_tail,
    mask_shell_segments, mask_value_with_enclosing_quote, mask_value_with_header_policy,
    peel_outer_quotes, quote_open_at, shell_unquote_from, word_has_active_shell_expansion,
};
use super::launch::direct_flag_or_header;
use super::reply::{
    flag_next_secret, has_literal_quoting, header_marker_next, is_secret_like_token,
    pending_header_marker, scrub_known_tokens,
};
use super::shell::{classify_shell_gap, is_redirect_fd, shell_unquote, shell_word_spans};
use super::url::{
    is_bare_padded_b64, is_identity_bare_query, is_identity_query_param, is_identity_token,
    is_unambiguous_secret_value,
};
use super::{
    NextSecret, REDACTED, is_path_like_name, is_pending_flag, is_secret_name, is_secret_value,
    is_standalone_padded_b64, unquote,
};

#[derive(Clone, Copy, PartialEq, Eq)]
struct IdState {
    next: NextSecret,
    preserve_header: bool,
}

impl IdState {
    const NONE: Self = Self {
        next: NextSecret::None,
        preserve_header: false,
    };

    fn plain(next: NextSecret) -> Self {
        Self {
            next,
            preserve_header: false,
        }
    }

    fn with_flag(word: &str, next: NextSecret) -> Self {
        Self {
            next,
            preserve_header: next == NextSecret::HeaderArg && header_policy(word).1,
        }
    }
}

fn is_auth(s: &str) -> bool {
    s.eq_ignore_ascii_case("bearer") || s.eq_ignore_ascii_case("basic")
}

/// Which follow-up secret state this word triggers (`None` if unrelated). `-k` and `-t` stay
/// ambiguous, while `-H` and `--header` enter `HeaderArg` and respect quoting checks.
fn introduces_secret(word: &str, spaced: bool) -> Option<NextSecret> {
    if word.starts_with('-') {
        return (!["-k", "-t"].contains(&word) && !word.contains(char::is_whitespace))
            .then(|| flag_next_secret(word))
            .flatten();
    }
    let plain = spaced
        && !is_secret_like_token(word)
        && word
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_".contains(c));
    if plain && is_secret_name(word) && !is_path_like_name(word) {
        let h = word.eq_ignore_ascii_case("header") || word.eq_ignore_ascii_case("auth");
        Some(if h {
            NextSecret::HeaderArg
        } else {
            NextSecret::Value
        })
    } else {
        (plain && is_auth(word)).then_some(NextSecret::Value)
    }
}

fn header_policy(prefix: &str) -> (bool, bool) {
    let k = prefix
        .trim_start_matches(['\'', '"', '`'])
        .trim_end_matches(['=', ':'])
        .to_ascii_lowercase();
    let h = k == "-h" || k == "--header" || (k.contains("header") && !k.contains("auth"));
    (
        h || k == "--auth" || k.contains("header") || k.ends_with("-auth"),
        h,
    )
}

fn masked_token_preserving_quotes(word: &str) -> String {
    let (open, inner, close) = peel_outer_quotes(word);
    format!(
        "{open}{}{close}",
        mask_shell_segments(inner, open.bytes().next())
    )
}

fn mask_quoted_direct(word: &str, bare_prefix: &str) -> String {
    let (open, inner, close) = peel_outer_quotes(word);
    if open.is_empty() && !bare_prefix.starts_with('-') && bare_prefix.ends_with(':') {
        return mask_value_with_header_policy(word, true, false);
    }
    let sep_at = if bare_prefix == "-H" {
        inner.find("-H").map(|i| i + 1).or_else(|| inner.find('H'))
    } else {
        bare_prefix
            .bytes()
            .last()
            .filter(|b| b"=:".contains(b))
            .and_then(|s| inner.find(s as char))
    };
    let (prefix, val) = sep_at.map_or((bare_prefix, ""), |at| (&inner[..=at], &inner[at + 1..]));
    let (is_hdr, pres_hdr) = header_policy(prefix);
    if open.is_empty()
        && let Some(q) = quote_open_at(prefix)
    {
        let masked = if is_hdr
            && let Some(end) = find_closing_quote(val, 0, q)
            && val[..end].trim().is_empty()
        {
            let rest = mask_value_with_header_policy(&val[end + 1..], true, pres_hdr);
            format!("{}{}{rest}", &val[..end], q as char)
        } else if is_hdr && let Some(m) = mask_open_header(val, Some(q), pres_hdr) {
            m
        } else {
            mask_open_quote_tail(val, q)
        };
        return format!("{prefix}{masked}");
    }
    let masked = mask_value_with_enclosing_quote(val, is_hdr, pres_hdr, open.bytes().next());
    format!("{open}{prefix}{masked}{close}")
}

fn mask_url_secret(val: &str, open_q: Option<u8>, outer_q: Option<u8>) -> String {
    if outer_q.is_some() {
        return mask_shell_segments(val, outer_q);
    }
    if let Some((q, idx)) = open_q.and_then(|q| find_closing_quote(val, 0, q).map(|i| (q, i))) {
        let pre = mask_shell_segments(&val[..idx], Some(q));
        let post = mask_shell_segments(&val[idx + 1..], None);
        return format!("{pre}{}{post}", q as char);
    }
    mask_shell_segments(val, open_q)
}

fn mask_url_units(units: &str, mut open_q: Option<u8>, outer_q: Option<u8>) -> String {
    let mask_pair = |pair: &str, oq: &mut Option<u8>| -> String {
        let next_q = advance_quote_at(*oq, pair);
        let unq = outer_q.map_or_else(
            || Cow::Owned(shell_unquote_from(pair, *oq)),
            |_| Cow::Borrowed(pair),
        );
        let bare = is_bare_padded_b64(pair)
            || is_bare_padded_b64(&unq)
            || (!unq.contains('=')
                && (is_identity_bare_query(pair) || is_identity_bare_query(&unq)));
        let out = if bare {
            mask_url_secret(pair, *oq, outer_q)
        } else if let Some((k, v)) = pair.split_once('=') {
            let vq = advance_quote_at(advance_quote_at(*oq, k), "=");
            let param = is_identity_query_param(k, v)
                || (outer_q.is_none()
                    && is_identity_query_param(
                        &shell_unquote_from(k, *oq),
                        &shell_unquote_from(v, vq),
                    ));
            if param {
                format!("{k}={}", mask_url_secret(v, vq, outer_q))
            } else {
                pair.into()
            }
        } else {
            pair.into()
        };
        *oq = next_q;
        out
    };
    let mut out = Vec::new();
    for g in units.split('&') {
        let subs: Vec<String> = g.split(';').map(|p| mask_pair(p, &mut open_q)).collect();
        out.push(subs.join(";"));
    }
    out.join("&")
}

fn url_part_has_expansion(val: &str, open_q: Option<u8>, outer_q: Option<u8>) -> bool {
    if outer_q.is_some() {
        return has_active_shell_expansion(val, outer_q);
    }
    match open_q.filter(|q| matches!(q, b'\'' | b'"')) {
        Some(q) => word_has_active_shell_expansion(&format!("{}{val}", q as char)),
        None => word_has_active_shell_expansion(val),
    }
}

/// Masks userinfo, secret query parameters, and secret fragment fields while keeping endpoints and anchors.
pub(super) fn identity_url(
    scheme: &str,
    rest: &str,
    outer_q: Option<u8>,
    init_q: Option<u8>,
) -> String {
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let q_base = advance_quote_at(init_q, scheme);
    let (login, rest, q_auth) = match authority.rsplit_once('@') {
        Some((u, _)) => {
            let (user, sec) = u.split_once(':').unwrap_or(("", u));
            let q_sec = advance_quote_at(q_base, user);
            let (qa, tail) = (advance_quote_at(q_base, u), &rest[u.len() + 1..]);
            let login = if outer_q != Some(b'\'') && url_part_has_expansion(sec, q_sec, outer_q) {
                format!("{user}:{sec}@")
            } else {
                format!("{user}@")
            };
            (login, tail, qa)
        }
        None => (String::new(), rest, q_base),
    };
    let q_for = |tail: &str| {
        outer_q
            .is_none()
            .then(|| advance_quote_at(q_auth, tail))
            .flatten()
    };
    let (before_frag, frag) = match rest.split_once('#') {
        Some((b, f)) => {
            let fq = q_for(b);
            let f_norm = match f.split_once('?') {
                Some((h, t))
                    if !t.is_empty() && (outer_q == Some(b'\'') || !h.ends_with('$')) && {
                        let head = h.trim_start_matches(['\'', '"']);
                        head.starts_with('/')
                            || !head.split(['/', ';']).next().unwrap_or("").contains('=')
                    } =>
                {
                    format!(
                        "{}?{}",
                        mask_url_units(h, fq, outer_q),
                        mask_url_units(t, advance_quote_at(fq, h), outer_q)
                    )
                }
                _ => mask_url_units(f, fq, outer_q),
            };
            (b, format!("#{f_norm}"))
        }
        None => (rest, String::new()),
    };
    match before_frag.split_once('?') {
        Some((base, q)) => format!(
            "{scheme}://{login}{base}?{}{frag}",
            mask_url_units(q, q_for(base), outer_q)
        ),
        None => format!("{scheme}://{login}{before_frag}{frag}"),
    }
}

fn identity_word(word: &str) -> String {
    let (open, inner, close) = peel_outer_quotes(word);
    let outer_q = open.bytes().next();
    if let Some((scheme, rest)) = inner.split_once("://") {
        if let Some(at) = scheme.find(['=', ':']) {
            let (name, sep, rhs) = (&inner[..at], &inner[at..=at], &inner[at + 1..]);
            let pre =
                if !unquote(name).starts_with(['/', '~']) && is_secret_like_token(unquote(name)) {
                    REDACTED
                } else {
                    name
                };
            let (o2, u_in, c2) = peel_outer_quotes(rhs);
            let (s2, r2) = u_in.split_once("://").unwrap_or((&scheme[at + 1..], rest));
            let iq = (open.is_empty() && o2.is_empty())
                .then(|| quote_open_at(&inner[..=at]))
                .flatten();
            return format!(
                "{open}{pre}{sep}{o2}{}{c2}{close}",
                identity_url(s2, r2, outer_q.or_else(|| o2.bytes().next()), iq)
            );
        }
        return format!("{open}{}{close}", identity_url(scheme, rest, outer_q, None));
    }
    if !inner.starts_with(['/', '~']) && is_standalone_padded_b64(inner) {
        return masked_token_preserving_quotes(word);
    }
    if let Some(at) = inner.find(['=', ':']) {
        let (name, sep, value) = (&inner[..at], &inner[at..=at], &inner[at + 1..]);
        let (name_unq, val_unq) = (unquote(name), unquote(value));
        let name_tok = is_identity_token(name_unq);
        if name_tok
            && inner
                .strip_prefix(name_unq)
                .and_then(|r| r.strip_prefix('='))
                .is_some_and(|pad| pad.bytes().all(|b| b == b'='))
        {
            return masked_token_preserving_quotes(word);
        }
        let named_secret = !name_tok
            && !name_unq.starts_with(['/', '~'])
            && is_secret_name(name_unq)
            && !is_path_like_name(name_unq);
        let path_val = val_unq.starts_with(['/', '~'])
            || (is_path_like_name(name_unq)
                && !is_secret_value(val_unq)
                && scrub_known_tokens(val_unq) == val_unq);
        let value_secret = !value.is_empty() && !path_val && is_unambiguous_secret_value(val_unq);
        let lhs = if name_tok { REDACTED } else { name };
        let rhs = if !value.is_empty() && (named_secret || value_secret) {
            mask_value_with_enclosing_quote(value, false, false, outer_q)
        } else {
            value.to_string()
        };
        return format!("{open}{lhs}{sep}{rhs}{close}");
    }
    let unq = unquote(word);
    if is_identity_token(unq) {
        masked_token_preserving_quotes(word)
    } else {
        word.to_string()
    }
}

fn mask_pending_value(raw: &str, alt: &str, prev: IdState, keep_exp: bool) -> String {
    if prev.next == NextSecret::HeaderArg
        && (has_any_header_with_value(raw) || has_any_header_with_value(alt))
    {
        mask_value_with_header_policy(raw, true, prev.preserve_header)
    } else if keep_exp && word_has_active_shell_expansion(raw) {
        mask_shell_segments(raw, None)
    } else {
        REDACTED.into()
    }
}

fn identity_span_words(text: &str, spaced: bool, state: &mut IdState) -> String {
    let trim = text.trim();
    let spans = shell_word_spans(text);
    let head = trim.split_whitespace().next().unwrap_or("");
    let plain_multi = spans.len() > 1
        && !text.contains([
            ';', '|', '&', '<', '>', '(', ')', '\n', '\r', '\\', '\'', '"', '`',
        ])
        && (trim.starts_with('-') || header_marker_next(head, false, NextSecret::None).is_some());
    if state.next == NextSecret::None
        && plain_multi
        && let Some((prefix, val)) = direct_flag_or_header(trim, false)
    {
        let lead = trim.as_ptr() as usize - text.as_ptr() as usize;
        let (is_hdr, pres_hdr) = header_policy(prefix);
        return format!(
            "{}{prefix}{}",
            &text[..lead],
            mask_value_with_header_policy(val, is_hdr, pres_hdr)
        );
    }
    if spans.len() == 1 && !spaced {
        let inner = unquote(trim);
        if inner != trim
            && inner.contains(char::is_whitespace)
            && !inner.split_whitespace().next().unwrap_or("").ends_with(':')
        {
            let start = inner.as_ptr() as usize - text.as_ptr() as usize;
            return format!(
                "{}{}{}",
                &text[..start],
                identity_span_words(inner, true, state),
                &text[start + inner.len()..]
            );
        }
    }
    let mut out = String::with_capacity(text.len());
    let mut pos = 0;
    for (start, end) in spans {
        let gap = &text[pos..start];
        let (resets_cmd, is_redirect) = classify_shell_gap(gap);
        if resets_cmd {
            *state = IdState::NONE;
        }
        out.push_str(gap);
        let word = &text[start..end];
        if is_redirect || is_redirect_fd(text, start, end) {
            out.push_str(word);
            pos = end;
            continue;
        }
        let bare_owned = shell_unquote(word);
        let bare = bare_owned.as_str();
        let lit = has_literal_quoting(word);
        let token = if bare.is_empty() {
            *state = IdState::NONE;
            word.to_string()
        } else if state.next == NextSecret::AuthHeader && is_auth(bare) {
            state.next = NextSecret::Value;
            word.to_string()
        } else if state.next != NextSecret::None {
            let prev = *state;
            *state = IdState::NONE;
            if let Some(kind) = pending_header_marker(word, bare, bare, spaced, prev.next) {
                *state = IdState::plain(kind);
                word.to_string()
            } else if !is_pending_flag(word, bare) {
                mask_pending_value(word, bare, prev, spaced)
            } else if let Some(kind) = introduces_secret(bare, spaced) {
                *state = IdState::with_flag(bare, kind);
                word.to_string()
            } else {
                identity_word(word)
            }
        } else if !lit && let Some(kind) = header_marker_next(bare, spaced, state.next) {
            *state = IdState::plain(kind);
            word.to_string()
        } else if let Some((prefix, val)) = direct_flag_or_header(word, lit) {
            let (is_hdr, pres_hdr) = header_policy(prefix);
            format!(
                "{prefix}{}",
                mask_value_with_header_policy(val, is_hdr, pres_hdr)
            )
        } else if let Some((prefix, _)) = direct_flag_or_header(bare, lit) {
            mask_quoted_direct(word, prefix)
        } else if bare.len() > 2 && bare.starts_with("-H") {
            mask_quoted_direct(word, "-H")
        } else if let Some(kind) = introduces_secret(bare, spaced) {
            *state = IdState::with_flag(bare, kind);
            word.to_string()
        } else {
            identity_word(word)
        };
        out.push_str(&token);
        pos = end;
    }
    out.push_str(&text[pos..]);
    out
}

/// Arguments as hashed into the connector ID. Only secret values are masked, so rotating one
/// keeps the ID while any other change to the launch moves it.
pub(crate) fn identity_args(args: &[String]) -> Vec<String> {
    let mut state = IdState::NONE;
    args.iter()
        .map(|arg| {
            let trimmed = arg.trim();
            let unquoted = unquote(trimmed);
            let unescaped = shell_unquote(trimmed);
            if state.next == NextSecret::AuthHeader && (is_auth(unquoted) || is_auth(&unescaped)) {
                state.next = NextSecret::Value;
                return arg.clone();
            }
            if state.next != NextSecret::None {
                let prev = state;
                state = IdState::NONE;
                if shell_word_spans(arg).len() <= 1
                    && let Some(kind) =
                        pending_header_marker(trimmed, unquoted, &unescaped, false, prev.next)
                {
                    state = IdState::plain(kind);
                    return arg.clone();
                }
                if !is_pending_flag(trimmed, &unescaped) {
                    return mask_pending_value(arg, &unescaped, prev, false);
                }
            }
            let spaced = shell_word_spans(arg).len() > 1;
            identity_span_words(arg, spaced, &mut state)
        })
        .collect()
}

/// Environment pairs as hashed into the connector ID. Credentials are masked while endpoints,
/// flags, and config values stay bound to the identity.
pub(crate) fn identity_env(env: &BTreeMap<String, String>) -> Vec<(String, String)> {
    env.iter()
        .map(|(k, v)| {
            let is_plain = k != "PATH" && !is_path_like_name(k);
            let masked = if is_secret_name(k) && !is_path_like_name(k) {
                mask_value_with_enclosing_quote(v, true, false, Some(b'\''))
            } else if let Some((scheme, rest)) = v.split_once("://") {
                identity_url(scheme, rest, Some(b'\''), None)
            } else if is_plain && (has_header_with_value(v) || has_auth_scheme_with_value(v)) {
                mask_value_with_enclosing_quote(v, true, true, Some(b'\''))
            } else if is_plain && is_unambiguous_secret_value(v) {
                mask_value_with_enclosing_quote(v, false, false, Some(b'\''))
            } else {
                v.clone()
            };
            (k.clone(), masked)
        })
        .collect()
}
