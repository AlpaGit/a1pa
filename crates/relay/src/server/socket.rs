//! One upgraded socket: a writer task fed by an [`Outbox`] whose queue is bounded in bytes, so a
//! sender waits for a slow receiver instead of filling the relay's memory, and a receiver that
//! takes nothing for too long is dropped. Each socket has its own budget and nothing is shared:
//! one socket that never reads cannot hold back any other. The writer also pings, so that
//! proxies (Cloudflare cuts after 100 s of silence) and dead peers are both handled.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;

use futures_util::stream::{SplitSink, SplitStream};
use futures_util::{SinkExt, StreamExt};
use tokio::net::TcpStream;
use tokio::sync::{OwnedSemaphorePermit, Semaphore, mpsc};
use tokio::time::{Instant, interval_at, timeout, timeout_at};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tokio_tungstenite::tungstenite::{Bytes, Message, Utf8Bytes};
use tokio_util::sync::CancellationToken;

use super::State;
use crate::wire::{Notice, close};

pub(crate) type Ws = WebSocketStream<TcpStream>;
pub(crate) type Rx = SplitStream<Ws>;

/// How long a closing socket waits for the peer's close frame before letting go.
#[cfg(not(test))]
const LINGER: Duration = Duration::from_secs(2);
/// The tests' peers on loopback answer at once: the ones that never answer on purpose are let
/// go sooner, so a test about it takes a moment, not seconds.
#[cfg(test)]
const LINGER: Duration = Duration::from_millis(500);

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

/// What a frame costs in a queue: its bytes, plus a little so that floods of tiny frames count
/// too.
pub(crate) fn cost(len: usize) -> usize {
    len.saturating_add(64)
}

/// Bytes queued right now, all sockets together (for `/health`; it limits nothing).
#[derive(Default)]
pub(crate) struct Queued(AtomicUsize);

impl Queued {
    pub fn bytes(&self) -> usize {
        self.0.load(Ordering::Relaxed)
    }
}

enum Out {
    Frame(Message, Option<Permit>),
    Close(u16, Utf8Bytes),
}

/// Room taken in one socket's queue, given back once the frame is written.
struct Permit {
    _own: OwnedSemaphorePermit,
    n: usize,
    queued: Arc<Queued>,
}

impl Drop for Permit {
    fn drop(&mut self) {
        self.queued.0.fetch_sub(self.n, Ordering::Relaxed);
    }
}

/// Why a frame could not be queued.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SendError {
    /// The receiver did not make room for `send_timeout`.
    Slow,
    /// The receiver's socket is gone.
    Gone,
}

/// The way into a socket's writer. Cheap to clone; the writer ends when every clone is gone or
/// after it sent a close frame.
#[derive(Clone)]
pub(crate) struct Outbox {
    id: u64,
    tx: mpsc::UnboundedSender<Out>,
    own: Arc<Semaphore>,
    queued: Arc<Queued>,
    closing: CancellationToken,
}

impl Outbox {
    pub fn id(&self) -> u64 {
        self.id
    }

    fn permit(&self, own: OwnedSemaphorePermit, n: usize) -> Permit {
        self.queued.0.fetch_add(n, Ordering::Relaxed);
        Permit {
            _own: own,
            n,
            queued: self.queued.clone(),
        }
    }

    /// Queues a frame, waiting up to `wait` for room in this socket's own queue.
    pub async fn send(&self, message: Message, wait: Duration) -> Result<(), SendError> {
        let n = cost(message.len());
        let permits = u32::try_from(n).map_err(|_| SendError::Slow)?;
        let own = timeout(wait, self.own.clone().acquire_many_owned(permits))
            .await
            .map_err(|_| SendError::Slow)?
            .map_err(|_| SendError::Gone)?;
        let permit = self.permit(own, n);
        self.tx
            .send(Out::Frame(message, Some(permit)))
            .map_err(|_| SendError::Gone)
    }

    /// Queues one of the relay's notices; a socket with no room even for that is too slow.
    pub fn notice(&self, notice: &Notice) {
        let message = Message::text(notice.to_json());
        let n = cost(message.len());
        let own = u32::try_from(n)
            .ok()
            .and_then(|p| self.own.clone().try_acquire_many_owned(p).ok());
        match own {
            Some(own) => {
                let permit = self.permit(own, n);
                let _ = self.tx.send(Out::Frame(message, Some(permit)));
            }
            None => self.close(close::TRY_LATER, "too slow"),
        }
    }

    /// Sends a close frame after what is already queued, then ends the socket.
    pub fn close(&self, code: u16, reason: impl Into<Utf8Bytes>) {
        let _ = self.tx.send(Out::Close(code, reason.into()));
    }

    /// Cancelled once the writer is done (close sent, peer gone or too slow).
    pub fn closing(&self) -> &CancellationToken {
        &self.closing
    }
}

/// Splits an upgraded socket: its outbox (with a running writer) and its reading half.
pub(crate) fn start(ws: Ws, state: &State) -> (Outbox, Rx) {
    let (sink, stream) = ws.split();
    let (tx, rx) = mpsc::unbounded_channel();
    // At least one frame of the largest size must always fit.
    let own_bytes = state.config.queue_bytes.max(cost(state.config.max_frame));
    let outbox = Outbox {
        id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
        tx,
        own: Arc::new(Semaphore::new(own_bytes.min(Semaphore::MAX_PERMITS))),
        queued: state.queued.clone(),
        closing: CancellationToken::new(),
    };
    tokio::spawn(writer(
        sink,
        rx,
        state.config.ping_interval,
        state.config.send_timeout,
        outbox.closing.clone(),
    ));
    (outbox, stream)
}

async fn writer(
    mut sink: SplitSink<Ws, Message>,
    mut rx: mpsc::UnboundedReceiver<Out>,
    ping_every: Duration,
    send_timeout: Duration,
    closing: CancellationToken,
) {
    let mut ping = interval_at(Instant::now() + ping_every, ping_every);
    ping.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        let (message, permit) = tokio::select! {
            out = rx.recv() => match out {
                Some(Out::Frame(m, p)) => (m, p),
                Some(Out::Close(code, reason)) => {
                    let frame = CloseFrame { code: CloseCode::from(code), reason };
                    let _ = timeout(LINGER, sink.send(Message::Close(Some(frame)))).await;
                    break;
                }
                None => break,
            },
            _ = ping.tick() => (Message::Ping(Bytes::new()), None),
        };
        let sent = timeout(send_timeout, sink.send(message)).await;
        drop(permit);
        if !matches!(sent, Ok(Ok(()))) {
            break;
        }
    }
    closing.cancel();
}

/// Why reading stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Ended {
    /// Nothing at all for the idle timeout.
    Idle,
    /// A frame over the size limit.
    TooBig,
    /// The peer is gone or broke the protocol.
    Gone,
}

impl Ended {
    /// Closes `out` with the code that says why, when there is still someone to tell.
    pub fn tell(self, out: &Outbox) {
        match self {
            Ended::Idle => out.close(close::IDLE, "nothing heard"),
            Ended::TooBig => out.close(close::TOO_BIG, "frame too large"),
            Ended::Gone => {}
        }
    }
}

/// The next frame before `deadline` (pushed back by the caller each time one comes), or why
/// there is none.
pub(crate) async fn next(rx: &mut Rx, deadline: Instant) -> Result<Message, Ended> {
    match timeout_at(deadline, rx.next()).await {
        Ok(Some(Ok(message))) => Ok(message),
        Ok(Some(Err(tokio_tungstenite::tungstenite::Error::Capacity(_)))) => Err(Ended::TooBig),
        Ok(Some(Err(_))) | Ok(None) => Err(Ended::Gone),
        Err(_) => Err(Ended::Idle),
    }
}

/// After the writer closed: reads (and drops) until the peer's close frame, briefly, so that
/// our close frame is not lost to a reset. After a frame over the limit, nothing more is read
/// (the WebSocket layer would buffer that frame whole, limit or not): the socket is only held a
/// moment, the kernel's window holding the sender back, so that our close frame gets there.
pub(crate) async fn linger(rx: &mut Rx, ended: Option<Ended>) {
    if ended == Some(Ended::TooBig) {
        tokio::time::sleep(LINGER / 4).await;
        return;
    }
    let _ = timeout(LINGER, async {
        while let Some(Ok(m)) = rx.next().await {
            if m.is_close() {
                break;
            }
        }
    })
    .await;
}
