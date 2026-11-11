//! The relay server (docs/MOBILE.md §8.2). It pairs the PC's sockets and the phones' sockets of
//! one session and forwards opaque binary frames between them. It never reads them, never keeps
//! them, and its limits protect the relay itself without looking at content.
//!
//! Plain HTTP and WebSocket on one port: TLS is the reverse proxy's job (Cloudflare, Caddy...).

mod app;
mod forward;
mod http;
mod hub;
mod limits;
mod proxy;
mod socket;

use std::future::Future;
use std::io;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tokio::net::{TcpListener, TcpStream};
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_util::sync::CancellationToken;

pub use proxy::{Cidr, private_ranges};

use crate::wire;

/// How the relay runs. Every limit protects the relay, none reads content.
///
/// Memory at worst is about `max_conns × (3 × max_frame + 8 KiB)` (a frame being read, one
/// queued, one being written): about 420 MiB with the defaults, under a 1 GiB machine's room.
#[derive(Clone, Debug)]
pub struct Config {
    pub listen: SocketAddr,
    /// The header that carries the client's address when a trusted proxy sits in front
    /// (`CF-Connecting-IP` behind Cloudflare). `None`: the TCP peer address.
    pub client_ip_header: Option<String>,
    /// Where that proxy connects from: the header is believed from these addresses only.
    pub trusted_proxies: Vec<Cidr>,
    /// Largest WebSocket message accepted (a record is at most 65 553 bytes).
    pub max_frame: usize,
    /// Connections at once, all addresses together.
    pub max_conns: usize,
    /// Connections at once from one address (one IPv6 /64 counts as one address).
    pub max_conns_per_ip: usize,
    /// New connections per minute from one address (a bucket that refills continuously).
    pub conn_rate_per_ip: u32,
    /// Phones connected to one PC at once.
    pub max_phones_per_session: usize,
    /// The relay pings every socket this often (under Cloudflare's 100 s idle cut).
    pub ping_interval: Duration,
    /// A socket that sends nothing at all (not even a pong) for this long is closed.
    pub idle_timeout: Duration,
    /// Time to send the request head.
    pub head_timeout: Duration,
    /// How long a phone may wait for an absent PC.
    pub wait_timeout: Duration,
    /// How long the PC's control socket has to answer a waiting phone before it is reset.
    pub attach_timeout: Duration,
    /// How long a sender waits for a slow receiver before the slow one is dropped.
    pub send_timeout: Duration,
    /// Bytes queued towards one socket at most (never less than one largest frame).
    pub queue_bytes: usize,
    /// What a phone may send before its PC joins, in frames and in bytes (each frame counted
    /// with 64 bytes more): only its 97-byte hello is expected.
    pub pending_frames: usize,
    pub pending_bytes: usize,
    /// The folder of the phone's web app bundles, served read-only at `/app/<id>/`
    /// (docs/MOBILE.md §2.1). None: `/app/` is a 404.
    pub app_dir: Option<std::path::PathBuf>,
    #[cfg(test)]
    pub(crate) tap: Option<tests_tap::Tap>,
}

impl Default for Config {
    fn default() -> Config {
        Config {
            listen: SocketAddr::from(([127, 0, 0, 1], wire::DEFAULT_PORT)),
            client_ip_header: None,
            trusted_proxies: private_ranges(),
            max_frame: 66 << 10,
            max_conns: 2048,
            max_conns_per_ip: 64,
            conn_rate_per_ip: 120,
            max_phones_per_session: 16,
            ping_interval: Duration::from_secs(30),
            idle_timeout: Duration::from_secs(75),
            head_timeout: Duration::from_secs(10),
            wait_timeout: Duration::from_secs(300),
            attach_timeout: Duration::from_secs(20),
            send_timeout: Duration::from_secs(30),
            queue_bytes: 64 << 10,
            pending_frames: 4,
            pending_bytes: 2 << 10,
            app_dir: None,
            #[cfg(test)]
            tap: None,
        }
    }
}

impl Config {
    fn websocket(&self) -> WebSocketConfig {
        // Small buffers: many sockets, little traffic each.
        WebSocketConfig::default()
            .read_buffer_size(8 << 10)
            .write_buffer_size(0)
            .max_message_size(Some(self.max_frame))
            .max_frame_size(Some(self.max_frame))
    }
}

/// What every connection shares.
pub(crate) struct State {
    pub config: Config,
    pub ws: WebSocketConfig,
    pub hub: hub::Hub,
    pub limits: Arc<limits::Limits>,
    pub queued: Arc<socket::Queued>,
    pub shutdown: CancellationToken,
    /// The web app's bundles, when a folder is set.
    pub apps: Option<app::Apps>,
    /// Upgraded sockets right now (for /health).
    pub sockets: AtomicUsize,
}

/// A bound relay, ready to serve.
pub struct Relay {
    listener: TcpListener,
    state: Arc<State>,
}

impl Relay {
    pub async fn bind(config: Config) -> io::Result<Relay> {
        let listener = TcpListener::bind(config.listen).await?;
        let state = Arc::new(State {
            ws: config.websocket(),
            hub: hub::Hub::default(),
            limits: Arc::new(limits::Limits::new(&config)),
            queued: Arc::default(),
            shutdown: CancellationToken::new(),
            sockets: AtomicUsize::new(0),
            // A copy of the path: the settings keep theirs (`Config` is `Clone`).
            apps: config.app_dir.clone().map(app::Apps::new),
            config,
        });
        Ok(Relay { listener, state })
    }

    pub fn local_addr(&self) -> io::Result<SocketAddr> {
        self.listener.local_addr()
    }

    #[cfg(test)]
    pub(crate) fn state(&self) -> Arc<State> {
        self.state.clone()
    }

    /// Serves until `shutdown` resolves, then closes every socket with "going away" so that
    /// clients come back as soon as a relay listens again.
    pub async fn serve(self, shutdown: impl Future<Output = ()>) -> io::Result<()> {
        let Relay { listener, state } = self;
        let mut sweep = tokio::time::interval(Duration::from_secs(60));
        tokio::pin!(shutdown);
        loop {
            tokio::select! {
                _ = &mut shutdown => break,
                _ = sweep.tick() => state.limits.sweep(),
                accepted = listener.accept() => match accepted {
                    Ok((stream, peer)) => accept(&state, stream, peer),
                    // Out of file descriptors and the like: wait a little, keep serving.
                    Err(e) => {
                        tracing::warn!("accept failed: {e}");
                        tokio::time::sleep(Duration::from_millis(100)).await;
                    }
                },
            }
        }
        state.shutdown.cancel();
        // Give the close frames a moment to leave.
        let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
        while state.sockets.load(Ordering::Relaxed) > 0 && tokio::time::Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        Ok(())
    }
}

fn accept(state: &Arc<State>, stream: TcpStream, peer: SocketAddr) {
    let Some(slot) = state.limits.open_slot() else {
        // Full: a 503 (a proxy then shows the relay as busy, not broken), from a few small
        // tasks at most; past that, the socket is just dropped.
        warn_now_and_then("connection refused: the relay is full");
        http::refuse_full(stream);
        return;
    };
    let _ = stream.set_nodelay(true);
    let state = state.clone();
    tokio::spawn(async move {
        let _slot = slot;
        http::handle(state, stream, peer).await;
    });
}

/// A warning at most every ten seconds, so that a flood does not fill the journal.
fn warn_now_and_then(what: &str) {
    static LAST: AtomicU64 = AtomicU64::new(0);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let last = LAST.load(Ordering::Relaxed);
    if now >= last + 10
        && LAST
            .compare_exchange(last, now, Ordering::Relaxed, Ordering::Relaxed)
            .is_ok()
    {
        tracing::warn!("{what}");
    }
}

/// A std mutex that shrugs off poisoning: what it guards (routing tables, counters) stays
/// consistent at every unlock, so a panicked holder leaves nothing half done.
pub(crate) struct Lock<T>(std::sync::Mutex<T>);

impl<T> Lock<T> {
    pub fn new(value: T) -> Lock<T> {
        Lock(std::sync::Mutex::new(value))
    }

    pub fn lock(&self) -> std::sync::MutexGuard<'_, T> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl<T: Default> Default for Lock<T> {
    fn default() -> Lock<T> {
        Lock::new(T::default())
    }
}

#[cfg(test)]
pub(crate) mod tests_tap {
    //! Lets tests see exactly what the relay forwards, and play a dishonest relay.

    use std::sync::Arc;

    pub(crate) use super::forward::Dir;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(crate) enum Act {
        Pass,
        Duplicate,
        Drop,
    }

    pub(crate) type TapFn = dyn Fn(Dir, &[u8]) -> Act + Send + Sync;

    #[derive(Clone)]
    pub(crate) struct Tap(pub Arc<TapFn>);

    impl std::fmt::Debug for Tap {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("Tap")
        }
    }
}
