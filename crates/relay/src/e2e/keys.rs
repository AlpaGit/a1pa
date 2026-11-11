//! Keys and tokens: the PC's persistent identity, a phone's key pair, the one-time pairing token.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use sha2::{Digest, Sha512};
use x25519_dalek::StaticSecret;
use zeroize::Zeroizing;

use super::{E2eError, random};
use crate::wire::SessionId;

/// A Curve25519 public key (32 bytes), the PC's or a phone's.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PublicKey([u8; 32]);

impl PublicKey {
    pub const fn from_bytes(bytes: [u8; 32]) -> PublicKey {
        PublicKey(bytes)
    }

    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// Unpadded base64url, as in the pairing offer.
    pub fn to_base64(&self) -> String {
        URL_SAFE_NO_PAD.encode(self.0)
    }

    pub fn from_base64(text: &str) -> Result<PublicKey, E2eError> {
        decode_exact(text).map(PublicKey)
    }
}

impl std::fmt::Debug for PublicKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "PublicKey({}..)", &self.to_base64()[..8])
    }
}

/// A Curve25519 key pair. The secret is wiped from memory when dropped.
#[derive(Clone)]
pub struct KeyPair {
    secret: StaticSecret,
    public: PublicKey,
}

impl KeyPair {
    pub fn generate() -> Result<KeyPair, E2eError> {
        let bytes = Zeroizing::new(random::<32>()?);
        Ok(KeyPair::from_secret_bytes(*bytes))
    }

    /// The pair of a stored secret (any 32 bytes: X25519 clamps them, as tweetnacl does).
    pub fn from_secret_bytes(bytes: [u8; 32]) -> KeyPair {
        let secret = StaticSecret::from(bytes);
        let public = PublicKey(*x25519_dalek::PublicKey::from(&secret).as_bytes());
        KeyPair { secret, public }
    }

    /// The secret, to store it (in the engine's data folder; the web app keeps its own).
    pub fn secret_bytes(&self) -> Zeroizing<[u8; 32]> {
        Zeroizing::new(self.secret.to_bytes())
    }

    pub fn public(&self) -> PublicKey {
        self.public
    }

    /// X25519 with a peer's public key; a low-order peer key (an all-zero result) is refused.
    pub(crate) fn dh(&self, peer: &PublicKey) -> Result<Zeroizing<[u8; 32]>, E2eError> {
        let shared = self
            .secret
            .diffie_hellman(&x25519_dalek::PublicKey::from(peer.0));
        if !shared.was_contributory() {
            return Err(E2eError::WeakKey);
        }
        Ok(Zeroizing::new(*shared.as_bytes()))
    }
}

impl std::fmt::Debug for KeyPair {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KeyPair")
            .field("public", &self.public)
            .finish_non_exhaustive()
    }
}

/// What the PC keeps for good: its key pair (phones know its public half from the QR code) and
/// the secret that proves to a relay it owns its session id.
#[derive(Clone)]
pub struct PcIdentity {
    pub key: KeyPair,
    owner: Zeroizing<[u8; 32]>,
}

impl PcIdentity {
    pub fn generate() -> Result<PcIdentity, E2eError> {
        Ok(PcIdentity {
            key: KeyPair::generate()?,
            owner: Zeroizing::new(random::<32>()?),
        })
    }

    /// 64 bytes to store: the secret key, then the owner secret.
    pub fn to_bytes(&self) -> Zeroizing<[u8; 64]> {
        let mut out = Zeroizing::new([0u8; 64]);
        out[..32].copy_from_slice(&*self.key.secret_bytes());
        out[32..].copy_from_slice(&*self.owner);
        out
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<PcIdentity, E2eError> {
        let bytes: &[u8; 64] = bytes.try_into().map_err(|_| E2eError::Encoding)?;
        let mut secret = Zeroizing::new([0u8; 32]);
        secret.copy_from_slice(&bytes[..32]);
        let mut owner = Zeroizing::new([0u8; 32]);
        owner.copy_from_slice(&bytes[32..]);
        Ok(PcIdentity {
            key: KeyPair::from_secret_bytes(*secret),
            owner,
        })
    }

    /// The session id phones use to find this PC on `relay`.
    pub fn session_for(&self, relay: &str) -> SessionId {
        SessionId::for_owner(&self.owner_for(relay))
    }

    /// The value of the owner header (`wire::OWNER_HEADER`) on `relay`.
    pub fn owner_proof_for(&self, relay: &str) -> Zeroizing<String> {
        Zeroizing::new(URL_SAFE_NO_PAD.encode(*self.owner_for(relay)))
    }

    /// A secret of its own for each relay, so that no relay (nor anything between it and its
    /// proxy) learns what opens this PC's session on another one.
    fn owner_for(&self, relay: &str) -> Zeroizing<[u8; 32]> {
        let mut h = Sha512::new();
        h.update(OWNER_LABEL);
        h.update(*self.owner);
        h.update(relay_key(relay).as_bytes());
        let digest = Zeroizing::new(h.finalize());
        let mut out = Zeroizing::new([0u8; 32]);
        out.copy_from_slice(&digest[..32]);
        out
    }
}

impl std::fmt::Debug for PcIdentity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PcIdentity")
            .field("key", &self.key)
            .finish_non_exhaustive()
    }
}

const OWNER_LABEL: &[u8] = b"a1pa relay owner v1";

/// A relay's address as it keys its owner secret: scheme and host in lower case, no trailing
/// slash, so that `WSS://Relay.example/` and `wss://relay.example` are the same relay.
pub(crate) fn relay_key(relay: &str) -> String {
    let relay = relay.trim().trim_end_matches('/');
    let Some(at) = relay.find("://") else {
        return relay.to_ascii_lowercase();
    };
    let (scheme, rest) = (&relay[..at], &relay[at + 3..]);
    let (authority, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    format!(
        "{}://{}{path}",
        scheme.to_ascii_lowercase(),
        authority.to_ascii_lowercase()
    )
}

/// A one-time pairing token (16 random bytes, never all zeros: zeros mean "no token" on the wire).
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct PairingToken([u8; 16]);

impl PairingToken {
    pub fn generate() -> Result<PairingToken, E2eError> {
        loop {
            let bytes = random::<16>()?;
            if bytes != [0; 16] {
                return Ok(PairingToken(bytes));
            }
        }
    }

    /// A token from its bytes; `None` for all zeros, which is not a token.
    pub fn from_bytes(bytes: [u8; 16]) -> Option<PairingToken> {
        (bytes != [0; 16]).then_some(PairingToken(bytes))
    }

    pub const fn as_bytes(&self) -> &[u8; 16] {
        &self.0
    }

    pub fn to_base64(&self) -> String {
        URL_SAFE_NO_PAD.encode(self.0)
    }

    pub fn from_base64(text: &str) -> Result<PairingToken, E2eError> {
        PairingToken::from_bytes(decode_exact(text)?).ok_or(E2eError::Encoding)
    }
}

impl std::fmt::Debug for PairingToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PairingToken(..)")
    }
}

/// Unpadded base64url of exactly `N` bytes, in its one canonical spelling.
fn decode_exact<const N: usize>(text: &str) -> Result<[u8; N], E2eError> {
    let bytes = URL_SAFE_NO_PAD
        .decode(text)
        .map_err(|_| E2eError::Encoding)?;
    let out: [u8; N] = bytes.try_into().map_err(|_| E2eError::Encoding)?;
    if URL_SAFE_NO_PAD.encode(out) != text {
        return Err(E2eError::Encoding);
    }
    Ok(out)
}
