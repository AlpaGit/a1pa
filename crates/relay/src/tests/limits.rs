//! The relay protects itself (frame size, connections, silence, slow receivers) and keeps its
//! rules (owner proof, binary only, one control socket), without ever reading content.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use futures_util::SinkExt;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use super::*;
use crate::client::{ChannelError, DialError};
use crate::wire::{self, Notice, close};

fn session(url: &str) -> (PcIdentity, String) {
    let id = PcIdentity::generate().unwrap();
    let path = wire::phone_path(&id.session_for(url));
    (id, path)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_frame_over_the_limit_closes_the_socket() {
    let mut cfg = config();
    cfg.max_frame = 100_000;
    let relay = TestRelay::start(cfg).await;
    let (_, path) = session(&relay.url);
    let mut ws = raw(&relay.url, &path, None).await;
    ws.send(Message::binary(vec![0u8; 150_000])).await.unwrap();
    assert_eq!(close_code(&mut ws).await, Some(close::TOO_BIG));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn connections_per_address_are_capped() {
    let mut cfg = config();
    cfg.max_conns_per_ip = 2;
    let relay = TestRelay::start(cfg).await;
    let (_, path) = session(&relay.url);
    let _a = raw(&relay.url, &path, None).await;
    let _b = raw(&relay.url, &path, None).await;
    let third = dial(&relay.url, &path, None, 1 << 20, 2 * SECOND)
        .await
        .err();
    assert_eq!(third, Some(DialError::Status(429)));
    drop(_a);
    // Once one leaves, there is room again.
    let mut again = None;
    for _ in 0..50 {
        if let Ok(ws) = dial(&relay.url, &path, None, 1 << 20, 2 * SECOND).await {
            again = Some(ws);
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(again.is_some());
}

/// A phone that said its hello (the relay keeps it until the PC comes).
async fn talking_phone(url: &str, path: &str) -> Ws {
    let mut ws = raw(url, path, None).await;
    let notice = within(2 * SECOND, ws.next()).await.unwrap().unwrap();
    assert_eq!(notice, Message::text(Notice::Wait.to_json()));
    ws.send(Message::binary(vec![1u8; 97])).await.unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    ws
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_full_session_drops_a_silent_phone_before_refusing_a_new_one() {
    let mut cfg = config();
    cfg.max_phones_per_session = 2;
    let relay = TestRelay::start(cfg).await;
    let (_, path) = session(&relay.url);
    let _talker = talking_phone(&relay.url, &path).await;
    // Someone holding a place without a word gives it up to the next phone.
    let mut silent = raw(&relay.url, &path, None).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    let _newcomer = talking_phone(&relay.url, &path).await;
    assert_eq!(close_code(&mut silent).await, Some(close::SESSION_FULL));
    // With every place held by a phone that talked, the next one is refused.
    let mut late = raw(&relay.url, &path, None).await;
    assert_eq!(close_code(&mut late).await, Some(close::SESSION_FULL));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_phone_may_say_little_before_its_pc_joins() {
    let relay = TestRelay::start(config()).await;
    let (_, path) = session(&relay.url);
    // Empty frames cost nothing on the wire but still count: the relay does not keep them.
    let mut ws = raw(&relay.url, &path, None).await;
    for _ in 0..100 {
        if ws.send(Message::binary(Vec::new())).await.is_err() {
            break;
        }
    }
    assert_eq!(close_code(&mut ws).await, Some(close::POLICY));
    // So do a few frames that are too large together.
    let mut ws = raw(&relay.url, &path, None).await;
    for _ in 0..3 {
        let _ = ws.send(Message::binary(vec![0u8; 1500])).await;
    }
    assert_eq!(close_code(&mut ws).await, Some(close::POLICY));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_phone_does_not_wait_for_its_pc_forever() {
    let mut cfg = config();
    cfg.wait_timeout = Duration::from_millis(300);
    let relay = TestRelay::start(cfg).await;
    let (_, path) = session(&relay.url);
    let mut ws = talking_phone(&relay.url, &path).await;
    assert_eq!(close_code(&mut ws).await, Some(close::WAIT_TIMEOUT));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn text_from_a_phone_closes_it() {
    let relay = TestRelay::start(config()).await;
    let (_, path) = session(&relay.url);
    let mut ws = raw(&relay.url, &path, None).await;
    ws.send(Message::text("hello in clear")).await.unwrap();
    assert_eq!(close_code(&mut ws).await, Some(close::UNSUPPORTED));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_pcs_side_needs_its_owner_proof() {
    let relay = TestRelay::start(config()).await;
    let id = PcIdentity::generate().unwrap();
    let other = PcIdentity::generate().unwrap();
    let control = wire::pc_control_path(&id.session_for(&relay.url));
    let status = |r: Result<Ws, DialError>| r.err();
    let none = dial(&relay.url, &control, None, 1 << 20, 2 * SECOND).await;
    assert_eq!(status(none), Some(DialError::Status(403)));
    let proof = other.owner_proof_for(&relay.url);
    let wrong = dial(&relay.url, &control, Some(&proof), 1 << 20, 2 * SECOND).await;
    assert_eq!(status(wrong), Some(DialError::Status(403)));
    // With the proof, a data socket for a phone that is not there is simply not found.
    let data = wire::pc_data_path(&id.session_for(&relay.url), "0123456789abcdef");
    let proof = id.owner_proof_for(&relay.url);
    let missing = dial(&relay.url, &data, Some(&proof), 1 << 20, 2 * SECOND).await;
    assert_eq!(status(missing), Some(DialError::Status(404)));
    let good = dial(&relay.url, &control, Some(&proof), 1 << 20, 2 * SECOND).await;
    assert!(good.is_ok());
}

async fn http(addr: SocketAddr, request: &str) -> String {
    let mut tcp = TcpStream::connect(addr).await.unwrap();
    tcp.write_all(request.as_bytes()).await.unwrap();
    let mut out = String::new();
    within(5 * SECOND, tcp.read_to_string(&mut out))
        .await
        .unwrap();
    out
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn health_and_plain_http() {
    let relay = TestRelay::start(config()).await;
    let health = http(relay.addr, "GET /health HTTP/1.1\r\nHost: x\r\n\r\n").await;
    assert!(health.starts_with("HTTP/1.1 200 OK"), "{health}");
    assert!(health.contains("\"status\":\"ok\""), "{health}");
    assert!(health.contains("\"sockets\":0"), "{health}");
    let root = http(relay.addr, "GET / HTTP/1.1\r\nHost: x\r\n\r\n").await;
    assert!(root.starts_with("HTTP/1.1 200 OK") && root.ends_with("a1pa relay\n"));
    let missing = http(relay.addr, "GET /nope HTTP/1.1\r\nHost: x\r\n\r\n").await;
    assert!(missing.starts_with("HTTP/1.1 404"), "{missing}");
    let post = http(relay.addr, "POST /health HTTP/1.1\r\nHost: x\r\n\r\n").await;
    assert!(post.starts_with("HTTP/1.1 405"), "{post}");
    let (_, path) = session(&relay.url);
    let plain = http(
        relay.addr,
        &format!("GET {path} HTTP/1.1\r\nHost: x\r\n\r\n"),
    )
    .await;
    assert!(plain.starts_with("HTTP/1.1 426"), "{plain}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_silent_socket_is_closed() {
    let mut cfg = config();
    cfg.ping_interval = Duration::from_millis(100);
    cfg.idle_timeout = Duration::from_millis(300);
    let relay = TestRelay::start(cfg).await;
    let (_, path) = session(&relay.url);
    // A client that upgrades, then never answers a ping nor says anything.
    let mut tcp = TcpStream::connect(relay.addr).await.unwrap();
    let request = format!(
        "GET {path} HTTP/1.1\r\nHost: x\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
         Sec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n"
    );
    tcp.write_all(request.as_bytes()).await.unwrap();
    let mut everything = Vec::new();
    let read = tokio::time::timeout(5 * SECOND, tcp.read_to_end(&mut everything)).await;
    assert!(read.is_ok(), "the relay kept a silent socket");
    assert!(contains(&everything, b"101 Switching Protocols"));
    // Its pings (opcode 0x9) came first, then the close (0x8) with 4005.
    assert!(everything.contains(&0x89));
    let idle = close::IDLE.to_be_bytes();
    assert!(contains(&everything, &[0x88, 0x0f, idle[0], idle[1]]));
    within(2 * SECOND, async {
        while relay.state.sockets.load(Ordering::Relaxed) > 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_slow_phone_is_dropped_and_the_relay_holds_little() {
    let mut cfg = config();
    cfg.max_frame = 100_000;
    cfg.queue_bytes = 64 << 10;
    cfg.send_timeout = Duration::from_millis(300);
    let per_socket = 100_000 + 64;
    let relay = TestRelay::start(cfg).await;
    let mut pc = Pc::start(&relay.url).await;
    let (_, mut p, a) = pair(&relay.url, &mut pc).await;

    let peak = Arc::new(AtomicUsize::new(0));
    let sampling = Arc::new(AtomicBool::new(true));
    let sampler = {
        let (peak, sampling, state) = (peak.clone(), sampling.clone(), relay.state.clone());
        tokio::spawn(async move {
            while sampling.load(Ordering::Relaxed) {
                peak.fetch_max(state.queued.bytes(), Ordering::Relaxed);
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        })
    };
    // The PC floods a phone that reads nothing.
    let (tx, _rx) = a.channel.split();
    let flood = tokio::spawn(async move {
        let chunk = vec![7u8; 32 << 10];
        let mut sent = 0usize;
        let end = loop {
            if let Err(e) = tx.send(chunk.clone()).await {
                break e;
            }
            sent += 1;
        };
        (sent, end)
    });
    let (sent, end) = within(30 * SECOND, flood).await.unwrap();
    sampling.store(false, Ordering::Relaxed);
    sampler.await.unwrap();
    // The relay dropped the slow side; the sender was held back, then told.
    assert!(matches!(end, ChannelError::Lost { .. }), "{end:?}");
    assert!(
        sent < 10_000,
        "the sender was never held back ({sent} sent)"
    );
    let peak = peak.load(Ordering::Relaxed);
    assert!(peak <= 2 * per_socket, "the relay held {peak} bytes");
    // The phone, reading at last, gets what had arrived, then the end.
    let ended = within(10 * SECOND, async {
        loop {
            if let Err(e) = p.recv().await {
                break e;
            }
        }
    })
    .await;
    assert!(matches!(ended, ChannelError::Lost { .. }), "{ended:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_newer_control_socket_replaces_the_older() {
    let relay = TestRelay::start(config()).await;
    let id = PcIdentity::generate().unwrap();
    let control = wire::pc_control_path(&id.session_for(&relay.url));
    let proof = id.owner_proof_for(&relay.url);
    let mut old = raw(&relay.url, &control, Some(&proof)).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    let _new = raw(&relay.url, &control, Some(&proof)).await;
    assert_eq!(close_code(&mut old).await, Some(close::REPLACED));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_control_socket_that_ignores_a_phone_is_reset() {
    let mut cfg = config();
    cfg.attach_timeout = Duration::from_millis(300);
    let relay = TestRelay::start(cfg).await;
    let id = PcIdentity::generate().unwrap();
    let proof = id.owner_proof_for(&relay.url);
    let mut control = raw(
        &relay.url,
        &wire::pc_control_path(&id.session_for(&relay.url)),
        Some(&proof),
    )
    .await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    let _phone = raw(
        &relay.url,
        &wire::phone_path(&id.session_for(&relay.url)),
        None,
    )
    .await;
    let first = within(2 * SECOND, control.next()).await.unwrap().unwrap();
    let Message::Text(text) = first else {
        panic!("a notice expected, got {first:?}");
    };
    assert!(matches!(
        Notice::parse(text.as_str()),
        Some(Notice::Open { .. })
    ));
    assert_eq!(close_code(&mut control).await, Some(close::UNRESPONSIVE));
}
