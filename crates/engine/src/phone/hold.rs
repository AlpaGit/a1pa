//! Who holds the pairing open (docs/MOBILE.md §4): this process's window (its page, the foot
//! of its list), a terminal's dialog, as a client of the host. The pairing stays open while any
//! front end holds it, each holder that is not this process's is told the code alone
//! (`EngineEvent::Pairing`), and a client's hold goes with its connection. A phone, a client too,
//! never holds it nor answers for another phone: only a click on the PC lets one in.

use std::sync::Arc;

use alpaa_relay::e2e::PublicKey;

use super::reconcile;
use super::view::{RelayApp, rotate};
use crate::drafts::{LOCAL, Writer};
use crate::{Engine, Inner};

/// A hold: the front end, and the connection it came by (0: this process's own).
pub(super) type Hold = (Writer, u64);

/// Whether front end `w` is a phone (`bridge::front_of`).
fn phone(w: Writer) -> bool {
    w & (1 << 62) != 0 && w & (1 << 63) == 0
}

impl Engine {
    /// "Connect a phone": a one-time token, and the routes open while the screen is (the QR
    /// code comes in a moment as `EngineEvent::Phones`). The first time, the PC's identity is
    /// made and kept. The screen's state is set here, at once, so a close that follows an open
    /// always wins over it, whatever order their work runs in.
    pub fn open_pairing(&self) {
        self.open_pairing_as(LOCAL, 0);
    }

    /// The same, for front end `w` (a terminal's palette): the pairing stays open while any front
    /// end holds it, and each holder that is not this process's is told the code
    /// (`EngineEvent::Pairing`).
    pub(crate) fn open_pairing_as(&self, w: Writer, conn: u64) {
        if phone(w) {
            return;
        }
        {
            let mut st = self.inner.phones.st.lock();
            // Opened anew, or again by the same front end (another phone to connect): a new
            // code. Another front end joining sees the code as it is.
            let anew = !st.pairing || st.holders.iter().any(|(h, _)| *h == w);
            if !st.holders.contains(&(w, conn)) {
                // A few front ends at most.
                st.holders.push((w, conn));
            }
            st.pairing = true;
            if !anew {
                drop(st);
                super::emit(&self.inner);
                return;
            }
            st.paired_now = None;
            st.page_served = false;
            // A new code: its kind is decided again.
            st.code_on_relay = None;
            // The relay's host had no copy of this build's app, or could not be asked: asked
            // again (the relay may have been deployed since).
            let stale = st
                .app
                .as_ref()
                .is_some_and(|c| matches!(c.state, RelayApp::Missing | RelayApp::Unreachable));
            if stale {
                st.app = None;
            }
        }
        let inner = Arc::clone(&self.inner);
        self.inner.rt.spawn(async move {
            let ph = &inner.phones;
            // The file read, and written the first time, off the runtime's workers.
            let book = Arc::clone(&ph.book);
            let made = tokio::task::spawn_blocking(move || {
                book.load();
                book.ensure().is_some()
            })
            .await;
            if !matches!(made, Ok(true)) {
                return;
            }
            {
                // Under the screen's lock: a token is never issued once the screen closed.
                let mut st = ph.st.lock();
                if st.pairing && ph.book.token().is_none() && ph.book.pending().is_none() {
                    ph.book.issue();
                }
                if st.pairing && st.rotation.is_none() {
                    st.rotation = Some(rotate(&inner));
                }
            }
            reconcile(&inner);
        });
    }

    /// The user's answer to the phone that spent the code (`PhonesView::asking`): accepted, it
    /// is paired for good; refused, it is let go, told so.
    pub fn answer_phone(&self, key: &str, accept: bool) {
        self.answer_phone_as(LOCAL, key, accept);
    }

    /// The same, from front end `w`: never a phone's.
    pub(crate) fn answer_phone_as(&self, w: Writer, key: &str, accept: bool) {
        if phone(w) {
            return;
        }
        let Ok(key) = PublicKey::from_base64(key) else {
            return;
        };
        super::answer(&self.inner, &key, accept);
    }

    /// The pairing screen closed: its token is void at once, and the routes it opened close.
    pub fn close_pairing(&self) {
        self.close_pairing_as(LOCAL, None);
    }

    /// Front end `w` no longer shows the code: closed (`conn` None: every hold it has), or its
    /// connection `conn` gone (that hold alone: a newer connection of the same front end keeps
    /// its own). The pairing closes with its last holder.
    pub(crate) fn close_pairing_as(&self, w: Writer, conn: Option<u64>) {
        {
            let mut st = self.inner.phones.st.lock();
            let had = st.holders.len();
            st.holders
                .retain(|(h, c)| *h != w || conn.is_some_and(|conn| *c != conn));
            if st.holders.len() == had || !st.holders.is_empty() {
                return;
            }
            st.pairing = false;
            st.paired_now = None;
            st.code_on_relay = None;
            st.rotation = None;
            self.inner.phones.book.revoke();
        }
        let inner = Arc::clone(&self.inner);
        self.inner.rt.spawn(async move { reconcile(&inner) });
    }
}

/// Front end `w` left the host by connection `conn`: the code it showed goes with it.
pub(crate) fn left(engine: &Engine, w: Writer, conn: u64) {
    engine.close_pairing_as(w, Some(conn));
}

/// The front ends besides this process's that hold the pairing, each told the code once.
pub(super) fn told(inner: &Inner) -> Vec<Writer> {
    let st = inner.phones.st.lock();
    // A handful of front ends at most, copied out of the lock.
    let mut out: Vec<Writer> = st
        .holders
        .iter()
        .map(|(w, _)| *w)
        .filter(|w| *w != LOCAL)
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}
