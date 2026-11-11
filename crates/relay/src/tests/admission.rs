//! Who gets in at all: the per-minute rate (the PC's own sockets exempt), the relay's
//! connection cap, the time to send a request, and the client's address behind a proxy.

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use super::*;
use crate::client::DialError;
use crate::wire;

/// An upgrade request with extra header lines; the socket and the answer's status line.
async fn upgrade(addr: SocketAddr, path: &str, extra: &str) -> (TcpStream, String) {
    let mut tcp = TcpStream::connect(addr).await.unwrap();
    let request = format!(
        "GET {path} HTTP/1.1\r\nHost: x\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
         Sec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n{extra}\r\n"
    );
    tcp.write_all(request.as_bytes()).await.unwrap();
    let mut buf = vec![0u8; 1024];
    let n = within(5 * SECOND, tcp.read(&mut buf)).await.unwrap();
    let text = String::from_utf8_lossy(&buf[..n]).to_string();
    let status = text.lines().next().unwrap_or_default().to_string();
    (tcp, status)
}

fn phone_path(relay: &TestRelay) -> (PcIdentity, String) {
    let id = PcIdentity::generate().unwrap();
    let path = wire::phone_path(&id.session_for(&relay.url));
    (id, path)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn new_connections_per_minute_are_capped_but_not_for_the_pc() {
    let mut cfg = config();
    cfg.conn_rate_per_ip = 3;
    let relay = TestRelay::start(cfg).await;
    let (id, path) = phone_path(&relay);
    for _ in 0..3 {
        drop(raw(&relay.url, &path, None).await);
    }
    let fourth = dial(&relay.url, &path, None, 1 << 20, 2 * SECOND)
        .await
        .err();
    assert_eq!(fourth, Some(DialError::Status(429)));
    // A flood of phones must not lock the PC out: its own sockets, proven, still get through.
    let control = wire::pc_control_path(&id.session_for(&relay.url));
    let proof = id.owner_proof_for(&relay.url);
    let pc = dial(&relay.url, &control, Some(&proof), 1 << 20, 2 * SECOND).await;
    assert!(pc.is_ok());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_full_relay_says_so() {
    let mut cfg = config();
    cfg.max_conns = 1;
    let relay = TestRelay::start(cfg).await;
    let (_, path) = phone_path(&relay);
    let _one = raw(&relay.url, &path, None).await;
    let refused = dial(&relay.url, &path, None, 1 << 20, 2 * SECOND)
        .await
        .err();
    assert_eq!(refused, Some(DialError::Status(503)));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_request_must_come_in_time() {
    let mut cfg = config();
    cfg.head_timeout = Duration::from_millis(300);
    let relay = TestRelay::start(cfg).await;
    let mut tcp = TcpStream::connect(relay.addr).await.unwrap();
    tcp.write_all(b"GET /health HTTP/1.1\r\n").await.unwrap();
    let mut rest = Vec::new();
    let read = tokio::time::timeout(3 * SECOND, tcp.read_to_end(&mut rest)).await;
    assert!(read.is_ok(), "the relay kept an unfinished request open");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn behind_a_proxy_each_client_counts_on_its_own() {
    let mut cfg = config();
    cfg.client_ip_header = Some("CF-Connecting-IP".into());
    cfg.max_conns_per_ip = 1;
    let relay = TestRelay::start(cfg).await;
    let (_, path) = phone_path(&relay);
    let (_a, first) = upgrade(relay.addr, &path, "CF-Connecting-IP: 198.51.100.1\r\n").await;
    assert!(first.contains(" 101 "), "{first}");
    let (_b, other) = upgrade(relay.addr, &path, "CF-Connecting-IP: 198.51.100.2\r\n").await;
    assert!(other.contains(" 101 "), "{other}");
    let (_c, again) = upgrade(relay.addr, &path, "CF-Connecting-IP: 198.51.100.1\r\n").await;
    assert!(again.contains(" 429 "), "{again}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_peer_that_is_not_the_proxy_does_not_choose_its_address() {
    let mut cfg = config();
    cfg.client_ip_header = Some("CF-Connecting-IP".into());
    cfg.trusted_proxies = Vec::new();
    cfg.max_conns_per_ip = 1;
    let relay = TestRelay::start(cfg).await;
    let (_, path) = phone_path(&relay);
    let (_a, first) = upgrade(relay.addr, &path, "CF-Connecting-IP: 198.51.100.1\r\n").await;
    assert!(first.contains(" 101 "), "{first}");
    // Another claimed address from the same peer is still the same peer.
    let (_b, second) = upgrade(relay.addr, &path, "CF-Connecting-IP: 198.51.100.2\r\n").await;
    assert!(second.contains(" 429 "), "{second}");
}
