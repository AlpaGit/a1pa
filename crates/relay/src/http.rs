//! A request head read by hand, and the plain answers and the WebSocket upgrade that follow it:
//! the relay settles its routes, the owner proof and its limits before the upgrade, and the
//! engine's own server on the local network (docs/MOBILE.md §3) serves the web app and the same
//! end-to-end socket. No HTTP server dependency: `httparse` and tungstenite's handshake helper.

use std::fmt::Write as _;
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::handshake::derive_accept_key;

const MAX_HEAD: usize = 8 << 10;
// Browsers and proxies (Cloudflare adds its own, visitor location included) send many.
const MAX_HEADERS: usize = 96;

/// A request's head, and the bytes read after it.
pub struct Head {
    pub method: String,
    pub path: String,
    headers: Vec<(String, String)>,
    pub(crate) leftover: Vec<u8>,
}

impl Head {
    /// A header's value, by case-insensitive name.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    /// A header's last value: a proxy that adds a line puts its own last.
    pub fn header_last(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .rev()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    /// What the client sent after its head (the first WebSocket frames, often).
    pub fn into_leftover(self) -> Vec<u8> {
        self.leftover
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum HeadError {
    Closed,
    TooLarge,
    Malformed,
}

pub async fn read_head<S: AsyncRead + Unpin>(stream: &mut S) -> Result<Head, HeadError> {
    // One buffer per request, grown to the head's size (8 KiB at most); a head comes in a few
    // reads, so a buffer per read would cost more.
    let mut buf = Vec::with_capacity(1024);
    let mut chunk = [0u8; 1024];
    loop {
        let n = stream
            .read(&mut chunk)
            .await
            .map_err(|_| HeadError::Closed)?;
        if n == 0 {
            return Err(HeadError::Closed);
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(head) = parse_head(&buf)? {
            return Ok(head);
        }
        if buf.len() >= MAX_HEAD {
            return Err(HeadError::TooLarge);
        }
    }
}

/// A complete head (with the bytes after it), `None` while more is needed.
pub(crate) fn parse_head(buf: &[u8]) -> Result<Option<Head>, HeadError> {
    let mut headers = [httparse::EMPTY_HEADER; MAX_HEADERS];
    let mut req = httparse::Request::new(&mut headers);
    match req.parse(buf) {
        // Owned: the head outlives the read buffer (the upgrade takes the stream after it).
        Ok(httparse::Status::Complete(len)) => Ok(Some(Head {
            method: req.method.unwrap_or_default().to_string(),
            path: req.path.unwrap_or_default().to_string(),
            headers: req
                .headers
                .iter()
                .map(|h| {
                    let value = String::from_utf8_lossy(h.value).into_owned();
                    (h.name.to_string(), value)
                })
                .collect(),
            leftover: buf[len..].to_vec(),
        })),
        Ok(httparse::Status::Partial) => Ok(None),
        Err(httparse::Error::TooManyHeaders) => Err(HeadError::TooLarge),
        Err(_) => Err(HeadError::Malformed),
    }
}

/// Whether the head asks for a WebSocket at all (a page load does not).
pub fn wants_upgrade(head: &Head) -> bool {
    head.header("Upgrade").is_some()
}

/// The `Sec-WebSocket-Key` of a valid upgrade request, or the status that refuses it.
pub fn upgrade_key(head: &Head) -> Result<String, (u16, &'static str)> {
    let has_token = |name: &str, token: &str| {
        head.header(name)
            .is_some_and(|v| v.split(',').any(|t| t.trim().eq_ignore_ascii_case(token)))
    };
    if !has_token("Upgrade", "websocket") {
        return Err((426, "Upgrade Required"));
    }
    if !has_token("Connection", "upgrade") {
        return Err((400, "Bad Request"));
    }
    if head.header("Sec-WebSocket-Version").map(str::trim) != Some("13") {
        return Err((426, "Upgrade Required"));
    }
    match head.header("Sec-WebSocket-Key").map(str::trim) {
        Some(key) if !key.is_empty() => Ok(key.to_string()),
        _ => Err((400, "Bad Request")),
    }
}

/// The answer that upgrades to a WebSocket, for the request's key.
pub fn switching_protocols(key: &str) -> String {
    let accept = derive_accept_key(key.as_bytes());
    // Built once per upgrade, a hundred bytes.
    format!(
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
         Sec-WebSocket-Accept: {accept}\r\n\r\n"
    )
}

/// A plain answer, then the connection closes.
pub async fn respond<S: AsyncRead + AsyncWrite + Unpin>(
    stream: &mut S,
    status: u16,
    reason: &str,
    extra: &[(&str, &str)],
    body: &str,
) {
    respond_bytes(stream, status, reason, extra, body.as_bytes()).await;
}

/// [`respond`] with a body of any bytes (a file).
pub async fn respond_bytes<S: AsyncRead + AsyncWrite + Unpin>(
    stream: &mut S,
    status: u16,
    reason: &str,
    extra: &[(&str, &str)],
    body: &[u8],
) {
    // The head and the body in one buffer: one write, so a small answer leaves in one packet.
    let mut out = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    );
    for (name, value) in extra {
        let _ = write!(out, "{name}: {value}\r\n");
    }
    out.push_str("\r\n");
    let mut out = out.into_bytes();
    out.extend_from_slice(body);
    let _ = timeout(Duration::from_secs(5), async {
        let _ = stream.write_all(&out).await;
        let _ = stream.shutdown().await;
    })
    .await;
    linger(stream).await;
}

/// `304 Not Modified`, with no body and no length (the length a 304 carries would be the one of
/// the file it stands for).
pub async fn not_modified<S: AsyncRead + AsyncWrite + Unpin>(
    stream: &mut S,
    extra: &[(&str, &str)],
) {
    // One small head, written at once.
    let mut out = String::from("HTTP/1.1 304 Not Modified\r\nConnection: close\r\n");
    for (name, value) in extra {
        let _ = write!(out, "{name}: {value}\r\n");
    }
    out.push_str("\r\n");
    let _ = timeout(Duration::from_secs(5), async {
        let _ = stream.write_all(out.as_bytes()).await;
        let _ = stream.shutdown().await;
    })
    .await;
    linger(stream).await;
}

/// Reads (and drops) what the client still sends, a moment and a few KiB at most, so that the
/// answer is not lost to a reset when the request was not read in full.
async fn linger<S: AsyncRead + Unpin>(stream: &mut S) {
    let _ = timeout(Duration::from_secs(1), async {
        let mut sink = [0u8; 1024];
        for _ in 0..64 {
            match stream.read(&mut sink).await {
                Ok(n) if n > 0 => {}
                _ => break,
            }
        }
    })
    .await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heads_parse_in_pieces_and_keep_what_follows() {
        let raw = b"GET /health HTTP/1.1\r\nHost: x\r\nUpgrade: WebSocket\r\n\r\nrest";
        assert_eq!(parse_head(&raw[..20]).unwrap().map(|h| h.path), None);
        let head = parse_head(raw).unwrap().unwrap();
        assert_eq!(head.method, "GET");
        assert_eq!(head.path, "/health");
        assert_eq!(head.header("upgrade"), Some("WebSocket"));
        assert_eq!(head.leftover, b"rest");
        assert_eq!(
            parse_head(b"\x00\x01garbage\r\n\r\n").err(),
            Some(HeadError::Malformed)
        );
        let many: String = (0..100).map(|i| format!("X-{i}: y\r\n")).collect();
        let raw = format!("GET / HTTP/1.1\r\n{many}\r\n");
        assert_eq!(parse_head(raw.as_bytes()).err(), Some(HeadError::TooLarge));
    }

    #[test]
    fn upgrades_are_checked() {
        let head = |extra: &str| {
            let raw = format!("GET / HTTP/1.1\r\nHost: x\r\n{extra}\r\n");
            parse_head(raw.as_bytes()).unwrap().unwrap()
        };
        let good = "Upgrade: websocket\r\nConnection: keep-alive, Upgrade\r\n\
                    Sec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n";
        assert_eq!(
            upgrade_key(&head(good)).unwrap(),
            "dGhlIHNhbXBsZSBub25jZQ=="
        );
        assert!(wants_upgrade(&head(good)));
        assert!(!wants_upgrade(&head("")));
        assert_eq!(upgrade_key(&head("")).unwrap_err().0, 426);
        let no_conn = "Upgrade: websocket\r\nSec-WebSocket-Version: 13\r\n";
        assert_eq!(upgrade_key(&head(no_conn)).unwrap_err().0, 400);
        let old = "Upgrade: websocket\r\nConnection: upgrade\r\nSec-WebSocket-Version: 8\r\n";
        assert_eq!(upgrade_key(&head(old)).unwrap_err().0, 426);
    }
}
