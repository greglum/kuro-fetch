//! Secret scrubbing for server errors, tool metadata, and pulled drafts.

use std::borrow::Cow;

use super::{
    NextSecret, REDACTED, REDACTED_URL, SECRET_FLAGS, SECRET_PREFIXES, is_high_entropy,
    is_non_ws_ctrl, is_path_like_name, is_secret_name, is_secret_value,
    replace_secret_ignoring_ctrl, scrub_urls_with_secrets, unquote, url_contains_launch_secret,
};

const TRIM_AFFIXES: [char; 18] = [
    '"', '\'', '`', ',', ';', ':', '=', '(', ')', '[', ']', '{', '}', '<', '>', '.', '!', '?',
];

fn trim_with_affixes(word: &str) -> (&str, &str, &str) {
    let start = word
        .char_indices()
        .find(|&(_, c)| !TRIM_AFFIXES.contains(&c))
        .map_or(word.len(), |(i, _)| i);
    let end = word[start..]
        .char_indices()
        .rfind(|&(_, c)| !TRIM_AFFIXES.contains(&c))
        .map_or(start, |(i, c)| start + i + c.len_utf8());
    (&word[..start], &word[start..end], &word[end..])
}

/// Replaces short secrets at alphanumeric boundaries (covering `_`, `-`, `/`, and punctuation).
fn scrub_short_in_word(word: &str, short_secrets: &[&str]) -> Option<String> {
    if short_secrets.is_empty() {
        return None;
    }
    let mut changed = false;
    let mut out = String::with_capacity(word.len());
    let mut i = 0;
    while i < word.len() {
        let rest = &word[i..];
        let matched = short_secrets.iter().copied().find(|&s| {
            if !rest.starts_with(s) {
                return false;
            }
            let starts_alnum = s.chars().next().is_some_and(char::is_alphanumeric);
            let ends_alnum = s.chars().last().is_some_and(char::is_alphanumeric);
            let left_ok = !starts_alnum
                || i == 0
                || !word[..i]
                    .chars()
                    .next_back()
                    .is_some_and(char::is_alphanumeric);
            let right_ok = !ends_alnum
                || i + s.len() == word.len()
                || !word[i + s.len()..]
                    .chars()
                    .next()
                    .is_some_and(char::is_alphanumeric);
            left_ok && right_ok
        });
        if let Some(s) = matched {
            out.push_str(REDACTED);
            changed = true;
            i += s.len();
        } else if let Some(c) = rest.chars().next() {
            out.push(c);
            i += c.len_utf8();
        }
    }
    changed.then_some(out)
}

fn is_known_token_delim(c: char) -> bool {
    ",;:=()[]{}<>\"'`/?&|!".contains(c)
}

pub(super) fn scrub_known_tokens(word: &str) -> String {
    let mut out = String::with_capacity(word.len());
    let mut pos = 0;
    while pos < word.len() {
        let seg_end = word[pos..]
            .find(is_known_token_delim)
            .map_or(word.len(), |n| pos + n);
        let seg = &word[pos..seg_end];
        let mut remaining_dots = seg.bytes().filter(|&b| b == b'.').count();
        let mut prev_alnum = false;
        for (i, c) in seg.char_indices() {
            let rest = &seg[i..];
            if !prev_alnum
                && (SECRET_PREFIXES.iter().any(|p| rest.starts_with(p))
                    || (rest.starts_with("eyJ") && remaining_dots >= 2))
            {
                out.push_str(REDACTED);
                break;
            }
            out.push(c);
            if c == '.' {
                remaining_dots -= 1;
            }
            prev_alnum = c.is_alphanumeric();
        }
        if let Some(delim) = word[seg_end..].chars().next() {
            out.push(delim);
            pos = seg_end + delim.len_utf8();
        } else {
            break;
        }
    }
    out
}

fn scrub_word(word: &str, secrets: &[String], error_mode: bool) -> String {
    let (lead, bare, trail) = trim_with_affixes(word);
    let scheme_pos = bare.find("://");
    if let Some(at) = bare.find(['=', ':'])
        && scheme_pos.is_none_or(|sp| at < sp)
        && at + 1 < bare.len()
    {
        let (key, val) = (&bare[..at], unquote(&bare[at + 1..]));
        let val_is_url = val.split_once("://").is_some_and(|(s, _)| {
            s.eq_ignore_ascii_case("http")
                || s.eq_ignore_ascii_case("https")
                || s.eq_ignore_ascii_case("obsidian")
        });
        if (!val_is_url && error_mode && (bare[at..].starts_with('=') || is_high_entropy(val)))
            || is_secret_name(key)
            || is_secret_value(key)
            || is_secret_value(val)
        {
            return format!(
                "{lead}{}{REDACTED}{trail}",
                scrub_known_tokens(&bare[..=at])
            );
        }
    }
    if let Some((scheme, rest)) = word.split_once("://") {
        let lower_scheme = scheme.to_ascii_lowercase();
        let scheme_name = lower_scheme
            .rsplit(|c: char| !c.is_ascii_alphanumeric())
            .next()
            .unwrap_or("");
        let scheme_start = scheme.len() - scheme_name.len();
        let prefix = &scheme[..scheme_start];
        let url_slice = &word[scheme_start..];
        if url_contains_launch_secret(url_slice, secrets) {
            return format!("{}{REDACTED_URL}", scrub_known_tokens(prefix));
        }
        if error_mode || !matches!(scheme_name, "http" | "https" | "obsidian") {
            let opaque_path = rest.split('/').skip(1).any(is_high_entropy);
            if !rest.contains(['?', '#', '@']) && !opaque_path {
                return scrub_known_tokens(word);
            }
            let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
            let host = authority.rsplit('@').next().unwrap_or("");
            return format!(
                "{}://{}",
                scrub_known_tokens(scheme),
                scrub_known_tokens(host)
            );
        }
        return scrub_known_tokens(word);
    }
    let opaque = error_mode
        && bare.len() >= 20
        && !bare.starts_with('/')
        && super::has_digit_and_letter(bare);
    if is_secret_value(bare) || opaque {
        format!("{lead}{REDACTED}{trail}")
    } else {
        format!("{lead}{}{trail}", scrub_known_tokens(bare))
    }
}

fn partition_secrets(secrets: &[String]) -> (Vec<&str>, Vec<&str>) {
    let mut long = Vec::new();
    let mut short = Vec::new();
    for s in secrets {
        if s.len() >= 4 || s.contains(char::is_whitespace) {
            long.push(s.as_str());
        } else if !s.is_empty() {
            short.push(s.as_str());
        }
    }
    long.sort_by_key(|s| std::cmp::Reverse(s.len()));
    short.sort_by_key(|s| std::cmp::Reverse(s.len()));
    (long, short)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum HeaderKind {
    None,
    Key,
    HeaderScheme,
    BareScheme,
}

fn header_raw(word: &str) -> &str {
    word.trim_matches(['"', '\'', '`', ':', ',', '{', '(', ';', '}', ')', '[', ']'])
}

fn header_trimmed(word: &str) -> String {
    header_raw(word).to_ascii_lowercase()
}

fn classify_header_marker(word: &str, error_mode: bool, allow_scheme_only: bool) -> HeaderKind {
    if word.contains("://") {
        return HeaderKind::None;
    }
    let raw_key = header_raw(word);
    let trimmed = raw_key.to_ascii_lowercase();
    if ["authorization", "proxy-authorization"].contains(&trimmed.as_str())
        && (error_mode || word.ends_with(':'))
    {
        return HeaderKind::Key;
    }
    if (trimmed == "x-api-key" && (error_mode || word.ends_with(':')))
        || (word.ends_with(':')
            && !word.contains('=')
            && !trimmed.contains(':')
            && !raw_key.starts_with('-')
            && !is_secret_like_token(raw_key)
            && is_secret_name(&trimmed)
            && !is_path_like_name(&trimmed)
            && trimmed != "header")
    {
        return HeaderKind::HeaderScheme;
    }
    if trimmed == "bearer" || (trimmed == "basic" && (error_mode || allow_scheme_only)) {
        return HeaderKind::BareScheme;
    }
    let mut segs = trimmed
        .split([':', '=', '"', '\''])
        .filter(|s| !s.is_empty());
    if let (Some(k), Some(s), None) = (segs.next(), segs.next(), segs.next())
        && ["authorization", "proxy-authorization"].contains(&k)
        && ["bearer", "basic"].contains(&s)
    {
        HeaderKind::HeaderScheme
    } else {
        HeaderKind::None
    }
}

pub(super) fn header_marker_next(
    bare: &str,
    spaced: bool,
    current: NextSecret,
) -> Option<NextSecret> {
    let candidate = if bare.starts_with('-')
        && let Some((flag, rhs)) = bare.split_once('=')
    {
        if flag_next_secret(flag) != Some(NextSecret::HeaderArg) || has_literal_quoting(rhs) {
            return None;
        }
        rhs
    } else if bare.len() > 2 && bare.starts_with("-H") {
        let rhs = &bare[2..];
        if has_literal_quoting(rhs) {
            return None;
        }
        rhs
    } else {
        bare
    };
    let allow_scheme = spaced || current == NextSecret::AuthHeader;
    match classify_header_marker(candidate, spaced, allow_scheme) {
        HeaderKind::Key => Some(NextSecret::AuthHeader),
        HeaderKind::HeaderScheme | HeaderKind::BareScheme => Some(NextSecret::Value),
        HeaderKind::None => None,
    }
}

pub(super) fn is_secret_like_token(s: &str) -> bool {
    let inner = s.trim_start_matches('-');
    is_secret_value(s)
        || (!inner.is_empty() && (is_secret_value(inner) || is_high_entropy(inner)))
        || scrub_known_tokens(s) != s
}

pub(super) fn is_clean_long_flag(arg: &str) -> bool {
    arg.strip_prefix("--").is_some_and(|name| {
        !name.is_empty()
            && !is_secret_like_token(name)
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "-_".contains(c))
    })
}

pub(super) fn flag_next_secret(arg: &str) -> Option<NextSecret> {
    if matches!(arg, "-H" | "--header" | "--auth") {
        Some(NextSecret::HeaderArg)
    } else if SECRET_FLAGS.contains(&arg) {
        Some(NextSecret::Value)
    } else if arg.starts_with("--")
        && is_clean_long_flag(arg)
        && is_secret_name(arg)
        && !is_path_like_name(arg)
    {
        let lower = arg.to_ascii_lowercase();
        if lower.contains("header") || lower.ends_with("-auth") {
            Some(NextSecret::HeaderArg)
        } else {
            Some(NextSecret::Value)
        }
    } else {
        None
    }
}

pub(super) fn has_literal_quoting(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\'' | b'"' | b'`' => return true,
            b'\\' => {
                if bytes.get(i + 1) == Some(&b'\n') {
                    i += 2;
                } else if bytes.get(i + 1) == Some(&b'\r') && bytes.get(i + 2) == Some(&b'\n') {
                    i += 3;
                } else {
                    return true;
                }
            }
            _ => i += 1,
        }
    }
    false
}

pub(super) fn pending_header_marker(
    raw_orig: &str,
    unquoted: &str,
    unescaped: &str,
    spaced: bool,
    prev: NextSecret,
) -> Option<NextSecret> {
    if prev != NextSecret::HeaderArg || has_literal_quoting(raw_orig) {
        return None;
    }
    let check = |s: &str| {
        (!s.contains(char::is_whitespace) && (s.contains(':') || s.contains('=')))
            .then(|| header_marker_next(s, spaced, prev))
            .flatten()
    };
    check(unescaped).or_else(|| (unquoted != unescaped).then(|| check(unquoted)).flatten())
}

fn is_folded_gap(gap: &str) -> bool {
    let mut breaks = 0_usize;
    let mut chars = gap.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\r' {
            if chars.peek() == Some(&'\n') {
                chars.next();
            }
            breaks += 1;
        } else if c == '\n' {
            breaks += 1;
        }
    }
    breaks == 1 && !gap.rsplit(['\n', '\r']).next().unwrap_or("").is_empty()
}

fn scrub_tokens(
    text: &str,
    secrets: &[String],
    short_secrets: &[&str],
    error_mode: bool,
) -> String {
    let mut out = String::with_capacity(text.len());
    let mut idx = 0;
    let mut auth_header = false;
    let mut credential_next = false;
    while let Some(rel) = text[idx..].find(|c: char| !c.is_whitespace()) {
        let start = idx + rel;
        let gap = &text[idx..start];
        if error_mode && !out.is_empty() {
            out.push(' ');
        } else if !error_mode {
            out.push_str(gap);
        }
        let end = text[start..]
            .find(char::is_whitespace)
            .map_or(text.len(), |n| start + n);
        let word = &text[start..end];
        let has_ctrl = word.chars().any(is_non_ws_ctrl);
        let check_word: Cow<'_, str> = if has_ctrl {
            Cow::Owned(word.chars().filter(|&c| !is_non_ws_ctrl(c)).collect())
        } else {
            Cow::Borrowed(word)
        };
        let has_newline = gap.contains(['\n', '\r']);
        if has_newline && !is_folded_gap(gap) {
            auth_header = false;
            credential_next = false;
        }
        let mut marker = classify_header_marker(&check_word, error_mode, auth_header);
        let has_explicit_header = matches!(marker, HeaderKind::Key | HeaderKind::HeaderScheme)
            && (check_word.contains(':') || check_word.contains('='));
        if credential_next && has_explicit_header {
            auth_header = false;
            credential_next = false;
            marker = classify_header_marker(&check_word, error_mode, false);
        }
        if std::mem::take(&mut credential_next) {
            let trimmed = header_trimmed(&check_word);
            if std::mem::take(&mut auth_header)
                && marker == HeaderKind::BareScheme
                && ["bearer", "basic"].contains(&trimmed.as_str())
            {
                credential_next = true;
                out.push_str(if has_ctrl { REDACTED } else { word });
            } else {
                out.push_str(REDACTED);
            }
        } else if marker != HeaderKind::None {
            auth_header = marker == HeaderKind::Key;
            credential_next = true;
            if has_ctrl {
                out.push_str(REDACTED);
            } else {
                let known = scrub_known_tokens(word);
                let clean = scrub_short_in_word(&known, short_secrets);
                out.push_str(clean.as_deref().unwrap_or(&known));
            }
        } else if has_ctrl {
            auth_header = false;
            out.push_str(if check_word.contains("://") {
                REDACTED_URL
            } else {
                REDACTED
            });
        } else {
            auth_header = false;
            let clean_word = scrub_word(word, secrets, error_mode);
            let clean = scrub_short_in_word(&clean_word, short_secrets);
            out.push_str(clean.as_deref().unwrap_or(&clean_word));
        }
        idx = end;
    }
    if !error_mode {
        out.push_str(&text[idx..]);
    }
    out
}

fn scrub_with_secrets(raw: &str, secrets: &[String], error_mode: bool) -> String {
    let (long, short) = partition_secrets(secrets);
    let mut text = if error_mode {
        raw.to_string()
    } else {
        scrub_urls_with_secrets(raw, secrets)
    };
    for secret in long {
        text = replace_secret_ignoring_ctrl(&text, secret);
    }
    scrub_tokens(&text, secrets, &short, error_mode)
}

/// Applies extracted launch credentials to a pre-redacted command preview without altering
/// credential-free paths or assignments.
pub(crate) fn scrub_display_text(raw: &str, secrets: &[String]) -> String {
    let (long, short) = partition_secrets(secrets);
    let mut text = raw.to_string();
    for secret in long {
        text = replace_secret_ignoring_ctrl(&text, secret);
    }
    if short.is_empty() {
        return text;
    }
    scrub_short_in_word(&text, &short).unwrap_or(text)
}

/// Scrubs URLs, launch secrets, bearer headers, and token shapes from successful MCP replies.
pub(crate) fn scrub_reply_text(raw: &str, secrets: &[String]) -> String {
    scrub_with_secrets(raw, secrets, false)
}

/// True when `raw` echoes a configured launch secret or an explicit token prefix.
pub(crate) fn contains_launch_secret(raw: &str, secrets: &[String]) -> bool {
    let (long, short) = partition_secrets(secrets);
    raw.chars().any(is_non_ws_ctrl)
        || raw.contains(REDACTED_URL)
        || long.iter().any(|s| raw.contains(s))
        || raw.split_whitespace().any(|w| {
            let (_, bare, _) = trim_with_affixes(w);
            scrub_short_in_word(w, &short).is_some()
                || is_secret_value(bare)
                || scrub_known_tokens(bare) != bare
        })
}

/// A server-supplied error, scrubbed before it is cut to length. `secrets` are launch values the
/// server may echo back.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn server_message(raw: &str, secrets: &[String]) -> String {
    scrub_with_secrets(raw, secrets, true)
        .chars()
        .take(300)
        .collect()
}
