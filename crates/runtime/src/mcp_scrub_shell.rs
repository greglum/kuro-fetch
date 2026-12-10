//! POSIX shell word-splitting, line continuation, and quoting helpers for MCP arguments.

fn is_shell_op(ch: char) -> bool {
    matches!(ch, ';' | '|' | '&' | '<' | '>' | '(' | ')')
}

fn continuation_len(raw: &str) -> Option<usize> {
    raw.starts_with("\\\r\n")
        .then_some(3)
        .or_else(|| raw.starts_with("\\\n").then_some(2))
}

pub(super) fn classify_shell_gap(gap: &str) -> (bool, bool) {
    let cleaned = gap.replace("\\\r\n", "").replace("\\\n", "");
    let bytes = cleaned.as_bytes();
    let (mut resets_cmd, mut redirect, mut i) = (false, false, 0);
    while i < bytes.len() {
        match bytes[i] {
            b'>' | b'<' => {
                redirect = true;
                i += 1;
                while bytes
                    .get(i)
                    .is_some_and(|b| matches!(b, b'>' | b'<' | b'&' | b'|'))
                {
                    i += 1;
                }
            }
            b'&' if bytes.get(i + 1) == Some(&b'>') => {
                redirect = true;
                i += 2;
                while bytes.get(i) == Some(&b'>') {
                    i += 1;
                }
            }
            b';' | b'|' | b'&' | b'(' | b')' | b'\n' | b'\r' => {
                resets_cmd = true;
                redirect = false;
                i += 1;
            }
            _ => i += 1,
        }
    }
    (resets_cmd, redirect)
}

pub(super) fn is_redirect_fd(text: &str, start: usize, end: usize) -> bool {
    let word = &text[start..end];
    if word.contains(['\'', '"']) {
        return false;
    }
    let stripped = word.replace("\\\r\n", "").replace("\\\n", "");
    !stripped.is_empty()
        && stripped.bytes().all(|b| b.is_ascii_digit())
        && text[end..].starts_with(['<', '>'])
}

pub(super) fn shell_word_spans(text: &str) -> Vec<(usize, usize)> {
    let split_ops = text.chars().any(char::is_whitespace) || !text.contains("://");
    let mut spans = Vec::new();
    let mut chars = text.char_indices().peekable();
    while let Some(&(start, c)) = chars.peek() {
        if c.is_whitespace() || (split_ops && is_shell_op(c)) {
            chars.next();
            continue;
        }
        if let Some(len) = continuation_len(&text[start..]) {
            while chars.peek().is_some_and(|&(idx, _)| idx < start + len) {
                chars.next();
            }
            continue;
        }
        let mut quote: Option<char> = None;
        let mut end = start;
        while let Some(&(i, ch)) = chars.peek() {
            if quote.is_none() && (ch.is_whitespace() || (split_ops && is_shell_op(ch))) {
                break;
            }
            chars.next();
            end = i + ch.len_utf8();
            if ch == '\\' && quote != Some('\'') {
                if let Some(len) = continuation_len(&text[i..]) {
                    while chars.peek().is_some_and(|&(idx, _)| idx < i + len) {
                        chars.next();
                    }
                    end = i + len;
                    continue;
                }
                if let Some(&(ni, nc)) = chars.peek()
                    && (quote.is_none() || (quote == Some('"') && is_dquote_escape(nc)))
                {
                    chars.next();
                    end = ni + nc.len_utf8();
                    continue;
                }
            }
            if let Some(q) = quote {
                if ch == q {
                    quote = None;
                }
            } else if matches!(ch, '\'' | '"') {
                quote = Some(ch);
            }
        }
        spans.push((start, end));
    }
    spans
}

fn is_dquote_escape(ch: char) -> bool {
    matches!(ch, '"' | '\\' | '$' | '`' | '\n')
}

/// Unescapes a single shell word (`'...'`, `"..."`, adjacent segments, and POSIX `\` rules).
pub(super) fn shell_unquote(word: &str) -> String {
    let mut out = String::with_capacity(word.len());
    let mut quote: Option<char> = None;
    let mut chars = word.char_indices().peekable();
    while let Some((i, ch)) = chars.next() {
        if ch == '\\' && quote != Some('\'') {
            if let Some(len) = continuation_len(&word[i..]) {
                while chars.peek().is_some_and(|&(idx, _)| idx < i + len) {
                    chars.next();
                }
                continue;
            }
            if let Some(&(_, next)) = chars.peek()
                && (quote.is_none() || (quote == Some('"') && is_dquote_escape(next)))
            {
                chars.next();
                if next != '\n' {
                    out.push(next);
                }
                continue;
            }
        }
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            } else {
                out.push(ch);
            }
        } else if matches!(ch, '\'' | '"') {
            quote = Some(ch);
        } else {
            out.push(ch);
        }
    }
    out
}
