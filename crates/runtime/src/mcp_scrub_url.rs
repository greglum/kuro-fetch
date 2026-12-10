//! Reply and launch URL sanitization helpers for MCP connector outputs.

use kuro_fetch_core::sanitize_external_url;

use super::identity_mask::peel_outer_quotes;
use super::reply::scrub_known_tokens;
use super::{
    REDACTED_URL, URL_SCHEMES, contains_launch_secret, is_high_entropy, is_opaque_b64_query,
    is_padded_b64, is_path_like_name, is_secret_name, is_secret_value, is_standalone_padded_b64,
};

const TRIM_CLOSE: [char; 10] = ['.', ',', ';', ':', '!', '?', '\'', '*', '_', '~'];

fn is_close_punct(c: char) -> bool {
    c == ')' || c == ']' || TRIM_CLOSE.contains(&c)
}

fn url_len_in_chunk(
    text: &str,
    start: usize,
    chunk_end: usize,
    non_close_end: usize,
    last_md_sep: Option<usize>,
) -> usize {
    let chunk = &text[start..chunk_end];
    let (mut round, mut square, mut end) = (0_usize, 0_usize, chunk.len());
    for (i, c) in chunk.char_indices() {
        match c {
            '(' => round += 1,
            ')' if round > 0 => round -= 1,
            '[' => square += 1,
            ']' if square > 0 => square -= 1,
            ')' | ']'
                if (start + i + c.len_utf8()) >= non_close_end
                    || (text[start + i + c.len_utf8()..chunk_end].starts_with('[')
                        && last_md_sep.is_some_and(|sep| sep > start + i + c.len_utf8())) =>
            {
                end = i;
                break;
            }
            _ => {}
        }
    }
    chunk[..end].trim_end_matches(TRIM_CLOSE).len()
}

/// Replaces every web or Obsidian URL in free text with its sanitized form (and redacts URLs
/// carrying any configured launch secret), so credentials never reach the store.
pub(crate) fn scrub_urls(text: &str) -> String {
    scrub_urls_with_secrets(text, &[])
}

pub(crate) fn scrub_urls_with_secrets(text: &str, secrets: &[String]) -> String {
    let lower = text.to_ascii_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    let mut next: [Option<usize>; URL_SCHEMES.len()] =
        std::array::from_fn(|i| lower.find(URL_SCHEMES[i]));
    let (mut chunk_end, mut non_close_end, mut last_md_sep) = (0, 0, None);
    while let Some(start) = next.iter().flatten().copied().min() {
        out.push_str(&text[at..start]);
        let rest = &text[start..];
        if start >= chunk_end {
            chunk_end = rest
                .find(|c: char| c.is_whitespace() || "<>\"`".contains(c))
                .map_or(text.len(), |n| start + n);
            let chunk = &text[start..chunk_end];
            non_close_end = start + chunk.trim_end_matches(is_close_punct).len();
            last_md_sep = chunk.rfind("](").map(|p| start + p);
        }
        let chunk = &text[start..chunk_end];
        let authority = chunk
            .split_once("://")
            .and_then(|(_, tail)| tail.split(['/', '?', '#']).next());
        let in_angles =
            start > 0 && text.as_bytes()[start - 1] == b'<' && text[chunk_end..].starts_with('>');
        let len = if in_angles || authority.is_some_and(|a| a.contains('@')) {
            chunk.len()
        } else {
            url_len_in_chunk(text, start, chunk_end, non_close_end, last_md_sep)
        };
        match sanitize_reply_url(&chunk[..len], secrets) {
            Some(url) => out.push_str(&url),
            None => out.push_str(REDACTED_URL),
        }
        at = start + len;
        for (i, slot) in next.iter_mut().enumerate() {
            if slot.is_some_and(|p| p < at) {
                *slot = lower[at..].find(URL_SCHEMES[i]).map(|n| at + n);
            }
        }
    }
    out.push_str(&text[at..]);
    out
}

pub(crate) fn percent_decode_once(raw: &str) -> String {
    let mut decoded = Vec::with_capacity(raw.len());
    let mut bytes = raw.as_bytes();
    while let Some((&byte, rest)) = bytes.split_first() {
        if byte == b'%'
            && let [hi, lo, tail @ ..] = rest
            && let (Some(hi), Some(lo)) = ((*hi as char).to_digit(16), (*lo as char).to_digit(16))
        {
            decoded.push((hi * 16 + lo) as u8);
            bytes = tail;
        } else {
            decoded.push(byte);
            bytes = rest;
        }
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

pub(crate) fn is_secret_query_param(key: &str, value: &str) -> bool {
    let (dec_k, dec_v) = (percent_decode_once(key), percent_decode_once(value));
    let dec2_v = percent_decode_once(&dec_v);
    let any_key = |f: fn(&str) -> bool| f(key) || f(&dec_k);
    let any_val = |f: fn(&str) -> bool| f(value) || f(&dec_v) || f(&dec2_v);
    any_val(is_high_entropy)
        || any_val(is_opaque_b64_query)
        || any_key(is_secret_name)
        || any_val(is_secret_value)
}

fn shannon_entropy(s: &str) -> f64 {
    let bytes = s.as_bytes();
    if bytes.is_empty() {
        return 0.0;
    }
    let mut counts = [0_u32; 256];
    for &b in bytes {
        counts[b as usize] += 1;
    }
    let len = bytes.len() as f64;
    counts
        .into_iter()
        .filter(|&c| c > 0)
        .map(|c| {
            let p = f64::from(c) / len;
            -p * p.log2()
        })
        .sum()
}

pub(super) fn looks_random_token(s: &str) -> bool {
    let (mut upper, mut lower, mut digits, mut transitions, mut prev) = (0, 0, 0, 0, 0u8);
    for b in s.bytes() {
        let kind = if b.is_ascii_uppercase() {
            upper += 1;
            1
        } else if b.is_ascii_lowercase() {
            lower += 1;
            2
        } else if b.is_ascii_digit() {
            digits += 1;
            3
        } else {
            0
        };
        if kind != 0 && prev != 0 && kind != prev {
            transitions += 1;
        }
        if kind != 0 {
            prev = kind;
        }
    }
    transitions >= 8
        || (upper >= 3 && lower >= 3 && digits >= 6)
        || (upper > 0
            && digits > 0
            && s.len() >= 16
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'_'))
            && shannon_entropy(s) >= 3.9)
}

pub(super) fn is_standalone_url(s: &str) -> bool {
    !s.contains(char::is_whitespace)
        && s.split_once("://").is_some_and(|(scheme, rest)| {
            !rest.is_empty()
                && scheme
                    .bytes()
                    .next()
                    .is_some_and(|b| b.is_ascii_alphabetic())
                && scheme
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
        })
}

pub(super) fn split_header_kv_chunk_spans(after: &str, esc_dq: bool) -> Vec<(usize, usize)> {
    let bytes = after.as_bytes();
    let mut spans = Vec::new();
    let (mut start, mut i, mut quote, mut in_esc) = (0_usize, 0_usize, None, false);
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\\' && quote != Some(b'\'') {
            if esc_dq && quote.is_none() && bytes.get(i + 1) == Some(&b'"') {
                in_esc = !in_esc;
            }
            i += if i + 1 < bytes.len() { 2 } else { 1 };
            continue;
        }
        if let Some(q) = quote {
            if b == q {
                quote = None;
            }
        } else if !in_esc && (b == b'\'' || b == b'"') {
            quote = Some(b);
        } else if !in_esc && b";, \t".contains(&b) {
            spans.push((start, i));
            start = i + 1;
        }
        i += 1;
    }
    spans.push((start, bytes.len()));
    spans
}

fn header_kv_parts(after: &str, want_url: bool) -> Vec<&str> {
    if is_standalone_url(peel_outer_quotes(after.trim()).1.trim()) {
        return Vec::new();
    }
    split_header_kv_chunk_spans(after, false)
        .into_iter()
        .filter_map(|(s, e)| {
            let chunk = &after[s..e];
            let (k, raw_v) = match chunk.split_once('=') {
                Some((rk, rv)) => (peel_outer_quotes(rk.trim()).1.trim(), rv.trim()),
                None if want_url => ("", chunk.trim()),
                None => return None,
            };
            let v = peel_outer_quotes(raw_v).1.trim();
            if k.contains("://") || v.is_empty() {
                return None;
            }
            let keep = if want_url {
                is_standalone_url(v)
            } else {
                !v.contains("://") && is_secret_name(k) && !is_path_like_name(k)
            };
            keep.then_some(v)
        })
        .collect()
}

pub(super) fn header_kv_secrets(after: &str) -> Vec<&str> {
    header_kv_parts(after, false)
}

pub(super) fn header_url_values(after: &str) -> Vec<&str> {
    header_kv_parts(after, true)
}

pub(super) fn is_identity_token(raw: &str) -> bool {
    let inner = raw.trim_start_matches('-');
    if inner.is_empty() || inner.starts_with(['/', '~']) {
        return false;
    }
    is_secret_value(raw)
        || is_secret_value(inner)
        || scrub_known_tokens(raw) != raw
        || is_standalone_padded_b64(inner)
        || (is_high_entropy(inner) && (is_secret_name(inner) || looks_random_token(inner)))
}

pub(super) fn is_unambiguous_secret_value(raw: &str) -> bool {
    let inner = raw.trim_start_matches('-');
    !inner.is_empty()
        && !inner.starts_with(['/', '~'])
        && (is_secret_value(raw)
            || is_secret_value(inner)
            || scrub_known_tokens(raw) != raw
            || is_standalone_padded_b64(inner))
}

pub(super) fn is_random_b64_token(v: &str) -> bool {
    v.len() >= 20
        && v.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'-' | b'_'))
        && looks_random_token(v)
        && (!v.contains('/')
            || v.bytes().filter(|b| b.is_ascii_uppercase()).count() * 4
                >= v.bytes().filter(|b| b.is_ascii_alphabetic()).count())
}

fn is_identity_query_val(v: &str, bare_unit: bool) -> bool {
    if bare_unit && is_padded_b64(v) {
        return is_url_bare_padded_b64(v);
    }
    is_secret_value(v)
        || scrub_known_tokens(v) != v
        || is_standalone_padded_b64(v)
        || (is_high_entropy(v) && looks_random_token(v))
        || is_random_b64_token(v)
}

pub(super) fn is_identity_bare_query(unit: &str) -> bool {
    let dec = percent_decode_once(unit);
    let dec2 = percent_decode_once(&dec);
    is_identity_query_val(unit, true)
        || is_identity_query_val(&dec, true)
        || is_identity_query_val(&dec2, true)
}

pub(super) fn is_identity_query_param(key: &str, value: &str) -> bool {
    let dec_k = percent_decode_once(key);
    let dec_v = percent_decode_once(value);
    let dec2_v = percent_decode_once(&dec_v);
    is_secret_name(key)
        || is_secret_name(&dec_k)
        || is_identity_query_val(value, false)
        || is_identity_query_val(&dec_v, false)
        || is_identity_query_val(&dec2_v, false)
}

pub(super) fn is_url_bare_padded_b64(cand: &str) -> bool {
    if !is_standalone_padded_b64(cand) {
        return false;
    }
    let unpadded = cand.trim_end_matches('=');
    let pad = cand.len() - unpadded.len();
    let upper = unpadded.bytes().filter(|b| b.is_ascii_uppercase()).count();
    let digits = unpadded.bytes().filter(|b| b.is_ascii_digit()).count();
    pad == 2
        || unpadded.bytes().any(|b| matches!(b, b'+' | b'/'))
        || (cand.len() == 4 && (upper > 0 || digits > 0))
        || (cand.len() >= 12 && looks_random_token(unpadded))
        || (cand.len() >= 8
            && !unpadded.contains(['_', '-'])
            && (upper >= 3 || (digits > 0 && upper >= 2)))
}

pub(super) fn is_bare_padded_b64(unit: &str) -> bool {
    let dec = percent_decode_once(unit);
    let dec2 = percent_decode_once(&dec);
    [unit, dec.as_str(), dec2.as_str()]
        .into_iter()
        .any(is_url_bare_padded_b64)
}

fn is_secret_bare_cand(c: &str) -> bool {
    if is_padded_b64(c) {
        return is_url_bare_padded_b64(c);
    }
    is_secret_value(c) || is_high_entropy(c) || is_opaque_b64_query(c)
}

pub(crate) fn is_secret_bare_query(unit: &str) -> bool {
    let dec = percent_decode_once(unit);
    let dec2 = percent_decode_once(&dec);
    is_secret_bare_cand(unit) || is_secret_bare_cand(&dec) || is_secret_bare_cand(&dec2)
}

fn is_secret_query_unit(unit: &str) -> bool {
    if is_bare_padded_b64(unit) {
        return true;
    }
    unit.split_once('=').map_or_else(
        || is_secret_bare_query(unit),
        |(k, v)| is_secret_query_param(k, v),
    )
}

fn is_opaque_obsidian_b64(trimmed: &str) -> bool {
    if !is_opaque_b64_query(trimmed) {
        return false;
    }
    if !trimmed.contains('/') || is_padded_b64(trimmed) || is_high_entropy(trimmed) {
        return true;
    }
    let alpha = trimmed.bytes().filter(|b| b.is_ascii_alphabetic()).count();
    let upper = trimmed.bytes().filter(|b| b.is_ascii_uppercase()).count();
    upper * 4 >= alpha
}

fn is_opaque_obsidian_part(trimmed: &str) -> bool {
    !trimmed.is_empty()
        && (is_secret_value(trimmed)
            || is_opaque_obsidian_b64(trimmed)
            || scrub_known_tokens(trimmed) != trimmed
            || trimmed
                .split(|c: char| !c.is_ascii_alphanumeric())
                .any(|run| {
                    run.len() >= 16
                        && run.bytes().any(|b| b.is_ascii_uppercase())
                        && run.bytes().any(|b| b.is_ascii_digit())
                }))
}

fn is_opaque_obsidian_value(raw: &str) -> bool {
    let raw_seg_hit = raw.split(['/', '#']).any(|seg| {
        let d1 = percent_decode_once(seg);
        let d2 = percent_decode_once(&d1);
        [seg, d1.as_str(), d2.as_str()]
            .into_iter()
            .any(|c| is_opaque_obsidian_part(c.trim()))
    });
    if raw_seg_hit {
        return true;
    }
    let dec = percent_decode_once(raw);
    let dec2 = percent_decode_once(&dec);
    [raw, dec.as_str(), dec2.as_str()].into_iter().any(|cand| {
        let full = cand.trim();
        let before_frag = full.split('#').next().unwrap_or(full).trim();
        let segs: Vec<&str> = before_frag
            .split('/')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        is_opaque_obsidian_part(full)
            || is_opaque_obsidian_part(before_frag)
            || full
                .split(['/', '#'])
                .any(|part| is_opaque_obsidian_part(part.trim()))
            || segs
                .windows(2)
                .any(|w| is_opaque_obsidian_part(&format!("{}/{}", w[0], w[1])))
    })
}

/// Sanitizes an external URL from server output, rejecting launch secrets and stripping opaque
/// high-entropy or secret-shaped query parameters while preserving benign parameters.
pub(crate) fn sanitize_reply_url(raw: &str, secrets: &[String]) -> Option<String> {
    let raw = raw.trim();
    if raw.is_empty() || raw.len() > 2048 || url_contains_launch_secret(raw, secrets) {
        return None;
    }
    let clean = sanitize_external_url(raw).ok()?;
    if url_contains_launch_secret(&clean, secrets) {
        return None;
    }
    if clean
        .get(..11)
        .is_some_and(|s| s.eq_ignore_ascii_case("obsidian://"))
    {
        if let Some((_, query)) = clean.split_once('?') {
            for pair in query.split('&') {
                let val = pair.split_once('=').map_or(pair, |(_, v)| v);
                if is_opaque_obsidian_value(val) {
                    return None;
                }
            }
        }
        return Some(clean);
    }
    let (base, frag_opt) = clean
        .split_once('#')
        .map_or((clean.as_str(), None), |(b, f)| (b, Some(f)));
    let kept_frag = frag_opt.filter(|frag| !frag.split(['&', ';']).any(is_secret_query_unit));
    let Some((prefix, query)) = base.split_once('?') else {
        return Some(kept_frag.map_or_else(|| base.to_string(), |f| format!("{base}#{f}")));
    };
    let kept: Vec<&str> = query
        .split('&')
        .filter(|pair| !pair.is_empty() && !pair.split(';').any(is_secret_query_unit))
        .collect();
    let mut out = prefix.to_string();
    if !kept.is_empty() {
        out.extend(["?", &kept.join("&")]);
    }
    if let Some(f) = kept_frag {
        out.extend(["#", f]);
    }
    Some(out)
}

/// Checks raw and iteratively percent-decoded forms of a URL for launch credentials or known
/// token prefixes, failing closed if nested percent-encoding persists past the decode bound.
pub(crate) fn url_contains_launch_secret(url: &str, secrets: &[String]) -> bool {
    let mut candidate = url.to_string();
    for _ in 0..=4 {
        if candidate.chars().any(char::is_control) || contains_launch_secret(&candidate, secrets) {
            return true;
        }
        if let Some((_, query)) = candidate.split_once('?')
            && query.contains('+')
            && contains_launch_secret(&query.replace('+', " "), secrets)
        {
            return true;
        }
        let next = percent_decode_once(&candidate);
        if next == candidate {
            return false;
        }
        candidate = next;
    }
    true
}
