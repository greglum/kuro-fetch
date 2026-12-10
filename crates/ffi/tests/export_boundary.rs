use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
enum Tok {
    Ident(String),
    Punct(char),
    ColonColon,
    Arrow,
    Other,
}

fn lex_rust(src: &str) -> Vec<Tok> {
    let (b, n, mut i, mut out) = (src.as_bytes(), src.len(), 0usize, Vec::new());
    let skip_while = |mut k: usize, pred: fn(&[u8], usize) -> bool| {
        while k < n && pred(b, k) {
            k += 1;
        }
        k
    };
    while i < n {
        let c = b[i];
        if c.is_ascii_whitespace() {
            i += 1;
        } else if b.get(i..i + 2) == Some(b"//") {
            i = skip_while(i + 2, |x, k| x[k] != b'\n');
        } else if b.get(i..i + 2) == Some(b"/*") {
            let mut d = 1usize;
            i += 2;
            while i < n && d > 0 {
                if b.get(i..i + 2) == Some(b"/*") {
                    d += 1;
                    i += 2;
                } else if b.get(i..i + 2) == Some(b"*/") {
                    d -= 1;
                    i += 2;
                } else {
                    i += 1;
                }
            }
        } else if matches!((c, b.get(i + 1)), (b'r', Some(b'"' | b'#')))
            || b.get(i..i + 3)
                .is_some_and(|s| s[..2] == *b"br" && matches!(s[2], b'"' | b'#'))
        {
            let mut j = i + 1 + usize::from(c == b'b');
            let mut h = 0usize;
            while j + h < n && b[j + h] == b'#' {
                h += 1;
            }
            j += h;
            if j < n && b[j] == b'"' {
                j += 1;
                while j < n
                    && !(b[j] == b'"' && b.get(j + 1..j + 1 + h) == Some(vec![b'#'; h].as_slice()))
                {
                    j += 1;
                }
                i = (j + 1 + h).min(n);
                out.push(Tok::Other);
            } else {
                i += 1;
            }
        } else if c == b'"' || (c == b'b' && b.get(i + 1) == Some(&b'"')) {
            i += 1 + usize::from(c == b'b');
            while i < n && b[i] != b'"' {
                i += if b[i] == b'\\' { 2 } else { 1 };
            }
            i = (i + 1).min(n);
            out.push(Tok::Other);
        } else if c == b'\'' || (c == b'b' && b.get(i + 1) == Some(&b'\'')) {
            let s = i + 1 + usize::from(c == b'b');
            if b.get(s) == Some(&b'\\') {
                i = (skip_while((s + 2).min(n), |x, k| x[k] != b'\'') + 1).min(n);
                out.push(Tok::Other);
            } else if c == b'b' && b.get(s + 1) == Some(&b'\'') {
                i = s + 2;
                out.push(Tok::Other);
            } else {
                let mut clen = 1usize;
                while s + clen < n && (b[s + clen] & 0xC0) == 0x80 {
                    clen += 1;
                }
                if b.get(s + clen) == Some(&b'\'') {
                    i = s + clen + 1;
                    out.push(Tok::Other);
                } else {
                    out.push(Tok::Punct('\''));
                    i += 1;
                }
            }
        } else if c.is_ascii_alphabetic() || c == b'_' {
            let end = skip_while(i + 1, |x, k| x[k].is_ascii_alphanumeric() || x[k] == b'_');
            out.push(Tok::Ident(src[i..end].to_string()));
            i = end;
        } else if c.is_ascii_digit() {
            i = skip_while(i + 1, |x, k| x[k].is_ascii_alphanumeric() || x[k] == b'_');
            out.push(Tok::Other);
        } else if b.get(i..i + 2) == Some(b"::") {
            out.push(Tok::ColonColon);
            i += 2;
        } else if b.get(i..i + 2) == Some(b"->") {
            out.push(Tok::Arrow);
            i += 2;
        } else {
            out.push(Tok::Punct(c as char));
            i += 1;
        }
    }
    out
}

fn find_matching(toks: &[Tok], open_idx: usize, open_ch: char, close_ch: char) -> usize {
    let mut depth = 0usize;
    for (idx, t) in toks.iter().enumerate().skip(open_idx) {
        if *t == Tok::Punct(open_ch) {
            depth += 1;
        } else if *t == Tok::Punct(close_ch) {
            depth -= 1;
            if depth == 0 {
                return idx;
            }
        }
    }
    toks.len().saturating_sub(1)
}

fn has_uniffi(attr: &[Tok], kind: &str) -> bool {
    let names: &[&str] = if kind == "export" {
        &["export"]
    } else {
        &["Record", "Enum", "Error"]
    };
    let derive_ok =
        kind != "derive" || matches!(attr.first(), Some(Tok::Ident(s)) if s == "derive");
    derive_ok
        && attr.windows(3).any(|w| match w {
            [Tok::Ident(a), Tok::ColonColon, Tok::Ident(b)] => {
                a == "uniffi" && names.contains(&b.as_str())
            }
            _ => false,
        })
}

fn split_top_level(toks: &[Tok], sep: char) -> Vec<&[Tok]> {
    let (mut out, mut p, mut br, mut ang, mut start) = (Vec::new(), 0usize, 0usize, 0usize, 0usize);
    for (i, t) in toks.iter().enumerate() {
        match t {
            Tok::Punct('(') => p += 1,
            Tok::Punct(')') => p = p.saturating_sub(1),
            Tok::Punct('[') => br += 1,
            Tok::Punct(']') => br = br.saturating_sub(1),
            Tok::Punct('<') => ang += 1,
            Tok::Punct('>') => ang = ang.saturating_sub(1),
            Tok::Punct(c) if *c == sep && p == 0 && br == 0 && ang == 0 => {
                out.push(&toks[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    if start < toks.len() {
        out.push(&toks[start..]);
    }
    out
}

fn check_ffi_type(ctx: &str, ty: &[Tok], out: &mut Vec<String>) {
    if ty.is_empty() {
        return;
    }
    let bad = if ty.contains(&Tok::Punct('&')) {
        Some("borrowed reference")
    } else if ty.contains(&Tok::Punct('*')) {
        Some("raw pointer")
    } else if matches!(ty.first(), Some(Tok::Ident(s)) if s == "impl" || s == "dyn") {
        Some("trait object")
    } else if ty.iter().enumerate().any(|(i, t)| {
        matches!(t, Tok::Ident(s) if s == "Value")
            && (i == 0
                || matches!(
                    ty.get(i - 1),
                    Some(Tok::ColonColon | Tok::Punct('<' | ',' | '(' | '['))
                ))
    }) {
        Some("untyped Value")
    } else {
        None
    };
    if let Some(msg) = bad {
        out.push(format!("{ctx}: {msg} in {ty:?}"));
        return;
    }
    for (o, c, sep) in [('(', ')', ','), ('[', ']', ';')] {
        if ty.first() == Some(&Tok::Punct(o))
            && ty.last() == Some(&Tok::Punct(c))
            && find_matching(ty, 0, o, c) == ty.len() - 1
        {
            let parts = split_top_level(&ty[1..ty.len() - 1], sep);
            for elem in if sep == ';' { &parts[..1] } else { &parts[..] } {
                check_ffi_type(ctx, elem, out);
            }
            return;
        }
    }
    if let Some(lt) = ty.iter().position(|t| *t == Tok::Punct('<')) {
        let gt = find_matching(ty, lt, '<', '>');
        let ident = ty[..lt]
            .iter()
            .rev()
            .find_map(|t| match t {
                Tok::Ident(s) => Some(s.as_str()),
                _ => None,
            })
            .unwrap_or("");
        let args = split_top_level(&ty[lt + 1..gt], ',');
        if !matches!(
            (ident, args.len()),
            ("Option" | "Vec" | "Arc", 1) | ("Result" | "HashMap", 2)
        ) {
            out.push(format!("{ctx}: unsupported generic `{ident}`"));
            return;
        }
        args.into_iter().for_each(|a| check_ffi_type(ctx, a, out));
    }
}

fn check_fields(ctx: &str, toks: &[Tok], out: &mut Vec<String>) {
    for f in split_top_level(toks, ',') {
        let mut s = 0usize;
        while f.get(s) == Some(&Tok::Punct('#')) && f.get(s + 1) == Some(&Tok::Punct('[')) {
            s = find_matching(f, s + 1, '[', ']') + 1;
        }
        if let Some(colon) = f[s..].iter().position(|t| *t == Tok::Punct(':')) {
            check_ffi_type(ctx, &f[s + colon + 1..], out);
        }
    }
}

fn check_fn_sig(ctx: &str, toks: &[Tok], mut i: usize, out: &mut Vec<String>) -> usize {
    let name = match toks.get(i) {
        Some(Tok::Ident(s)) => s.clone(),
        _ => "<anon>".into(),
    };
    i = (i + 1).min(toks.len());
    if toks.get(i) == Some(&Tok::Punct('<')) {
        out.push(format!(
            "{ctx}::{name}: generic fn unsupported on #[uniffi::export]"
        ));
        i = find_matching(toks, i, '<', '>') + 1;
    }
    if toks.get(i) == Some(&Tok::Punct('(')) {
        let close = find_matching(toks, i, '(', ')');
        for p in split_top_level(&toks[i + 1..close], ',') {
            let is_recv =
                p.iter().any(|t| *t == Tok::Ident("self".into())) && !p.contains(&Tok::Punct(':'));
            if !p.is_empty()
                && !is_recv
                && let Some(colon) = p.iter().position(|t| *t == Tok::Punct(':'))
            {
                check_ffi_type(&format!("{ctx}::{name}"), &p[colon + 1..], out);
            }
        }
        i = close + 1;
    }
    if toks.get(i) == Some(&Tok::Arrow) {
        let (mut end, mut ang, mut par) = (i + 1, 0usize, 0usize);
        while end < toks.len() {
            match &toks[end] {
                Tok::Punct('<') => ang += 1,
                Tok::Punct('>') => ang = ang.saturating_sub(1),
                Tok::Punct('(') => par += 1,
                Tok::Punct(')') => par = par.saturating_sub(1),
                Tok::Punct('{') | Tok::Punct(';') if ang == 0 && par == 0 => break,
                Tok::Ident(s) if s == "where" && ang == 0 && par == 0 => break,
                _ => {}
            }
            end += 1;
        }
        check_ffi_type(&format!("{ctx}::{name} return"), &toks[i + 1..end], out);
        i = end;
    }
    toks[i..]
        .iter()
        .position(|t| *t == Tok::Punct('{'))
        .map_or(i, |b| find_matching(toks, i + b, '{', '}') + 1)
}

fn check_adt(
    file: &str,
    toks: &[Tok],
    mut i: usize,
    is_enum: bool,
    out: &mut Vec<String>,
) -> usize {
    let name = match toks.get(i) {
        Some(Tok::Ident(s)) => s.clone(),
        _ => "<anon>".into(),
    };
    i = (i + 1).min(toks.len());
    if toks.get(i) == Some(&Tok::Punct('<')) {
        out.push(format!("{file}::{name}: generic UniFFI type unsupported"));
        i = find_matching(toks, i, '<', '>') + 1;
    }
    let Some(b) = toks[i..].iter().position(|t| *t == Tok::Punct('{')) else {
        return i;
    };
    let close = find_matching(toks, i + b, '{', '}');
    let body = &toks[i + b + 1..close];
    let ctx = format!("{file}::{name}");
    if !is_enum {
        check_fields(&ctx, body, out);
    } else {
        for v in split_top_level(body, ',') {
            if let Some(p) = v.iter().position(|t| *t == Tok::Punct('(')) {
                split_top_level(&v[p + 1..find_matching(v, p, '(', ')')], ',')
                    .into_iter()
                    .for_each(|x| check_ffi_type(&ctx, x, out));
            } else if let Some(br) = v.iter().position(|t| *t == Tok::Punct('{')) {
                check_fields(&ctx, &v[br + 1..find_matching(v, br, '{', '}')], out);
            }
        }
    }
    close + 1
}

fn scan_source(label: &str, src: &str) -> (usize, Vec<String>) {
    let toks = lex_rust(src);
    let (mut i, mut attrs, mut checked, mut out) = (0usize, Vec::new(), 0usize, Vec::new());
    while i < toks.len() {
        if toks[i] == Tok::Punct('#') && toks.get(i + 1) == Some(&Tok::Punct('[')) {
            let close = find_matching(&toks, i + 1, '[', ']');
            attrs.push(&toks[i + 2..close]);
            i = close + 1;
            continue;
        }
        if matches!(&toks[i], Tok::Ident(s) if matches!(s.as_str(), "pub" | "async" | "unsafe" | "const" | "extern"))
        {
            i = if toks[i] == Tok::Ident("pub".into()) && toks.get(i + 1) == Some(&Tok::Punct('('))
            {
                find_matching(&toks, i + 1, '(', ')') + 1
            } else {
                i + 1
            };
            continue;
        }
        let exp = attrs.iter().any(|a| has_uniffi(a, "export"));
        let drv = attrs.iter().any(|a| has_uniffi(a, "derive"));
        match &toks[i] {
            Tok::Ident(s) if s == "fn" && exp => {
                checked += 1;
                i = check_fn_sig(label, &toks, i + 1, &mut out);
            }
            Tok::Ident(s) if s == "impl" && exp => {
                if let Some(b) = toks[i..].iter().position(|t| *t == Tok::Punct('{')) {
                    let imp = toks[i + 1..i + b]
                        .iter()
                        .rev()
                        .find_map(|t| match t {
                            Tok::Ident(n) => Some(n.clone()),
                            _ => None,
                        })
                        .unwrap_or_else(|| "<impl>".into());
                    let close = find_matching(&toks, i + b, '{', '}');
                    let mut m = i + b + 1;
                    while m < close {
                        if toks[m] == Tok::Punct('#') && toks.get(m + 1) == Some(&Tok::Punct('[')) {
                            m = find_matching(&toks, m + 1, '[', ']') + 1;
                        } else if toks[m] == Tok::Ident("fn".into()) {
                            checked += 1;
                            m = check_fn_sig(&format!("{label}::{imp}"), &toks, m + 1, &mut out);
                        } else {
                            m += 1;
                        }
                    }
                    i = close + 1;
                } else {
                    i += 1;
                }
            }
            Tok::Ident(s) if (s == "struct" || s == "enum") && drv => {
                checked += 1;
                i = check_adt(label, &toks, i + 1, s == "enum", &mut out);
            }
            _ => i += 1,
        }
        attrs.clear();
    }
    (checked, out)
}

fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).expect("read ffi src dir").flatten() {
        let p = entry.path();
        if p.is_dir() {
            collect_rs_files(&p, out);
        } else if p.extension().and_then(|s| s.to_str()) == Some("rs") {
            out.push(p);
        }
    }
}

#[test]
fn crate_ffi_sources_satisfy_uniffi_export_boundary() {
    let src_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    collect_rs_files(&src_dir, &mut files);
    files.sort();
    let (mut checked_total, mut all_violations) = (0usize, Vec::new());
    for path in files {
        let label = path
            .strip_prefix(&src_dir)
            .unwrap()
            .to_string_lossy()
            .to_string();
        let (checked, violations) =
            scan_source(&label, &fs::read_to_string(&path).expect("read ffi"));
        checked_total += checked;
        all_violations.extend(violations);
    }
    assert!(
        checked_total >= 25,
        "checked only {checked_total} UniFFI items"
    );
    assert!(
        all_violations.is_empty(),
        "UniFFI boundary violations:\n{}",
        all_violations.join("\n")
    );
}

#[test]
fn export_boundary_rejects_borrowed_refs_raw_pointers_json_value_and_arbitrary_generics() {
    for (name, snippet) in [
        (
            "borrowed_arg",
            "#[uniffi::export] pub fn bad(s: &str) -> String { s.to_string() }",
        ),
        (
            "method_value_ret",
            "#[uniffi::export] impl Engine { pub fn dump(&self) -> serde_json::Value { todo!() } }",
        ),
        (
            "raw_ptr_record",
            "#[derive(Debug, uniffi::Record)] pub struct BadPtr { pub ptr: *const u8 }",
        ),
        (
            "box_generic_record",
            "#[derive(uniffi::Record)] pub struct BadBox { pub boxed: Box<String> }",
        ),
        (
            "nested_ref_enum",
            "#[derive(uniffi::Enum)] pub enum BadEnum { Variant(Option<&'static str>) }",
        ),
    ] {
        let (checked, violations) = scan_source(name, snippet);
        assert!(checked >= 1, "{name}: failed to parse exported item");
        assert!(
            !violations.is_empty(),
            "{name}: seeded FFI boundary violation was not rejected"
        );
    }
}
