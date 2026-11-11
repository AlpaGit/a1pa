//! What must not get in does not: a wrong PC key, a replayed frame, a used token, a removed
//! phone, an unknown phone.

use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;
use crate::client::ChannelError;
use crate::server::tests_tap::{Act, Dir, Tap};

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_wrong_pc_key_is_refused_and_the_pc_keeps_serving() {
    let relay = TestRelay::start(config()).await;
    let mut pc = Pc::start(&relay.url).await;
    let key = KeyPair::generate().unwrap();
    let token = pc.roster.issue().unwrap();
    // The right session, but a PC key that is not this PC's (an old or forged QR code).
    let wrong = KeyPair::generate().unwrap().public();
    let session = pc.id.session_for(&relay.url);
    let opts = phone_options();
    let err = client::connect_phone(&relay.url, &session, &wrong, &key, Some(&token), &opts)
        .await
        .err();
    assert_eq!(err, Some(ConnectError::HandshakeFailed));
    // The token was not spent, and the PC still lets the right phone in.
    let id = pc.id.clone();
    let (p, a) = tokio::join!(phone(&relay.url, &id, &key, Some(&token)), pc.accept());
    assert!(p.is_ok());
    assert!(a.newly_paired);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_replayed_frame_ends_the_channel() {
    // A dishonest relay plays the phone's first record twice.
    let count = Arc::new(AtomicUsize::new(0));
    let tap_count = count.clone();
    let mut cfg = config();
    cfg.tap = Some(Tap(Arc::new(move |dir, _| {
        // Frames from the phone: hello, confirm, then the first record.
        if dir == Dir::PhoneToPc && tap_count.fetch_add(1, Ordering::SeqCst) == 2 {
            Act::Duplicate
        } else {
            Act::Pass
        }
    })));
    let relay = TestRelay::start(cfg).await;
    let mut pc = Pc::start(&relay.url).await;
    let (key, mut p, mut a) = pair(&relay.url, &mut pc).await;
    p.send(b"pay 10 euros").await.unwrap();
    assert_eq!(
        within(5 * SECOND, a.channel.recv()).await.unwrap(),
        b"pay 10 euros"
    );
    assert_eq!(
        within(5 * SECOND, a.channel.recv()).await.unwrap_err(),
        ChannelError::Tampered
    );
    // The phone hears that its connection ended, and comes back with a fresh handshake.
    let ended = within(5 * SECOND, p.recv()).await.unwrap_err();
    assert!(matches!(ended, ChannelError::Lost { .. }), "{ended:?}");
    let id = pc.id.clone();
    let (p2, a2) = tokio::join!(phone(&relay.url, &id, &key, None), pc.accept());
    let (p2, mut a2) = (p2.unwrap(), a2);
    assert!(!a2.newly_paired);
    p2.send(b"again").await.unwrap();
    assert_eq!(
        within(5 * SECOND, a2.channel.recv()).await.unwrap(),
        b"again"
    );
    p2.send(b"and once more").await.unwrap();
    assert_eq!(
        within(5 * SECOND, a2.channel.recv()).await.unwrap(),
        b"and once more"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_used_pairing_token_is_refused() {
    let relay = TestRelay::start(config()).await;
    let mut pc = Pc::start(&relay.url).await;
    let first = KeyPair::generate().unwrap();
    let token = pc.roster.issue().unwrap();
    let id = pc.id.clone();
    let (p, _a) = tokio::join!(phone(&relay.url, &id, &first, Some(&token)), pc.accept());
    assert!(p.is_ok());

    // Someone else scans the same QR code afterwards.
    let second = KeyPair::generate().unwrap();
    let err = phone(&relay.url, &id, &second, Some(&token)).await.err();
    assert_eq!(err, Some(ConnectError::Refused));
    assert_eq!(pc.roster.phones(), vec![first.public()]);
    // The first phone still gets in, without any token now.
    let (p, a) = tokio::join!(phone(&relay.url, &id, &first, None), pc.accept());
    assert!(p.is_ok());
    assert!(!a.newly_paired);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_removed_phone_and_an_unknown_phone_are_refused() {
    let relay = TestRelay::start(config()).await;
    let mut pc = Pc::start(&relay.url).await;
    let (key, _p, _a) = pair(&relay.url, &mut pc).await;
    let id = pc.id.clone();

    assert!(pc.roster.remove(&key.public()));
    let err = phone(&relay.url, &id, &key, None).await.err();
    assert_eq!(err, Some(ConnectError::Refused));

    let stranger = KeyPair::generate().unwrap();
    let err = phone(&relay.url, &id, &stranger, None).await.err();
    assert_eq!(err, Some(ConnectError::Refused));
    // A made-up token is no better.
    let made_up = PairingToken::generate().unwrap();
    let err = phone(&relay.url, &id, &stranger, Some(&made_up))
        .await
        .err();
    assert_eq!(err, Some(ConnectError::Refused));
    assert!(pc.roster.phones().is_empty());
}
