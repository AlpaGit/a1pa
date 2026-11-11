//! Whether a relay's host serves a bundle of the phone's web app (docs/MOBILE.md §2.1): the PC
//! asks before its pairing QR code opens the copy there, and falls back to its own local
//! address when the relay does not have its version.

use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::time::timeout;

use super::ws::{DialError, connect};
use crate::app;

/// A manifest is a couple of KiB; anything past this is not one.
const MAX_ANSWER: usize = 64 << 10;

/// Whether the host of `relay` (`wss://host`) serves bundle `id`: its manifest is there and
/// hashes to `id`. `Ok(false)` when the host says it has no such bundle (404); an error when it
/// can't be asked (network, TLS, another status), within `within`.
pub async fn app_on_relay(relay: &str, id: &str, within: Duration) -> Result<bool, DialError> {
    timeout(within, ask(relay, id))
        .await
        .map_err(|_| DialError::Timeout)?
}

async fn ask(relay: &str, id: &str) -> Result<bool, DialError> {
    let folder = app::app_url(relay, id).ok_or_else(|| DialError::Address(relay.to_string()))?;
    let url = format!("{folder}{}", app::MANIFEST);
    let (mut io, uri) = connect(&url).await?;
    let host = uri
        .authority()
        .map(|a| a.as_str())
        .ok_or_else(|| DialError::Address(relay.to_string()))?;
    // A query of its own each time: a cache on the way (a proxy's) never answers for the relay,
    // which ignores it.
    let mut fresh = [0u8; 8];
    getrandom::fill(&mut fresh).map_err(|e| DialError::Network(e.to_string()))?;
    // 16 hex digits, once per question.
    let fresh: String = fresh.iter().map(|b| format!("{b:02x}")).collect();
    let request = format!(
        "GET {}?fresh={fresh} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: a1pa\r\n\
         Accept: text/plain\r\nConnection: close\r\n\r\n",
        uri.path()
    );
    io.write_all(request.as_bytes())
        .await
        .map_err(|e| DialError::Network(e.to_string()))?;
    // One answer, read whole (the connection closes after it), a few KiB.
    let mut answer = Vec::with_capacity(4096);
    let mut chunk = [0u8; 4096];
    loop {
        match io.read(&mut chunk).await {
            Ok(0) => break,
            Ok(n) => answer.extend_from_slice(&chunk[..n]),
            // A TLS peer that closes without its notice still gave the whole answer.
            Err(_) if !answer.is_empty() => break,
            Err(e) => return Err(DialError::Network(e.to_string())),
        }
        if answer.len() > MAX_ANSWER {
            return Err(DialError::Network("answer too large".into()));
        }
    }
    let (status, body) = parse_answer(&answer)?;
    match status {
        200 => Ok(app::bundle_id(&body) == id),
        404 => Ok(false),
        other => Err(DialError::Status(other)),
    }
}

/// The status and the body of a whole HTTP/1.1 answer (a fixed length, chunks, or up to the
/// end of the connection).
fn parse_answer(raw: &[u8]) -> Result<(u16, Vec<u8>), DialError> {
    let broken = || DialError::Network("malformed answer".into());
    let mut headers = [httparse::EMPTY_HEADER; 64];
    let mut res = httparse::Response::new(&mut headers);
    let head = match res.parse(raw) {
        Ok(httparse::Status::Complete(n)) => n,
        _ => return Err(broken()),
    };
    let status = res.code.ok_or_else(broken)?;
    let header = |name: &str| {
        res.headers
            .iter()
            .find(|h| h.name.eq_ignore_ascii_case(name))
            .and_then(|h| std::str::from_utf8(h.value).ok())
    };
    let rest = &raw[head..];
    let chunked =
        header("Transfer-Encoding").is_some_and(|v| v.to_ascii_lowercase().contains("chunked"));
    let body = if chunked {
        unchunk(rest).ok_or_else(broken)?
    } else if let Some(len) = header("Content-Length").and_then(|v| v.trim().parse::<usize>().ok())
    {
        rest.get(..len).ok_or_else(broken)?.to_vec()
    } else {
        rest.to_vec()
    };
    Ok((status, body))
}

/// A chunked body put back together; None if it is cut short or malformed.
fn unchunk(mut rest: &[u8]) -> Option<Vec<u8>> {
    // The body, about the size of what was read.
    let mut out = Vec::with_capacity(rest.len());
    loop {
        let line_end = rest.windows(2).position(|w| w == b"\r\n")?;
        let size_text = std::str::from_utf8(&rest[..line_end]).ok()?;
        let size_text = size_text.split(';').next()?.trim();
        let size = usize::from_str_radix(size_text, 16).ok()?;
        rest = &rest[line_end + 2..];
        if size == 0 {
            return Some(out);
        }
        out.extend_from_slice(rest.get(..size)?);
        rest = rest.get(size..)?.strip_prefix(b"\r\n")?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_read_whole_whatever_their_framing() {
        let fixed = b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nhello";
        assert_eq!(parse_answer(fixed).unwrap(), (200, b"hello".to_vec()));
        let chunks = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3;x=1\r\nhel\r\n2\r\nlo\r\n0\r\n\r\n";
        assert_eq!(parse_answer(chunks).unwrap(), (200, b"hello".to_vec()));
        let to_end = b"HTTP/1.1 404 Not Found\r\nConnection: close\r\n\r\n";
        assert_eq!(parse_answer(to_end).unwrap(), (404, Vec::new()));
        let cut = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n9\r\nhel";
        assert!(parse_answer(cut).is_err());
        let short = b"HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\nhello";
        assert!(parse_answer(short).is_err());
        assert!(parse_answer(b"garbage").is_err());
    }
}
