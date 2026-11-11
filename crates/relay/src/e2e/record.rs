//! Records (docs/MOBILE.md §8.5): after the handshake, every message is cut into chunks of at
//! most 64 KiB, each sealed on its own with the direction's key and an implicit counter. The
//! counter is never sent: each side expects exactly the next one, so a replayed, dropped,
//! reordered or injected record fails authentication and ends the connection.
//!
//! ```text
//! record = secretbox(k_dir, nonce(n), type || payload)     n = 1, 2, 3...
//! type   0 = chunk, more follows   1 = last chunk of a message   2 = close (payload: reason)
//!        3 = ready: the PC's first record, once the phone is let in for good
//! ```

use zeroize::Zeroizing;

use super::{E2eError, nacl};

/// The largest payload of one record; larger messages span several.
pub const MAX_CHUNK: usize = 65_536;
/// What a record adds to its payload on the wire: the tag and the type byte.
pub const RECORD_OVERHEAD: usize = nacl::TAG + 1;
/// The largest record on the wire.
pub const MAX_RECORD: usize = MAX_CHUNK + RECORD_OVERHEAD;

const MORE: u8 = 0;
const END: u8 = 1;
const CLOSE: u8 = 2;
const READY: u8 = 3;
/// Number 0 of each direction went to WELCOME and CONFIRM.
const FIRST: u64 = 1;

/// The two directional keys the handshake gave.
pub struct SessionKeys {
    pub(crate) send: Zeroizing<[u8; 32]>,
    pub(crate) recv: Zeroizing<[u8; 32]>,
}

impl std::fmt::Debug for SessionKeys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SessionKeys(..)")
    }
}

impl SessionKeys {
    /// The sealing and opening halves; messages over `max_message` bytes are refused.
    pub fn split(self, max_message: usize) -> (Sealer, Opener) {
        let sealer = Sealer {
            key: self.send,
            next: FIRST,
        };
        let opener = Opener {
            key: self.recv,
            next: FIRST,
            partial: Vec::new(),
            max_message,
        };
        (sealer, opener)
    }
}

/// Why a peer ended the connection, inside the encrypted channel (the relay cannot forge it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloseReason {
    /// Done, nothing wrong.
    Normal,
    /// The PC does not (or no longer) accept this phone.
    Refused,
    /// A reason this version does not know.
    Other(u8),
}

impl CloseReason {
    fn byte(self) -> u8 {
        match self {
            CloseReason::Normal => 0,
            CloseReason::Refused => 1,
            CloseReason::Other(b) => b,
        }
    }

    fn from_byte(b: u8) -> CloseReason {
        match b {
            0 => CloseReason::Normal,
            1 => CloseReason::Refused,
            b => CloseReason::Other(b),
        }
    }
}

/// Seals what this side sends.
pub struct Sealer {
    key: Zeroizing<[u8; 32]>,
    next: u64,
}

impl Sealer {
    /// The records of one message, in order (an empty message is one empty last chunk).
    pub fn seal_message(&mut self, message: &[u8]) -> Result<Vec<Vec<u8>>, E2eError> {
        if message.is_empty() {
            return Ok(vec![self.seal(END, &[])?]);
        }
        let mut out = Vec::with_capacity(message.len().div_ceil(MAX_CHUNK));
        let mut chunks = message.chunks(MAX_CHUNK).peekable();
        while let Some(chunk) = chunks.next() {
            let kind = if chunks.peek().is_some() { MORE } else { END };
            out.push(self.seal(kind, chunk)?);
        }
        Ok(out)
    }

    pub fn seal_close(&mut self, reason: CloseReason) -> Result<Vec<u8>, E2eError> {
        self.seal(CLOSE, &[reason.byte()])
    }

    /// The PC's first record: the phone is let in, its token (if any) is spent and it is
    /// remembered. Until it gets this, a phone keeps presenting its token.
    pub fn seal_ready(&mut self) -> Result<Vec<u8>, E2eError> {
        self.seal(READY, &[])
    }

    fn seal(&mut self, kind: u8, payload: &[u8]) -> Result<Vec<u8>, E2eError> {
        let n = self.next;
        self.next = n.checked_add(1).ok_or(E2eError::Exhausted)?;
        let mut plain = Vec::with_capacity(1 + payload.len());
        plain.push(kind);
        plain.extend_from_slice(payload);
        nacl::seal(&self.key, n, &plain)
    }
}

/// What one record gave.
#[derive(Debug, PartialEq, Eq)]
pub enum Opened {
    /// A whole message.
    Message(Vec<u8>),
    /// A chunk; the message continues in the next record.
    Partial,
    /// The peer closed.
    Close(CloseReason),
    /// The PC let the phone in (only ever the PC's first record).
    Ready,
}

/// Opens what the peer sent, in order. After an error, the connection must end.
pub struct Opener {
    key: Zeroizing<[u8; 32]>,
    next: u64,
    partial: Vec<u8>,
    max_message: usize,
}

impl Opener {
    pub fn open(&mut self, record: &[u8]) -> Result<Opened, E2eError> {
        let n = self.next;
        let plain = nacl::open(&self.key, n, record)?;
        self.next = n.checked_add(1).ok_or(E2eError::Exhausted)?;
        let Some((&kind, payload)) = plain.split_first() else {
            return Err(E2eError::Auth);
        };
        match kind {
            MORE | END => {
                if payload.len() > MAX_CHUNK {
                    return Err(E2eError::TooLarge(MAX_CHUNK));
                }
                if self.partial.len() + payload.len() > self.max_message {
                    return Err(E2eError::TooLarge(self.max_message));
                }
                self.partial.extend_from_slice(payload);
                if kind == END {
                    Ok(Opened::Message(std::mem::take(&mut self.partial)))
                } else {
                    Ok(Opened::Partial)
                }
            }
            CLOSE => Ok(Opened::Close(
                payload
                    .first()
                    .map_or(CloseReason::Normal, |&b| CloseReason::from_byte(b)),
            )),
            READY if payload.is_empty() => Ok(Opened::Ready),
            other => Err(E2eError::Record(other)),
        }
    }
}
