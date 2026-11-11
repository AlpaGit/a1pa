//! What the engine keeps for the phones (docs/MOBILE.md §4, §8.10), in one small file,
//! `<data>/phones`, written only when it changes (a phone paired, removed, put back):
//!
//! | bytes  | what |
//! |--------|------|
//! | 1      | the format's version (1) |
//! | 64     | the PC's identity (`PcIdentity::to_bytes`): its static key and its relay owner secret, in clear like the API keys (AGENTS.md §5) |
//! | 2      | the port of the local network route, drawn once so that a phone finds it again at the same address (little-endian) |
//! | 36 × n | each paired phone: its public key (32), and the second it was paired (unix, u32 little-endian: the settings tell two phones apart by it) |
//!
//! 103 bytes with one phone. There is no file before the first "Connect a phone". The pairing
//! token is never written: it lives as long as the pairing screen, which a restart closes.

use std::path::Path;

use alpaa_relay::e2e::{PcIdentity, PublicKey};

const VERSION: u8 = 1;
const HEAD: usize = 1 + 64 + 2;
const PHONE: usize = 32 + 4;

/// A phone the PC lets in.
// Copy: 36 bytes, handed to views and to the undo of a removal by value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Paired {
    pub key: PublicKey,
    /// When it was paired, in seconds since the epoch.
    pub since: u32,
}

/// The file's content.
// Clone: the writer takes a snapshot to encode off the lock (the file is small and rarely
// written; a shared buffer would hold the lock across the disk write).
#[derive(Clone)]
pub(crate) struct Store {
    pub identity: PcIdentity,
    pub port: u16,
    pub phones: Vec<Paired>,
}

impl Store {
    /// A new identity, and a port for the local route (`draw_port`).
    pub fn create(free: impl Fn(u16) -> bool) -> Option<Store> {
        let identity = PcIdentity::generate().ok()?;
        Some(Store {
            identity,
            port: draw_port(free)?,
            // Empty: no allocation until a phone is paired.
            phones: Vec::new(),
        })
    }

    pub fn encode(&self) -> Vec<u8> {
        // One buffer of the file's exact size, written once.
        let mut out = Vec::with_capacity(HEAD + PHONE * self.phones.len());
        out.push(VERSION);
        out.extend_from_slice(&*self.identity.to_bytes());
        out.extend_from_slice(&self.port.to_le_bytes());
        for p in &self.phones {
            out.extend_from_slice(p.key.as_bytes());
            out.extend_from_slice(&p.since.to_le_bytes());
        }
        out
    }

    /// None: not this format (a damaged file, or one a newer version wrote).
    pub fn decode(bytes: &[u8]) -> Option<Store> {
        if bytes.len() < HEAD || bytes[0] != VERSION || !(bytes.len() - HEAD).is_multiple_of(PHONE)
        {
            return None;
        }
        let identity = PcIdentity::from_bytes(&bytes[1..65]).ok()?;
        let port = u16::from_le_bytes([bytes[65], bytes[66]]);
        let phones = bytes[HEAD..]
            .chunks_exact(PHONE)
            .map(|c| {
                let mut key = [0u8; 32];
                key.copy_from_slice(&c[..32]);
                Paired {
                    key: PublicKey::from_bytes(key),
                    since: u32::from_le_bytes([c[32], c[33], c[34], c[35]]),
                }
            })
            // The phones are kept in a list, read once at the start.
            .collect();
        Some(Store {
            identity,
            port,
            phones,
        })
    }
}

/// Ports the local route draws from: under the system's dynamic range (49152 and up), which
/// virtual machines reserve blocks of on Windows, and away from the usual development ports.
const PORTS: std::ops::Range<u16> = 20000..40000;

/// A port of `PORTS` that `free` says can be listened on, drawn from the system's random
/// source (the last one drawn if none of a few tries is free: tried again later, `lan`).
pub(crate) fn draw_port(free: impl Fn(u16) -> bool) -> Option<u16> {
    let span = PORTS.end - PORTS.start;
    let mut port = PORTS.start;
    for _ in 0..32 {
        let token = alpaa_relay::e2e::PairingToken::generate().ok()?;
        let [a, b, ..] = *token.as_bytes();
        port = PORTS.start + u16::from_le_bytes([a, b]) % span;
        if free(port) {
            break;
        }
    }
    Some(port)
}

/// The store on disk; None if there is none yet. A file that does not read is kept aside
/// (`phones.bad`) and the phones pair again: logged, never a question (AGENTS.md §3).
pub(crate) fn load(path: &Path) -> Option<Store> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
        Err(e) => {
            tracing::warn!("phones: {e}");
            return None;
        }
    };
    let store = Store::decode(&bytes);
    if store.is_none() {
        tracing::warn!("phones: the file does not read; kept aside, the phones pair again");
        crate::saver::keep_aside(path);
    }
    store
}

pub(crate) fn save(path: &Path, store: &Store) {
    if let Err(e) = crate::saver::write_atomic(path, &store.encode()) {
        tracing::warn!("phones: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_store_reads_back_what_it_wrote() {
        let mut store = Store::create(|_| true).unwrap();
        assert!(PORTS.contains(&store.port));
        assert_eq!(
            store.encode().len(),
            67,
            "no phone: the identity and the port"
        );
        store.phones.push(Paired {
            key: PublicKey::from_bytes([3; 32]),
            since: 1_762_600_000,
        });
        let bytes = store.encode();
        assert_eq!(bytes.len(), 103);
        let back = Store::decode(&bytes).unwrap();
        assert_eq!(back.phones, store.phones);
        assert_eq!(back.port, store.port);
        assert_eq!(back.identity.key.public(), store.identity.key.public());
        assert!(Store::decode(&bytes[..100]).is_none(), "a cut file");
        let mut newer = bytes.clone();
        newer[0] = 2;
        assert!(Store::decode(&newer).is_none(), "a newer format");
    }

    #[test]
    fn a_damaged_file_is_kept_aside() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("phones");
        assert!(load(&path).is_none(), "no file yet");
        std::fs::write(&path, b"broken").unwrap();
        assert!(load(&path).is_none());
        assert!(dir.path().join("phones.bad").exists());
        let store = Store::create(|_| true).unwrap();
        save(&path, &store);
        assert_eq!(load(&path).unwrap().port, store.port);
    }
}

#[cfg(test)]
mod port_tests {
    use super::*;

    #[test]
    fn a_port_that_can_not_be_listened_on_is_not_drawn() {
        let taken = std::cell::Cell::new(0);
        let port = draw_port(|p| {
            taken.set(taken.get() + 1);
            taken.get() > 3 && p % 2 == 0
        })
        .unwrap();
        assert!(PORTS.contains(&port));
        assert_eq!(port % 2, 0);
    }
}
