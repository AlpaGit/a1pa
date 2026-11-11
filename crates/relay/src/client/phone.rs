//! The phone's side: what the web app does in JavaScript, written once here for the tests and as
//! its reference. Connect, say hello (the relay keeps it until the PC joins), read the welcome,
//! confirm, wait for the PC's ready record, and the channel is open.

use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use tokio::time::{Instant, timeout, timeout_at};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;

use super::channel::{Channel, ChannelOptions};
use super::ws::{self, DialError, Ws};
use crate::e2e::{
    CloseReason, E2eError, KeyPair, Opened, PairingToken, PhoneHandshake, PhoneOutcome, PublicKey,
};
use crate::wire::{self, Notice, SessionId, close};

/// How the phone's side behaves.
#[derive(Clone, Debug)]
pub struct PhoneOptions {
    /// How long to wait for a PC the relay says is away.
    pub wait: Duration,
    pub connect_timeout: Duration,
    /// Time the PC has to answer once it is there.
    pub handshake_timeout: Duration,
    pub channel: ChannelOptions,
}

impl Default for PhoneOptions {
    fn default() -> PhoneOptions {
        PhoneOptions {
            wait: Duration::from_secs(30),
            connect_timeout: Duration::from_secs(15),
            handshake_timeout: Duration::from_secs(15),
            channel: ChannelOptions::default(),
        }
    }
}

/// Why the phone could not get in. Only `Refused` (said by the PC itself, authenticated) and,
/// after a few tries, `HandshakeFailed` or `NotThePc` call for the user (scan a new QR code);
/// everything else is retried quietly.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ConnectError {
    #[error("the PC refused this phone")]
    Refused,
    #[error("the PC is not connected to the relay")]
    PcOffline,
    /// The PC could not open the hello: its key is not the QR code's any more.
    #[error("the PC could not read this phone's hello")]
    HandshakeFailed,
    /// The welcome did not open: whoever answered is not the PC of the QR code.
    #[error("the answer did not come from the PC of the QR code")]
    NotThePc,
    #[error("relay: {0}")]
    Relay(DialError),
    #[error("connection lost")]
    Lost { code: Option<u16>, reason: String },
    #[error("timed out")]
    Timeout,
    #[error("{0}")]
    E2e(E2eError),
}

/// Connects to the PC through the relay. `token` is the QR code's token until a first connection
/// succeeded (the PC's ready record came), `None` after that.
pub async fn connect_phone(
    relay: &str,
    session: &SessionId,
    pc: &PublicKey,
    phone: &KeyPair,
    token: Option<&PairingToken>,
    opts: &PhoneOptions,
) -> Result<Channel, ConnectError> {
    connect_phone_at(relay, &wire::phone_path(session), pc, phone, token, opts).await
}

/// [`connect_phone`] at a socket of the PC's own (`ws://host:port` and `/ws` on a local network
/// route), or any path: the same handshake and records.
pub async fn connect_phone_at(
    base: &str,
    path: &str,
    pc: &PublicKey,
    phone: &KeyPair,
    token: Option<&PairingToken>,
    opts: &PhoneOptions,
) -> Result<Channel, ConnectError> {
    let max = opts.channel.max_frame;
    let mut ws = ws::dial(base, path, None, max, opts.connect_timeout)
        .await
        .map_err(ConnectError::Relay)?;
    let (state, hello) = PhoneHandshake::start(phone, pc, token).map_err(ConnectError::E2e)?;
    ws.send(Message::binary(hello))
        .await
        .map_err(|e| lost(None, &e.to_string()))?;
    let mut wait = Waiting {
        deadline: Instant::now() + opts.handshake_timeout,
        extra: Some(opts.wait + opts.handshake_timeout),
    };
    let welcome = next_binary(&mut ws, &mut wait).await?;
    let (confirm, keys) = match state.finish(&welcome) {
        Ok(PhoneOutcome::Accepted { confirm, keys }) => (confirm, keys),
        Ok(PhoneOutcome::Refused) => {
            close_ws(&mut ws).await;
            return Err(ConnectError::Refused);
        }
        Err(_) => {
            close_ws(&mut ws).await;
            return Err(ConnectError::NotThePc);
        }
    };
    ws.send(Message::binary(confirm))
        .await
        .map_err(|e| lost(None, &e.to_string()))?;
    // The PC's ready record says the phone is in for good (its token spent, the phone
    // remembered). Until then, the caller keeps the token: a connection lost here comes back
    // with it, and gets in.
    let (sealer, mut opener) = keys.split(opts.channel.max_message);
    let mut wait = Waiting {
        deadline: Instant::now() + opts.handshake_timeout,
        extra: None,
    };
    let ready = next_binary(&mut ws, &mut wait).await?;
    match opener.open(&ready) {
        Ok(Opened::Ready) => Ok(Channel::spawn(ws, (sealer, opener), *pc, &opts.channel)),
        Ok(Opened::Close(CloseReason::Refused)) => {
            close_ws(&mut ws).await;
            Err(ConnectError::Refused)
        }
        Ok(_) | Err(_) => {
            close_ws(&mut ws).await;
            Err(ConnectError::NotThePc)
        }
    }
}

/// How long to wait for the PC's next frame; `extra` is the longer wait granted once, when the
/// relay says the PC is away.
struct Waiting {
    deadline: Instant,
    extra: Option<Duration>,
}

/// The next binary frame from the PC, through the relay's notices and closes.
async fn next_binary(ws: &mut Ws, wait: &mut Waiting) -> Result<Vec<u8>, ConnectError> {
    let mut waited = false;
    loop {
        let frame = match timeout_at(wait.deadline, ws.next()).await {
            Err(_) if waited => return Err(ConnectError::PcOffline),
            Err(_) => return Err(ConnectError::Timeout),
            Ok(None) => return Err(lost(None, "connection lost")),
            Ok(Some(Err(e))) => return Err(lost(None, &e.to_string())),
            Ok(Some(Ok(frame))) => frame,
        };
        match frame {
            Message::Binary(bytes) => return Ok(bytes.to_vec()),
            Message::Text(text) => {
                if Notice::parse(text.as_str()) == Some(Notice::Wait)
                    && let Some(extra) = wait.extra.take()
                {
                    waited = true;
                    wait.deadline = Instant::now() + extra;
                }
            }
            Message::Close(frame) => {
                let code = frame.as_ref().map(|f| u16::from(f.code));
                return Err(match code {
                    Some(close::HANDSHAKE_FAILED) => ConnectError::HandshakeFailed,
                    Some(close::WAIT_TIMEOUT) => ConnectError::PcOffline,
                    _ => lost(
                        code,
                        &frame.map(|f| f.reason.to_string()).unwrap_or_default(),
                    ),
                });
            }
            Message::Ping(_) | Message::Pong(_) | Message::Frame(_) => {}
        }
    }
}

fn lost(code: Option<u16>, reason: &str) -> ConnectError {
    ConnectError::Lost {
        code,
        reason: reason.to_string(),
    }
}

async fn close_ws(ws: &mut Ws) {
    let frame = CloseFrame {
        code: close::NORMAL.into(),
        reason: "".into(),
    };
    let _ = timeout(Duration::from_secs(1), ws.close(Some(frame))).await;
}
