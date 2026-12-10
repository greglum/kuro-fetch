//! Iterative quote-preserving masking and header field parsing for MCP launch identity.

use super::identity::identity_url;
use super::reply::has_literal_quoting;
use super::shell::shell_unquote;
use super::url::{
    header_kv_secrets, is_identity_token, is_standalone_url, is_unambiguous_secret_value,
    split_header_kv_chunk_spans,
};
use super::{REDACTED, is_path_like_name, is_secret_name};

#[derive(Clone, Copy, PartialEq, Eq)]
enum HeaderKind {
    Secret,
    KvSecret,
    Plain,
}

pub(super) fn find_closing_quote(s: &str, mut i: usize, q: u8) -> Option<usize> {
    let bytes = s.as_bytes();
    while i < bytes.len() {
        if bytes[i] == b'\\' && q != b'\'' {
            i += if i + 1 < bytes.len() { 2 } else { 1 };
        } else if bytes[i] == q {
            return Some(i);
        } else {
            i += 1;
        }
    }
    None
}

/// Peels matching outer single, double, or backtick quote wrappers iteratively with O(1) stack.
pub(super) fn peel_outer_quotes(s: &str) -> (&str, &str, &str) {
    let mut cur = s;
    let mut n = 0_usize;
    while let Some(&q) = cur.as_bytes().first().filter(|b| b"'\"`".contains(b))
        && cur.len() >= 2
        && cur.as_bytes()[cur.len() - 1] == q
        && find_closing_quote(cur, 1, q) == Some(cur.len() - 1)
    {
        cur = &cur[1..cur.len() - 1];
        n += 1;
    }
    (&s[..n], cur, &s[s.len() - n..])
}

fn is_shell_dollar(bytes: &[u8], i: usize) -> bool {
    bytes
        .get(i + 1)
        .is_some_and(|&n| n.is_ascii_alphanumeric() || b"_{($?#*@-!".contains(&n))
}

pub(super) fn has_active_shell_expansion(s: &str, quote: Option<u8>) -> bool {
    if matches!(quote, Some(b'\'' | b'`')) {
        return quote == Some(b'`');
    }
    let bytes = s.as_bytes();
    let mut i = 0_usize;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\\' {
            if quote.is_none() || bytes.get(i + 1).is_some_and(|&n| b"$`\"\\\n".contains(&n)) {
                i += if i + 1 < bytes.len() { 2 } else { 1 };
                continue;
            }
        } else if b == b'`' || (b == b'$' && is_shell_dollar(bytes, i)) {
            return true;
        }
        i += 1;
    }
    false
}

fn scan_shell_segments(body: &str, build: bool) -> (String, bool) {
    let bytes = body.as_bytes();
    let mut out = if build {
        String::with_capacity(body.len())
    } else {
        String::new()
    };
    let (mut i, mut active_any) = (0_usize, false);
    while i < bytes.len() {
        let q = b"'\"`".contains(&bytes[i]).then_some(bytes[i]);
        let end = match q {
            Some(qc) => find_closing_quote(body, i + 1, qc),
            None => {
                let mut k = i;
                while k < bytes.len() && !b"'\"`".contains(&bytes[k]) {
                    k += if bytes[k] == b'\\' && k + 1 < bytes.len() {
                        2
                    } else {
                        1
                    };
                }
                Some(k)
            }
        };
        let next = q.map_or_else(|| end.unwrap(), |_| end.map_or(bytes.len(), |j| j + 1));
        let inner = if q.is_some() {
            &body[i + 1..end.unwrap_or(bytes.len())]
        } else {
            &body[i..next]
        };
        let active = has_active_shell_expansion(inner, q);
        active_any |= active;
        if !build && active {
            return (out, true);
        }
        if build {
            if active || (q.is_some() && inner.is_empty()) {
                out.push_str(&body[i..next]);
            } else if let Some(qc) = q {
                out.push(qc as char);
                out.push_str(REDACTED);
                if end.is_some() {
                    out.push(qc as char);
                }
            } else {
                out.push_str(REDACTED);
            }
        }
        i = next;
    }
    (out, active_any)
}

/// True when any unquoted, double-quoted, or backtick segment can expand shell syntax.
pub(super) fn word_has_active_shell_expansion(word: &str) -> bool {
    scan_shell_segments(word, false).1
}

/// Masks literal secret segments while preserving active shell expansions and internal quotes.
pub(super) fn mask_shell_segments(cur: &str, outer_quote: Option<u8>) -> String {
    if outer_quote.is_some() {
        let end = cur.trim_end().len();
        return if end == 0 || has_active_shell_expansion(cur, outer_quote) {
            cur.to_string()
        } else {
            format!("{REDACTED}{}", &cur[end..])
        };
    }
    let (lead, body_end) = (cur.len() - cur.trim_start().len(), cur.trim_end().len());
    if lead >= body_end {
        return cur.to_string();
    }
    let mid = scan_shell_segments(&cur[lead..body_end], true).0;
    format!("{}{mid}{}", &cur[..lead], &cur[body_end..])
}

pub(super) fn advance_quote_at(mut quote: Option<u8>, s: &str) -> Option<u8> {
    let bytes = s.as_bytes();
    let mut i = 0_usize;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\\' && quote != Some(b'\'') {
            i += if i + 1 < bytes.len() { 2 } else { 1 };
            continue;
        }
        quote = match quote {
            Some(q) if b == q => None,
            Some(q) => Some(q),
            None if b == b'\'' || b == b'"' => Some(b),
            None => None,
        };
        i += 1;
    }
    quote
}

pub(super) fn quote_open_at(s: &str) -> Option<u8> {
    advance_quote_at(None, s)
}

/// Unquotes POSIX shell quotes and escapes starting from an existing open quote state.
pub(super) fn shell_unquote_from(s: &str, quote: Option<u8>) -> String {
    match quote.filter(|q| matches!(q, b'\'' | b'"')) {
        Some(q) => shell_unquote(&format!("{}{s}", q as char)),
        None => shell_unquote(s),
    }
}

fn unwrap_kv_part(s: &str, esc_dq: bool) -> (&str, &str, &str) {
    if esc_dq && let Some(mid) = s.strip_prefix("\\\"").and_then(|r| r.strip_suffix("\\\"")) {
        let bytes = mid.as_bytes();
        let mut i = 0_usize;
        while i + 1 < bytes.len() {
            if bytes[i] == b'\\' && bytes[i + 1] == b'"' {
                return peel_outer_quotes(s);
            }
            i += if bytes[i] == b'\\' { 2 } else { 1 };
        }
        return ("\\\"", mid, "\\\"");
    }
    peel_outer_quotes(s)
}

fn mask_kv_raw_value(raw_v: &str, outer_q: Option<u8>, secret_mask: bool) -> Option<String> {
    let (lead, v_trim) = (raw_v.len() - raw_v.trim_start().len(), raw_v.trim());
    let trail = &raw_v[lead + v_trim.len()..];
    let (o_v, v_in, c_v) = unwrap_kv_part(v_trim, outer_q == Some(b'"'));
    let v_untrim = v_in.trim();
    if is_standalone_url(v_untrim)
        && let Some((scheme, url_rest)) = v_untrim.split_once("://")
    {
        let il = v_in.len() - v_in.trim_start().len();
        let q = outer_q.or_else(|| o_v.bytes().next());
        let norm = identity_url(scheme, url_rest, q, None);
        let tail_v = &v_in[il + v_untrim.len()..];
        return Some(format!(
            "{}{o_v}{}{norm}{tail_v}{c_v}{trail}",
            &raw_v[..lead],
            &v_in[..il]
        ));
    }
    (secret_mask && !v_untrim.is_empty()).then(|| {
        let masked = mask_shell_segments(v_in, outer_q.or_else(|| o_v.bytes().next()));
        format!("{}{o_v}{masked}{c_v}{trail}", &raw_v[..lead])
    })
}

fn mask_header_kv_fields(after: &str, outer_q: Option<u8>) -> Option<String> {
    if is_standalone_url(peel_outer_quotes(after.trim()).1.trim()) {
        return None;
    }
    let esc_dq = outer_q == Some(b'"');
    let mut out = String::with_capacity(after.len());
    let (mut pos, mut changed) = (0_usize, false);
    for (s, e) in split_header_kv_chunk_spans(after, esc_dq) {
        out.push_str(&after[pos..s]);
        let chunk = &after[s..e];
        let (rk_opt, raw_v) = chunk
            .split_once('=')
            .map_or((None, chunk), |(rk, rv)| (Some(rk), rv));
        changed |= rk_opt.is_some();
        let k = rk_opt.map_or("", |rk| unwrap_kv_part(rk.trim(), esc_dq).1.trim());
        let v_in = unwrap_kv_part(raw_v.trim(), esc_dq).1.trim();
        let sec = !v_in.is_empty()
            && (is_unambiguous_secret_value(v_in)
                || (rk_opt.is_none() && is_identity_token(v_in))
                || (rk_opt.is_some()
                    && !is_path_like_name(k)
                    && (is_secret_name(k) || is_identity_token(v_in))));
        let skip = rk_opt.is_some_and(|rk| rk.contains("://") || k.contains("://"));
        if let Some(rep) = (!skip)
            .then(|| mask_kv_raw_value(raw_v, outer_q, sec))
            .flatten()
        {
            changed = true;
            if let Some(rk) = rk_opt {
                out.extend([rk, "="]);
            }
            out.push_str(&rep);
        } else {
            out.push_str(chunk);
        }
        pos = e;
    }
    out.push_str(&after[pos..]);
    changed.then_some(out)
}

fn split_auth_scheme(s: &str) -> Option<(&str, &str, &str)> {
    let (scheme, tail) = s.split_at(s.find(char::is_whitespace)?);
    let rest = tail.trim_start();
    (!rest.is_empty()
        && (scheme.eq_ignore_ascii_case("bearer") || scheme.eq_ignore_ascii_case("basic")))
    .then_some((scheme, &tail[..tail.len() - rest.len()], rest))
}

fn parse_header_kv(rest: &str) -> Option<(&str, &str, HeaderKind)> {
    let colon = rest.find(':')?;
    if rest.find("://").is_some_and(|sp| colon >= sp) {
        return None;
    }
    let (hdr, after) = (&rest[..colon], &rest[colon + 1..]);
    let ok = !hdr.is_empty()
        && !has_literal_quoting(hdr)
        && hdr.bytes().any(|b| b.is_ascii_alphabetic())
        && hdr
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b));
    if !ok || after.trim().is_empty() {
        return None;
    }
    let after_trim = after.trim();
    let after_in = peel_outer_quotes(after_trim).1.trim();
    let is_url = is_standalone_url(after_in);
    let kind = if is_secret_name(hdr) || split_auth_scheme(after_in).is_some() {
        HeaderKind::Secret
    } else if !is_url && !header_kv_secrets(after_in).is_empty() {
        HeaderKind::KvSecret
    } else if !is_url && (is_identity_token(after_trim) || is_identity_token(after_in)) {
        HeaderKind::Secret
    } else {
        HeaderKind::Plain
    };
    Some((hdr, after, kind))
}

fn has_any_header_inner(raw: &str) -> &str {
    peel_outer_quotes(raw.trim()).1.trim_start()
}

pub(super) fn has_any_header_with_value(raw: &str) -> bool {
    parse_header_kv(has_any_header_inner(raw)).is_some()
}

pub(super) fn has_header_with_value(raw: &str) -> bool {
    parse_header_kv(has_any_header_inner(raw)).is_some_and(|(_, _, k)| k != HeaderKind::Plain)
}

pub(super) fn has_auth_scheme_with_value(raw: &str) -> bool {
    split_auth_scheme(has_any_header_inner(raw)).is_some()
}

fn splice_standalone_url(
    full: &str,
    candidate: &str,
    outer_q: Option<u8>,
    base_q: Option<u8>,
) -> Option<String> {
    let (o, inner, _) = peel_outer_quotes(candidate.trim());
    let raw_in = inner.trim();
    let start = raw_in.as_ptr() as usize - full.as_ptr() as usize;
    let url_q = outer_q.or_else(|| o.bytes().next());
    let init_q = url_q
        .is_none()
        .then(|| advance_quote_at(base_q, &full[..start]))
        .flatten();
    if !is_standalone_url(raw_in) && !is_standalone_url(shell_unquote_from(raw_in, init_q).trim()) {
        return None;
    }
    let (scheme, url_rest) = raw_in.split_once("://")?;
    Some(format!(
        "{}{}{}",
        &full[..start],
        identity_url(scheme, url_rest, url_q, init_q),
        &full[start + raw_in.len()..]
    ))
}

pub(super) fn mask_open_quote_tail(tail_src: &str, q: u8) -> String {
    let end = find_closing_quote(tail_src, 0, q);
    let head = &tail_src[..end.unwrap_or(tail_src.len())];
    let hl = head.len() - head.trim_start().len();
    let mut out = String::from(&head[..hl]);
    let mut rem = &head[hl..];
    if let Some(ws) = rem.find(char::is_whitespace) {
        let (scheme, after_s) = rem.split_at(ws);
        let gap_len = after_s.len() - after_s.trim_start().len();
        let cs = &after_s[gap_len..];
        if (scheme.eq_ignore_ascii_case("bearer") || scheme.eq_ignore_ascii_case("basic"))
            && (!cs.is_empty() || end.is_some())
        {
            out.extend([scheme, &after_s[..gap_len]]);
            rem = cs;
        }
    }
    if !rem.is_empty() {
        out.push_str(&mask_shell_segments(rem, Some(q)));
    }
    if let Some(idx) = end {
        out.push(q as char);
        out.push_str(&mask_shell_segments(&tail_src[idx + 1..], None));
    }
    out
}

pub(super) fn mask_open_header(
    val: &str,
    init_q: Option<u8>,
    preserve_non_secret_header: bool,
) -> Option<String> {
    let unq = shell_unquote_from(val, init_q);
    if init_q.is_none() && unq == val {
        return None;
    }
    let (hdr, _, kind) = parse_header_kv(unq.trim_start())?;
    let c = val.match_indices(':').find_map(|(i, _)| {
        (shell_unquote_from(&val[..i], init_q).trim_start() == hdr).then_some(i)
    })?;
    let mut split = c + 1;
    if let Some(q) = advance_quote_at(init_q, &val[..c]) {
        let ws = val[split..].len() - val[split..].trim_start().len();
        if val.as_bytes().get(split + ws) == Some(&q) {
            split += ws + 1;
        }
    }
    let (head, rest) = val.split_at(split);
    if preserve_non_secret_header && kind != HeaderKind::Secret {
        if let Some(u) = splice_standalone_url(val, rest, None, init_q) {
            return Some(u);
        }
        let open_q = advance_quote_at(init_q, head);
        let (o, inner, close) = if open_q.is_some() {
            ("", rest, "")
        } else {
            peel_outer_quotes(rest)
        };
        let norm = mask_header_kv_fields(inner, open_q.or_else(|| o.bytes().next()));
        return Some(norm.map_or_else(|| val.into(), |n| format!("{head}{o}{n}{close}")));
    }
    let masked = match advance_quote_at(init_q, head) {
        Some(q) => mask_open_quote_tail(rest, q),
        None => mask_value_once(rest, false, false, None),
    };
    Some(format!("{head}{masked}"))
}

/// Masks a secret value while optionally preserving non-secret HTTP headers (`X-Workspace: staging`).
pub(super) fn mask_value_with_header_policy(
    val: &str,
    allow_header: bool,
    preserve_non_secret_header: bool,
) -> String {
    mask_value_with_enclosing_quote(val, allow_header, preserve_non_secret_header, None)
}

/// Variant of `mask_value_with_header_policy` that keeps an already-peeled enclosing shell quote.
pub(super) fn mask_value_with_enclosing_quote(
    val: &str,
    allow_header: bool,
    preserve_non_secret_header: bool,
    enclosing_q: Option<u8>,
) -> String {
    if allow_header
        && enclosing_q.is_none()
        && parse_header_kv(peel_outer_quotes(val).1.trim_start()).is_none()
        && let Some(masked) = mask_open_header(val, None, preserve_non_secret_header)
    {
        return masked;
    }
    mask_value_once(val, allow_header, preserve_non_secret_header, enclosing_q)
}

fn peel_segment<'a>(
    raw: &'a str,
    prefix: &mut String,
    suffix: &mut Vec<&'a str>,
) -> (&'a str, Option<u8>) {
    let ws = raw.trim_start();
    prefix.push_str(&raw[..raw.len() - ws.len()]);
    let (o, i, c) = peel_outer_quotes(ws);
    prefix.push_str(o);
    if !c.is_empty() {
        suffix.push(c);
    }
    let cur = i.trim_start();
    prefix.push_str(&i[..i.len() - cur.len()]);
    (cur, o.bytes().next())
}

fn mask_value_once(
    val: &str,
    allow_header: bool,
    preserve_non_secret_header: bool,
    enclosing_q: Option<u8>,
) -> String {
    let (mut prefix, mut suffix) = (String::new(), Vec::new());
    let (mut cur, q1) = peel_segment(val, &mut prefix, &mut suffix);
    let eff_q = enclosing_q.or(q1);
    let (mut q2, mut q3) = (None, None);

    let finish = |mut out: String, suf: Vec<&str>| {
        suf.into_iter().rev().for_each(|q| out.push_str(q));
        out
    };
    if allow_header && let Some((hdr, after, kind)) = parse_header_kv(cur) {
        if preserve_non_secret_header && kind != HeaderKind::Secret {
            if let Some(u) = splice_standalone_url(val, after, eff_q, None) {
                return u;
            }
            return mask_header_kv_fields(after, eff_q).map_or_else(
                || val.to_string(),
                |kv| finish(format!("{prefix}{hdr}:{kv}"), suffix),
            );
        }
        if kind != HeaderKind::Plain || !preserve_non_secret_header {
            prefix.extend([hdr, ":"]);
            (cur, q2) = peel_segment(after, &mut prefix, &mut suffix);
        }
    }

    if let Some((scheme, gap, rest)) = split_auth_scheme(cur) {
        prefix.extend([scheme, gap]);
        (cur, q3) = peel_segment(rest, &mut prefix, &mut suffix);
    }

    finish(
        format!("{prefix}{}", mask_shell_segments(cur, eff_q.or(q2).or(q3))),
        suffix,
    )
}
