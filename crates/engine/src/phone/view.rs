//! What the settings and the pairing screen show of the phones, and the engine's methods for
//! them ("Connect a phone", remove a phone and undo it). Each change comes as
//! `EngineEvent::Phones`; the view stays with the front end that hosts (it never travels).

use std::sync::Arc;

use alpaa_relay::e2e::{CloseReason, PublicKey};
use serde::{Deserialize, Serialize};

use super::store::Paired;
use super::{ROTATE, close_links, emit, pairing_url, reconcile, routes};

use crate::{Engine, Inner};

/// A route's state, for a calm line in the settings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RouteState {
    #[default]
    Off,
    Starting,
    On,
    /// Out of reach for now: tried again on its own.
    Retrying,
    /// The address in the settings is not one (the relay's, or the local route's listening
    /// address): only the user can fix it.
    BadAddress,
    /// The local route's port is taken (by the host before this one, another program, a range
    /// the system reserved): tried again on its own, and moved if it stays taken.
    Busy,
    /// The local route's listening address is not on this PC for now (a VPN not up yet):
    /// tried again on its own.
    Unavailable,
}

/// Whether the relay's host serves this build's web app (docs/MOBILE.md §2.1), while the
/// relay is on: when it does, the pairing QR code opens it there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RelayApp {
    /// Not asked: the relay is off, or its route has not started.
    #[default]
    Unknown,
    /// Being asked (a few seconds at most): the QR code waits for the answer.
    Checking,
    /// It does.
    Present,
    /// It does not (the relay was not deployed with this version): the QR code opens the local
    /// address, and the settings say so.
    Missing,
    /// It could not be asked (the relay out of reach): the QR code opens the local address; asked
    /// again once the relay answers.
    Unreachable,
}

/// A paired phone.
// Clone: views are handed to the window, which keeps the last one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PhoneView {
    /// Its public key (base64url): what names it in `remove_phone`.
    pub key: String,
    /// When it was paired (seconds since the epoch).
    pub since: u32,
    /// Connected now.
    pub online: bool,
}

// Clone: the window keeps the last view it was sent, and the event carries one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PhonesView {
    /// The phones' file was read (before: nothing to show yet, a moment at the start).
    pub loaded: bool,
    pub phones: Vec<PhoneView>,
    /// While the pairing screen is open and the local route serves the page: what its QR code
    /// opens. None while it gets ready, or once a phone used the token.
    pub pairing: Option<String>,
    /// The QR code opens the copy of the web app on the relay's host: no page is loaded from this
    /// PC (the screen does not wait for one).
    pub pairing_on_relay: bool,
    /// Whether the relay's host serves this build's web app, while the relay is on.
    pub relay_app: RelayApp,
    /// The phone paired while the screen is open.
    pub paired_now: Option<String>,
    pub relay: RouteState,
    pub lan: RouteState,
    /// `host:port` the local route is reached at, while it listens.
    pub lan_at: Option<String>,
    /// This process hosts the engine, so it can serve phones (else the screen says so).
    pub hosting: bool,
    /// A phone loaded the page since the screen opened (else, after a while, the screen says
    /// what may block it: the system's firewall).
    pub page_served: bool,
    /// A phone spent the code and waits for the user's answer (`Engine::answer_phone`).
    pub asking: Option<AskingPhone>,
    /// This PC has its identity: the pairing was opened here before, so its local route has
    /// listened once already (and the system's firewall asked about it then).
    pub known: bool,
}

/// The pairing as a front end served by the host sees it (a terminal's palette): the code, the
/// phone waiting for an answer, the phone just let in. It goes to the front ends that hold the
/// pairing open, and to them alone (`EngineEvent::Pairing`).
// Clone: the terminal keeps the last one it was sent.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairingView {
    /// What the QR code opens; None while it gets ready.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asking: Option<AskingPhone>,
    /// A phone was let in while the code showed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub paired: bool,
    /// The local route listens, but this PC has no address on a network.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_network: bool,
}

impl PairingView {
    pub fn of(v: &PhonesView) -> PairingView {
        PairingView {
            // Owned: the view travels (an address and a key, once per change of the phones).
            code: v.pairing.clone(),
            asking: v.asking.clone(),
            paired: v.paired_now.is_some(),
            no_network: v.lan == RouteState::On && v.lan_at.is_none() && v.pairing.is_none(),
        }
    }
}

/// A phone that spent the code, waiting for the user's answer on the PC.
// Clone: part of the view the window keeps.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskingPhone {
    /// Its public key (base64url): what `answer_phone` names.
    pub key: String,
    /// What it calls itself, once it said it.
    pub name: Option<String>,
}

/// A phone just removed, to put it back with an undo.
// Copy: 36 bytes, kept by the window's notice until its time runs out.
#[derive(Clone, Copy, Debug)]
pub struct RemovedPhone(Paired);

pub(super) fn of(inner: &Inner) -> PhonesView {
    let ph = &inner.phones;
    // Mutable: the kind of the code shown is kept for as long as it is (`State::code_kind`).
    let mut st = ph.st.lock();
    let online = |key: &PublicKey| {
        st.links
            .iter()
            .any(|l| l.phone == *key && !l.closer.is_closed())
    };
    // Keys as text for the window (a handful of phones, once per change).
    let phones = ph
        .book
        .phones()
        .into_iter()
        .map(|p| PhoneView {
            key: p.key.to_base64(),
            since: p.since,
            online: online(&p.key),
        })
        // A handful of phones, for the window's view.
        .collect();
    // Looked up at each view: the PC may have changed networks since the route started.
    let hosts = st.lan_at.map(routes::reachable_at).unwrap_or_default();
    let config = inner.config.read();
    let relay_app = st.relay_app(&config.phone);
    let kind = st.code_kind(&config.phone);
    let pairing = match (st.pairing, ph.book.token(), ph.book.identity(), kind) {
        (true, Some(token), Some((id, _)), Some(on_relay)) => {
            pairing_url(&id, token, &hosts, &config.phone, on_relay).map(|url| (url, on_relay))
        }
        _ => None,
    };
    drop(config);
    let (pairing, pairing_on_relay) = match pairing {
        Some((url, on_relay)) => {
            st.code_on_relay = Some(on_relay);
            (Some(url), on_relay)
        }
        None => (None, false),
    };
    PhonesView {
        loaded: ph.book.loaded(),
        phones,
        pairing,
        pairing_on_relay,
        relay_app,
        // Owned: the view goes to the window, past the lock.
        paired_now: st.paired_now.map(|k| k.to_base64()),
        relay: st.relay_state,
        lan: st.lan_state,
        lan_at: hosts.into_iter().next(),
        hosting: st.door.is_some(),
        page_served: st.page_served,
        // Owned: the view goes to the window, past the lock (a key and a short name).
        asking: st.asking.as_ref().map(|a| AskingPhone {
            key: a.phone.to_base64(),
            name: a.name.clone(),
        }),
        known: ph.book.made(),
    }
}

/// Changes the code's token every `ROTATE` while it is shown, and while no phone waits for an
/// answer: a photo of the code, or a shared screen, is soon worth nothing. Stops when dropped.
pub(super) fn rotate(inner: &Arc<Inner>) -> tokio_util::sync::DropGuard {
    let stop = tokio_util::sync::CancellationToken::new();
    let token = stop.clone();
    let weak = Arc::downgrade(inner);
    inner.rt.spawn(async move {
        loop {
            tokio::select! {
                _ = tokio::time::sleep(ROTATE) => {}
                _ = token.cancelled() => return,
            }
            let Some(inner) = weak.upgrade() else {
                return;
            };
            {
                let mut st = inner.phones.st.lock();
                if !st.pairing || inner.phones.book.pending().is_some() {
                    continue;
                }
                inner.phones.book.issue();
                st.code_on_relay = None;
            }
            emit(&inner);
        }
    });
    stop.drop_guard()
}

impl Engine {
    /// The phones as the settings show them now (`EngineEvent::Phones` says each change).
    pub fn phones(&self) -> PhonesView {
        of(&self.inner)
    }

    /// The phones' settings alone (the window reads them at each frame of its phone views:
    /// the whole settings would be copied for nothing).
    pub fn phone_config(&self) -> crate::config::PhoneConfig {
        self.inner.config.read().phone.clone()
    }

    /// Removes a phone at once: its connections close (it is told it was removed), and it is
    /// refused from now on. What it was, for an undo; None if it is not paired.
    pub fn remove_phone(&self, key: &str) -> Option<RemovedPhone> {
        let key = PublicKey::from_base64(key).ok()?;
        let ph = &self.inner.phones;
        let removed = ph.book.remove(&key)?;
        let links = {
            let mut st = ph.st.lock();
            let (gone, kept) = std::mem::take(&mut st.links)
                .into_iter()
                .partition(|l| l.phone == key);
            st.links = kept;
            gone
        };
        close_links(&self.inner, links, CloseReason::Refused);
        self.saved_then_reconciled();
        Some(RemovedPhone(removed))
    }

    /// Puts a removed phone back (Undo): it gets in again at its next try.
    pub fn restore_phone(&self, phone: RemovedPhone) {
        self.inner.phones.book.restore(phone.0);
        self.saved_then_reconciled();
    }

    /// Writes the phones off the window's thread, then follows with the routes.
    fn saved_then_reconciled(&self) {
        let inner = Arc::clone(&self.inner);
        self.inner.rt.spawn(async move {
            let book = Arc::clone(&inner.phones.book);
            let _ = tokio::task::spawn_blocking(move || book.save()).await;
            reconcile(&inner);
        });
        emit(&self.inner);
    }
}
