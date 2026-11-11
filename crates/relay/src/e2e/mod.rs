//! The end-to-end layer between the PC and a phone (docs/MOBILE.md §8.3 to §8.6), pure and
//! without IO, so the PC (this crate), the test phone and the web app (tweetnacl) share it byte
//! for byte.
//!
//! Primitives, all in tweetnacl: X25519 (`nacl.scalarMult`), SHA-512 (`nacl.hash`) and
//! XSalsa20-Poly1305 (`nacl.secretbox`). No WebCrypto, so the web app works even where the
//! browser does not give `crypto.subtle` (a page over plain HTTP on the local network).

mod handshake;
mod keys;
mod offer;
mod record;

pub use handshake::{
    CONFIRM_LEN, HELLO_LEN, Hello, PendingConfirm, PhoneHandshake, PhoneOutcome, Status, VERSION,
    WELCOME_LEN, read_hello,
};
pub use keys::{KeyPair, PairingToken, PcIdentity, PublicKey};
pub use offer::{OfferError, PairingOffer};
pub use record::{
    CloseReason, MAX_CHUNK, MAX_RECORD, Opened, Opener, RECORD_OVERHEAD, Sealer, SessionKeys,
};

/// Why an end-to-end step failed. None of these says more than needed to whoever sent the bytes.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum E2eError {
    #[error("the system's random source failed")]
    Random,
    #[error("a handshake message has the wrong length")]
    Length,
    #[error("unknown protocol version {0}")]
    Version(u8),
    /// Wrong key, tampered bytes, a replayed, dropped or reordered record: all look the same.
    #[error("a message failed authentication")]
    Auth,
    #[error("a peer key is a low-order point")]
    WeakKey,
    #[error("a message is over {0} bytes")]
    TooLarge(usize),
    #[error("unknown record type {0}")]
    Record(u8),
    #[error("the message counter is exhausted")]
    Exhausted,
    #[error("malformed key or token")]
    Encoding,
}

pub(crate) mod nacl {
    //! The NaCl `secretbox` construction (XSalsa20-Poly1305, 16-byte tag first), and the nonce
    //! made of a counter.

    use crypto_secretbox::aead::{Aead, KeyInit};
    use crypto_secretbox::{Key, Nonce, XSalsa20Poly1305};

    use super::E2eError;

    pub const TAG: usize = 16;

    /// The 24-byte nonce of message number `n`: `n` as 8 little-endian bytes, then 16 zeros.
    pub fn nonce(n: u64) -> [u8; 24] {
        let mut out = [0u8; 24];
        out[..8].copy_from_slice(&n.to_le_bytes());
        out
    }

    pub fn seal(key: &[u8; 32], n: u64, plain: &[u8]) -> Result<Vec<u8>, E2eError> {
        XSalsa20Poly1305::new(Key::from_slice(key))
            .encrypt(Nonce::from_slice(&nonce(n)), plain)
            .map_err(|_| E2eError::TooLarge(plain.len()))
    }

    pub fn open(key: &[u8; 32], n: u64, sealed: &[u8]) -> Result<Vec<u8>, E2eError> {
        if sealed.len() < TAG {
            return Err(E2eError::Auth);
        }
        XSalsa20Poly1305::new(Key::from_slice(key))
            .decrypt(Nonce::from_slice(&nonce(n)), sealed)
            .map_err(|_| E2eError::Auth)
    }
}

/// Bytes from the system's random source.
pub(crate) fn random<const N: usize>() -> Result<[u8; N], E2eError> {
    let mut out = [0u8; N];
    getrandom::fill(&mut out).map_err(|_| E2eError::Random)?;
    Ok(out)
}

#[cfg(test)]
mod tests;
