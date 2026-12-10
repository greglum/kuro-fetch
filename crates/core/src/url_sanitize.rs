use crate::CoreError;

fn percent_decoded(raw: &str) -> String {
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

fn is_secret_parameter(pair: &str) -> bool {
    pair.split(';').any(is_secret_parameter_unit)
}

fn is_secret_parameter_unit(pair: &str) -> bool {
    const SECRET_SUFFIXES: &str = "token secret password passwd signature credential credentials bearer jwt apikey sessionid privatekey accesskey authorization googleaccessid secretkey authkey authcode accesscode signingkey subscriptionkey clientkey masterkey sharedkey encryptionkey";
    const BOUNDED_SUFFIXES: &str = "st sp se sr sv sid pat exp key code auth sig sas cookie policy expires expiry pwd spr session session_id key-pair-id";
    let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
    let key = percent_decoded(key).trim().to_ascii_lowercase();
    let value = percent_decoded(value);
    key.split(['[', ']'])
        .filter(|seg| !seg.is_empty())
        .any(|seg| {
            SECRET_SUFFIXES
                .split_ascii_whitespace()
                .any(|blocked| seg.ends_with(blocked))
                || BOUNDED_SUFFIXES.split_ascii_whitespace().any(|blocked| {
                    seg.strip_suffix(blocked).is_some_and(|prefix| {
                        prefix.is_empty() || prefix.ends_with(['_', '-', '.'])
                    })
                })
                || "x-amz- x-goog- x-ms- aws gh_ oauth_ auth_ cf-"
                    .split_ascii_whitespace()
                    .any(|prefix| seg.starts_with(prefix))
        })
        || "ghp_ github_pat_ xoxb- xoxp- sk- AIza AKIA"
            .split_ascii_whitespace()
            .any(|prefix| value.trim_start().starts_with(prefix))
        || (value.trim_start().starts_with("eyJ") && value.matches('.').count() == 2)
}

pub fn sanitize_external_url(raw: &str) -> Result<String, CoreError> {
    let invalid = || CoreError::Validation("invalid external URL".into());
    if raw.len() > 2048
        || raw.chars().any(|c| {
            c.is_control() || matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
        })
    {
        return Err(invalid());
    }
    let raw = raw.trim();
    let lower = raw.to_ascii_lowercase();
    if lower.starts_with("mailto:") {
        let address = raw.split(['?', '#']).next().unwrap_or(raw);
        return (!address[7..].trim().is_empty())
            .then(|| address.to_owned())
            .ok_or_else(invalid);
    }
    if lower.starts_with("obsidian://open?") {
        let mut has_vault = false;
        for pair in raw[16..].split('&') {
            let (key, value) = pair.split_once('=').ok_or_else(invalid)?;
            if !matches!(key, "vault" | "file" | "path" | "block" | "heading")
                || value.contains('#')
            {
                return Err(invalid());
            }
            if key == "vault" {
                if percent_decoded(value).trim().is_empty() {
                    return Err(invalid());
                }
                has_vault = true;
            }
        }
        return has_vault.then(|| raw.to_owned()).ok_or_else(invalid);
    }
    let scheme_len = if lower.starts_with("https://") {
        8
    } else if lower.starts_with("http://") {
        7
    } else {
        return Err(invalid());
    };
    let authority = raw[scheme_len..]
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("");
    let decoded = percent_decoded(authority);
    if decoded.contains('@') {
        return Err(CoreError::Validation(
            "external URL must not contain credentials".into(),
        ));
    }
    if decoded.is_empty()
        || decoded.starts_with(':')
        || decoded.contains(['\\', '/', '?', '#'])
        || decoded.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return Err(invalid());
    }
    let (base, fragment) = raw
        .split_once('#')
        .map_or((raw, ""), |(base, frag)| (base, frag));
    let decoded_fragment = percent_decoded(fragment).to_ascii_lowercase();
    if ["access_token=", "id_token=", "token=", "code=", "secret="]
        .iter()
        .any(|secret| decoded_fragment.contains(secret))
    {
        return Err(CoreError::Validation(
            "external URL must not contain token fragments".into(),
        ));
    }
    let (path, query) = base.split_once('?').unwrap_or((base, ""));
    let kept = query
        .split('&')
        .filter(|pair| !pair.is_empty() && !is_secret_parameter(pair))
        .collect::<Vec<_>>()
        .join("&");
    let mut sanitized = path.to_owned();
    if !kept.is_empty() {
        sanitized.push('?');
        sanitized.push_str(&kept);
    }
    if raw.contains('#') {
        sanitized.push('#');
        sanitized.push_str(fragment);
    }
    Ok(sanitized)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_drop_credentials_and_preserve_safe_navigation() {
        for raw in [
            "",
            "https://",
            "https://:443",
            "https://user:pass@example.com",
            "https://user%40example.com",
            "javascript:alert(1)",
            "https://example.com/#ACCESS_TOKEN=sample",
            "https://example.com/#%63ode=sample",
            "https://example.com/\n",
            "https://example.com/\u{202E}hidden",
            "mailto: ?subject=x",
            "obsidian://open?",
            "obsidian://open?file=note",
            "obsidian://open?vault=",
            "obsidian://open?vault=home&token=sample",
            "obsidian://search?vault=home",
        ] {
            assert!(
                matches!(sanitize_external_url(raw), Err(CoreError::Validation(_))),
                "{raw:?}"
            );
        }
        assert!(
            sanitize_external_url(&format!("https://example.com/{}", "q".repeat(2048))).is_err()
        );
        for (raw, expected) in [
            (
                " HTTPS://example.com/?q=term&X-Amz-Credential=sample&token=sample&sig=sample&Expires=9#section ",
                "HTTPS://example.com/?q=term#section",
            ),
            (
                "http://example.com/?q=ghp_sample&x=%41KIA-sample&y=eyJdemo.a.b&ext-token=sample&%61uth=sample",
                "http://example.com/",
            ),
            (
                "https://example.com/?zipcode=98101&monkey=yes",
                "https://example.com/?zipcode=98101&monkey=yes",
            ),
            (
                "mailto:user@example.com?subject=sample",
                "mailto:user@example.com",
            ),
            ("mailto:a@b.com#token=x", "mailto:a@b.com"),
            ("https://example.com/?a=1;token=xyz", "https://example.com/"),
            (
                "obsidian://open?vault=home&file=note%23%5Eanchor",
                "obsidian://open?vault=home&file=note%23%5Eanchor",
            ),
        ] {
            assert_eq!(sanitize_external_url(raw).unwrap(), expected);
        }
        let safe = "https://example.com/?page=1&sort=asc&view=board&milestone=2";
        for key in "accessToken AccessToken authToken sessionToken refreshToken apiToken \
                    oauthToken xsrfToken clientSecret sessionId privateKey secretKey authKey \
                    authCode accessCode signingKey subscriptionKey clientKey masterKey sharedKey \
                    encryptionKey token[] token[0] auth[token] token%20"
            .split_whitespace()
        {
            assert_eq!(
                sanitize_external_url(&format!("{safe}&{key}=sample")).unwrap(),
                safe,
                "{key}"
            );
        }
    }
}
