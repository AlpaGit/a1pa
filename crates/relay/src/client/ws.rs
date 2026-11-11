//! Opening a WebSocket to the relay: `ws://` on a local network or in tests, `wss://` through
//! [`super::tls`].

use std::time::Duration;

use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::{HeaderValue, Uri};
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::{WebSocketStream, client_async_with_config};

use crate::wire::OWNER_HEADER;

pub(crate) trait Io: AsyncRead + AsyncWrite + Unpin + Send {}

impl<T: AsyncRead + AsyncWrite + Unpin + Send> Io for T {}

pub(crate) type Ws = WebSocketStream<Box<dyn Io>>;

/// Why the relay could not be reached.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DialError {
    #[error("not a relay address: {0}")]
    Address(String),
    #[error("network: {0}")]
    Network(String),
    #[error("timed out")]
    Timeout,
    #[error("TLS: {0}")]
    Tls(String),
    /// The relay answered with an HTTP status instead of upgrading (403, 404, 429...).
    #[error("the relay answered {0}")]
    Status(u16),
    #[error("WebSocket: {0}")]
    WebSocket(String),
}

pub(crate) async fn dial(
    base: &str,
    path: &str,
    owner: Option<&str>,
    max_frame: usize,
    within: Duration,
) -> Result<Ws, DialError> {
    timeout(within, dial_now(base, path, owner, max_frame))
        .await
        .map_err(|_| DialError::Timeout)?
}

async fn dial_now(
    base: &str,
    path: &str,
    owner: Option<&str>,
    max_frame: usize,
) -> Result<Ws, DialError> {
    let url = format!("{}{path}", base.trim_end_matches('/'));
    let bad = || DialError::Address(base.to_string());
    let websocket = url
        .parse::<Uri>()
        .is_ok_and(|u| matches!(u.scheme_str(), Some("ws" | "wss")));
    if !websocket {
        return Err(bad());
    }
    let (io, _) = connect(&url).await.map_err(|e| match e {
        DialError::Address(_) => bad(),
        other => other,
    })?;
    let mut request = url.as_str().into_client_request().map_err(|_| bad())?;
    if let Some(owner) = owner {
        let value = HeaderValue::from_str(owner).map_err(|_| bad())?;
        request.headers_mut().insert(OWNER_HEADER, value);
    }
    let config = WebSocketConfig::default()
        .max_message_size(Some(max_frame))
        .max_frame_size(Some(max_frame));
    let (ws, _) = client_async_with_config(request, io, Some(config))
        .await
        .map_err(|e| match e {
            tokio_tungstenite::tungstenite::Error::Http(response) => {
                DialError::Status(response.status().as_u16())
            }
            other => DialError::WebSocket(other.to_string()),
        })?;
    Ok(ws)
}

/// A connection to the host of `url` (`ws://`, `wss://`, or their web twins `http://` and
/// `https://`), TLS done for the secure ones; the address parsed.
pub(crate) async fn connect(url: &str) -> Result<(Box<dyn Io>, Uri), DialError> {
    let bad = || DialError::Address(url.to_string());
    let uri: Uri = url.parse().map_err(|_| bad())?;
    let tls = match uri.scheme_str() {
        Some("wss" | "https") => true,
        Some("ws" | "http") => false,
        _ => return Err(bad()),
    };
    let host = uri.host().ok_or_else(bad)?;
    // Owned: the TLS name outlives the parsed address's borrow.
    let host = host
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_string();
    let port = uri.port_u16().unwrap_or(if tls { 443 } else { 80 });
    let tcp = TcpStream::connect((host.as_str(), port))
        .await
        .map_err(|e| DialError::Network(e.to_string()))?;
    let _ = tcp.set_nodelay(true);
    let io: Box<dyn Io> = if tls {
        super::tls::wrap(host, tcp).await?
    } else {
        Box::new(tcp)
    };
    Ok((io, uri))
}
