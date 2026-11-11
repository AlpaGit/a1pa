//! What the relay and its clients agree on (docs/MOBILE.md §8.2): the paths, the owner proof,
//! the relay's own notices and its close codes. The relay's own words are always text frames;
//! end-to-end data is always binary, so the two never mix.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha512};

/// The relay a1pa uses unless the user sets another (a setting, docs/MOBILE.md §3.1).
pub const DEFAULT_RELAY: &str = "wss://relay.noalpa.com";
/// The port the relay listens on by default.
pub const DEFAULT_PORT: u16 = 8787;

/// The header in which the PC proves it owns its session (the relay checks it, stores nothing).
pub const OWNER_HEADER: &str = "a1pa-owner";

/// Length of a session id: 16 bytes in unpadded base64url.
pub const SESSION_LEN: usize = 22;
/// Length of a connection id: 8 bytes in lowercase hex.
pub const CONN_LEN: usize = 16;

const SESSION_LABEL: &[u8] = b"a1pa relay session v1";

/// Close codes of the relay protocol (RFC 6455 private range), and the standard ones it uses.
pub mod close {
    /// Normal end.
    pub const NORMAL: u16 = 1000;
    /// The relay is shutting down: come back later.
    pub const GOING_AWAY: u16 = 1001;
    /// A text frame where only binary is allowed (or the reverse).
    pub const UNSUPPORTED: u16 = 1003;
    /// A rule of the protocol was broken.
    pub const POLICY: u16 = 1008;
    /// A frame over the relay's size limit.
    pub const TOO_BIG: u16 = 1009;
    /// The PC's control socket did not answer a waiting phone: reconnect.
    pub const UNRESPONSIVE: u16 = 1011;
    /// Too slow to take what was sent: try again later (a full relay answers HTTP 503).
    pub const TRY_LATER: u16 = 1013;
    /// A newer socket took this one's place (the PC reconnected).
    pub const REPLACED: u16 = 4000;
    /// The PC's side of this phone's connection went away: reconnect.
    pub const PC_GONE: u16 = 4001;
    /// The phone went away.
    pub const PHONE_GONE: u16 = 4002;
    /// The PC did not come back in time.
    pub const WAIT_TIMEOUT: u16 = 4003;
    /// Too many phones on this session at once.
    pub const SESSION_FULL: u16 = 4004;
    /// No frame for too long.
    pub const IDLE: u16 = 4005;
    /// The PC could not read the phone's hello (wrong PC key, damaged or unknown version).
    /// Codes 4100 to 4199 set by the PC are passed on to the phone as they are.
    pub const HANDSHAKE_FAILED: u16 = 4100;
    /// The range the relay passes from the PC to the phone untouched.
    pub const PEER_RANGE: std::ops::RangeInclusive<u16> = 4100..=4199;
}

/// The relay's own words, as JSON text frames.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "lowercase")]
pub enum Notice {
    /// To the PC's control socket: a phone waits on this connection; open its data socket.
    Open { conn: String },
    /// To the PC's control socket: the phone of this connection left before it was joined.
    Gone { conn: String },
    /// To a phone: the PC is not connected to the relay right now. The socket stays open and the
    /// handshake goes through as soon as the PC comes back.
    Wait,
}

impl Notice {
    pub fn to_json(&self) -> String {
        // INVARIANT: a fieldless or string-only enum always serializes.
        serde_json::to_string(self).unwrap_or_default()
    }

    pub fn parse(text: &str) -> Option<Notice> {
        serde_json::from_str(text).ok()
    }
}

/// The opaque id under which a PC is found on a relay: the first 16 bytes of
/// `SHA-512("a1pa relay session v1" || owner secret)`, in unpadded base64url. Only the PC knows
/// the secret, so only the PC can open its control socket; phones learn the id from the QR code.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct SessionId(String);

impl SessionId {
    pub fn for_owner(owner: &[u8; 32]) -> SessionId {
        let mut h = Sha512::new();
        h.update(SESSION_LABEL);
        h.update(owner);
        let digest = h.finalize();
        SessionId(URL_SAFE_NO_PAD.encode(&digest[..16]))
    }

    /// A session id as it appears in a path or an offer; `None` unless well formed.
    pub fn parse(text: &str) -> Option<SessionId> {
        let ok = text.len() == SESSION_LEN
            && URL_SAFE_NO_PAD
                .decode(text)
                .is_ok_and(|b| b.len() == 16 && URL_SAFE_NO_PAD.encode(&b) == text);
        ok.then(|| SessionId(text.to_string()))
    }

    /// Whether `proof` (the base64url owner secret sent in [`OWNER_HEADER`]) opens this session.
    pub fn is_owned_by(&self, proof: &str) -> bool {
        let Ok(bytes) = URL_SAFE_NO_PAD.decode(proof.trim()) else {
            return false;
        };
        let Ok(owner) = <[u8; 32]>::try_from(bytes.as_slice()) else {
            return false;
        };
        SessionId::for_owner(&owner) == *self
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for SessionId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Enough to tell sessions apart in a debug log, not enough to join one.
        write!(f, "SessionId({}..)", &self.0[..4.min(self.0.len())])
    }
}

/// A connection id the relay gives a phone socket: 16 lowercase hex digits.
pub fn is_conn_id(text: &str) -> bool {
    text.len() == CONN_LEN && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

pub fn pc_control_path(session: &SessionId) -> String {
    format!("/v1/pc/{}", session.as_str())
}

pub fn pc_data_path(session: &SessionId, conn: &str) -> String {
    format!("/v1/pc/{}/{conn}", session.as_str())
}

pub fn phone_path(session: &SessionId) -> String {
    format!("/v1/phone/{}", session.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_id_comes_from_its_owner_and_only_its_owner_opens_it() {
        let owner = [7u8; 32];
        let id = SessionId::for_owner(&owner);
        // docs/MOBILE.md §8.7, computed with Node's own SHA-512.
        assert_eq!(id.as_str(), "Xw8HUmiI-5Up22tK7UItgQ");
        assert_eq!(id.as_str().len(), SESSION_LEN);
        assert_eq!(SessionId::parse(id.as_str()), Some(id.clone()));
        assert!(id.is_owned_by(&URL_SAFE_NO_PAD.encode(owner)));
        assert!(!id.is_owned_by(&URL_SAFE_NO_PAD.encode([8u8; 32])));
        assert!(!id.is_owned_by("not base64 at all!"));
        assert!(!id.is_owned_by(&URL_SAFE_NO_PAD.encode([7u8; 31])));
    }

    #[test]
    fn malformed_ids_are_refused() {
        assert!(SessionId::parse("short").is_none());
        assert!(SessionId::parse("AAAAAAAAAAAAAAAAAAAAA/").is_none());
        assert!(
            SessionId::parse("AAAAAAAAAAAAAAAAAAAAAB").is_none(),
            "non-canonical tail"
        );
        assert!(is_conn_id("0123456789abcdef"));
        assert!(!is_conn_id("0123456789ABCDEF"));
        assert!(!is_conn_id("0123"));
    }

    #[test]
    fn notices_round_trip_as_small_json() {
        let open = Notice::Open {
            conn: "00ff00ff00ff00ff".into(),
        };
        assert_eq!(open.to_json(), r#"{"t":"open","conn":"00ff00ff00ff00ff"}"#);
        assert_eq!(Notice::parse(&open.to_json()), Some(open));
        assert_eq!(Notice::Wait.to_json(), r#"{"t":"wait"}"#);
        assert_eq!(Notice::parse("{\"t\":\"nope\"}"), None);
    }
}
