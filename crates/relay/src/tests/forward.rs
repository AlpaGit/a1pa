//! Frames go where they should, whole and in order, and the relay sees none of their content.

use std::sync::Mutex;

use tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::*;
use crate::e2e::{CONFIRM_LEN, HELLO_LEN, RECORD_OVERHEAD, WELCOME_LEN};
use crate::server::tests_tap::{Act, Dir, Tap};

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_pc_and_two_phones_talk_through_the_relay() {
    let relay = TestRelay::start(config()).await;
    let mut pc = Pc::start(&relay.url).await;
    let (k1, mut p1, mut a1) = pair(&relay.url, &mut pc).await;
    let (k2, mut p2, mut a2) = pair(&relay.url, &mut pc).await;
    assert_eq!(a1.phone, k1.public());
    assert_eq!(a2.phone, k2.public());
    assert!(a1.newly_paired && a2.newly_paired);
    assert_eq!(p1.peer(), pc.id.key.public());
    assert_eq!(a1.channel.peer(), k1.public());
    assert_eq!(pc.roster.phones().len(), 2);

    p1.send(b"from phone 1").await.unwrap();
    p2.send(b"from phone 2").await.unwrap();
    assert_eq!(
        within(5 * SECOND, a1.channel.recv()).await.unwrap(),
        b"from phone 1"
    );
    assert_eq!(
        within(5 * SECOND, a2.channel.recv()).await.unwrap(),
        b"from phone 2"
    );
    a1.channel.send(b"to phone 1").await.unwrap();
    a2.channel.send(b"to phone 2").await.unwrap();
    assert_eq!(within(5 * SECOND, p1.recv()).await.unwrap(), b"to phone 1");
    assert_eq!(within(5 * SECOND, p2.recv()).await.unwrap(), b"to phone 2");

    // Larger than one record, both ways.
    let big: Vec<u8> = (0..300_000u32).map(|i| (i * 7 % 256) as u8).collect();
    a2.channel.send(big.clone()).await.unwrap();
    assert_eq!(within(5 * SECOND, p2.recv()).await.unwrap(), big);
    p1.send(big.clone()).await.unwrap();
    assert_eq!(within(5 * SECOND, a1.channel.recv()).await.unwrap(), big);

    // Many, in order.
    for i in 0..200u32 {
        p1.send(i.to_le_bytes()).await.unwrap();
    }
    for i in 0..200u32 {
        let got = within(5 * SECOND, a1.channel.recv()).await.unwrap();
        assert_eq!(got, i.to_le_bytes());
    }
    // Nothing crossed over to the other phone.
    assert!(
        tokio::time::timeout(Duration::from_millis(200), p2.recv())
            .await
            .is_err()
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_relay_never_sees_plaintext() {
    type Seen = Vec<(Dir, Vec<u8>)>;
    let seen: Arc<Mutex<Seen>> = Arc::default();
    let tap_seen = seen.clone();
    let mut cfg = config();
    cfg.tap = Some(Tap(Arc::new(move |dir, bytes| {
        tap_seen.lock().unwrap().push((dir, bytes.to_vec()));
        Act::Pass
    })));
    let relay = TestRelay::start(cfg).await;
    let mut pc = Pc::start(&relay.url).await;
    let key = KeyPair::generate().unwrap();
    let token = pc.roster.issue().unwrap();
    let id = pc.id.clone();
    let (p, a) = tokio::join!(phone(&relay.url, &id, &key, Some(&token)), pc.accept());
    let (mut p, mut a) = (p.unwrap(), a);

    let secret = b"SECRET PLAINTEXT: the meeting moved to noon".to_vec();
    let answer = b"ANSWER IN CLEAR: noted, see you at noon".to_vec();
    p.send(secret.clone()).await.unwrap();
    assert_eq!(within(5 * SECOND, a.channel.recv()).await.unwrap(), secret);
    a.channel.send(answer.clone()).await.unwrap();
    assert_eq!(within(5 * SECOND, p.recv()).await.unwrap(), answer);

    let frames = seen.lock().unwrap().clone();
    let (phone_key, pc_key) = (key.public(), id.key.public());
    let needles: [&[u8]; 6] = [
        &secret,
        &answer,
        &secret[..12],
        token.as_bytes(),
        phone_key.as_bytes(),
        pc_key.as_bytes(),
    ];
    for (_, frame) in &frames {
        for needle in needles {
            assert!(!contains(frame, needle), "the relay saw something in clear");
        }
    }
    // What the relay can tell: sizes and order, nothing else.
    let sizes = |d: Dir| -> Vec<usize> {
        frames
            .iter()
            .filter(|(dir, _)| *dir == d)
            .map(|(_, f)| f.len())
            .collect()
    };
    assert_eq!(
        sizes(Dir::PhoneToPc),
        vec![HELLO_LEN, CONFIRM_LEN, secret.len() + RECORD_OVERHEAD]
    );
    // From the PC: the welcome, its ready record (empty), then the answer.
    assert_eq!(
        sizes(Dir::PcToPhone),
        vec![WELCOME_LEN, RECORD_OVERHEAD, answer.len() + RECORD_OVERHEAD]
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_channel_works_as_a_byte_stream() {
    let relay = TestRelay::start(config()).await;
    let mut pc = Pc::start(&relay.url).await;
    let (_, p, a) = pair(&relay.url, &mut pc).await;
    let mut phone_io = p.into_io();
    let mut pc_io = a.channel.into_io();

    phone_io
        .write_all(b"{\"line\":1}\n{\"line\":2}\n")
        .await
        .unwrap();
    let mut got = vec![0u8; 22];
    within(5 * SECOND, pc_io.read_exact(&mut got))
        .await
        .unwrap();
    assert_eq!(got, b"{\"line\":1}\n{\"line\":2}\n");
    pc_io.write_all(b"ok\n").await.unwrap();
    let mut got = [0u8; 3];
    within(5 * SECOND, phone_io.read_exact(&mut got))
        .await
        .unwrap();
    assert_eq!(&got, b"ok\n");

    // Shutting down the writing side still reads what comes back.
    phone_io.shutdown().await.unwrap();
    pc_io.write_all(b"late reply\n").await.unwrap();
    let mut got = [0u8; 11];
    within(5 * SECOND, phone_io.read_exact(&mut got))
        .await
        .unwrap();
    assert_eq!(&got, b"late reply\n");

    // Dropping one end ends the other, as an end of file.
    drop(phone_io);
    let mut rest = Vec::new();
    let n = within(5 * SECOND, pc_io.read_to_end(&mut rest))
        .await
        .unwrap();
    assert_eq!(n, 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_byte_stream_reports_an_abnormal_end_as_an_error() {
    let relay = TestRelay::start(config()).await;
    let mut pc = Pc::start(&relay.url).await;
    let (_, p, a) = pair(&relay.url, &mut pc).await;
    let mut phone_io = p.into_io();
    a.channel.close(crate::e2e::CloseReason::Refused).await;
    let mut buf = Vec::new();
    let err = within(5 * SECOND, phone_io.read_to_end(&mut buf))
        .await
        .unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::PermissionDenied);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn dropping_a_channel_still_delivers_what_was_sent() {
    let relay = TestRelay::start(config()).await;
    let mut pc = Pc::start(&relay.url).await;
    let (_, p, mut a) = pair(&relay.url, &mut pc).await;
    for i in 0..50u32 {
        p.send(i.to_le_bytes()).await.unwrap();
    }
    drop(p);
    for i in 0..50u32 {
        let got = within(5 * SECOND, a.channel.recv()).await.unwrap();
        assert_eq!(got, i.to_le_bytes());
    }
    assert_eq!(
        within(5 * SECOND, a.channel.recv()).await.unwrap_err(),
        crate::client::ChannelError::Closed
    );
}
