//! A phone that reaches the PC straight, on a route of the PC's own (the local network,
//! Tailscale, a VPN: docs/MOBILE.md §3): the engine's server reads the request head, and the
//! socket gets the same handshake and records as through a relay. Confidentiality never
//! depends on HTTPS there: the page may well come over plain HTTP.

use std::time::Duration;

use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt};
use tokio::time::Instant;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::protocol::{Role, WebSocketConfig};

use super::admission::Admission;
use super::admit::admit;
use super::channel::ChannelOptions;
use super::pc::Accepted;
use super::ws::{Io, Ws};
use crate::e2e::KeyPair;
use crate::http::{Head, respond, switching_protocols, upgrade_key};

/// How a direct route behaves.
// Clone: each connection's task takes the server's options (a few durations and sizes).
#[derive(Clone, Debug)]
pub struct DirectOptions {
    /// Time a phone has to finish the handshake.
    pub handshake_timeout: Duration,
    pub channel: ChannelOptions,
}

impl Default for DirectOptions {
    fn default() -> DirectOptions {
        DirectOptions {
            handshake_timeout: Duration::from_secs(15),
            channel: ChannelOptions::default(),
        }
    }
}

/// Upgrades the request `head` read on `io` to a WebSocket and runs the PC's handshake on it:
/// the phone let in, or `None` (not an upgrade, refused, broken, too slow: answered or closed
/// here, and logged at debug level only).
pub async fn accept_direct<S>(
    mut io: S,
    head: Head,
    key: &KeyPair,
    admission: &dyn Admission,
    options: &DirectOptions,
) -> Option<Accepted>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let upgrade = match upgrade_key(&head) {
        Ok(upgrade) => upgrade,
        Err((status, reason)) => {
            let extra = [("Upgrade", "websocket"), ("Sec-WebSocket-Version", "13")];
            respond(&mut io, status, reason, &extra, "").await;
            return None;
        }
    };
    if io
        .write_all(switching_protocols(&upgrade).as_bytes())
        .await
        .is_err()
    {
        return None;
    }
    let max = options.channel.max_frame;
    let config = WebSocketConfig::default()
        .max_message_size(Some(max))
        .max_frame_size(Some(max));
    // Boxed: the channel runs on one socket type, whatever stream the route has (a relay's
    // TLS stream, or this server's TCP).
    let io: Box<dyn Io> = Box::new(io);
    let ws: Ws =
        WebSocketStream::from_partially_read(io, head.into_leftover(), Role::Server, Some(config))
            .await;
    let deadline = Instant::now() + options.handshake_timeout;
    match admit(ws, key, admission, &options.channel, deadline).await {
        Ok(accepted) => accepted,
        Err(e) => {
            tracing::debug!("a phone did not get in: {e}");
            None
        }
    }
}
