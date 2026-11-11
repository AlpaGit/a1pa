//! The PC's side: keeps a control socket open on the relay (reconnecting forever, with backoff),
//! opens one data socket per waiting phone, runs the handshake, and hands the engine each phone
//! it lets in as a [`Channel`], like a listener hands out connections.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use tokio::sync::{mpsc, watch};
use tokio::time::{Instant, MissedTickBehavior, interval_at, sleep, timeout, timeout_at};
use tokio_tungstenite::tungstenite::{Bytes, Message};
use tokio_util::sync::CancellationToken;

use super::admission::Admission;
use super::admit::{JoinError, admit};
use super::channel::{Channel, ChannelOptions};
use super::ws::{self, DialError, Ws};
use crate::e2e::{PcIdentity, PublicKey};
use crate::wire::{self, Notice};

/// How the PC's endpoint behaves.
#[derive(Clone, Debug)]
pub struct PcOptions {
    /// The relay's address (a setting): `wss://host[:port][/prefix]`.
    pub relay: String,
    pub connect_timeout: Duration,
    /// Time a phone has to finish the handshake.
    pub handshake_timeout: Duration,
    /// With nothing heard on the control socket for this long (the relay pings every 30 s),
    /// it is dead: reconnect.
    pub idle_timeout: Duration,
    /// First and longest wait between two attempts to reach the relay.
    pub retry_min: Duration,
    pub retry_max: Duration,
    pub channel: ChannelOptions,
}

impl Default for PcOptions {
    fn default() -> PcOptions {
        PcOptions {
            relay: wire::DEFAULT_RELAY.to_string(),
            connect_timeout: Duration::from_secs(15),
            handshake_timeout: Duration::from_secs(15),
            idle_timeout: Duration::from_secs(75),
            retry_min: Duration::from_millis(500),
            retry_max: Duration::from_secs(30),
            channel: ChannelOptions::default(),
        }
    }
}

/// Where the endpoint stands with the relay (for a calm line in the settings).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PcStatus {
    Connecting,
    /// Registered: phones can join.
    Online,
    /// The relay is out of reach; the endpoint tries again by itself.
    Retrying,
    /// The relay address in the settings is not one (`wss://host[:port]`): only the user can
    /// fix it.
    BadAddress,
}

/// A phone the PC let in. A newer one for the same phone key means that phone reconnected: its
/// older channel, if still open, is stale (it ends by itself within the idle timeout) and is
/// best closed at once.
pub struct Accepted {
    pub channel: Channel,
    pub phone: PublicKey,
    /// Paired just now, with a one-time token (else a phone known from before).
    pub newly_paired: bool,
}

/// The PC on a relay. Dropping it leaves the relay.
pub struct PcEndpoint {
    incoming: mpsc::Receiver<Accepted>,
    status: watch::Receiver<PcStatus>,
    stop: CancellationToken,
}

impl PcEndpoint {
    /// Starts on the current tokio runtime; it reconnects by itself until dropped.
    pub fn start(
        identity: PcIdentity,
        admission: Arc<dyn Admission>,
        options: PcOptions,
    ) -> PcEndpoint {
        let (accepted, incoming) = mpsc::channel(16);
        let (status_tx, status) = watch::channel(PcStatus::Connecting);
        let stop = CancellationToken::new();
        let ctx = Arc::new(Ctx {
            identity,
            admission,
            options,
            accepted,
            stop: stop.clone(),
            joining: Mutex::new(HashSet::new()),
        });
        tokio::spawn(control_loop(ctx, status_tx));
        PcEndpoint {
            incoming,
            status,
            stop,
        }
    }

    /// The next phone let in; `None` once stopped.
    pub async fn accept(&mut self) -> Option<Accepted> {
        self.incoming.recv().await
    }

    pub fn status(&self) -> watch::Receiver<PcStatus> {
        self.status.clone()
    }
}

impl Drop for PcEndpoint {
    fn drop(&mut self) {
        self.stop.cancel();
    }
}

struct Ctx {
    identity: PcIdentity,
    admission: Arc<dyn Admission>,
    options: PcOptions,
    accepted: mpsc::Sender<Accepted>,
    stop: CancellationToken,
    /// Phones whose data socket is being opened, so a repeated notice opens only one.
    joining: Mutex<HashSet<String>>,
}

/// A connection that lasted this long resets the backoff (one that drops at once does not, so
/// two processes sharing an identity cannot replace each other in a tight loop).
const STABLE: Duration = Duration::from_secs(10);
/// Handshakes in progress at most.
const MAX_JOINING: usize = 32;

async fn control_loop(ctx: Arc<Ctx>, status: watch::Sender<PcStatus>) {
    let path = wire::pc_control_path(&ctx.identity.session_for(&ctx.options.relay));
    let mut backoff = ctx.options.retry_min;
    loop {
        let _ = status.send(PcStatus::Connecting);
        let dialed = tokio::select! {
            _ = ctx.stop.cancelled() => break,
            dialed = dial(&ctx, &path) => dialed,
        };
        match dialed {
            Ok(ws) => {
                let _ = status.send(PcStatus::Online);
                let since = Instant::now();
                run_control(&ctx, ws).await;
                if since.elapsed() >= STABLE {
                    backoff = ctx.options.retry_min;
                }
            }
            Err(DialError::Address(_)) => {
                // Only the user can fix this one; still tried now and then, without hurry.
                let _ = status.send(PcStatus::BadAddress);
                backoff = ctx.options.retry_max;
                tokio::select! {
                    _ = ctx.stop.cancelled() => break,
                    _ = sleep(backoff) => {}
                }
                continue;
            }
            Err(e) => tracing::debug!("relay out of reach: {e}"),
        }
        if ctx.stop.is_cancelled() {
            break;
        }
        let _ = status.send(PcStatus::Retrying);
        tokio::select! {
            _ = ctx.stop.cancelled() => break,
            _ = sleep(jitter(backoff)) => {}
        }
        backoff = (backoff * 2).min(ctx.options.retry_max);
    }
}

async fn dial(ctx: &Ctx, path: &str) -> Result<Ws, DialError> {
    let o = &ctx.options;
    let proof = ctx.identity.owner_proof_for(&ctx.options.relay);
    ws::dial(
        &o.relay,
        path,
        Some(&proof),
        o.channel.max_frame,
        o.connect_timeout,
    )
    .await
}

async fn run_control(ctx: &Arc<Ctx>, ws: Ws) {
    let (mut sink, mut stream) = ws.split();
    // Pings of its own: the relay's pongs keep the idle timer fed even where the relay does not
    // ping (a host that bills its own wake-ups).
    let every = ctx.options.idle_timeout / 3;
    let mut ping = interval_at(Instant::now() + every, every);
    ping.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut idle_until = Instant::now() + ctx.options.idle_timeout;
    loop {
        let frame = tokio::select! {
            _ = ctx.stop.cancelled() => {
                let _ = timeout(Duration::from_secs(1), sink.send(Message::Close(None))).await;
                return;
            }
            _ = ping.tick() => {
                let ping = sink.send(Message::Ping(Bytes::new()));
                match timeout(ctx.options.connect_timeout, ping).await {
                    Ok(Ok(())) => continue,
                    _ => return,
                }
            }
            frame = timeout_at(idle_until, stream.next()) => frame,
        };
        idle_until = Instant::now() + ctx.options.idle_timeout;
        match frame {
            Ok(Some(Ok(Message::Text(text)))) => {
                // At most MAX_JOINING handshakes at once, whatever a relay asks: one that is
                // skipped stays waiting, and the relay offers it again.
                if let Some(Notice::Open { conn }) = Notice::parse(text.as_str())
                    && wire::is_conn_id(&conn)
                {
                    let mut joining = lock(&ctx.joining);
                    // The set keeps its own copy, to tell a repeated notice; the join task shares
                    // the endpoint's context.
                    if joining.len() < MAX_JOINING && joining.insert(conn.clone()) {
                        tokio::spawn(join(Arc::clone(ctx), conn));
                    }
                }
            }
            Ok(Some(Ok(Message::Close(_)))) | Ok(Some(Err(_))) | Ok(None) | Err(_) => return,
            Ok(Some(Ok(_))) => {}
        }
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

async fn join(ctx: Arc<Ctx>, conn: String) {
    let joined = tokio::select! {
        _ = ctx.stop.cancelled() => Ok(None),
        joined = accept_phone(&ctx, &conn) => joined,
    };
    lock(&ctx.joining).remove(&conn);
    match joined {
        Ok(Some(accepted)) => {
            let _ = ctx.accepted.send(accepted).await;
        }
        Ok(None) => {}
        Err(e) => tracing::debug!("a phone did not get in: {e}"),
    }
}

async fn accept_phone(ctx: &Ctx, conn: &str) -> Result<Option<Accepted>, JoinError> {
    let o = &ctx.options;
    let path = wire::pc_data_path(&ctx.identity.session_for(&ctx.options.relay), conn);
    let ws = dial(ctx, &path).await?;
    let deadline = Instant::now() + o.handshake_timeout;
    admit(ws, &ctx.identity.key, &*ctx.admission, &o.channel, deadline).await
}

/// The backoff, give or take a fifth, so that many PCs do not come back in step.
fn jitter(base: Duration) -> Duration {
    let mut byte = [0u8; 1];
    let r = match getrandom::fill(&mut byte) {
        Ok(()) => f64::from(byte[0]) / 255.0,
        Err(_) => 0.5,
    };
    base.mul_f64(0.8 + 0.4 * r)
}
