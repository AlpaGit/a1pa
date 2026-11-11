//! The handshake (docs/MOBILE.md §8.4): the phone says hello, the PC welcomes it (or refuses it),
//! the phone confirms. Three messages, built from X25519, SHA-512 and XSalsa20-Poly1305 only.
//!
//! ```text
//! HELLO   phone -> PC  0x01 || E_ph || secretbox(k1, nonce 0, S_ph || T)          97 bytes
//! WELCOME PC -> phone  E_pc || secretbox(k_pc2ph, nonce 0, status)                49 bytes
//! CONFIRM phone -> PC  secretbox(k_ph2pc, nonce 0, 0x00)                          17 bytes
//!
//! k1   = SHA-512("a1pa relay v1 hello" || S_pc || E_ph || es)[0..32]
//! keys = SHA-512("a1pa relay v1 keys" || S_pc || S_ph || E_ph || E_pc || T || es || ee || se || ss)
//! k_ph2pc = keys[0..32], k_pc2ph = keys[32..64]
//! es = DH(e_ph, S_pc), ee = DH(e_ph, E_pc), se = DH(s_ph, E_pc), ss = DH(s_ph, S_pc)
//! ```
//!
//! The phone's static key and the token travel only inside HELLO's box, which only the holder of
//! the PC's secret opens. WELCOME opens only for whoever holds the phone's secret and the fresh
//! E_ph (se, ee); CONFIRM proves to the PC, freshly (E_pc), that the phone holds its secret.

use sha2::{Digest, Sha512};
use zeroize::Zeroizing;

use super::nacl;
use super::record::SessionKeys;
use super::{E2eError, KeyPair, PairingToken, PublicKey};

/// The handshake version, the first byte of HELLO.
pub const VERSION: u8 = 1;
pub const HELLO_LEN: usize = 1 + 32 + nacl::TAG + 32 + 16;
pub const WELCOME_LEN: usize = 32 + nacl::TAG + 1;
pub const CONFIRM_LEN: usize = nacl::TAG + 1;

const HELLO_LABEL: &[u8] = b"a1pa relay v1 hello";
const KEYS_LABEL: &[u8] = b"a1pa relay v1 keys";
const CONFIRM: u8 = 0;

/// The PC's answer to a hello.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// A known phone, or a valid one-time token.
    Accepted,
    /// Neither: a removed phone, an unknown one, a used token.
    Refused,
}

impl Status {
    fn byte(self) -> u8 {
        match self {
            Status::Accepted => 0,
            Status::Refused => 1,
        }
    }
}

/// The phone's side, between HELLO and WELCOME.
pub struct PhoneHandshake {
    phone: KeyPair,
    pc: PublicKey,
    eph: KeyPair,
    token: [u8; 16],
    es: Zeroizing<[u8; 32]>,
}

impl std::fmt::Debug for PhoneHandshake {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PhoneHandshake")
            .field("pc", &self.pc)
            .finish_non_exhaustive()
    }
}

/// What WELCOME said.
#[derive(Debug)]
pub enum PhoneOutcome {
    /// Send `confirm`, then records under `keys`.
    Accepted { confirm: Vec<u8>, keys: SessionKeys },
    /// The PC refused this phone (removed, unknown, or a used token): scan a new QR code.
    Refused,
}

impl PhoneHandshake {
    /// Starts a handshake with a fresh ephemeral key; returns the state and HELLO. `token` is the
    /// QR code's one-time token the first time, `None` once paired.
    pub fn start(
        phone: &KeyPair,
        pc: &PublicKey,
        token: Option<&PairingToken>,
    ) -> Result<(PhoneHandshake, Vec<u8>), E2eError> {
        PhoneHandshake::start_with(phone, pc, token, KeyPair::generate()?)
    }

    pub(crate) fn start_with(
        phone: &KeyPair,
        pc: &PublicKey,
        token: Option<&PairingToken>,
        eph: KeyPair,
    ) -> Result<(PhoneHandshake, Vec<u8>), E2eError> {
        let es = eph.dh(pc)?;
        let k1 = hello_key(pc, &eph.public(), &es);
        let token = token.map_or([0; 16], |t| *t.as_bytes());
        let mut plain = Zeroizing::new([0u8; 48]);
        plain[..32].copy_from_slice(phone.public().as_bytes());
        plain[32..].copy_from_slice(&token);
        let sealed = nacl::seal(&k1, 0, &*plain)?;
        let mut hello = Vec::with_capacity(HELLO_LEN);
        hello.push(VERSION);
        hello.extend_from_slice(eph.public().as_bytes());
        hello.extend_from_slice(&sealed);
        let state = PhoneHandshake {
            phone: phone.clone(),
            pc: *pc,
            eph,
            token,
            es,
        };
        Ok((state, hello))
    }

    /// Reads WELCOME. An error means it did not come from the PC of the QR code.
    pub fn finish(self, welcome: &[u8]) -> Result<PhoneOutcome, E2eError> {
        if welcome.len() != WELCOME_LEN {
            return Err(E2eError::Length);
        }
        let e_pc = PublicKey::from_bytes(array(&welcome[..32]));
        let ee = self.eph.dh(&e_pc)?;
        let se = self.phone.dh(&e_pc)?;
        let ss = self.phone.dh(&self.pc)?;
        let t = Transcript {
            pc: &self.pc,
            phone: &self.phone.public(),
            e_ph: &self.eph.public(),
            e_pc: &e_pc,
            token: &self.token,
        };
        let (ph2pc, pc2ph) = session_keys(&t, &self.es, &ee, &se, &ss);
        let status = nacl::open(&pc2ph, 0, &welcome[32..])?;
        match status.as_slice() {
            [0] => {
                let confirm = nacl::seal(&ph2pc, 0, &[CONFIRM])?;
                let keys = SessionKeys {
                    send: ph2pc,
                    recv: pc2ph,
                };
                Ok(PhoneOutcome::Accepted { confirm, keys })
            }
            // A refusal, or an answer this version does not know: not let in either way.
            _ => Ok(PhoneOutcome::Refused),
        }
    }
}

/// A hello the PC could open: who the phone says it is, and the token it brings.
pub struct Hello {
    phone: PublicKey,
    token: [u8; 16],
    e_ph: PublicKey,
    es: Zeroizing<[u8; 32]>,
}

impl std::fmt::Debug for Hello {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Hello")
            .field("phone", &self.phone)
            .finish_non_exhaustive()
    }
}

/// Opens HELLO with the PC's key. An error means a wrong PC key on the phone's side, damaged
/// bytes, or an unknown version: answer nothing.
pub fn read_hello(pc: &KeyPair, hello: &[u8]) -> Result<Hello, E2eError> {
    match hello.first() {
        None => return Err(E2eError::Length),
        Some(&VERSION) => {}
        Some(&v) => return Err(E2eError::Version(v)),
    }
    if hello.len() != HELLO_LEN {
        return Err(E2eError::Length);
    }
    let e_ph = PublicKey::from_bytes(array(&hello[1..33]));
    let es = pc.dh(&e_ph)?;
    let k1 = hello_key(&pc.public(), &e_ph, &es);
    let plain = Zeroizing::new(nacl::open(&k1, 0, &hello[33..])?);
    let phone = PublicKey::from_bytes(array(&plain[..32]));
    let mut token = [0u8; 16];
    token.copy_from_slice(&plain[32..48]);
    Ok(Hello {
        phone,
        token,
        e_ph,
        es,
    })
}

impl Hello {
    /// The phone's static key, as it claims it. CONFIRM is what proves it.
    pub fn phone(&self) -> PublicKey {
        self.phone
    }

    pub fn token(&self) -> Option<PairingToken> {
        PairingToken::from_bytes(self.token)
    }

    /// Answers with a fresh ephemeral key: WELCOME, and (when accepted) what reads CONFIRM.
    pub fn answer(
        self,
        pc: &KeyPair,
        status: Status,
    ) -> Result<(Vec<u8>, PendingConfirm), E2eError> {
        self.answer_with(pc, status, KeyPair::generate()?)
    }

    pub(crate) fn answer_with(
        self,
        pc: &KeyPair,
        status: Status,
        eph: KeyPair,
    ) -> Result<(Vec<u8>, PendingConfirm), E2eError> {
        let ee = eph.dh(&self.e_ph)?;
        let se = eph.dh(&self.phone)?;
        let ss = pc.dh(&self.phone)?;
        let t = Transcript {
            pc: &pc.public(),
            phone: &self.phone,
            e_ph: &self.e_ph,
            e_pc: &eph.public(),
            token: &self.token,
        };
        let (ph2pc, pc2ph) = session_keys(&t, &self.es, &ee, &se, &ss);
        let sealed = nacl::seal(&pc2ph, 0, &[status.byte()])?;
        let mut welcome = Vec::with_capacity(WELCOME_LEN);
        welcome.extend_from_slice(eph.public().as_bytes());
        welcome.extend_from_slice(&sealed);
        let keys = SessionKeys {
            send: pc2ph,
            recv: ph2pc,
        };
        Ok((welcome, PendingConfirm { keys }))
    }
}

/// The PC's side, between WELCOME and CONFIRM.
#[derive(Debug)]
pub struct PendingConfirm {
    keys: SessionKeys,
}

impl PendingConfirm {
    /// Reads CONFIRM: the phone holds its secret and derived the same keys.
    pub fn confirm(self, confirm: &[u8]) -> Result<SessionKeys, E2eError> {
        if confirm.len() != CONFIRM_LEN {
            return Err(E2eError::Length);
        }
        match nacl::open(&self.keys.recv, 0, confirm)?.as_slice() {
            [CONFIRM] => Ok(self.keys),
            _ => Err(E2eError::Auth),
        }
    }
}

struct Transcript<'a> {
    pc: &'a PublicKey,
    phone: &'a PublicKey,
    e_ph: &'a PublicKey,
    e_pc: &'a PublicKey,
    token: &'a [u8; 16],
}

pub(super) fn hello_key(pc: &PublicKey, e_ph: &PublicKey, es: &[u8; 32]) -> Zeroizing<[u8; 32]> {
    let mut h = Sha512::new();
    h.update(HELLO_LABEL);
    h.update(pc.as_bytes());
    h.update(e_ph.as_bytes());
    h.update(es);
    let digest = Zeroizing::new(h.finalize());
    Zeroizing::new(array(&digest[..32]))
}

/// Every input has a fixed length, so plain concatenation is unambiguous.
fn session_keys(
    t: &Transcript<'_>,
    es: &[u8; 32],
    ee: &[u8; 32],
    se: &[u8; 32],
    ss: &[u8; 32],
) -> (Zeroizing<[u8; 32]>, Zeroizing<[u8; 32]>) {
    let mut h = Sha512::new();
    h.update(KEYS_LABEL);
    for part in [t.pc, t.phone, t.e_ph, t.e_pc] {
        h.update(part.as_bytes());
    }
    h.update(t.token);
    for dh in [es, ee, se, ss] {
        h.update(dh);
    }
    let digest = Zeroizing::new(h.finalize());
    (
        Zeroizing::new(array(&digest[..32])),
        Zeroizing::new(array(&digest[32..64])),
    )
}

/// The first 32 bytes of a slice the caller sized.
fn array(bytes: &[u8]) -> [u8; 32] {
    let mut out = [0u8; 32];
    out.copy_from_slice(&bytes[..32]);
    out
}
