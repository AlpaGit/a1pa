//! An engine that hosts, and test phones on loopback: pairing on the local route and through a
//! relay of its own (nothing reaches the internet), the protocol a phone then speaks, refusals,
//! a removed phone, a newer connection of the same phone.

use std::sync::Arc;
use std::time::Duration;

use alpaa_core::Pick;
use alpaa_relay::client::{
    Channel, ChannelError, ConnectError, PhoneOptions, connect_phone, connect_phone_at,
};
use alpaa_relay::e2e::{KeyPair, PairingOffer};
use alpaa_relay::server::{Config as RelayConfig, Relay};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::time::timeout;

use super::*;
use crate::config::{Config, Paths};
use crate::host::{self, BUILD, Claim, Serving, Who};
use crate::{Engine, Options, demo};

/// How long a test waits on the state it checks (a view, a line, a connection) before it calls
/// it a hang: real sockets and handshakes, which a loaded machine slows down to seconds, as the
/// other tests that wait on a state (20 s).
const WAIT: Duration = Duration::from_secs(20);

struct Pc {
    engine: Arc<Engine>,
    events: UnboundedReceiver<EngineEvent>,
    _serving: Serving,
    _dir: tempfile::TempDir,
}

impl Drop for Pc {
    /// The engine lets its folder go before the folder goes (`Inner::let_go`): the host's
    /// threads, which hold the engine too, drop it after (a late write made the folder again,
    /// the index still open kept it).
    fn drop(&mut self) {
        self.engine.inner.let_go();
    }
}

/// An engine on the test's runtime, hosting a throwaway folder, its local route on loopback.
fn pc(settings: impl FnOnce(&mut Config)) -> Pc {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::in_dir(dir.path());
    let options = Options {
        paths: paths.clone(),
        factory: demo::factory(Duration::ZERO, None),
        pricer: Arc::new(|_: &Pick, _: &alpaa_core::Usage| 0),
        features: Default::default(),
    };
    let (engine, events) = Engine::start_on(tokio::runtime::Handle::current(), options);
    engine.set_config(|c| {
        c.phone.listen = Some("127.0.0.1".into());
        settings(c);
    });
    let engine = Arc::new(engine);
    let Claim::Host(seat) = host::claim(&paths.data, Who::Window) else {
        panic!("a fresh folder is free");
    };
    let serving = seat.serve(Arc::clone(&engine), Who::Window, |_| {});
    Pc {
        engine,
        events,
        _serving: serving,
        _dir: dir,
    }
}

impl Pc {
    /// The first view of the phones that `f` accepts.
    async fn view(&mut self, what: &str, f: impl Fn(&PhonesView) -> bool) -> PhonesView {
        let now = self.engine.phones();
        if f(&now) {
            return now;
        }
        let wait = async {
            loop {
                match self.events.recv().await {
                    Some(EngineEvent::Phones(v)) if f(&v) => return v,
                    Some(_) => {}
                    None => panic!("the engine stopped"),
                }
            }
        };
        timeout(WAIT, wait)
            .await
            .unwrap_or_else(|_| panic!("never came: {what}"))
    }

    /// Opens the pairing screen: its offer, and the local route's `host:port`.
    async fn pair(&mut self) -> (PairingOffer, String) {
        self.engine.open_pairing();
        let url = self
            .view("a QR code", |v| v.pairing.is_some())
            .await
            .pairing
            .unwrap();
        let (base, fragment) = url.split_once('#').unwrap();
        let lan = fragment
            .split('&')
            .find_map(|p| p.strip_prefix("l="))
            .unwrap()
            .to_string();
        assert_eq!(
            base,
            format!("http://{lan}/"),
            "the page comes from the local route"
        );
        (PairingOffer::from_query(fragment).unwrap(), lan)
    }
}

fn options() -> PhoneOptions {
    PhoneOptions {
        wait: WAIT,
        connect_timeout: WAIT,
        handshake_timeout: WAIT,
        ..PhoneOptions::default()
    }
}

async fn direct(
    lan: &str,
    offer: &PairingOffer,
    phone: &KeyPair,
    token: bool,
) -> Result<Channel, ConnectError> {
    let token = token.then_some(&offer.token);
    connect_phone_at(
        &format!("ws://{lan}"),
        "/ws",
        &offer.pc,
        phone,
        token,
        &options(),
    )
    .await
}

/// The protocol's lines over a channel.
struct Lines {
    channel: Channel,
    buf: Vec<u8>,
}

impl Lines {
    async fn say(&self, line: &str) {
        self.channel.send(format!("{line}\n")).await.unwrap();
    }

    async fn next(&mut self) -> Result<serde_json::Value, ChannelError> {
        self.within(WAIT).await.expect("a line in time")
    }

    /// The next line, `wait` at most: None when none came in time.
    async fn within(&mut self, wait: Duration) -> Option<Result<serde_json::Value, ChannelError>> {
        let end = tokio::time::Instant::now() + wait;
        loop {
            if let Some(at) = self.buf.iter().position(|b| *b == b'\n') {
                let line: Vec<u8> = self.buf.drain(..=at).collect();
                return Some(Ok(serde_json::from_slice(&line).unwrap()));
            }
            match tokio::time::timeout_at(end, self.channel.recv()).await {
                Ok(Ok(more)) => self.buf.extend_from_slice(&more),
                Ok(Err(e)) => return Some(Err(e)),
                Err(_) => return None,
            }
        }
    }

    /// The next line that `f` accepts, `WAIT` at most in all: the lines the bridge says on its
    /// own (a beat, "Asking" every 2 s) never keep it waiting.
    async fn until(
        &mut self,
        what: &str,
        f: impl Fn(&serde_json::Value) -> bool,
    ) -> serde_json::Value {
        let end = tokio::time::Instant::now() + WAIT;
        loop {
            let left = end.saturating_duration_since(tokio::time::Instant::now());
            match self.within(left).await {
                Some(Ok(line)) if f(&line) => return line,
                Some(Ok(_)) => {}
                Some(Err(e)) => panic!("the link ended ({e:?}) before: {what}"),
                None => panic!("never came: {what}"),
            }
        }
    }

    /// How the channel ends, `WAIT` at most in all; `each` sees every line before.
    async fn end(&mut self, what: &str, mut each: impl FnMut(serde_json::Value)) -> ChannelError {
        let end = tokio::time::Instant::now() + WAIT;
        loop {
            let left = end.saturating_duration_since(tokio::time::Instant::now());
            match self.within(left).await {
                Some(Ok(line)) => each(line),
                Some(Err(e)) => return e,
                None => panic!("never ended: {what}"),
            }
        }
    }
}

/// A phone says its build, and gets what a client gets: its routes first, then the welcome.
async fn joined(channel: Channel) -> Lines {
    let lines = Lines {
        channel,
        buf: Vec::new(),
    };
    lines
        .say(&format!(r#"{{"a1pa":1,"as":"phone","build":"{BUILD}"}}"#))
        .await;
    welcomed(lines).await
}

/// A phone that spent the code says its build and its name, and is told it waits for the user's
/// answer on the PC, which says its name; `accept`: the user's answer.
async fn asked(pc: &mut Pc, channel: Channel, phone: &KeyPair, accept: bool) -> Lines {
    let mut lines = Lines {
        channel,
        buf: Vec::new(),
    };
    lines
        .say(&format!(
            r#"{{"a1pa":1,"as":"phone","build":"{BUILD}","name":"Pixel 8"}}"#
        ))
        .await;
    assert_eq!(lines.next().await.unwrap(), serde_json::json!("Asking"));
    let key = phone.public().to_base64();
    let view = pc
        .view("asked", |v| {
            v.asking
                .as_ref()
                .is_some_and(|a| a.name.as_deref() == Some("Pixel 8"))
        })
        .await;
    assert_eq!(view.asking.map(|a| a.key), Some(key.clone()));
    assert!(view.phones.is_empty(), "nothing kept before the answer");
    pc.engine.answer_phone(&key, accept);
    lines
}

/// After the user's answer, past the lines that said it waited: the routes, then the welcome.
async fn welcomed(mut lines: Lines) -> Lines {
    let routes = lines
        .until("the routes", |l| *l != serde_json::json!("Asking"))
        .await;
    assert!(routes["Phone"]["lan"].is_array(), "{routes}");
    // This build's app, and the user's signature color (the default one here).
    assert_eq!(routes["Phone"]["bundle"], web::bundle().id.as_str());
    assert_eq!(routes["Phone"]["sig"][0], "#f0609e");
    let welcome = lines.next().await.unwrap();
    assert!(welcome["Welcome"]["config"].is_object(), "{welcome}");
    lines
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_phone_pairs_on_the_local_route_and_speaks_the_protocol() {
    let mut pc = pc(|_| {});
    let (offer, lan) = pc.pair().await;
    let phone = KeyPair::generate().unwrap();
    let channel = direct(&lan, &offer, &phone, true).await.unwrap();
    let mut lines = welcomed(asked(&mut pc, channel, &phone, true).await).await;
    let view = pc.view("paired", |v| v.paired_now.is_some()).await;
    assert_eq!(view.paired_now, Some(phone.public().to_base64()));
    assert!(view.asking.is_none());
    let next = view.pairing.expect("a new code follows the one spent");
    assert!(
        !next.contains(&offer.token.to_base64()),
        "the token is spent"
    );
    assert_eq!(view.phones.len(), 1);
    // A call answers to the phone alone; a beat is answered by the bridge.
    lines.say(r#"{"n":7,"command":{"conversations":{}}}"#).await;
    lines.until("the reply", |l| l["Reply"]["n"] == 7).await;
    lines.say(r#""Beat""#).await;
    lines
        .until("the beat", |l| *l == serde_json::json!("Beat"))
        .await;
    // Back later, without the token: it is known.
    drop(lines);
    let again = direct(&lan, &offer, &phone, false).await.unwrap();
    joined(again).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn strangers_and_spent_or_revoked_tokens_are_refused() {
    let mut pc = pc(|_| {});
    let (offer, lan) = pc.pair().await;
    let stranger = KeyPair::generate().unwrap();
    let refused = direct(&lan, &offer, &stranger, false).await.err();
    assert_eq!(refused, Some(ConnectError::Refused), "no token, not paired");
    let first = KeyPair::generate().unwrap();
    direct(&lan, &offer, &first, true).await.unwrap();
    let second = KeyPair::generate().unwrap();
    let refused = direct(&lan, &offer, &second, true).await.err();
    assert_eq!(refused, Some(ConnectError::Refused), "the token was spent");
    // While the first waits for the user's answer, no other code; answered, a new one comes
    // (accepted: the local route stays open for it).
    pc.view("asked", |v| v.asking.is_some() && v.pairing.is_none())
        .await;
    pc.engine.answer_phone(&first.public().to_base64(), true);
    // A new code, closed before it is used.
    let (offer, lan) = pc.pair().await;
    pc.engine.close_pairing();
    pc.view("closed", |v| v.pairing.is_none()).await;
    let late = KeyPair::generate().unwrap();
    let refused = direct(&lan, &offer, &late, true).await.err();
    assert_eq!(
        refused,
        Some(ConnectError::Refused),
        "the screen took its token back"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_phone_refused_on_the_pc_is_let_go_and_stays_out() {
    let mut pc = pc(|_| {});
    let (offer, lan) = pc.pair().await;
    let phone = KeyPair::generate().unwrap();
    let channel = direct(&lan, &offer, &phone, true).await.unwrap();
    let mut lines = asked(&mut pc, channel, &phone, false).await;
    let end = lines
        .end("the refusal", |line| {
            assert_eq!(line, serde_json::json!("Asking"), "nothing else")
        })
        .await;
    assert_eq!(end, ChannelError::Refused, "told it was refused");
    let view = pc
        .view("a new code", |v| v.asking.is_none() && v.pairing.is_some())
        .await;
    assert!(view.phones.is_empty());
    let refused = direct(&lan, &offer, &phone, false).await.err();
    assert_eq!(refused, Some(ConnectError::Refused), "forgotten");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn another_build_is_told_and_let_go() {
    let mut pc = pc(|_| {});
    let (offer, lan) = pc.pair().await;
    let phone = KeyPair::generate().unwrap();
    let mut lines = Lines {
        channel: direct(&lan, &offer, &phone, true).await.unwrap(),
        buf: Vec::new(),
    };
    lines
        .say(r#"{"a1pa":1,"as":"phone","build":"0.0.0+p0"}"#)
        .await;
    let other = lines.next().await.unwrap();
    assert_eq!(other["OtherBuild"]["build"], BUILD);
    // Its page follows: the PC's own, or this bundle on the relay's host.
    assert_eq!(other["OtherBuild"]["bundle"], web::bundle().id.as_str());
    assert_eq!(lines.next().await.err(), Some(ChannelError::Closed));

    // A page the relay's host served gets the PC's app itself first, whole: each file as the
    // manifest lists it, the manifest as the id says.
    let mut hosted = Lines {
        channel: direct(&lan, &offer, &phone, false).await.unwrap(),
        buf: Vec::new(),
    };
    hosted
        .say(r#"{"a1pa":1,"as":"phone","build":"0.0.0+p0","bundle":"AAAAAAAAAAAAAAAAAAAAAA"}"#)
        .await;
    let app = hosted.next().await.unwrap();
    let b = web::bundle();
    assert_eq!(app["App"]["id"], b.id.as_str());
    let manifest = app["App"]["manifest"].as_str().unwrap();
    assert_eq!(alpaa_relay::app::bundle_id(manifest.as_bytes()), b.id);
    let listed = alpaa_relay::app::parse_manifest(manifest).unwrap();
    let files = app["App"]["files"].as_object().unwrap();
    assert_eq!(files.len(), listed.len());
    for (name, hash) in listed {
        let b64 = files[name].as_str().unwrap();
        let bytes = alpaa_relay::app::from_base64(b64).unwrap();
        assert_eq!(alpaa_relay::app::integrity(&bytes), hash, "{name}");
    }
    let other = hosted.next().await.unwrap();
    assert_eq!(other["OtherBuild"]["bundle"], b.id.as_str());
    assert_eq!(hosted.next().await.err(), Some(ChannelError::Closed));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_removed_phone_is_cut_off_until_undone_and_a_newer_link_replaces_the_older() {
    let mut pc = pc(|_| {});
    let (offer, lan) = pc.pair().await;
    let phone = KeyPair::generate().unwrap();
    let channel = direct(&lan, &offer, &phone, true).await.unwrap();
    let mut older = welcomed(asked(&mut pc, channel, &phone, true).await).await;
    let mut newer = joined(direct(&lan, &offer, &phone, false).await.unwrap()).await;
    let end = older.end("the older link", drop).await;
    assert_eq!(end, ChannelError::Closed, "replaced");
    let key = phone.public().to_base64();
    pc.view("online", |v| {
        v.phones.iter().any(|p| p.key == key && p.online)
    })
    .await;
    let removed = pc.engine.remove_phone(&key).expect("it was paired");
    let end = newer.end("the removed phone's link", drop).await;
    assert_eq!(end, ChannelError::Refused, "told it was removed");
    let refused = direct(&lan, &offer, &phone, false).await.err();
    assert_eq!(refused, Some(ConnectError::Refused));
    pc.engine.restore_phone(removed);
    pc.view("back", |v| v.phones.iter().any(|p| p.key == key))
        .await;
    joined(direct(&lan, &offer, &phone, false).await.unwrap()).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_local_route_serves_the_web_app() {
    let mut pc = pc(|_| {});
    let (_, lan) = pc.pair().await;
    let get = |path: &'static str, extra: String| {
        let lan = lan.clone();
        async move {
            let mut s = tokio::net::TcpStream::connect(&lan).await.unwrap();
            let req = format!("GET {path} HTTP/1.1\r\nHost: {lan}\r\n{extra}\r\n");
            s.write_all(req.as_bytes()).await.unwrap();
            let mut out = Vec::new();
            timeout(WAIT, s.read_to_end(&mut out))
                .await
                .expect("the page whole in time")
                .unwrap();
            String::from_utf8_lossy(&out).into_owned()
        }
    };
    let page = get("/", String::new()).await;
    assert!(page.starts_with("HTTP/1.1 200 OK\r\n"), "{page}");
    assert!(page.contains("Content-Type: text/html"));
    let tag = page
        .lines()
        .find_map(|l| l.strip_prefix("ETag: "))
        .unwrap()
        .to_string();
    let same = get("/", format!("If-None-Match: {tag}\r\n")).await;
    assert!(same.starts_with("HTTP/1.1 304"), "{same}");
    assert!(
        get("/nothing", String::new())
            .await
            .starts_with("HTTP/1.1 404")
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_phone_joins_through_a_relay() {
    let relay = Relay::bind(RelayConfig {
        listen: ([127, 0, 0, 1], 0).into(),
        ..RelayConfig::default()
    })
    .await
    .unwrap();
    let address = format!("ws://{}", relay.local_addr().unwrap());
    tokio::spawn(relay.serve(std::future::pending()));
    let mut pc = pc(|c| {
        c.phone.relay = true;
        c.phone.relay_address = Some(address.clone());
        c.phone.lan = Some(false);
    });
    let (offer, _) = pc.pair().await;
    assert_eq!(offer.relay, address);
    pc.view("on the relay", |v| v.relay == RouteState::On).await;
    let phone = KeyPair::generate().unwrap();
    let channel = connect_phone(
        &offer.relay,
        &offer.session,
        &offer.pc,
        &phone,
        Some(&offer.token),
        &options(),
    )
    .await
    .unwrap();
    let mut lines = welcomed(asked(&mut pc, channel, &phone, true).await).await;
    lines.say(r#"{"n":1,"command":{"config":{}}}"#).await;
    let reply = lines.until("the reply", |l| l["Reply"]["n"] == 1).await;
    assert_eq!(reply["Reply"]["value"]["phone"]["relay"], true);
    // The screen closed and the local route off by the settings: the relay stays, a phone is
    // paired.
    pc.engine.close_pairing();
    let view = pc
        .view("the local route closed", |v| {
            v.pairing.is_none() && v.lan == RouteState::Off
        })
        .await;
    assert_ne!(view.relay, RouteState::Off);
    // Switched off means off: the phone connected through the relay is let go.
    pc.engine.set_config(|c| c.phone.relay = false);
    let end = lines.end("the relay's link", drop).await;
    assert_eq!(end, ChannelError::Closed);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn nothing_runs_for_the_phone_before_one_is_asked_for() {
    let mut pc = pc(|c| c.phone.relay = true);
    let view = pc.view("read", |v| v.loaded).await;
    assert_eq!((view.relay, view.lan), (RouteState::Off, RouteState::Off));
    assert!(view.phones.is_empty() && view.pairing.is_none());
    assert!(!pc._dir.path().join("data").join("phones").exists());
}

/// A relay on loopback whose host serves the bundles of `apps` (none: no `/app/` at all).
async fn relay_with(apps: Option<&std::path::Path>) -> String {
    let relay = Relay::bind(RelayConfig {
        listen: ([127, 0, 0, 1], 0).into(),
        app_dir: apps.map(std::path::Path::to_path_buf),
        ..RelayConfig::default()
    })
    .await
    .unwrap();
    let address = format!("ws://{}", relay.local_addr().unwrap());
    tokio::spawn(relay.serve(std::future::pending()));
    address
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_code_opens_the_relays_copy_only_when_its_host_serves_this_build() {
    // The relay's host without this build's app: the code opens the local address, and the
    // settings can say why.
    let bare = relay_with(None).await;
    let mut pc = pc(|c| {
        c.phone.relay = true;
        c.phone.relay_address = Some(bare.clone());
    });
    let (offer, _) = pc.pair().await;
    assert_eq!(offer.relay, bare);
    let view = pc.view("asked", |v| v.relay_app == RelayApp::Missing).await;
    assert!(!view.pairing_on_relay);
    assert!(view.pairing.unwrap().contains("&o=1"), "the relay is on");

    // The bundle deployed: the code opens it on the relay's host, with the offer and nothing
    // of the local network (a page served there can't reach it).
    let apps = tempfile::tempdir().unwrap();
    let b = web::bundle();
    let folder = apps.path().join(&b.id);
    std::fs::create_dir_all(&folder).unwrap();
    for (name, bytes) in b.files() {
        std::fs::write(folder.join(name), bytes).unwrap();
    }
    std::fs::write(folder.join(alpaa_relay::app::MANIFEST), &b.manifest).unwrap();
    let served = relay_with(Some(apps.path())).await;
    pc.engine.close_pairing();
    pc.engine
        .set_config(|c| c.phone.relay_address = Some(served.clone()));
    pc.engine.open_pairing();
    let view = pc
        .view("the relay's copy", |v| {
            v.pairing_on_relay && v.pairing.is_some()
        })
        .await;
    assert_eq!(view.relay_app, RelayApp::Present);
    let url = view.pairing.unwrap();
    let (page, fragment) = url.split_once('#').unwrap();
    let host = served.trim_start_matches("ws://");
    assert_eq!(page, format!("http://{host}/app/{}/", b.id));
    assert!(
        fragment.ends_with("&o=1") && !fragment.contains("&l="),
        "{fragment}"
    );
    let offer = PairingOffer::from_query(fragment).unwrap();
    assert_eq!(offer.relay, served);

    // The code shown keeps its kind while the screen is open: the relay's copy stays.
    pc.engine.set_config(|c| c.phone.lan = Some(true));
    let again = pc.engine.phones();
    assert!(again.pairing_on_relay && again.pairing.as_deref() == Some(url.as_str()));

    // The relay off: the local address again, whatever its host serves.
    pc.engine.set_config(|c| c.phone.relay = false);
    let view = pc
        .view("local", |v| {
            v.pairing.as_deref().is_some_and(|u| u.contains("&o=0"))
        })
        .await;
    assert!(!view.pairing_on_relay);
    assert_eq!(view.relay_app, RelayApp::Unknown);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_relay_out_of_reach_gives_the_local_code() {
    // A host that hangs up at once: the relay can't be reached, nor asked about the app. (A port
    // nothing listens on says the same, but Windows takes two seconds to give up on it.)
    let closing = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("ws://{}", closing.local_addr().unwrap());
    std::thread::spawn(move || closing.incoming().for_each(drop));
    let mut pc = pc(|c| {
        c.phone.relay = true;
        c.phone.relay_address = Some(address.clone());
    });
    let (offer, _) = pc.pair().await;
    assert_eq!(offer.relay, address);
    let view = pc
        .view("asked", |v| v.relay_app == RelayApp::Unreachable)
        .await;
    assert!(!view.pairing_on_relay);
}

/// The code closed while a phone waits for the user's answer keeps its route and its link; a
/// phone never answers for it nor holds the pairing; the pairing stays open while any front end
/// holds it, and a client's hold goes with its connection.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_phone_waiting_outlives_the_code_and_only_the_pc_lets_it_in() {
    let mut pc = pc(|_| {});
    let (offer, lan) = pc.pair().await;
    let phone = KeyPair::generate().unwrap();
    let channel = direct(&lan, &offer, &phone, true).await.unwrap();
    let mut lines = Lines {
        channel,
        buf: Vec::new(),
    };
    lines
        .say(&format!(r#"{{"a1pa":1,"as":"phone","build":"{BUILD}"}}"#))
        .await;
    assert_eq!(lines.next().await.unwrap(), serde_json::json!("Asking"));
    pc.view("asked", |v| v.asking.is_some()).await;
    // The row's card shows in place of the code: the code closes, the phone waits on.
    pc.engine.close_pairing();
    pc.view("closed", |v| v.pairing.is_none()).await;
    let key = phone.public().to_base64();
    let a_phone = bridge::front_of(&phone.public());
    pc.engine.answer_phone_as(a_phone, &key, true);
    pc.engine.open_pairing_as(a_phone, 9);
    let view = pc.engine.phones();
    assert!(view.asking.is_some(), "a phone never answers");
    assert!(view.phones.is_empty());
    assert!(
        !pc.engine.inner.phones.st.lock().pairing,
        "nor holds the code"
    );
    pc.engine.answer_phone(&key, true);
    welcomed(lines).await;

    // A terminal and the window hold it; the window lets go, then the terminal's connection.
    pc.engine.open_pairing_as(5, 1);
    pc.engine.open_pairing();
    pc.view("a code", |v| v.pairing.is_some()).await;
    pc.engine.close_pairing();
    assert!(
        pc.engine.inner.phones.st.lock().pairing,
        "the terminal holds it"
    );
    left(&pc.engine, 5, 2);
    assert!(
        pc.engine.inner.phones.st.lock().pairing,
        "another connection's"
    );
    left(&pc.engine, 5, 1);
    pc.view("closed", |v| v.pairing.is_none()).await;
}

/// The user's click that lets a waiting phone in, landing while the routes follow the code that
/// closes, never closes the phone's route under it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_phone_let_in_while_the_routes_follow_keeps_its_link() {
    let mut pc = pc(|_| {});
    let (offer, lan) = pc.pair().await;
    let phone = KeyPair::generate().unwrap();
    let channel = direct(&lan, &offer, &phone, true).await.unwrap();
    let mut lines = Lines {
        channel,
        buf: Vec::new(),
    };
    lines
        .say(&format!(r#"{{"a1pa":1,"as":"phone","build":"{BUILD}"}}"#))
        .await;
    assert_eq!(lines.next().await.unwrap(), serde_json::json!("Asking"));
    pc.view("asked", |v| v.asking.is_some()).await;
    // The routes start to follow the closed code; the click comes before they look.
    let inner = Arc::downgrade(&pc.engine.inner);
    let key = phone.public();
    *pc.engine.inner.phones.before_reconcile.lock() = Some(Box::new(move || {
        if let Some(inner) = inner.upgrade() {
            answer(&inner, &key, true);
        }
    }));
    pc.engine.close_pairing();
    welcomed(lines).await;
    let view = pc.view("paired", |v| v.phones.len() == 1).await;
    assert_eq!(view.lan, RouteState::On, "the route stays for the phone");
}
