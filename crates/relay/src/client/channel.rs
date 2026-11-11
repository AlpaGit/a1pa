//! A channel: one authenticated, end-to-end encrypted connection between the PC and a phone,
//! seen as a stream of opaque messages. Like a TCP connection: ordered, reliable, flushed before
//! it closes, and over when it breaks (the phone reconnects; the PC accepts it again). Reading
//! and writing run in their own tasks, so a side that is busy sending still reads, and both
//! sides waiting on each other never lock up.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::stream::{SplitSink, SplitStream};
use futures_util::{SinkExt, StreamExt};
use tokio::sync::mpsc;
use tokio::time::{Instant, MissedTickBehavior, interval_at, timeout};
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tokio_tungstenite::tungstenite::{Bytes, Message};
use tokio_util::sync::{CancellationToken, PollSender};

use super::channel_io::ChannelIo;
use super::ws::Ws;
use crate::e2e::{CloseReason, E2eError, MAX_RECORD, Opened, Opener, PublicKey, Sealer};

/// How a channel behaves.
#[derive(Clone, Debug)]
pub struct ChannelOptions {
    /// With nothing heard for this long, the connection is dead. Both sides ping a third of it.
    pub idle_timeout: Duration,
    /// A record the relay does not take for this long ends the connection.
    pub send_timeout: Duration,
    /// Largest message accepted from the peer.
    pub max_message: usize,
    /// Largest WebSocket frame accepted from the relay (a record is at most `MAX_RECORD`).
    pub max_frame: usize,
}

impl Default for ChannelOptions {
    fn default() -> ChannelOptions {
        ChannelOptions {
            idle_timeout: Duration::from_secs(75),
            send_timeout: Duration::from_secs(30),
            max_message: 64 << 20,
            max_frame: MAX_RECORD,
        }
    }
}

/// How a channel ended.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ChannelError {
    /// Closed normally, by this side or the peer.
    #[error("closed")]
    Closed,
    /// The PC does not (or no longer) accept this phone (said inside the encrypted channel).
    #[error("refused by the PC")]
    Refused,
    /// The relay or the network dropped the connection: reconnect.
    #[error("connection lost")]
    Lost { code: Option<u16>, reason: String },
    /// Nothing heard for the idle timeout: reconnect.
    #[error("nothing heard for too long")]
    Timeout,
    /// A record failed authentication (tampered, replayed, dropped or reordered), or broke the
    /// protocol: reconnect.
    #[error("a record failed authentication")]
    Tampered,
    /// The peer sent a message over the limit.
    #[error("a message over the limit")]
    TooLarge,
}

pub(crate) enum Outgoing {
    Message(Vec<u8>),
    Close(CloseReason),
}

pub(crate) struct Shared {
    end: Mutex<Option<ChannelError>>,
    /// The channel is over (any reason): both tasks stop.
    done: CancellationToken,
    /// Both halves were dropped: send what is queued, then close normally.
    stop: CancellationToken,
    senders_gone: AtomicBool,
    receiver_gone: AtomicBool,
}

impl Shared {
    fn finish(&self, why: ChannelError) {
        let mut end = self.end.lock().unwrap_or_else(|e| e.into_inner());
        if end.is_none() {
            *end = Some(why);
        }
        drop(end);
        self.done.cancel();
    }

    pub(crate) fn reason(&self) -> ChannelError {
        self.end
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .unwrap_or(ChannelError::Closed)
    }
}

/// Lives as long as one of the sender's clones.
pub(crate) struct SenderLife(Arc<Shared>);

impl Drop for SenderLife {
    fn drop(&mut self) {
        self.0.senders_gone.store(true, Ordering::SeqCst);
        if self.0.receiver_gone.load(Ordering::SeqCst) {
            self.0.stop.cancel();
        }
    }
}

/// The sending half (cheap to clone).
#[derive(Clone)]
pub struct ChannelSender {
    out: mpsc::Sender<Outgoing>,
    shared: Arc<Shared>,
    life: Arc<SenderLife>,
}

/// The receiving half.
pub struct ChannelReceiver {
    pub(crate) inc: mpsc::Receiver<Vec<u8>>,
    pub(crate) shared: Arc<Shared>,
}

/// Both halves, and who is on the other side.
pub struct Channel {
    sender: ChannelSender,
    receiver: ChannelReceiver,
    peer: PublicKey,
}

impl Channel {
    /// Runs a channel on a socket whose handshake (and, on the phone, the PC's ready record)
    /// went through.
    pub(crate) fn spawn(
        ws: Ws,
        (sealer, opener): (Sealer, Opener),
        peer: PublicKey,
        opts: &ChannelOptions,
    ) -> Channel {
        let (sink, stream) = ws.split();
        let shared = Arc::new(Shared {
            end: Mutex::new(None),
            done: CancellationToken::new(),
            stop: CancellationToken::new(),
            senders_gone: AtomicBool::new(false),
            receiver_gone: AtomicBool::new(false),
        });
        let (out_tx, out_rx) = mpsc::channel(16);
        let (inc_tx, inc_rx) = mpsc::channel(4);
        let idle = opts.idle_timeout;
        tokio::spawn(reader(stream, opener, inc_tx, shared.clone(), idle));
        let timing = (opts.send_timeout, opts.idle_timeout / 3);
        tokio::spawn(writer(sink, sealer, out_rx, shared.clone(), timing));
        Channel {
            sender: ChannelSender {
                out: out_tx,
                shared: shared.clone(),
                life: Arc::new(SenderLife(shared.clone())),
            },
            receiver: ChannelReceiver {
                inc: inc_rx,
                shared,
            },
            peer,
        }
    }

    /// The other side's static public key (a phone's on the PC, the PC's on a phone).
    pub fn peer(&self) -> PublicKey {
        self.peer
    }

    pub async fn send(&self, message: impl Into<Vec<u8>>) -> Result<(), ChannelError> {
        self.sender.send(message).await
    }

    pub async fn recv(&mut self) -> Result<Vec<u8>, ChannelError> {
        self.receiver.recv().await
    }

    /// Ends the channel after what is already queued, telling the peer why (inside the
    /// encrypted channel).
    pub async fn close(self, reason: CloseReason) {
        self.sender.close(reason).await;
    }

    pub fn split(self) -> (ChannelSender, ChannelReceiver) {
        (self.sender, self.receiver)
    }

    /// What ends this channel from elsewhere (a phone removed, a newer channel from the same
    /// phone), without keeping it open: dropping the channel's halves still closes it.
    pub fn closer(&self) -> ChannelCloser {
        ChannelCloser {
            // Shares: the writer's queue (a close goes after what is already queued) and the
            // channel's end; no `SenderLife`, so the closer never holds the channel open.
            out: self.sender.out.clone(),
            shared: Arc::clone(&self.sender.shared),
        }
    }

    /// The channel as a byte stream (`AsyncRead + AsyncWrite`; message boundaries are not kept),
    /// for a protocol that frames itself, like lines of JSON over TCP. A normal end reads as
    /// end of file, any other as an error. Shutting down the writing side keeps reading;
    /// dropping it closes the channel after what was written.
    pub fn into_io(self) -> ChannelIo {
        let ChannelSender { out, shared, life } = self.sender;
        ChannelIo::new(PollSender::new(out), self.receiver, shared, life)
    }
}

impl ChannelSender {
    /// Sends one message; waits while the relay is busy (back-pressure).
    pub async fn send(&self, message: impl Into<Vec<u8>>) -> Result<(), ChannelError> {
        if self.shared.done.is_cancelled() {
            return Err(self.shared.reason());
        }
        tokio::select! {
            sent = self.out.send(Outgoing::Message(message.into())) => {
                sent.map_err(|_| self.shared.reason())
            }
            _ = self.shared.done.cancelled() => Err(self.shared.reason()),
        }
    }

    /// Ends the channel after what is already queued, telling the peer why.
    pub async fn close(&self, reason: CloseReason) {
        close(&self.out, &self.shared, reason).await;
    }

    pub fn is_closed(&self) -> bool {
        self.shared.done.is_cancelled()
    }
}

/// See [`Channel::closer`].
// Clone: one closer per place that may end the channel (the engine keeps one per phone link).
#[derive(Clone)]
pub struct ChannelCloser {
    out: mpsc::Sender<Outgoing>,
    shared: Arc<Shared>,
}

impl ChannelCloser {
    /// Ends the channel after what is already queued, telling the peer why.
    pub async fn close(&self, reason: CloseReason) {
        close(&self.out, &self.shared, reason).await;
    }

    pub fn is_closed(&self) -> bool {
        self.shared.done.is_cancelled()
    }
}

impl ChannelReceiver {
    /// The next message; after the end, what was already received comes first, then the reason.
    pub async fn recv(&mut self) -> Result<Vec<u8>, ChannelError> {
        tokio::select! {
            biased;
            message = self.inc.recv() => message.ok_or_else(|| self.shared.reason()),
            _ = self.shared.done.cancelled() => {
                self.inc.try_recv().map_err(|_| self.shared.reason())
            }
        }
    }
}

impl Drop for ChannelReceiver {
    fn drop(&mut self) {
        self.shared.receiver_gone.store(true, Ordering::SeqCst);
        if self.shared.senders_gone.load(Ordering::SeqCst) {
            self.shared.stop.cancel();
        }
    }
}

/// Queues the end after what is already queued, and waits for it (5 s at most).
async fn close(out: &mpsc::Sender<Outgoing>, shared: &Shared, reason: CloseReason) {
    if shared.done.is_cancelled() {
        return;
    }
    let _ = timeout(Duration::from_secs(5), async {
        tokio::select! {
            _ = out.send(Outgoing::Close(reason)) => {}
            _ = shared.done.cancelled() => {}
        }
        shared.done.cancelled().await;
    })
    .await;
    shared.finish(ChannelError::Closed);
}

async fn reader(
    mut stream: SplitStream<Ws>,
    mut opener: Opener,
    inc: mpsc::Sender<Vec<u8>>,
    shared: Arc<Shared>,
    idle: Duration,
) {
    let end = loop {
        let frame = tokio::select! {
            _ = shared.done.cancelled() => return,
            frame = timeout(idle, stream.next()) => frame,
        };
        let message = match frame {
            Err(_) => break ChannelError::Timeout,
            Ok(None) => break lost(None, "connection lost"),
            Ok(Some(Err(e))) => break lost(None, &e.to_string()),
            Ok(Some(Ok(message))) => message,
        };
        match message {
            Message::Binary(record) => match opener.open(&record) {
                Ok(Opened::Message(m)) => {
                    // A dropped receiver just means nobody reads any more.
                    tokio::select! {
                        _ = inc.send(m) => {}
                        _ = shared.done.cancelled() => return,
                    }
                }
                Ok(Opened::Partial) => {}
                Ok(Opened::Close(CloseReason::Refused)) => break ChannelError::Refused,
                Ok(Opened::Close(_)) => break ChannelError::Closed,
                // A ready record comes once, before the channel starts.
                Ok(Opened::Ready) => break ChannelError::Tampered,
                Err(E2eError::TooLarge(_)) => break ChannelError::TooLarge,
                Err(_) => break ChannelError::Tampered,
            },
            Message::Close(frame) => {
                let (code, reason) = frame
                    .map(|f| (Some(u16::from(f.code)), f.reason.to_string()))
                    .unwrap_or((None, String::new()));
                break lost(code, &reason);
            }
            // The relay's notices and pings.
            Message::Text(_) | Message::Ping(_) | Message::Pong(_) | Message::Frame(_) => {}
        }
    };
    shared.finish(end);
}

fn lost(code: Option<u16>, reason: &str) -> ChannelError {
    ChannelError::Lost {
        code,
        reason: reason.to_string(),
    }
}

/// What the writer does next.
enum Next {
    Send(Outgoing),
    /// Both halves are gone: send everything already accepted, then close normally.
    Drain,
    Ping,
}

async fn writer(
    mut sink: SplitSink<Ws, Message>,
    mut sealer: Sealer,
    mut out: mpsc::Receiver<Outgoing>,
    shared: Arc<Shared>,
    (send_timeout, ping_every): (Duration, Duration),
) {
    // This side pings too, so that it hears from the relay (its pongs) even where the relay does
    // not ping on its own.
    let mut ping = interval_at(Instant::now() + ping_every, ping_every);
    ping.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut out_open = true;
    loop {
        let next = tokio::select! {
            biased;
            _ = shared.done.cancelled() => break,
            _ = shared.stop.cancelled() => Next::Drain,
            next = out.recv(), if out_open => match next {
                Some(next) => Next::Send(next),
                None => {
                    out_open = false;
                    continue;
                }
            },
            _ = ping.tick() => Next::Ping,
        };
        let mut batch = Vec::new();
        match next {
            Next::Send(outgoing) => batch.push(outgoing),
            Next::Ping => {}
            Next::Drain => {
                while let Ok(outgoing) = out.try_recv() {
                    batch.push(outgoing);
                }
                batch.push(Outgoing::Close(CloseReason::Normal));
            }
        }
        let mut frames = Vec::new();
        let mut closing = false;
        if batch.is_empty() {
            frames.push(Message::Ping(Bytes::new()));
        }
        for outgoing in batch {
            match outgoing {
                Outgoing::Message(m) => match sealer.seal_message(&m) {
                    Ok(records) => frames.extend(records.into_iter().map(Message::binary)),
                    Err(_) => {
                        shared.finish(lost(None, "message counter exhausted"));
                        break;
                    }
                },
                Outgoing::Close(reason) => {
                    if let Ok(record) = sealer.seal_close(reason) {
                        frames.push(Message::binary(record));
                    }
                    closing = true;
                    break;
                }
            }
        }
        for frame in frames {
            match timeout(send_timeout, sink.send(frame)).await {
                Ok(Ok(())) => {}
                Ok(Err(e)) => {
                    shared.finish(lost(None, &e.to_string()));
                    break;
                }
                Err(_) => {
                    shared.finish(lost(None, "the relay did not take what was sent"));
                    break;
                }
            }
        }
        if closing {
            shared.finish(ChannelError::Closed);
        }
        if shared.done.is_cancelled() {
            break;
        }
    }
    let frame = CloseFrame {
        code: CloseCode::Normal,
        reason: "".into(),
    };
    let _ = timeout(
        Duration::from_secs(1),
        sink.send(Message::Close(Some(frame))),
    )
    .await;
}
