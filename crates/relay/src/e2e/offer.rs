//! The relay part of the pairing QR code (docs/MOBILE.md §8.3): the relay's address, the
//! session id, the PC's public key and the one-time token, as URL parameters. The engine puts
//! them in the fragment of the web app's address (`#v=1&r=...`), which browsers never send to
//! any server, next to its other routes; unknown parameters are ignored here.

use super::{PairingToken, PublicKey};
use crate::wire::SessionId;

/// What a phone needs to find and pair with a PC over a relay.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PairingOffer {
    /// `wss://host[:port][/prefix]`, or `ws://` on a local network.
    pub relay: String,
    pub session: SessionId,
    pub pc: PublicKey,
    pub token: PairingToken,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum OfferError {
    #[error("the offer has no `{0}`")]
    Missing(&'static str),
    #[error("the offer's `{0}` is malformed")]
    Malformed(&'static str),
    #[error("unknown offer version")]
    Version,
}

impl PairingOffer {
    /// `v=1&r=<relay, percent-encoded>&s=<session>&k=<PC key>&t=<token>`.
    pub fn to_query(&self) -> String {
        format!(
            "v=1&r={}&s={}&k={}&t={}",
            percent_encode(&self.relay),
            self.session.as_str(),
            self.pc.to_base64(),
            self.token.to_base64()
        )
    }

    /// Reads an offer from a query or a fragment (a leading `?` or `#` is skipped).
    pub fn from_query(text: &str) -> Result<PairingOffer, OfferError> {
        let text = text.trim_start_matches(['?', '#']);
        let mut version = None;
        let mut relay = None;
        let mut session = None;
        let mut pc = None;
        let mut token = None;
        for pair in text.split('&') {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            match key {
                "v" => version = Some(value),
                "r" => relay = Some(percent_decode(value).ok_or(OfferError::Malformed("r"))?),
                "s" => session = Some(value),
                "k" => pc = Some(value),
                "t" => token = Some(value),
                _ => {}
            }
        }
        if version.ok_or(OfferError::Missing("v"))? != "1" {
            return Err(OfferError::Version);
        }
        let relay = relay.ok_or(OfferError::Missing("r"))?;
        if !(relay.starts_with("wss://") || relay.starts_with("ws://")) {
            return Err(OfferError::Malformed("r"));
        }
        let session = SessionId::parse(session.ok_or(OfferError::Missing("s"))?)
            .ok_or(OfferError::Malformed("s"))?;
        let pc = PublicKey::from_base64(pc.ok_or(OfferError::Missing("k"))?)
            .map_err(|_| OfferError::Malformed("k"))?;
        let token = PairingToken::from_base64(token.ok_or(OfferError::Missing("t"))?)
            .map_err(|_| OfferError::Malformed("t"))?;
        Ok(PairingOffer {
            relay,
            session,
            pc,
            token,
        })
    }
}

/// Everything but unreserved characters, `:` and `/` becomes `%XX` (what `decodeURIComponent`
/// and `URLSearchParams` read back).
fn percent_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~' | b':' | b'/') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// `%XX` and `+` (a space, as forms write it); `None` for a broken escape or invalid UTF-8.
fn percent_decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' => {
                let hex = text.get(i + 1..i + 3)?;
                out.push(u8::from_str_radix(hex, 16).ok()?);
                i += 3;
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8(out).ok()
}
