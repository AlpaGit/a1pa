//! The PC's side of the handshake on a phone's socket, wherever the socket comes from: a data
//! socket opened on a relay (`pc`), or one the engine's own server accepted on a local network
//! (`direct`). The same decisions either way (docs/MOBILE.md §8.4).

use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use tokio::time::{Instant, timeout, timeout_at};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;

use super::admission::Admission;
use super::channel::{Channel, ChannelOptions};
use super::pc::Accepted;
use super::ws::{DialError, Ws};
use crate::e2e::{self, CloseReason, E2eError, KeyPair, Status};
use crate::wire::close;

/// Why a phone did not get in (for debug logs only).
#[derive(Debug, thiserror::Error)]
pub(crate) enum JoinError {
    #[error("{0}")]
    Dial(#[from] DialError),
    #[error("handshake: {0}")]
    Handshake(#[from] E2eError),
    #[error("the phone went away")]
    Lost,
    #[error("the phone took too long")]
    Timeout,
}

/// Runs the handshake on a phone's socket until `deadline`: the phone let in, or `None` if it
/// was refused (told inside the encrypted channel, so only the real phone reads it).
pub(crate) async fn admit(
    mut ws: Ws,
    key: &KeyPair,
    admission: &dyn Admission,
    options: &ChannelOptions,
    deadline: Instant,
) -> Result<Option<Accepted>, JoinError> {
    let hello = next_binary(&mut ws, deadline).await?;
    let hello = match e2e::read_hello(key, &hello) {
        Ok(hello) => hello,
        Err(e) => {
            // Said in clear to the phone: its QR code no longer matches this PC.
            close_ws(&mut ws, close::HANDSHAKE_FAILED, "handshake failed").await;
            return Err(e.into());
        }
    };
    let phone = hello.phone();
    let known = admission.knows(&phone);
    let token = match known {
        true => None,
        false => hello.token().filter(|t| admission.token_valid(t)),
    };
    let status = match known || token.is_some() {
        true => Status::Accepted,
        false => Status::Refused,
    };
    let (welcome, pending) = hello.answer(key, status)?;
    ws.send(Message::binary(welcome))
        .await
        .map_err(|_| JoinError::Lost)?;
    if status == Status::Refused {
        tracing::info!("a phone that is not paired was refused");
        close_ws(&mut ws, close::NORMAL, "").await;
        return Ok(None);
    }
    let confirm = next_binary(&mut ws, deadline).await?;
    let keys = match pending.confirm(&confirm) {
        Ok(keys) => keys,
        Err(e) => {
            // Not the QR code's fault (the phone read the welcome): a plain protocol close.
            close_ws(&mut ws, close::POLICY, "handshake failed").await;
            return Err(e.into());
        }
    };
    let (mut sealer, opener) = keys.split(options.max_message);
    // Decided for good now: a known phone must still be known (removed meanwhile: refused); a
    // token is spent now, and if another connection of this same phone spent it first, the
    // phone is known anyway.
    let redeemed = token.as_ref().is_some_and(|t| admission.redeem(t, &phone));
    if !redeemed && !admission.knows(&phone) {
        // Removed meanwhile, or another phone used this QR code first: say so inside the
        // channel, then leave.
        if let Ok(record) = sealer.seal_close(CloseReason::Refused) {
            let _ = ws.send(Message::binary(record)).await;
        }
        close_ws(&mut ws, close::NORMAL, "").await;
        return Ok(None);
    }
    let ready = sealer.seal_ready()?;
    ws.send(Message::binary(ready))
        .await
        .map_err(|_| JoinError::Lost)?;
    let channel = Channel::spawn(ws, (sealer, opener), phone, options);
    Ok(Some(Accepted {
        channel,
        phone,
        newly_paired: redeemed,
    }))
}

/// The next binary frame (pings and notices skipped).
async fn next_binary(ws: &mut Ws, deadline: Instant) -> Result<Vec<u8>, JoinError> {
    loop {
        match timeout_at(deadline, ws.next()).await {
            Err(_) => return Err(JoinError::Timeout),
            // Copied out of the frame: two small handshake messages per phone.
            Ok(Some(Ok(Message::Binary(bytes)))) => return Ok(bytes.to_vec()),
            Ok(Some(Ok(Message::Close(_)))) | Ok(Some(Err(_))) | Ok(None) => {
                return Err(JoinError::Lost);
            }
            Ok(Some(Ok(_))) => {}
        }
    }
}

async fn close_ws(ws: &mut Ws, code: u16, reason: &'static str) {
    let frame = CloseFrame {
        code: code.into(),
        reason: reason.into(),
    };
    let _ = timeout(Duration::from_secs(1), ws.close(Some(frame))).await;
}
