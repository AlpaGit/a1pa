//! Who gets in (docs/MOBILE.md §4, §8.4): the phones paired and not removed, and, once, the
//! holder of the pairing token shown now. A phone that spends the token is not paired yet: it
//! waits for the user's click on the PC (`pending`), in memory only, and is let in to wait (a
//! connection lost meanwhile comes back); accepted, it is kept, refused, it is forgotten. The
//! relay and local network tasks ask it (`Admission`), the settings change it; every change is
//! written at once (`store`), off the window's thread.

use std::path::PathBuf;
use std::time::Instant;

use alpaa_relay::client::Admission;
use alpaa_relay::e2e::{PairingToken, PcIdentity, PublicKey};
use parking_lot::Mutex;

use super::store::{self, Paired, Store};

pub(crate) struct Book {
    path: PathBuf,
    st: Mutex<St>,
    /// Writes go one at a time, each with the state as it is then: the last one wins.
    saving: Mutex<()>,
}

#[derive(Default)]
struct St {
    /// None until read, or while no phone was ever asked for (no file).
    store: Option<Store>,
    loaded: bool,
    /// The pairing code's token, until a phone uses it, the code changes or it is hidden.
    token: Option<PairingToken>,
    /// The phone that spent a token and waits for the user's answer on the PC, since when: one
    /// that never got as far as its card (its connection lost before) is let go after
    /// `ASK_WAIT` all the same, and a new code can show.
    pending: Option<(PublicKey, Instant)>,
}

impl St {
    /// The phone waiting, as of `now`; one waiting past `ASK_WAIT` is let go.
    fn pending_at(&mut self, now: Instant) -> Option<PublicKey> {
        if self
            .pending
            .is_some_and(|(_, since)| now.duration_since(since) > super::ASK_WAIT)
        {
            self.pending = None;
        }
        self.pending.map(|(p, _)| p)
    }
}

impl Book {
    pub fn new(path: PathBuf) -> Book {
        Book {
            path,
            st: Mutex::new(St::default()),
            saving: Mutex::new(()),
        }
    }

    /// Reads the file, once (on the engine's runtime: never on the window's thread).
    pub fn load(&self) {
        if self.st.lock().loaded {
            return;
        }
        let store = store::load(&self.path);
        let mut st = self.st.lock();
        if !st.loaded {
            st.store = store;
            st.loaded = true;
        }
    }

    pub fn loaded(&self) -> bool {
        self.st.lock().loaded
    }

    /// The identity and the local route's port, made the first time a phone is asked for.
    /// None: the system's random source failed (said in the log; the screen says it waits).
    pub fn ensure(&self) -> Option<(PcIdentity, u16)> {
        let created = {
            let mut st = self.st.lock();
            if let Some(s) = &st.store {
                // Clone: the endpoints own their identity (the relay library takes it by value).
                return Some((s.identity.clone(), s.port));
            }
            let Some(store) = Store::create(free) else {
                tracing::warn!("phones: no identity: the system's random source failed");
                return None;
            };
            // Clone: as above, the caller's copy.
            let made = (store.identity.clone(), store.port);
            st.store = Some(store);
            made
        };
        self.save();
        Some(created)
    }

    /// The local route's port could not be listened on for a long while (another program took
    /// it, the system reserved it): a new one, kept. A phone paired before finds it through the
    /// relay, or with a new scan.
    pub fn move_port(&self) -> Option<u16> {
        let port = store::draw_port(free)?;
        {
            let mut st = self.st.lock();
            st.store.as_mut()?.port = port;
        }
        self.save();
        Some(port)
    }

    /// This PC has its identity: the pairing was opened here before (so the local route has
    /// listened once, and the system's firewall asked about it then).
    pub fn made(&self) -> bool {
        self.st.lock().store.is_some()
    }

    /// The identity and port, if there is a store.
    pub fn identity(&self) -> Option<(PcIdentity, u16)> {
        // Clone: the endpoints own their identity.
        self.st
            .lock()
            .store
            .as_ref()
            .map(|s| (s.identity.clone(), s.port))
    }

    pub fn phones(&self) -> Vec<Paired> {
        // A copy for a view: a handful of 36-byte entries.
        let st = self.st.lock();
        st.store
            .as_ref()
            .map_or_else(Vec::new, |s| s.phones.clone())
    }

    pub fn any_phone(&self) -> bool {
        self.st
            .lock()
            .store
            .as_ref()
            .is_some_and(|s| !s.phones.is_empty())
    }

    /// A new token for the pairing screen; the one before is void.
    pub fn issue(&self) -> Option<PairingToken> {
        let token = PairingToken::generate().ok()?;
        self.st.lock().token = Some(token);
        Some(token)
    }

    pub fn revoke(&self) {
        self.st.lock().token = None;
    }

    pub fn token(&self) -> Option<PairingToken> {
        self.st.lock().token
    }

    /// The phone waiting for the user's answer.
    pub fn pending(&self) -> Option<PublicKey> {
        self.pending_at(Instant::now())
    }

    /// The same, as of `now`.
    pub fn pending_at(&self, now: Instant) -> Option<PublicKey> {
        self.st.lock().pending_at(now)
    }

    /// The user accepted the phone waiting: it is paired, for good. Written by the caller
    /// (`save`), off the window's thread. False if no such phone waits.
    pub fn accept(&self, phone: &PublicKey) -> bool {
        let mut st = self.st.lock();
        if st.pending_at(Instant::now()) != Some(*phone) {
            return false;
        }
        st.pending = None;
        let Some(store) = st.store.as_mut() else {
            return false;
        };
        if !store.phones.iter().any(|p| p.key == *phone) {
            store.phones.push(Paired {
                key: *phone,
                since: now_secs(),
            });
        }
        true
    }

    /// The phone waiting is refused (by the user, or the wait ran out): it is forgotten. False
    /// if it was not waiting.
    pub fn refuse(&self, phone: &PublicKey) -> bool {
        let mut st = self.st.lock();
        let was = st.pending_at(Instant::now()) == Some(*phone);
        if was {
            st.pending = None;
        }
        was
    }

    /// Removes a phone: its next hello is refused. What it was, for an undo. Written by the
    /// caller (`save`), off the window's thread.
    pub fn remove(&self, key: &PublicKey) -> Option<Paired> {
        let removed = {
            let mut st = self.st.lock();
            let phones = &mut st.store.as_mut()?.phones;
            let at = phones.iter().position(|p| p.key == *key)?;
            phones.remove(at)
        };
        Some(removed)
    }

    /// Puts a removed phone back (an undo): it gets in again at its next try. Written by the
    /// caller.
    pub fn restore(&self, phone: Paired) {
        {
            let mut st = self.st.lock();
            let Some(store) = st.store.as_mut() else {
                return;
            };
            if store.phones.iter().any(|p| p.key == phone.key) {
                return;
            }
            store.phones.push(phone);
            store.phones.sort_by_key(|p| p.since);
        }
    }

    /// Writes the store as it is now.
    pub fn save(&self) {
        let _one = self.saving.lock();
        // Clone: encoded off the state's lock, so the admission never waits on the disk.
        let Some(store) = self.st.lock().store.clone() else {
            return;
        };
        store::save(&self.path, &store);
    }
}

impl Admission for Book {
    /// Paired, or waiting for the user's answer (let in to wait).
    fn knows(&self, phone: &PublicKey) -> bool {
        let mut st = self.st.lock();
        st.pending_at(Instant::now()) == Some(*phone)
            || st
                .store
                .as_ref()
                .is_some_and(|s| s.phones.iter().any(|p| p.key == *phone))
    }

    fn token_valid(&self, token: &PairingToken) -> bool {
        self.st.lock().token == Some(*token)
    }

    /// The token spent and the phone set waiting for the user's answer, in one step: nothing is
    /// written before the user accepts it. A phone that waited before is refused by the one
    /// that comes now (one answer is asked at a time).
    fn redeem(&self, token: &PairingToken, phone: &PublicKey) -> bool {
        let mut st = self.st.lock();
        if st.token != Some(*token) || st.store.is_none() {
            return false;
        }
        st.token = None;
        st.pending = Some((*phone, Instant::now()));
        true
    }
}

/// Whether the local route could listen on `port` (asked on loopback: what the system reserves,
/// or another program holds, is so on every address).
fn free(port: u16) -> bool {
    std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, port)).is_ok()
}

fn now_secs() -> u32 {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    u32::try_from(secs).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_token_lets_one_phone_in_once_and_is_kept_on_disk() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("phones");
        let book = Book::new(path.clone());
        book.load();
        assert!(
            book.identity().is_none(),
            "nothing before a phone is asked for"
        );
        let (identity, port) = book.ensure().unwrap();
        let token = book.issue().unwrap();
        let (a, b) = (
            PublicKey::from_bytes([1; 32]),
            PublicKey::from_bytes([2; 32]),
        );
        assert!(!book.knows(&a));
        assert!(book.token_valid(&token));
        assert!(book.redeem(&token, &a));
        assert!(!book.redeem(&token, &b), "one phone per token");
        assert!(!book.token_valid(&token));
        // Let in to wait for the user's answer, and nothing written before it.
        assert!(book.knows(&a) && !book.knows(&b));
        assert_eq!(book.pending(), Some(a));
        assert!(book.phones().is_empty());
        assert!(book.accept(&a));
        assert!(!book.accept(&a), "answered once");
        book.save();
        // Another engine on the same folder finds the same PC and the same phone.
        let again = Book::new(path);
        again.load();
        let (same, same_port) = again.identity().unwrap();
        assert_eq!(same.key.public(), identity.key.public());
        assert_eq!(same_port, port);
        assert!(again.knows(&a));
        // Removed, then put back (an undo), it is written each time.
        let removed = again.remove(&a).unwrap();
        again.save();
        assert!(!again.knows(&a));
        let reread = Book::new(dir.path().join("phones"));
        reread.load();
        assert!(!reread.knows(&a), "a removal is written");
        again.restore(removed);
        assert!(again.knows(&a));
        assert_eq!(again.phones(), vec![removed]);
    }

    #[test]
    fn a_phone_refused_or_left_waiting_never_gets_in() {
        let dir = tempfile::tempdir().unwrap();
        let book = Book::new(dir.path().join("phones"));
        book.load();
        book.ensure().unwrap();
        let (a, b) = (
            PublicKey::from_bytes([1; 32]),
            PublicKey::from_bytes([2; 32]),
        );
        let token = book.issue().unwrap();
        assert!(book.redeem(&token, &a));
        assert!(book.refuse(&a));
        assert!(!book.knows(&a) && !book.accept(&a));
        // A second phone with the next code: the first, still waiting, gives way to it.
        let first = book.issue().unwrap();
        assert!(book.redeem(&first, &a));
        let second = book.issue().unwrap();
        assert!(book.redeem(&second, &b));
        assert!(!book.knows(&a) && book.knows(&b));
        assert!(book.phones().is_empty(), "nothing kept without an answer");
        // Waiting past the wait (its connection lost before its card): let go, and a new code
        // can show.
        let later = Instant::now() + super::super::ASK_WAIT + std::time::Duration::from_secs(1);
        assert_eq!(book.pending_at(later), None);
        assert!(!book.knows(&b) && !book.accept(&b));
    }

    #[test]
    fn a_new_code_voids_the_one_before() {
        let dir = tempfile::tempdir().unwrap();
        let book = Book::new(dir.path().join("phones"));
        book.load();
        book.ensure().unwrap();
        let first = book.issue().unwrap();
        let second = book.issue().unwrap();
        assert!(!book.token_valid(&first), "a new code voids the one before");
        assert!(book.token_valid(&second));
    }
}
