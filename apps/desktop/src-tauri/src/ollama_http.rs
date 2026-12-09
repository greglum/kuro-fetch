use kuro_fetch_core::settings::is_valid_loopback_ollama_url;
use serde_json::Value;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

fn parse_loopback_authority(raw: &str) -> Result<(String, String, u16, String), String> {
    if !is_valid_loopback_ollama_url(raw) {
        return Err(
            "Ollama URL must use loopback http://127.0.0.1 or http://localhost".to_string(),
        );
    }
    let rest = raw.trim().strip_prefix("http://").unwrap_or("");
    let (authority, base_path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], rest[idx..].trim_end_matches('/').to_string()),
        None => (rest, String::new()),
    };
    let (connect_host, port) = if let Some(after) = authority.strip_prefix("[::1]") {
        let port = after
            .strip_prefix(':')
            .and_then(|p| p.parse::<u16>().ok())
            .unwrap_or(11434);
        ("::1".to_string(), port)
    } else if let Some((h, p)) = authority.split_once(':') {
        let port = p.parse::<u16>().unwrap_or(11434);
        (
            if h.eq_ignore_ascii_case("localhost") {
                "127.0.0.1"
            } else {
                h
            }
            .to_string(),
            port,
        )
    } else {
        (
            if authority.eq_ignore_ascii_case("localhost") {
                "127.0.0.1"
            } else {
                authority
            }
            .to_string(),
            11434,
        )
    };
    Ok((connect_host, authority.to_string(), port, base_path))
}

fn decode_http_body(raw_body: &str, headers: &str) -> String {
    let chunked = headers.lines().any(|l| {
        let low = l.to_ascii_lowercase();
        low.starts_with("transfer-encoding:") && low.contains("chunked")
    });
    if !chunked {
        return raw_body.to_string();
    }
    let bytes = raw_body.as_bytes();
    let mut out = Vec::new();
    let mut pos = 0_usize;
    while pos < bytes.len() {
        let Some(rel_end) = bytes[pos..].windows(2).position(|w| w == b"\r\n") else {
            break;
        };
        let size_line = std::str::from_utf8(&bytes[pos..pos + rel_end]).unwrap_or("");
        let hex_part = size_line.split(';').next().unwrap_or("").trim();
        let Ok(len) = usize::from_str_radix(hex_part, 16) else {
            break;
        };
        pos += rel_end + 2;
        if len == 0 || pos + len > bytes.len() {
            break;
        }
        out.extend_from_slice(&bytes[pos..pos + len]);
        pos += len + 2;
    }
    String::from_utf8_lossy(&out).to_string()
}

pub(crate) fn ollama_http_json(
    base_url: &str,
    endpoint_path: &str,
    body: Option<&str>,
    timeout: Duration,
) -> Result<Value, String> {
    let (host, host_header, port, base_path) = parse_loopback_authority(base_url)?;
    let full_path = format!("{base_path}{endpoint_path}");
    let addr = if host == "::1" {
        format!("[::1]:{port}")
    } else {
        format!("{host}:{port}")
    };
    let mut stream = TcpStream::connect_timeout(
        &addr
            .parse()
            .map_err(|e| format!("invalid address {addr}: {e}"))?,
        Duration::from_secs(3),
    )
    .map_err(|e| format!("Ollama unreachable at {base_url}: {e}"))?;
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));

    let req = if let Some(payload) = body {
        format!(
            "POST {full_path} HTTP/1.1\r\nHost: {host_header}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
            payload.len()
        )
    } else {
        format!("GET {full_path} HTTP/1.1\r\nHost: {host_header}\r\nConnection: close\r\n\r\n")
    };
    stream
        .write_all(req.as_bytes())
        .map_err(|e| e.to_string())?;
    let mut raw = String::new();
    stream.read_to_string(&mut raw).map_err(|e| e.to_string())?;

    let (head, raw_body) = raw
        .split_once("\r\n\r\n")
        .ok_or("invalid HTTP response from Ollama")?;
    let status_line = head.lines().next().unwrap_or("");
    let status_code = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0);
    let body_str = decode_http_body(raw_body, head);
    if !(200..300).contains(&status_code) {
        let preview: String = body_str.chars().take(180).collect();
        return Err(format!("Ollama HTTP {status_code}: {preview}"));
    }
    serde_json::from_str(&body_str).map_err(|e| format!("invalid Ollama JSON: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_non_loopback_and_userinfo_urls() {
        assert!(parse_loopback_authority("http://127.0.0.1:11434").is_ok());
        assert!(parse_loopback_authority("http://localhost:11434").is_ok());
        assert!(parse_loopback_authority("http://[::1]:11434").is_ok());
        assert!(parse_loopback_authority("http://localhost@evil.com:11434").is_err());
        assert!(parse_loopback_authority("http://169.254.169.254/latest").is_err());
        assert!(parse_loopback_authority("https://127.0.0.1:11434").is_err());
    }

    #[test]
    fn decodes_chunked_http_bodies() {
        let decoded = decode_http_body(
            "5\r\nhello\r\n6\r\n world\r\n0\r\n\r\n",
            "Transfer-Encoding: chunked\r\n",
        );
        assert_eq!(decoded, "hello world");
    }
}
