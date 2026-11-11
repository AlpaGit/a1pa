//! The phone (docs/MOBILE.md): a client of this engine, as a terminal is, through a web app
//! the engine serves. The engine of the front end that hosts serves the phones too: a terminal
//! host as well as the window.
//!
//! - `store`: the PC's identity, its local route's port and the paired phones, on disk.
//! - `book`: who gets in (`Admission`): the paired phones and the pairing screen's token.
//! - `routes`: the relay and the local route, started and stopped as the settings ask.
//! - `lan`: the local network route, the web app's files and the end-to-end socket.
//! - `relay`: the relay endpoint, while the relay is on, and whether the relay's host serves
//!   this build's web app (the QR code opens it there when it does, docs/MOBILE.md §2.1).
//! - `bridge`: each phone let in becomes a client of the host's loopback channel.
//! - `view`: what the settings and the pairing screen show, and the engine's methods for them.
//! - `web`, `texts`: the web app's files and texts.
//!
//! Nothing runs for the phone while no phone can connect (§5, "Coût"): no file before the
//! first "Connect a phone", the relay only while it is on and a phone is paired (or the screen
//! is open), the local route only once a phone is paired (or the screen is open), unless the
//! settings say otherwise.

mod book;
mod bridge;
mod hold;
mod lan;
mod qr;
mod relay;
mod routes;
pub mod said;
mod store;
pub mod texts;
mod view;
pub mod web;

use std::net::SocketAddr;
use std::sync::{Arc, Weak};

use alpaa_relay::client::{Accepted, Admission, ChannelCloser};
use alpaa_relay::e2e::{CloseReason, PairingOffer, PcIdentity, PublicKey};
use parking_lot::Mutex;
use tokio_util::sync::DropGuard;

pub use alpaa_relay::wire::DEFAULT_RELAY;
pub(crate) use bridge::Door;
pub use bridge::{EffortLine, ModelLine, RelayRoute, Routes, SpeedLine};
pub(crate) use hold::left;
pub use qr::Qr;
pub use view::{
    AskingPhone, PairingView, PhoneView, PhonesView, RelayApp, RemovedPhone, RouteState,
};

use crate::config::PhoneConfig;
use crate::{EngineEvent, Inner};
use book::Book;
use routes::reconcile;

/// The phones' part of the engine.
pub(crate) struct Phones {
    /// Shared with the relay and local network tasks, which ask it who gets in.
    book: Arc<Book>,
    st: Mutex<State>,
    /// A test's step, run by the next reconcile just before it takes `st`: what lands between
    /// two of its steps.
    #[cfg(test)]
    before_reconcile: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

#[derive(Default)]
struct State {
    /// The host's loopback channel, while this process serves.
    door: Option<Door>,
    /// The pairing screen is open: some front end holds it (`holders`).
    pairing: bool,
    /// The front ends showing the code (this process's window, a terminal's palette).
    holders: Vec<hold::Hold>,
    /// The phone paired while the screen is open (the screen says so).
    paired_now: Option<PublicKey>,
    /// A page was served on the local route since the screen opened: a phone reached the PC
    /// (else the screen says what may block it, the system's firewall).
    page_served: bool,
    relay: Option<Running>,
    relay_state: RouteState,
    lan: Option<Running>,
    lan_state: RouteState,
    /// Where the local route listens, once it does.
    lan_at: Option<SocketAddr>,
    /// The phones connected now, each by its channel.
    links: Vec<LinkEntry>,
    next_link: u64,
    /// Numbers each route started, so a route's task never speaks for the one that replaced it.
    next_run: u64,
    /// What the relay's host said of this build's web app, for the relay it was asked of.
    app: Option<AppCheck>,
    /// The kind of the code shown for the current token (the relay's copy, or the local
    /// address), kept while it is shown: a code never changes under the camera.
    code_on_relay: Option<bool>,
    /// The phone that spent the code and waits for the user's answer on the PC.
    asking: Option<Asking>,
    /// Changes the code's token every `ROTATE` while it is shown; dropped (stopped) with it.
    rotation: Option<DropGuard>,
}

/// A phone waiting for the user's answer (`Book::pending`): its name once it said it, and what
/// tells its bridge the answer (dropped: refused).
struct Asking {
    phone: PublicKey,
    name: Option<String>,
    answer: tokio::sync::watch::Sender<bool>,
}

/// How long a phone waits for the user's answer before it is refused, as if the code had run
/// out: nothing happens without the click.
pub(super) const ASK_WAIT: std::time::Duration = std::time::Duration::from_secs(5 * 60);
/// How often the code shown changes: a photo of it, or a shared screen, is soon worth nothing.
const ROTATE: std::time::Duration = std::time::Duration::from_secs(3 * 60);

/// The relay's host asked whether it serves this build's web app (`relay::check_app`).
struct AppCheck {
    relay: String,
    state: RelayApp,
    run: u64,
}

impl State {
    /// What is known of the app on the relay `cfg` names, while the relay is on.
    fn relay_app(&self, cfg: &PhoneConfig) -> RelayApp {
        match &self.app {
            Some(c) if cfg.relay && c.relay == cfg.relay_address() => c.state,
            _ => RelayApp::Unknown,
        }
    }

    /// Whether the code opens the relay's copy of the app: decided once per code (the relay on,
    /// its host serving this build's app, the relay not out of reach), then kept; None while the
    /// relay's host has not answered yet. The relay switched off goes back to the local address.
    fn code_kind(&self, cfg: &PhoneConfig) -> Option<bool> {
        if !cfg.relay {
            return Some(false);
        }
        if let Some(kind) = self.code_on_relay {
            return Some(kind);
        }
        match self.relay_app(cfg) {
            RelayApp::Present => Some(self.relay_state != RouteState::Retrying),
            RelayApp::Unknown | RelayApp::Checking => None,
            RelayApp::Missing | RelayApp::Unreachable => Some(false),
        }
    }
}

/// The two ways a phone reaches the PC.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    Relay,
    Lan,
}

/// A route running: what it was started with (a relay's address, a listening address), its
/// number, and what stops it when dropped.
struct Running {
    with: String,
    run: u64,
    _stop: DropGuard,
}

struct LinkEntry {
    id: u64,
    phone: PublicKey,
    way: Way,
    closer: ChannelCloser,
}

impl Phones {
    /// Whether a phone is paired with this PC (`background`).
    pub(crate) fn any_paired(&self) -> bool {
        self.book.any_phone()
    }

    pub(crate) fn new(data: &std::path::Path) -> Phones {
        Phones {
            // Shared: the relay endpoint's and the local route's tasks ask it who gets in.
            book: Arc::new(Book::new(data.join("phones"))),
            st: Mutex::new(State::default()),
            #[cfg(test)]
            before_reconcile: Mutex::new(None),
        }
    }
}

/// This process serves phones as long as it lives (`host::Serving`): dropped, the routes stop
/// and the phones connected now go (they come back to the next host).
pub(crate) struct Attached(Weak<Inner>);

/// The host starts serving with its loopback channel at `door`.
pub(crate) fn attach(inner: &Arc<Inner>, door: Door) -> Attached {
    inner.phones.st.lock().door = Some(door);
    let weak = Arc::downgrade(inner);
    let task = Weak::clone(&weak);
    inner.rt.spawn(async move {
        let Some(inner) = task.upgrade() else {
            return;
        };
        // The file is read off the runtime's workers: they keep serving meanwhile.
        let book = Arc::clone(&inner.phones.book);
        let _ = tokio::task::spawn_blocking(move || book.load()).await;
        reconcile(&inner);
    });
    Attached(weak)
}

impl Drop for Attached {
    fn drop(&mut self) {
        let Some(inner) = self.0.upgrade() else {
            return;
        };
        let links = {
            let mut st = inner.phones.st.lock();
            st.door = None;
            st.relay = None;
            st.lan = None;
            st.relay_state = RouteState::Off;
            st.lan_state = RouteState::Off;
            st.lan_at = None;
            std::mem::take(&mut st.links)
        };
        close_links(&inner, links, CloseReason::Normal);
        emit(&inner);
    }
}

/// The phones' settings changed: the routes follow, on the engine's runtime (never on the
/// window's thread).
pub(crate) fn settings_changed(inner: &Arc<Inner>) {
    let task = Arc::clone(inner);
    inner.rt.spawn(async move { reconcile(&task) });
}

/// A phone let in, by the relay or the local route: a newer channel of a phone replaces the
/// one before it, and it joins the host as a client. A phone removed since its handshake is
/// told so here (the removal takes the book before the links, so one of the two sees it).
fn welcome(inner: &Arc<Inner>, accepted: Accepted, way: Way) {
    // Whether it spent the code now is the book's to say: it waits for the user's answer then.
    let Accepted { channel, phone, .. } = accepted;
    let (id, stale, door, routes, gate) = {
        let mut st = inner.phones.st.lock();
        if !inner.phones.book.knows(&phone) {
            drop(st);
            let closer = channel.closer();
            inner
                .rt
                .spawn(async move { closer.close(CloseReason::Refused).await });
            return;
        }
        // A copy for the bridge task, which outlives the lock (a port and a token).
        let Some(door) = st.door.clone() else {
            return;
        };
        st.next_link += 1;
        let id = st.next_link;
        let (stale, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut st.links)
            .into_iter()
            .partition(|l| l.phone == phone);
        st.links = kept;
        st.links.push(LinkEntry {
            id,
            phone,
            way,
            closer: channel.closer(),
        });
        // Spent the code: it waits for the user's answer, the phone that waited before refused.
        let gate = (inner.phones.book.pending() == Some(phone)).then(|| {
            let (answer, heard) = tokio::sync::watch::channel(false);
            let before = st.asking.replace(Asking {
                phone,
                name: None,
                answer,
            });
            (before, heard)
        });
        let routes = told(inner, &st);
        (id, stale, door, routes, gate)
    };
    let (gate, gone) = match gate {
        Some((before, heard)) => {
            // Another phone that waited gives way: its link is told it was refused.
            let gone = before.filter(|b| b.phone != phone).map(|b| b.phone);
            let weak = Arc::downgrade(inner);
            inner.rt.spawn(async move {
                tokio::time::sleep(ASK_WAIT).await;
                if let Some(inner) = weak.upgrade() {
                    answer(&inner, &phone, false);
                }
            });
            (
                Some(bridge::Gate {
                    inner: Arc::downgrade(inner),
                    phone,
                    heard,
                }),
                gone,
            )
        }
        None => (None, None),
    };
    if let Some(gone) = gone {
        refuse_links(inner, &gone);
    }
    close_links(inner, stale, CloseReason::Normal);
    emit(inner);
    let weak = Arc::downgrade(inner);
    inner.rt.spawn(async move {
        bridge::run(channel, door, routes, gate).await;
        if let Some(inner) = weak.upgrade() {
            inner.phones.st.lock().links.retain(|l| l.id != id);
            emit(&inner);
        }
    });
}

/// What a phone is told at each connection: the routes, and each connector's models.
fn told(inner: &Inner, st: &State) -> Routes {
    let config = inner.config.read();
    let cfg = &config.phone;
    let relay = match (cfg.relay, inner.phones.book.identity()) {
        (true, Some((id, _))) => {
            let address = cfg.relay_address();
            Some(RelayRoute {
                // Owned: the line is serialized once the lock is released.
                r: address.to_string(),
                s: id.session_for(address).as_str().to_string(),
            })
        }
        _ => None,
    };
    // The demo's own models say so, in the PC's language (`connect::model_label`).
    let demo = match crate::lang::current() {
        crate::lang::Lang::Fr => "Démo",
        crate::lang::Lang::En => "Demo",
    };
    // Owned: the line is serialized on the bridge's task, once per connection (a few dozen
    // models). What an account told it offers counts (`connect::Offering`).
    let usage = inner.usage.lock();
    let models = config
        .connectors
        .iter()
        .map(|c| {
            let offer = usage.offered(&c.id);
            let offered = offer.as_deref().map_or(&[][..], |o| o.models.as_slice());
            let o = crate::connect::Offering { config: c, offered };
            let listed = o.models();
            let list = listed
                .iter()
                .map(|&id| ModelLine {
                    id: id.to_string(),
                    label: o.label(id, demo),
                    about: o.about(id),
                    aka: o
                        .aliases(id, &listed)
                        .into_iter()
                        .map(str::to_string)
                        .collect(),
                    speeds: o
                        .speeds(id)
                        .into_iter()
                        .map(|s| SpeedLine {
                            id: s.to_string(),
                            label: crate::speed::name(Some(s), o.speed_name(id, s)).to_string(),
                            price: crate::speed::price_line(&o, id, s),
                        })
                        .collect(),
                    efforts: o
                        .efforts(id)
                        .into_iter()
                        .map(|e| EffortLine {
                            id: e.to_string(),
                            label: crate::effort::word(e).to_string(),
                        })
                        .collect(),
                    effort: o.default_effort(id).map(str::to_string),
                })
                .collect();
            (c.id.clone(), list)
        })
        .collect();
    drop(usage);
    Routes {
        // Looked up now: the PC's address may have changed since the route started.
        lan: st.lan_at.map(routes::reachable_at).unwrap_or_default(),
        relay,
        models,
        // Owned: the line is serialized on the bridge's task (22 characters).
        bundle: web::bundle().id.clone(),
        sig: web::signature_colors(&config.signature()),
    }
}

/// The user's answer for the phone waiting (or the wait ran out: refused). Accepted, it is
/// paired for good and its bridge goes on; refused, it is forgotten and told so. Either way the
/// code shown, spent, is followed by a new one while it is shown.
pub(super) fn answer(inner: &Arc<Inner>, phone: &PublicKey, accept: bool) {
    let ph = &inner.phones;
    let asking = {
        let mut st = ph.st.lock();
        if st.asking.as_ref().is_none_or(|a| a.phone != *phone) {
            return;
        }
        let asking = st.asking.take();
        if accept && ph.book.accept(phone) {
            if st.pairing {
                st.paired_now = Some(*phone);
            }
        } else {
            ph.book.refuse(phone);
        }
        if st.pairing && ph.book.token().is_none() {
            ph.book.issue();
            st.code_on_relay = None;
        }
        asking
    };
    match asking {
        Some(a) if accept => {
            let _ = a.answer.send(true);
        }
        // Dropped unanswered: the bridge lets the phone go, told it was refused here.
        _ => refuse_links(inner, phone),
    }
    let task = Arc::clone(inner);
    inner.rt.spawn(async move {
        // Written off the runtime's workers, then the routes follow (a first phone keeps the
        // local route open).
        let book = Arc::clone(&task.phones.book);
        let _ = tokio::task::spawn_blocking(move || book.save()).await;
        reconcile(&task);
    });
    emit(inner);
}

/// A phone waiting for the user's answer that never connected, for a demo's captures only
/// (`demo::seed`): its card shows; answered, it goes.
pub(crate) fn pretend_asking(inner: &Inner, name: String) {
    let (answer, _) = tokio::sync::watch::channel(false);
    inner.phones.st.lock().asking = Some(Asking {
        phone: PublicKey::from_bytes([7; 32]),
        name: Some(name),
        answer,
    });
}

/// Phones paired already, for a demo's captures only (`demo::seed`), kept in the demo's own data
/// folder.
pub(crate) fn pretend_paired(inner: &Inner, n: u8) {
    let book = &inner.phones.book;
    book.load();
    if book.ensure().is_none() {
        return;
    }
    let since = u32::try_from(chrono::Utc::now().timestamp()).unwrap_or(0);
    for i in 0..n {
        book.restore(store::Paired {
            key: PublicKey::from_bytes([i.wrapping_add(11); 32]),
            since: since.saturating_sub(u32::from(i) * 86_400),
        });
    }
    book.save();
}

/// The phone waiting said its name: the card on the PC says it.
pub(super) fn named(inner: &Inner, phone: &PublicKey, name: String) {
    {
        let mut st = inner.phones.st.lock();
        match st.asking.as_mut() {
            Some(a) if a.phone == *phone => a.name = Some(name),
            _ => return,
        }
    }
    emit(inner);
}

/// Closes a phone's links, told inside the channel that it was refused.
fn refuse_links(inner: &Inner, phone: &PublicKey) {
    let links = {
        let mut st = inner.phones.st.lock();
        // Split in two short lists, once per refusal.
        let (gone, kept) = std::mem::take(&mut st.links)
            .into_iter()
            .partition(|l| l.phone == *phone);
        st.links = kept;
        gone
    };
    close_links(inner, links, CloseReason::Refused);
}

fn close_links(inner: &Inner, links: Vec<LinkEntry>, reason: CloseReason) {
    for link in links {
        inner
            .rt
            .spawn(async move { link.closer.close(reason).await });
    }
}

/// The address the pairing QR code opens, with the offer in the fragment (never sent to a
/// server, docs/MOBILE.md §8.3); `on_relay` (`State::code_kind`) says which (§2.1):
///
/// - the copy of the web app the relay's host serves, over HTTPS, installable and reachable from
///   anywhere (`<relay's host>/app/<bundle>/#…&o=1`);
/// - the web app on the local route, with the direct routes (`l`) and whether the relay is on
///   (`o`).
fn pairing_url(
    id: &PcIdentity,
    token: alpaa_relay::e2e::PairingToken,
    hosts: &[String],
    cfg: &PhoneConfig,
    on_relay: bool,
) -> Option<String> {
    let relay = cfg.relay_address();
    let offer = PairingOffer {
        // Owned: the offer's type keeps its relay.
        relay: relay.to_string(),
        session: id.session_for(relay),
        pc: id.key.public(),
        token,
    };
    if on_relay {
        let folder = alpaa_relay::app::app_url(relay, &web::bundle().id)?;
        // Built once per view, while the screen is open.
        return Some(format!("{folder}#{}&o=1", offer.to_query()));
    }
    let first = hosts.first()?;
    // Built once per view, while the screen is open.
    Some(format!(
        "http://{first}/#{}&l={}&o={}",
        offer.to_query(),
        hosts.join(","),
        u8::from(cfg.relay)
    ))
}

/// The bridge's own lines, for the wire's shape.
#[cfg(test)]
pub(crate) fn bridge_sample_lines() -> Vec<String> {
    bridge::sample_lines()
}

fn emit(inner: &Inner) {
    let view = view::of(inner);
    for w in hold::told(inner) {
        inner
            .events
            .send_to(w, EngineEvent::Pairing(view::PairingView::of(&view)));
    }
    let _ = inner.events.send(EngineEvent::Phones(view));
}

#[cfg(test)]
mod tests;
