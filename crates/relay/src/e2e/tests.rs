//! The end-to-end layer on its own: standard vectors, the handshake vectors of
//! docs/MOBILE.md §8.7 (computed independently with tweetnacl 1.0.3), and every refusal.

use super::*;

fn hex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
        .collect()
}

fn key32(text: &str) -> [u8; 32] {
    hex(text).try_into().unwrap()
}

const ALICE: &str = "77076d0a7318a57d3c16c17251b26645df4c2f87ebc0992ab177fba51db92c2a";
const BOB: &str = "5dab087e624a8a4b79e17f8b83800ee66f3bb1292618b6fd1c2f8b27ff88e0eb";

#[test]
fn x25519_matches_rfc_7748() {
    let alice = KeyPair::from_secret_bytes(key32(ALICE));
    let bob = KeyPair::from_secret_bytes(key32(BOB));
    assert_eq!(
        alice.public().as_bytes().to_vec(),
        hex("8520f0098930a754748b7ddcb43ef75a0dbf3a0d26381af4eba4a98eaa9b4e6a")
    );
    assert_eq!(
        bob.public().as_bytes().to_vec(),
        hex("de9edb7d7b7dc1b4d35b61c2ece435373f8343c85b78674dadfc7e146f882b4f")
    );
    let shared = alice.dh(&bob.public()).unwrap();
    assert_eq!(
        shared.to_vec(),
        hex("4a5d9d5ba4ce2de1728e3bf480350f25e07e21c947d19e3376f09b3c1e161742")
    );
}

#[test]
fn secretbox_matches_nacl_tag_first() {
    let key = key32("1b27556473e985d462cd51197a9a46c76009549eac6474f206c4ee0844f68389");
    let nonce = hex("69696ee955b62b73cd62bda875fc73d68219e0036b7a0b37");
    let message = hex(concat!(
        "be075fc53c81f2d5cf141316ebeb0c7b5228c52a4c62cbd44b66849b64244ffce5ecbaaf33bd751a1ac728d45e6c",
        "61296cdc3c01233561f41db66cce314adb310e3be8250c46f06dceea3a7fa1348057e2f6556ad6b1318a024a838f",
        "21af1fde048977eb48f59ffd4924ca1c60902e52f0a089bc76897040e082f937763848645e0705"
    ));
    let expected = hex(concat!(
        "f3ffc7703f9400e52a7dfb4b3d3305d98e993b9f48681273c29650ba32fc76ce48332ea7164d96a4476fb8c531a1",
        "186ac0dfc17c98dce87b4da7f011ec48c97271d2c20f9b928fe2270d6fb863d51738b48eeee314a7cc8ab9321645",
        "48e526ae90224368517acfeabd6bb3732bc0e9da99832b61ca01b6de56244a9e88d5f9b37973f622a43d14a6599b",
        "1f654cb45a74e355a5"
    ));
    use crypto_secretbox::aead::{Aead, KeyInit};
    let sealed = crypto_secretbox::XSalsa20Poly1305::new((&key).into())
        .encrypt(nonce.as_slice().into(), message.as_slice())
        .unwrap();
    assert_eq!(sealed, expected);
}

#[test]
fn a_nonce_is_the_counter_little_endian_then_zeros() {
    let n = nacl::nonce(0x0102_0304_0506_0708);
    assert_eq!(&n[..8], &[8, 7, 6, 5, 4, 3, 2, 1]);
    assert_eq!(&n[8..], &[0; 16]);
}

/// The vector of docs/MOBILE.md §8.7: PC = RFC 7748 Alice, phone = Bob, ephemerals 0x11 and
/// 0x22 repeated, token 01..10, then "bonjour" from the phone, and from the PC its ready record,
/// "salut" and a refusing close.
#[test]
fn the_handshake_matches_the_tweetnacl_vectors() {
    let pc = KeyPair::from_secret_bytes(key32(ALICE));
    let phone = KeyPair::from_secret_bytes(key32(BOB));
    let token = PairingToken::from_bytes(core::array::from_fn(|i| i as u8 + 1)).unwrap();
    let e_ph = KeyPair::from_secret_bytes([0x11; 32]);
    let e_pc = KeyPair::from_secret_bytes([0x22; 32]);

    let (state, hello) =
        PhoneHandshake::start_with(&phone, &pc.public(), Some(&token), e_ph).unwrap();
    assert_eq!(
        hello,
        hex(concat!(
            "017b4e909bbe7ffe44c465a220037d608ee35897d31ef972f07f74892cb0f73f133415a436d31660fe10b23",
            "77c41a0b60cb0dfd1648c275258482de23de04095b44d9dcfaec521ed07e0d511ca1b648a7e9342bfc11d99",
            "049e4c3196da28854040"
        ))
    );
    assert_eq!(hello.len(), HELLO_LEN);

    let read = read_hello(&pc, &hello).unwrap();
    assert_eq!(read.phone(), phone.public());
    assert_eq!(read.token(), Some(token));
    let (welcome, pending) = read.answer_with(&pc, Status::Accepted, e_pc).unwrap();
    assert_eq!(
        welcome,
        hex(concat!(
            "0faa684ed28867b97f4a6a2dee5df8ce974e76b7018e3f22a1c4cf2678570f20",
            "324b2363df050dd7c03fa9253d57150f50"
        ))
    );
    assert_eq!(welcome.len(), WELCOME_LEN);

    let PhoneOutcome::Accepted { confirm, keys } = state.finish(&welcome).unwrap() else {
        panic!("accepted expected");
    };
    assert_eq!(confirm, hex("02ae6302dbbef6704ca51695b7bfdcec93"));
    assert_eq!(confirm.len(), CONFIRM_LEN);
    assert_eq!(
        keys.send.to_vec(),
        hex("79485bc1915a5db8b9d08943cc1fa2fb0c8bb024475306a8e629feb78c5d9fb8")
    );
    assert_eq!(
        keys.recv.to_vec(),
        hex("da774bd43d2c22966b2396900a1dd7d99c2ef0ecb6b8d1dedbf8a897643192b7")
    );
    let pc_keys = pending.confirm(&confirm).unwrap();

    let (mut phone_seal, mut phone_open) = keys.split(1 << 20);
    let (mut pc_seal, mut pc_open) = pc_keys.split(1 << 20);
    let from_phone = phone_seal.seal_message(b"bonjour").unwrap();
    assert_eq!(
        from_phone,
        vec![hex("dbda87a0e2fdb5f0b9f13d02edccc9acd03cb9e284f044e1")]
    );
    let ready = pc_seal.seal_ready().unwrap();
    assert_eq!(ready, hex("9e8e8caffb2edb1181e01d2369eeacb87e"));
    let from_pc = pc_seal.seal_message(b"salut").unwrap();
    assert_eq!(
        from_pc,
        vec![hex("53873f6135dcd8ae319fca8e6221777ce530e63623ff")]
    );
    let close = pc_seal.seal_close(CloseReason::Refused).unwrap();
    assert_eq!(close, hex("dbf10a81c33b7b85b8a2340abccb908c9e00"));

    assert_eq!(
        pc_open.open(&from_phone[0]).unwrap(),
        Opened::Message(b"bonjour".to_vec())
    );
    assert_eq!(phone_open.open(&ready).unwrap(), Opened::Ready);
    assert_eq!(
        phone_open.open(&from_pc[0]).unwrap(),
        Opened::Message(b"salut".to_vec())
    );
    assert_eq!(
        phone_open.open(&close).unwrap(),
        Opened::Close(CloseReason::Refused)
    );
}

struct Pair {
    phone: (Sealer, Opener),
    pc: (Sealer, Opener),
}

fn handshake(pc: &KeyPair, phone: &KeyPair, token: Option<&PairingToken>) -> Pair {
    let (state, hello) = PhoneHandshake::start(phone, &pc.public(), token).unwrap();
    let (welcome, pending) = read_hello(pc, &hello)
        .unwrap()
        .answer(pc, Status::Accepted)
        .unwrap();
    let PhoneOutcome::Accepted { confirm, keys } = state.finish(&welcome).unwrap() else {
        panic!("accepted expected");
    };
    let pc_keys = pending.confirm(&confirm).unwrap();
    Pair {
        phone: keys.split(1 << 20),
        pc: pc_keys.split(1 << 20),
    }
}

#[test]
fn a_known_phone_says_hello_without_a_token() {
    let pc = KeyPair::generate().unwrap();
    let phone = KeyPair::generate().unwrap();
    let (_, hello) = PhoneHandshake::start(&phone, &pc.public(), None).unwrap();
    let read = read_hello(&pc, &hello).unwrap();
    assert_eq!(read.token(), None);
    assert_eq!(read.phone(), phone.public());
}

#[test]
fn a_hello_for_another_pc_cannot_be_opened() {
    let pc = KeyPair::generate().unwrap();
    let other = KeyPair::generate().unwrap();
    let phone = KeyPair::generate().unwrap();
    let (_, hello) = PhoneHandshake::start(&phone, &other.public(), None).unwrap();
    assert_eq!(read_hello(&pc, &hello).unwrap_err(), E2eError::Auth);
}

#[test]
fn an_impostor_pc_is_not_believed() {
    // Someone answers a hello it could not open (it does not hold the PC's secret): its welcome
    // fails on the phone, whatever status it claims.
    let pc = KeyPair::generate().unwrap();
    let impostor = KeyPair::generate().unwrap();
    let phone = KeyPair::generate().unwrap();
    let (state, hello) = PhoneHandshake::start(&phone, &pc.public(), None).unwrap();
    assert!(read_hello(&impostor, &hello).is_err());
    // The best it can do is answer as a PC it controls, from a hello it can read.
    let (_, readable) = PhoneHandshake::start(&phone, &impostor.public(), None).unwrap();
    let (welcome, _) = read_hello(&impostor, &readable)
        .unwrap()
        .answer(&impostor, Status::Accepted)
        .unwrap();
    assert_eq!(state.finish(&welcome).unwrap_err(), E2eError::Auth);
}

#[test]
fn a_phone_claiming_another_phones_key_cannot_confirm() {
    // Anyone who saw the QR code can write a hello claiming a paired phone's public key; without
    // that phone's secret, it can neither read the welcome nor confirm.
    let pc = KeyPair::generate().unwrap();
    let victim = KeyPair::generate().unwrap();
    let attacker = KeyPair::generate().unwrap();
    // k1 only needs an ephemeral and the PC's public key: the attacker seals the victim's key.
    let e = KeyPair::generate().unwrap();
    let es = e.dh(&pc.public()).unwrap();
    let k1 = super::handshake::hello_key(&pc.public(), &e.public(), &es);
    let mut plain = victim.public().as_bytes().to_vec();
    plain.extend_from_slice(&[0; 16]);
    let mut hello = vec![VERSION];
    hello.extend_from_slice(e.public().as_bytes());
    hello.extend_from_slice(&nacl::seal(&k1, 0, &plain).unwrap());
    let read = read_hello(&pc, &hello).unwrap();
    assert_eq!(read.phone(), victim.public());
    let (welcome, pending) = read.answer(&pc, Status::Accepted).unwrap();
    // The welcome is sealed under keys that need the victim's secret (se, ss).
    let e_pc = PublicKey::from_bytes(welcome[..32].try_into().unwrap());
    let wrong_se = attacker.dh(&e_pc).unwrap();
    assert_ne!(*wrong_se, *victim.dh(&e_pc).unwrap());
    // And without those keys there is no confirm the PC accepts.
    let guess = nacl::seal(&[0; 32], 0, &[0]).unwrap();
    assert_eq!(pending.confirm(&guess).unwrap_err(), E2eError::Auth);
}

#[test]
fn a_refusal_reaches_the_phone_authenticated() {
    let pc = KeyPair::generate().unwrap();
    let phone = KeyPair::generate().unwrap();
    let (state, hello) = PhoneHandshake::start(&phone, &pc.public(), None).unwrap();
    let (welcome, _) = read_hello(&pc, &hello)
        .unwrap()
        .answer(&pc, Status::Refused)
        .unwrap();
    assert!(matches!(
        state.finish(&welcome).unwrap(),
        PhoneOutcome::Refused
    ));
}

#[test]
fn a_replayed_hello_gets_nowhere() {
    // The relay keeps a hello and plays it again later: the PC answers with a fresh ephemeral,
    // and the old confirm does not open under the new keys.
    let pc = KeyPair::generate().unwrap();
    let phone = KeyPair::generate().unwrap();
    let (state, hello) = PhoneHandshake::start(&phone, &pc.public(), None).unwrap();
    let (welcome, pending) = read_hello(&pc, &hello)
        .unwrap()
        .answer(&pc, Status::Accepted)
        .unwrap();
    let PhoneOutcome::Accepted { confirm, .. } = state.finish(&welcome).unwrap() else {
        panic!("accepted expected");
    };
    pending.confirm(&confirm).unwrap();
    let (_, replayed) = read_hello(&pc, &hello)
        .unwrap()
        .answer(&pc, Status::Accepted)
        .unwrap();
    assert_eq!(replayed.confirm(&confirm).unwrap_err(), E2eError::Auth);
}

#[test]
fn replayed_reordered_dropped_or_tampered_records_are_refused() {
    let pc = KeyPair::generate().unwrap();
    let phone = KeyPair::generate().unwrap();
    let mut pair = handshake(&pc, &phone, None);
    let a = pair.phone.0.seal_message(b"one").unwrap().remove(0);
    let b = pair.phone.0.seal_message(b"two").unwrap().remove(0);
    let c = pair.phone.0.seal_message(b"three").unwrap().remove(0);

    let open = &mut pair.pc.1;
    assert_eq!(open.open(&a).unwrap(), Opened::Message(b"one".to_vec()));
    assert_eq!(open.open(&a).unwrap_err(), E2eError::Auth, "replayed");
    let pair2 = &mut handshake(&pc, &phone, None);
    let x = pair2.phone.0.seal_message(b"x").unwrap().remove(0);
    let y = pair2.phone.0.seal_message(b"y").unwrap().remove(0);
    assert_eq!(
        pair2.pc.1.open(&y).unwrap_err(),
        E2eError::Auth,
        "reordered"
    );
    let mut tampered = x.clone();
    tampered[17] ^= 1;
    assert_eq!(pair2.pc.1.open(&tampered).unwrap_err(), E2eError::Auth);
    // `b` dropped by the relay: `c` comes with the wrong number.
    let _ = b;
    let pair3 = &mut handshake(&pc, &phone, None);
    let first = pair3.phone.0.seal_message(b"1").unwrap().remove(0);
    let _dropped = pair3.phone.0.seal_message(b"2").unwrap().remove(0);
    let third = pair3.phone.0.seal_message(b"3").unwrap().remove(0);
    pair3.pc.1.open(&first).unwrap();
    assert_eq!(
        pair3.pc.1.open(&third).unwrap_err(),
        E2eError::Auth,
        "dropped"
    );
    // A record from one direction does not open in the other, nor in another session.
    assert!(pair.phone.1.open(&c).is_err());
    assert!(pair2.pc.1.open(&c).is_err());
}

#[test]
fn large_messages_span_records_and_come_back_whole() {
    let pc = KeyPair::generate().unwrap();
    let phone = KeyPair::generate().unwrap();
    let mut pair = handshake(&pc, &phone, None);
    let big: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
    let records = pair.pc.0.seal_message(&big).unwrap();
    assert_eq!(records.len(), 4);
    assert!(
        records
            .iter()
            .all(|r| r.len() <= MAX_CHUNK + RECORD_OVERHEAD)
    );
    let mut got = None;
    for r in &records {
        match pair.phone.1.open(r).unwrap() {
            Opened::Message(m) => got = Some(m),
            Opened::Partial => {}
            Opened::Close(_) | Opened::Ready => panic!("only chunks"),
        }
    }
    assert_eq!(got.unwrap(), big);
    let empty = pair.pc.0.seal_message(&[]).unwrap();
    assert_eq!(empty.len(), 1);
    assert_eq!(
        pair.phone.1.open(&empty[0]).unwrap(),
        Opened::Message(Vec::new())
    );
}

#[test]
fn a_message_over_the_limit_is_refused() {
    let pc = KeyPair::generate().unwrap();
    let phone = KeyPair::generate().unwrap();
    let (state, hello) = PhoneHandshake::start(&phone, &pc.public(), None).unwrap();
    let (welcome, pending) = read_hello(&pc, &hello)
        .unwrap()
        .answer(&pc, Status::Accepted)
        .unwrap();
    let PhoneOutcome::Accepted { confirm, keys } = state.finish(&welcome).unwrap() else {
        panic!("accepted expected");
    };
    let (mut seal, _) = keys.split(1 << 20);
    let (_, mut open) = pending.confirm(&confirm).unwrap().split(100_000);
    let records = seal.seal_message(&vec![1u8; 150_000]).unwrap();
    assert_eq!(open.open(&records[0]).unwrap(), Opened::Partial);
    assert_eq!(
        open.open(&records[1]).unwrap_err(),
        E2eError::TooLarge(100_000)
    );
}

#[test]
fn low_order_keys_and_bad_lengths_are_refused() {
    let pc = KeyPair::generate().unwrap();
    let phone = KeyPair::generate().unwrap();
    assert_eq!(
        PhoneHandshake::start(&phone, &PublicKey::from_bytes([0; 32]), None).unwrap_err(),
        E2eError::WeakKey
    );
    let mut hello = vec![VERSION];
    hello.extend_from_slice(&[0; 32]);
    hello.extend_from_slice(&[0; 64]);
    assert_eq!(read_hello(&pc, &hello).unwrap_err(), E2eError::WeakKey);
    assert_eq!(read_hello(&pc, &[]).unwrap_err(), E2eError::Length);
    assert_eq!(
        read_hello(&pc, &[2; HELLO_LEN]).unwrap_err(),
        E2eError::Version(2)
    );
    assert_eq!(read_hello(&pc, &[1; 10]).unwrap_err(), E2eError::Length);
}

const RELAY: &str = "wss://relay.noalpa.com";

#[test]
fn each_relay_gets_its_own_owner_secret() {
    // docs/MOBILE.md §8.7: owner 07 repeated, relay wss://relay.noalpa.com (Node's SHA-512).
    let mut bytes = [0u8; 64];
    bytes[32..].fill(7);
    let id = PcIdentity::from_bytes(&bytes).unwrap();
    assert_eq!(
        id.owner_proof_for(RELAY).as_str(),
        "zRq6-HKsf9O7yNJN4giJi7GxioZ434FIgMDNe-fVGA0"
    );
    assert_eq!(id.session_for(RELAY).as_str(), "nKVdt3X8oVGkBEKChRCzkw");
    // The same relay however it is written; another relay, another secret.
    assert_eq!(
        id.session_for(" WSS://Relay.Noalpa.com/ "),
        id.session_for(RELAY)
    );
    assert_ne!(id.session_for("wss://other.example"), id.session_for(RELAY));
    assert!(
        !id.session_for("wss://other.example")
            .is_owned_by(&id.owner_proof_for(RELAY))
    );
}

#[test]
fn identities_tokens_and_offers_round_trip() {
    let id = PcIdentity::generate().unwrap();
    let back = PcIdentity::from_bytes(&*id.to_bytes()).unwrap();
    assert_eq!(back.key.public(), id.key.public());
    assert_eq!(back.session_for(RELAY), id.session_for(RELAY));
    assert!(
        id.session_for(RELAY)
            .is_owned_by(&id.owner_proof_for(RELAY))
    );
    assert!(PcIdentity::from_bytes(&[0; 63]).is_err());
    assert!(!format!("{id:?}").contains(&id.owner_proof_for(RELAY).to_string()));

    let token = PairingToken::generate().unwrap();
    assert_eq!(
        PairingToken::from_base64(&token.to_base64()).unwrap(),
        token
    );
    assert!(PairingToken::from_bytes([0; 16]).is_none());
    assert!(PairingToken::from_base64("AAAAAAAAAAAAAAAAAAAAAA").is_err());

    let offer = PairingOffer {
        relay: "wss://relay.noalpa.com/a b&c".into(),
        session: id.session_for(RELAY),
        pc: id.key.public(),
        token,
    };
    let query = offer.to_query();
    assert!(query.starts_with("v=1&r=wss://relay.noalpa.com/a%20b%26c&s="));
    assert_eq!(PairingOffer::from_query(&query).unwrap(), offer);
    assert_eq!(
        PairingOffer::from_query(&format!("#{query}&lan=http://192.168.1.2:8080")).unwrap(),
        offer
    );
    assert_eq!(
        PairingOffer::from_query(&query.replace("v=1", "v=2")).unwrap_err(),
        OfferError::Version
    );
    assert_eq!(
        PairingOffer::from_query("v=1&r=https://x").unwrap_err(),
        OfferError::Malformed("r")
    );
    assert_eq!(
        PairingOffer::from_query(&query.replace("&t=", "&x=")).unwrap_err(),
        OfferError::Missing("t")
    );
}
