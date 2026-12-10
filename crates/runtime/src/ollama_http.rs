use kuro_fetch_core::settings::is_valid_loopback_ollama_url;
use serde_json::Value;
use std::io::{ErrorKind, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::time::{Duration, Instant};

use crate::RuntimeError;

const MAX_OLLAMA_RESPONSE_BYTES: usize = 4 * 1024 * 1024;

fn parse_port(raw: &str) -> Result<u16, RuntimeError> {
    if raw.is_empty() || !raw.chars().all(|c| c.is_ascii_digit()) {
        return Err(RuntimeError::Validation(format!(
            "invalid Ollama port: {raw}"
        )));
    }
    raw.parse::<u16>()
        .ok()
        .filter(|&p| p > 0)
        .ok_or_else(|| RuntimeError::Validation(format!("invalid Ollama port: {raw}")))
}

fn parse_loopback_authority(raw: &str) -> Result<(String, String, u16, String), RuntimeError> {
    if !is_valid_loopback_ollama_url(raw) {
        return Err(RuntimeError::Validation(
            "Ollama URL must use loopback http://127.0.0.1 or http://localhost".to_string(),
        ));
    }
    let rest = raw.trim().strip_prefix("http://").unwrap_or("");
    let (authority, base_path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], rest[idx..].trim_end_matches('/').to_string()),
        None => (rest, String::new()),
    };
    let (connect_host, port) = if let Some(after) = authority.strip_prefix("[::1]") {
        let port = match after.strip_prefix(':') {
            Some(p) => parse_port(p)?,
            None => 11434,
        };
        ("::1".to_string(), port)
    } else {
        let (host, port_str) = match authority.split_once(':') {
            Some((h, p)) => (h, Some(p)),
            None => (authority, None),
        };
        let port = port_str.map(parse_port).transpose()?.unwrap_or(11434);
        let normalized = if host.eq_ignore_ascii_case("localhost") {
            "127.0.0.1"
        } else {
            host
        };
        (normalized.to_string(), port)
    };
    Ok((connect_host, authority.to_string(), port, base_path))
}

fn decode_chunked(bytes: &[u8]) -> Result<String, String> {
    let mut out = Vec::new();
    let mut pos = 0_usize;
    while pos < bytes.len() {
        let rel_end = bytes[pos..]
            .windows(2)
            .position(|w| w == b"\r\n")
            .ok_or("invalid Ollama chunked response: missing chunk header CRLF")?;
        let size_line = std::str::from_utf8(&bytes[pos..pos + rel_end]).unwrap_or("");
        let hex_part = size_line.split(';').next().unwrap_or("").trim();
        let len = usize::from_str_radix(hex_part, 16)
            .map_err(|_| "invalid Ollama chunked response: bad chunk size".to_string())?;
        pos += rel_end + 2;
        if len == 0 {
            return Ok(String::from_utf8_lossy(&out).to_string());
        }
        let end = pos
            .checked_add(len)
            .ok_or("invalid Ollama chunked response: chunk length overflow")?;
        let next_pos = end
            .checked_add(2)
            .ok_or("invalid Ollama chunked response: chunk length overflow")?;
        if next_pos > bytes.len() || &bytes[end..next_pos] != b"\r\n" {
            return Err(
                "invalid Ollama chunked response: truncated or malformed chunk".to_string(),
            );
        }
        out.extend_from_slice(&bytes[pos..end]);
        pos = next_pos;
    }
    Err("invalid Ollama chunked response: missing terminating zero chunk".to_string())
}

fn decode_http_body(raw_body: impl AsRef<[u8]>, headers: &str) -> Result<String, RuntimeError> {
    let bytes = raw_body.as_ref();
    let chunked = headers.lines().any(|l| {
        let low = l.to_ascii_lowercase();
        low.starts_with("transfer-encoding:") && low.contains("chunked")
    });
    if !chunked {
        return Ok(String::from_utf8_lossy(bytes).to_string());
    }
    decode_chunked(bytes).map_err(RuntimeError::Provider)
}

pub fn ollama_http_json(
    base_url: &str,
    path: &str,
    post_json: Option<&str>,
    timeout: Duration,
) -> Result<Value, RuntimeError> {
    ollama_http_json_cancellable(base_url, path, post_json, timeout, || false)
}

fn remaining_budget(deadline: Instant, timeout: Duration) -> Result<Duration, RuntimeError> {
    deadline
        .checked_duration_since(Instant::now())
        .filter(|d| !d.is_zero())
        .ok_or_else(|| RuntimeError::Timeout(format!("Ollama timed out after {timeout:?}")))
}

/// Read to EOF in slices of at most one second, so cancellation and the shared deadline are
/// noticed while Ollama is still generating.
fn read_response(
    stream: &mut TcpStream,
    deadline: Instant,
    timeout: Duration,
    mut is_cancelled: impl FnMut() -> bool,
) -> Result<Vec<u8>, RuntimeError> {
    let mut raw = Vec::new();
    let mut chunk = [0_u8; 8192];
    loop {
        if is_cancelled() {
            let _ = stream.shutdown(Shutdown::Both);
            return Err(RuntimeError::Cancelled);
        }
        let rem = match remaining_budget(deadline, timeout) {
            Ok(d) => d,
            Err(err) => {
                let _ = stream.shutdown(Shutdown::Both);
                return Err(err);
            }
        };
        let slice = rem
            .min(Duration::from_secs(1))
            .max(Duration::from_millis(1));
        stream
            .set_read_timeout(Some(slice))
            .map_err(|e| RuntimeError::Io(e.to_string()))?;
        match stream.read(&mut chunk) {
            Ok(0) => return Ok(raw),
            Ok(n) => {
                if raw.len().saturating_add(n) > MAX_OLLAMA_RESPONSE_BYTES {
                    let _ = stream.shutdown(Shutdown::Both);
                    return Err(RuntimeError::Provider(
                        "Ollama response exceeded size limit".to_string(),
                    ));
                }
                raw.extend_from_slice(&chunk[..n]);
            }
            Err(e)
                if matches!(
                    e.kind(),
                    ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted
                ) => {}
            Err(e) => return Err(RuntimeError::Io(e.to_string())),
        }
    }
}

pub fn ollama_http_json_cancellable(
    base_url: &str,
    path: &str,
    post_json: Option<&str>,
    timeout: Duration,
    mut is_cancelled: impl FnMut() -> bool,
) -> Result<Value, RuntimeError> {
    if !path.starts_with('/') || path.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(RuntimeError::Validation(
            "invalid Ollama request path".to_string(),
        ));
    }
    let (host, host_header, port, base_path) = parse_loopback_authority(base_url)?;
    if is_cancelled() {
        return Err(RuntimeError::Cancelled);
    }
    let deadline = Instant::now() + timeout;
    let connect_cap = remaining_budget(deadline, timeout)?
        .min(Duration::from_secs(3))
        .max(Duration::from_millis(1));
    let full_path = format!("{base_path}{path}");
    let addr = if host == "::1" {
        format!("[::1]:{port}")
    } else {
        format!("{host}:{port}")
    };
    let mut stream = TcpStream::connect_timeout(
        &addr
            .parse()
            .map_err(|e| RuntimeError::Validation(format!("invalid address {addr}: {e}")))?,
        connect_cap,
    )
    .map_err(|e| RuntimeError::Provider(format!("Ollama unreachable at {base_url}: {e}")))?;
    let write_cap = remaining_budget(deadline, timeout)?
        .min(Duration::from_secs(5))
        .max(Duration::from_millis(1));
    stream
        .set_write_timeout(Some(write_cap))
        .map_err(|e| RuntimeError::Io(e.to_string()))?;

    let req = if let Some(payload) = post_json {
        format!(
            "POST {full_path} HTTP/1.1\r\nHost: {host_header}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
            payload.len()
        )
    } else {
        format!("GET {full_path} HTTP/1.1\r\nHost: {host_header}\r\nConnection: close\r\n\r\n")
    };
    stream
        .write_all(req.as_bytes())
        .map_err(|e| RuntimeError::Io(e.to_string()))?;
    let raw = read_response(&mut stream, deadline, timeout, is_cancelled)?;

    let head_end = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| RuntimeError::Provider("invalid HTTP response from Ollama".to_string()))?;
    let head = String::from_utf8_lossy(&raw[..head_end]);
    let status_line = head.lines().next().unwrap_or("");
    let status_code = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0);
    let body_str = decode_http_body(&raw[head_end + 4..], &head)?;
    if !(200..300).contains(&status_code) {
        let preview: String = body_str.chars().take(180).collect();
        return Err(RuntimeError::Provider(format!(
            "Ollama HTTP {status_code}: {preview}"
        )));
    }
    serde_json::from_str(&body_str)
        .map_err(|e| RuntimeError::Provider(format!("invalid Ollama JSON: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_non_loopback_and_userinfo_urls() {
        assert!(parse_loopback_authority("http://127.0.0.1:11434").is_ok());
        assert!(parse_loopback_authority("http://127.0.0.1:11434/ollama").is_ok());
        assert!(parse_loopback_authority("http://localhost:11434").is_ok());
        assert!(parse_loopback_authority("http://[::1]:11434").is_ok());
        assert!(parse_loopback_authority("http://localhost@evil.com:11434").is_err());
        assert!(parse_loopback_authority("http://127.0.0.1:11434/?x=1").is_err());
        assert!(parse_loopback_authority("http://127.0.0.1:11434/#frag").is_err());
        assert!(parse_loopback_authority("http://169.254.169.254/latest").is_err());
        assert!(parse_loopback_authority("https://127.0.0.1:11434").is_err());
    }

    #[test]
    fn decodes_chunked_http_bodies_and_rejects_overflows() {
        let decoded = decode_http_body(
            "5\r\nhello\r\n6\r\n world\r\n0\r\n\r\n",
            "Transfer-Encoding: chunked\r\n",
        )
        .unwrap();
        assert_eq!(decoded, "hello world");

        assert!(decode_chunked(b"ffffffffffffffff\r\nabc\r\n0\r\n\r\n").is_err());
        assert!(decode_chunked(b"fffffffffffffffe\r\nabc\r\n").is_err());
    }

    #[test]
    fn silent_server_honours_cancel_and_deadline() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let started = Instant::now();

        let mut polls = 0;
        let cancelled =
            ollama_http_json_cancellable(&url, "/api/chat", None, Duration::from_secs(60), || {
                polls += 1;
                polls > 1
            });
        assert!(matches!(cancelled, Err(RuntimeError::Cancelled)));

        let expired = ollama_http_json(&url, "/api/tags", None, Duration::from_millis(50));
        assert!(matches!(expired, Err(RuntimeError::Timeout(_))));
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn rejects_plus_ports_malformed_paths_and_cancelled_before_connect() {
        assert!(parse_loopback_authority("http://127.0.0.1:+11434").is_err());
        assert!(parse_loopback_authority("http://[::1]:+11434").is_err());

        let pre_cancelled = ollama_http_json_cancellable(
            "http://127.0.0.1:1",
            "/api/tags",
            None,
            Duration::from_secs(1),
            || true,
        );
        assert!(matches!(pre_cancelled, Err(RuntimeError::Cancelled)));

        let injected = ollama_http_json_cancellable(
            "http://127.0.0.1:1",
            "/api/tags\r\nHost: evil",
            None,
            Duration::from_secs(1),
            || false,
        );
        assert!(matches!(injected, Err(RuntimeError::Validation(_))));
    }

    #[test]
    fn reports_http_errors_and_oversized_responses() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let srv = std::thread::spawn(move || {
            let (mut s1, _) = listener.accept().unwrap();
            let mut req_buf = [0_u8; 1024];
            let _ = s1.read(&mut req_buf);
            let _ = s1.write_all(
                b"HTTP/1.1 500 Internal Server Error\r\nContent-Length: 4\r\nConnection: close\r\n\r\nfail",
            );
            let _ = s1.shutdown(Shutdown::Both);
            drop(s1);
            let (mut s2, _) = listener.accept().unwrap();
            let _ = s2.read(&mut req_buf);
            let over = MAX_OLLAMA_RESPONSE_BYTES + 256;
            let header =
                format!("HTTP/1.1 200 OK\r\nContent-Length: {over}\r\nConnection: close\r\n\r\n");
            let _ = s2.write_all(header.as_bytes());
            let _ = s2.write_all(&vec![b'x'; over]);
            let _ = s2.shutdown(Shutdown::Both);
        });
        let err500 = ollama_http_json(&url, "/api/tags", None, Duration::from_secs(2)).unwrap_err();
        assert!(matches!(err500, RuntimeError::Provider(ref m) if m.contains("HTTP 500")));
        let err_big =
            ollama_http_json(&url, "/api/tags", None, Duration::from_secs(2)).unwrap_err();
        assert!(matches!(err_big, RuntimeError::Provider(ref m) if m.contains("size limit")));
        srv.join().unwrap();
    }
}
