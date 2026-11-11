//! The relay, the PC endpoint and phones together, all on loopback: nothing here reaches the
//! internet.

mod admission;
mod app;
mod forward;
mod limits;
mod reconnect;
mod refuse;

use std::future::Future;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::Message;

use crate::client::ws::{Ws, dial};
use crate::client::{
    self, Accepted, Channel, ChannelOptions, ConnectError, PcEndpoint, PcOptions, PcStatus,
    PhoneOptions, Roster,
};
use crate::e2e::{KeyPair, PairingToken, PcIdentity};
use crate::server::{Config, Relay, State};

const SECOND: Duration = Duration::from_secs(1);

pub(crate) struct TestRelay {
    pub url: String,
    pub addr: SocketAddr,
    pub state: Arc<State>,
    stop: Option<oneshot::Sender<()>>,
    task: Option<JoinHandle<()>>,
}

impl TestRelay {
    pub async fn start(config: Config) -> TestRelay {
        TestRelay::start_on(config, SocketAddr::from(([127, 0, 0, 1], 0))).await
    }

    /// On a given address (to come back on the same port after a stop).
    pub async fn start_on(mut config: Config, addr: SocketAddr) -> TestRelay {
        config.listen = addr;
        let mut tries = 0;
        let relay = loop {
            match Relay::bind(config.clone()).await {
                Ok(relay) => break relay,
                Err(e) if tries < 50 => {
                    tries += 1;
                    let _ = e;
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
                Err(e) => panic!("cannot bind {addr}: {e}"),
            }
        };
        let addr = relay.local_addr().unwrap();
        let state = relay.state();
        let (stop, stopped) = oneshot::channel::<()>();
        let task = tokio::spawn(async move {
            relay
                .serve(async {
                    let _ = stopped.await;
                })
                .await
                .unwrap();
        });
        TestRelay {
            url: format!("ws://{addr}"),
            addr,
            state,
            stop: Some(stop),
            task: Some(task),
        }
    }

    pub async fn stop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        if let Some(task) = self.task.take() {
            let _ = task.await;
        }
    }
}

/// Short timeouts, so that tests about time do not take long.
pub(crate) fn config() -> Config {
    Config {
        ping_interval: Duration::from_millis(500),
        idle_timeout: 2 * SECOND,
        attach_timeout: SECOND,
        send_timeout: SECOND,
        ..Config::default()
    }
}

fn channel_options() -> ChannelOptions {
    ChannelOptions {
        idle_timeout: 3 * SECOND,
        send_timeout: 2 * SECOND,
        ..ChannelOptions::default()
    }
}

fn pc_options(url: &str) -> PcOptions {
    PcOptions {
        relay: url.to_string(),
        connect_timeout: 2 * SECOND,
        handshake_timeout: 3 * SECOND,
        idle_timeout: 3 * SECOND,
        retry_min: Duration::from_millis(50),
        retry_max: Duration::from_millis(300),
        channel: channel_options(),
    }
}

pub(crate) fn phone_options() -> PhoneOptions {
    PhoneOptions {
        wait: 5 * SECOND,
        connect_timeout: 2 * SECOND,
        handshake_timeout: 3 * SECOND,
        channel: channel_options(),
    }
}

pub(crate) struct Pc {
    pub id: PcIdentity,
    pub roster: Arc<Roster>,
    pub endpoint: PcEndpoint,
}

impl Pc {
    pub async fn start(url: &str) -> Pc {
        let id = PcIdentity::generate().unwrap();
        Pc::start_with(url, id, Arc::new(Roster::new())).await
    }

    pub async fn start_with(url: &str, id: PcIdentity, roster: Arc<Roster>) -> Pc {
        let endpoint = PcEndpoint::start(id.clone(), roster.clone(), pc_options(url));
        online(&endpoint).await;
        Pc {
            id,
            roster,
            endpoint,
        }
    }

    pub async fn accept(&mut self) -> Accepted {
        within(5 * SECOND, self.endpoint.accept())
            .await
            .expect("a phone")
    }
}

pub(crate) async fn online(endpoint: &PcEndpoint) {
    let mut status = endpoint.status();
    within(5 * SECOND, status.wait_for(|s| *s == PcStatus::Online))
        .await
        .unwrap();
}

pub(crate) async fn phone(
    url: &str,
    pc: &PcIdentity,
    key: &KeyPair,
    token: Option<&PairingToken>,
) -> Result<Channel, ConnectError> {
    let (session, pc_key) = (pc.session_for(url), pc.key.public());
    client::connect_phone(url, &session, &pc_key, key, token, &phone_options()).await
}

/// Pairs a new phone with a fresh token: the phone's key, its channel, and the PC's side.
pub(crate) async fn pair(url: &str, pc: &mut Pc) -> (KeyPair, Channel, Accepted) {
    let key = KeyPair::generate().unwrap();
    let token = pc.roster.issue().unwrap();
    let id = pc.id.clone();
    let (channel, accepted) = tokio::join!(phone(url, &id, &key, Some(&token)), pc.accept());
    (key, channel.unwrap(), accepted)
}

pub(crate) async fn within<F: Future>(limit: Duration, f: F) -> F::Output {
    tokio::time::timeout(limit, f).await.expect("timed out")
}

/// A bare WebSocket to the relay, for the tests that misbehave on purpose.
pub(crate) async fn raw(url: &str, path: &str, owner: Option<&str>) -> Ws {
    dial(url, path, owner, 4 << 20, 2 * SECOND).await.unwrap()
}

/// The close code the relay ends a bare socket with (skipping everything before it).
pub(crate) async fn close_code(ws: &mut Ws) -> Option<u16> {
    within(5 * SECOND, async {
        while let Some(frame) = ws.next().await {
            match frame {
                Ok(Message::Close(frame)) => return frame.map(|f| u16::from(f.code)),
                Ok(_) => {}
                Err(_) => return None,
            }
        }
        None
    })
    .await
}

/// The next data frame on a bare socket (pings skipped).
pub(crate) async fn next_data(ws: &mut Ws) -> Message {
    within(5 * SECOND, async {
        loop {
            match ws.next().await {
                Some(Ok(Message::Ping(_) | Message::Pong(_))) => {}
                Some(Ok(m)) => return m,
                other => panic!("the socket ended: {other:?}"),
            }
        }
    })
    .await
}

/// Whether `haystack` contains `needle`.
pub(crate) fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}
