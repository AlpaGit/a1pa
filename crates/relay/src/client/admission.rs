//! Who the PC lets in (docs/MOBILE.md §4 and §8.4): phones it paired before and has not removed,
//! and, once, the holder of a pairing token. The engine keeps this in its settings; [`Roster`] is
//! the in-memory version (tests, and the reference for what the engine stores).

use std::collections::HashSet;
use std::sync::Mutex;

use crate::e2e::{E2eError, PairingToken, PublicKey};

/// The PC's decisions about phones. Called from the relay tasks: keep each call short.
pub trait Admission: Send + Sync {
    /// A phone paired before and not removed since.
    fn knows(&self, phone: &PublicKey) -> bool;
    /// A pairing token issued and not used yet (checked when an unknown phone says hello).
    fn token_valid(&self, token: &PairingToken) -> bool;
    /// Uses the token for this phone and remembers the phone, at once; `false` if the token was
    /// used meanwhile (two phones racing with the same QR code: only one gets in).
    fn redeem(&self, token: &PairingToken, phone: &PublicKey) -> bool;
}

#[derive(Default)]
struct Inner {
    phones: HashSet<PublicKey>,
    tokens: HashSet<PairingToken>,
}

/// Paired phones and live tokens, in memory.
#[derive(Default)]
pub struct Roster {
    inner: Mutex<Inner>,
}

impl Roster {
    pub fn new() -> Roster {
        Roster::default()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// A new one-time token, for a new QR code.
    pub fn issue(&self) -> Result<PairingToken, E2eError> {
        let token = PairingToken::generate()?;
        self.lock().tokens.insert(token);
        Ok(token)
    }

    /// Forgets every unused token (the QR code was closed).
    pub fn revoke_tokens(&self) {
        self.lock().tokens.clear();
    }

    pub fn add(&self, phone: PublicKey) {
        self.lock().phones.insert(phone);
    }

    /// Removes a phone: its next hello is refused. `true` if it was there.
    pub fn remove(&self, phone: &PublicKey) -> bool {
        self.lock().phones.remove(phone)
    }

    pub fn phones(&self) -> Vec<PublicKey> {
        let mut phones: Vec<_> = self.lock().phones.iter().copied().collect();
        phones.sort();
        phones
    }
}

impl Admission for Roster {
    fn knows(&self, phone: &PublicKey) -> bool {
        self.lock().phones.contains(phone)
    }

    fn token_valid(&self, token: &PairingToken) -> bool {
        self.lock().tokens.contains(token)
    }

    fn redeem(&self, token: &PairingToken, phone: &PublicKey) -> bool {
        let mut inner = self.lock();
        if !inner.tokens.remove(token) {
            return false;
        }
        inner.phones.insert(*phone);
        true
    }
}
