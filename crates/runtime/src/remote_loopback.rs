//! RFC 8252 loopback redirect: a one-shot listener on 127.0.0.1 that receives the browser's
//! authorization response, checks `state` and `iss`, and hands back the code.

use std::io::{ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::{Duration, Instant};

use crate::RuntimeError;
use crate::ai_process::RunTicket;
use crate::mcp_discovery::scrub::percent_decode_once;

const CALLBACK_PATH: &str = "/callback";
const WAIT: Duration = Duration::from_secs(300);
const TICK: Duration = Duration::from_millis(50);
/// Absolute limit for one browser connection to send its request line.
const REQUEST_WAIT: Duration = Duration::from_secs(5);
const MAX_REQUEST: usize = 16 * 1024;

pub(crate) struct Loopback {
    listener: TcpListener,
    pub(crate) redirect_uri: String,
}

/// What the authorization response must carry.
pub(crate) struct Expect<'a> {
    pub(crate) state: &'a str,
    pub(crate) issuer: &'a str,
    pub(crate) iss_required: bool,
}

fn page(status: &str, message: &str) -> String {
    let body = format!(
        "<!doctype html><meta charset=\"utf-8\"><title>Kuro Fetch</title>\
         <body style=\"font:16px -apple-system,sans-serif;margin:3em\"><p>{message}</p></body>"
    );
    format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\n\
         Cache-Control: no-store\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

/// Same-length comparison without early exit.
fn same_secret(a: &str, b: &str) -> bool {
    a.len() == b.len()
        && a.bytes()
            .zip(b.bytes())
            .fold(0u8, |acc, (x, y)| acc | (x ^ y))
            == 0
}

/// Reads one request line within an absolute deadline, checking for Cancel between short reads,
/// so a slow or idle connection can neither hold the listener nor outlive a cancelled sign-in.
fn read_request_target(
    stream: &mut TcpStream,
    ticket: &RunTicket,
    until: Instant,
) -> Result<Option<String>, RuntimeError> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 2048];
    while !buf.windows(4).any(|w| w == b"\r\n\r\n") && buf.len() < MAX_REQUEST {
        ticket.check()?;
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() || stream.set_read_timeout(Some(left.min(TICK))).is_err() {
            return Ok(None);
        }
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
            Err(e)
                if matches!(
                    e.kind(),
                    ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted
                ) => {}
            Err(_) => return Ok(None),
        }
    }
    let text = String::from_utf8_lossy(&buf);
    let Some(line) = text.lines().next() else {
        return Ok(None);
    };
    let mut parts = line.split_whitespace();
    Ok((parts.next() == Some("GET"))
        .then(|| parts.next().map(str::to_string))
        .flatten())
}

/// What one browser request to the loopback listener means.
enum Callback {
    Code(String),
    /// The real authorization response, saying the user declined or the server refused.
    Denied,
    /// Wrong path, wrong state or issuer, or no code: answered with 400 and ignored.
    Invalid,
}

fn query_value(query: &str, key: &str) -> Option<String> {
    query.split('&').find_map(|pair| {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        (k == key).then(|| percent_decode_once(&v.replace('+', " ")))
    })
}

impl Loopback {
    /// Binds 127.0.0.1, preferring the port of an earlier registration when it is free.
    pub(crate) fn bind(preferred_port: Option<u16>) -> Result<Self, RuntimeError> {
        let listener = preferred_port
            .and_then(|p| TcpListener::bind(("127.0.0.1", p)).ok())
            .map_or_else(|| TcpListener::bind(("127.0.0.1", 0)), Ok)
            .map_err(|_| RuntimeError::Io("Could not start the sign-in helper.".into()))?;
        listener
            .set_nonblocking(true)
            .map_err(|_| RuntimeError::Io("Could not start the sign-in helper.".into()))?;
        let port = listener
            .local_addr()
            .map_err(|_| RuntimeError::Io("Could not start the sign-in helper.".into()))?
            .port();
        Ok(Self {
            listener,
            redirect_uri: format!("http://127.0.0.1:{port}{CALLBACK_PATH}"),
        })
    }

    /// Waits for the browser's redirect and returns the authorization code. Requests that are not
    /// a valid response to this sign-in get a 400 and are ignored; waiting continues until one
    /// valid response, the overall timeout, or Cancel.
    pub(crate) fn wait(&self, ticket: &RunTicket, expect: &Expect) -> Result<String, RuntimeError> {
        let deadline = Instant::now() + WAIT;
        loop {
            ticket.check()?;
            if Instant::now() >= deadline {
                return Err(RuntimeError::Timeout(
                    "Sign-in timed out. Try connecting again.".into(),
                ));
            }
            let mut stream = match self.listener.accept() {
                Ok((stream, _)) => stream,
                Err(e) if e.kind() == ErrorKind::WouldBlock => {
                    std::thread::sleep(TICK);
                    continue;
                }
                Err(_) => continue,
            };
            let _ = stream.set_nonblocking(false);
            let until = (Instant::now() + REQUEST_WAIT).min(deadline);
            let Some(target) = read_request_target(&mut stream, ticket, until)? else {
                continue;
            };
            match Self::judge(&target, expect) {
                Callback::Code(code) => {
                    let msg =
                        "You are signed in. You can close this tab and go back to Kuro Fetch.";
                    let _ = stream.write_all(page("200 OK", msg).as_bytes());
                    return Ok(code);
                }
                Callback::Denied => {
                    let msg = "Sign-in did not finish. Go back to Kuro Fetch and try again.";
                    let _ = stream.write_all(page("200 OK", msg).as_bytes());
                    return Err(RuntimeError::Provider(
                        "Sign-in was cancelled or not allowed.".into(),
                    ));
                }
                Callback::Invalid => {
                    let msg = "This sign-in link is not valid for Kuro Fetch.";
                    let _ = stream.write_all(page("400 Bad Request", msg).as_bytes());
                }
            }
        }
    }

    fn judge(target: &str, expect: &Expect) -> Callback {
        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        if path != CALLBACK_PATH {
            return Callback::Invalid;
        }
        let state_ok = query_value(query, "state").is_some_and(|s| same_secret(&s, expect.state));
        let iss_ok = match query_value(query, "iss") {
            Some(iss) => iss == expect.issuer,
            None => !expect.iss_required,
        };
        if !state_ok || !iss_ok {
            return Callback::Invalid;
        }
        if query_value(query, "error").is_some() {
            return Callback::Denied;
        }
        query_value(query, "code")
            .filter(|c| !c.is_empty() && c.len() <= 4096)
            .map_or(Callback::Invalid, Callback::Code)
    }
}
