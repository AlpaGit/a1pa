//! Whoever drops comes back without anyone doing anything: the phone, the PC, the relay.

use super::*;
use crate::client::ChannelError;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_phone_that_drops_comes_back_as_a_known_phone() {
    let relay = TestRelay::start(config()).await;
    let mut pc = Pc::start(&relay.url).await;
    let (key, p, mut a) = pair(&relay.url, &mut pc).await;
    drop(p);
    assert_eq!(
        within(5 * SECOND, a.channel.recv()).await.unwrap_err(),
        ChannelError::Closed
    );
    let id = pc.id.clone();
    let (p, a) = tokio::join!(phone(&relay.url, &id, &key, None), pc.accept());
    let (mut p, a) = (p.unwrap(), a);
    assert!(!a.newly_paired);
    assert_eq!(a.phone, key.public());
    a.channel.send(b"welcome back").await.unwrap();
    assert_eq!(within(5 * SECOND, p.recv()).await.unwrap(), b"welcome back");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_pc_restarting_takes_its_phones_back() {
    let relay = TestRelay::start(config()).await;
    let mut pc = Pc::start(&relay.url).await;
    let (key, mut p, a) = pair(&relay.url, &mut pc).await;
    let (id, roster) = (pc.id.clone(), pc.roster.clone());
    drop(a);
    drop(pc);
    assert_eq!(
        within(5 * SECOND, p.recv()).await.unwrap_err(),
        ChannelError::Closed
    );
    // The same identity and paired phones, as after a restart of a1pa.
    let mut pc = Pc::start_with(&relay.url, id.clone(), roster).await;
    let (p, a) = tokio::join!(phone(&relay.url, &id, &key, None), pc.accept());
    let (p, mut a) = (p.unwrap(), a);
    assert!(!a.newly_paired);
    p.send(b"still here").await.unwrap();
    assert_eq!(
        within(5 * SECOND, a.channel.recv()).await.unwrap(),
        b"still here"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_relay_restart_heals_by_itself() {
    let mut relay = TestRelay::start(config()).await;
    let addr = relay.addr;
    let mut pc = Pc::start(&relay.url).await;
    let (key, mut p, mut a) = pair(&relay.url, &mut pc).await;

    relay.stop().await;
    let ended = within(5 * SECOND, p.recv()).await.unwrap_err();
    assert!(matches!(ended, ChannelError::Lost { .. }), "{ended:?}");
    assert!(within(5 * SECOND, a.channel.recv()).await.is_err());
    let mut status = pc.endpoint.status();
    within(5 * SECOND, status.wait_for(|s| *s != PcStatus::Online))
        .await
        .unwrap();

    // The relay comes back on the same address; the PC finds it again on its own.
    let relay = TestRelay::start_on(config(), addr).await;
    online(&pc.endpoint).await;
    let id = pc.id.clone();
    let (p, a) = tokio::join!(phone(&relay.url, &id, &key, None), pc.accept());
    let (mut p, a) = (p.unwrap(), a);
    assert!(!a.newly_paired);
    a.channel.send(b"back").await.unwrap();
    assert_eq!(within(5 * SECOND, p.recv()).await.unwrap(), b"back");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_phone_waits_for_its_pc_or_gives_up_calmly() {
    let relay = TestRelay::start(config()).await;
    let id = PcIdentity::generate().unwrap();
    let roster = Arc::new(Roster::new());
    let token = roster.issue().unwrap();
    let key = KeyPair::generate().unwrap();

    // Nobody home, and the phone does not wait long: it says so.
    let short = PhoneOptions {
        wait: Duration::from_millis(150),
        handshake_timeout: Duration::from_millis(300),
        ..phone_options()
    };
    let (session, pc_key) = (id.session_for(&relay.url), id.key.public());
    let err = client::connect_phone(&relay.url, &session, &pc_key, &key, Some(&token), &short)
        .await
        .err();
    assert_eq!(err, Some(ConnectError::PcOffline));

    // The phone arrives first; the PC a moment later; the hello waited at the relay.
    let (url, waiting_id, waiting_key) = (relay.url.clone(), id.clone(), key.clone());
    let waiting =
        tokio::spawn(async move { phone(&url, &waiting_id, &waiting_key, Some(&token)).await });
    tokio::time::sleep(Duration::from_millis(150)).await;
    let mut pc = Pc::start_with(&relay.url, id, roster).await;
    let mut a = pc.accept().await;
    let p = within(10 * SECOND, waiting).await.unwrap().unwrap();
    assert!(a.newly_paired);
    p.send(b"there you are").await.unwrap();
    assert_eq!(
        within(5 * SECOND, a.channel.recv()).await.unwrap(),
        b"there you are"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_lost_confirm_heals_with_the_same_token() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use crate::server::tests_tap::{Act, Dir, Tap};

    // The relay loses the phone's confirm (its second frame), once.
    let count = Arc::new(AtomicUsize::new(0));
    let tap_count = count.clone();
    let mut cfg = config();
    cfg.tap = Some(Tap(Arc::new(move |dir, _| {
        if dir == Dir::PhoneToPc && tap_count.fetch_add(1, Ordering::SeqCst) == 1 {
            Act::Drop
        } else {
            Act::Pass
        }
    })));
    let relay = TestRelay::start(cfg).await;
    let mut pc = Pc::start(&relay.url).await;
    let key = KeyPair::generate().unwrap();
    let token = pc.roster.issue().unwrap();
    let id = pc.id.clone();
    // No ready record came: the phone does not count itself paired, and keeps its token. (It
    // gives up on that handshake sooner than the others: it cannot end.)
    let (session, pc_key) = (id.session_for(&relay.url), id.key.public());
    let options = PhoneOptions {
        handshake_timeout: Duration::from_millis(300),
        ..phone_options()
    };
    let first = within(
        10 * SECOND,
        client::connect_phone(&relay.url, &session, &pc_key, &key, Some(&token), &options),
    )
    .await;
    assert!(first.is_err());
    assert!(pc.roster.phones().is_empty());
    let (p, a) = tokio::join!(phone(&relay.url, &id, &key, Some(&token)), pc.accept());
    assert!(p.is_ok());
    assert!(a.newly_paired);
    assert_eq!(pc.roster.phones(), vec![key.public()]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_waiting_phone_is_offered_again_to_a_reconnected_pc() {
    let relay = TestRelay::start(config()).await;
    let id = PcIdentity::generate().unwrap();
    let session = id.session_for(&relay.url);
    let proof = id.owner_proof_for(&relay.url);
    let control_path = crate::wire::pc_control_path(&session);
    let mut control = raw(&relay.url, &control_path, Some(&proof)).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    let mut phone_ws = raw(&relay.url, &crate::wire::phone_path(&session), None).await;
    let Message::Text(open) = next_data(&mut control).await else {
        panic!("a notice expected");
    };
    let Some(crate::wire::Notice::Open { conn }) = crate::wire::Notice::parse(open.as_str()) else {
        panic!("an open notice expected");
    };
    // The PC's control socket drops: the phone hears the PC is away, and waits.
    drop(control);
    let wait = next_data(&mut phone_ws).await;
    assert_eq!(wait, Message::text(crate::wire::Notice::Wait.to_json()));
    // The PC comes back: it hears of the same phone again.
    let mut control = raw(&relay.url, &control_path, Some(&proof)).await;
    let again = next_data(&mut control).await;
    assert_eq!(
        again,
        Message::text(crate::wire::Notice::Open { conn }.to_json())
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_pc_side_dropping_mid_channel_tells_the_phone() {
    use futures_util::SinkExt;

    let relay = TestRelay::start(config()).await;
    let id = PcIdentity::generate().unwrap();
    let session = id.session_for(&relay.url);
    let proof = id.owner_proof_for(&relay.url);
    let mut control = raw(
        &relay.url,
        &crate::wire::pc_control_path(&session),
        Some(&proof),
    )
    .await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    let mut phone_ws = raw(&relay.url, &crate::wire::phone_path(&session), None).await;
    phone_ws.send(Message::binary(vec![9u8; 97])).await.unwrap();
    let Message::Text(open) = next_data(&mut control).await else {
        panic!("a notice expected");
    };
    let Some(crate::wire::Notice::Open { conn }) = crate::wire::Notice::parse(open.as_str()) else {
        panic!("an open notice expected");
    };
    let data_path = crate::wire::pc_data_path(&session, &conn);
    let mut data = raw(&relay.url, &data_path, Some(&proof)).await;
    // What the phone sent before the PC joined arrives first, untouched; then both ways.
    assert_eq!(next_data(&mut data).await, Message::binary(vec![9u8; 97]));
    data.send(Message::binary(vec![7u8; 10])).await.unwrap();
    assert_eq!(
        next_data(&mut phone_ws).await,
        Message::binary(vec![7u8; 10])
    );
    // The PC's side vanishes without a word: the phone is told, and reconnects.
    drop(data);
    assert_eq!(
        close_code(&mut phone_ws).await,
        Some(crate::wire::close::PC_GONE)
    );
}
