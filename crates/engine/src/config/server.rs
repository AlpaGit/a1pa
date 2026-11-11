//! A server of the user's own (`[connector.server]`, docs/CONNECTORS.md §1.3): its protocol,
//! headers, timeout and models, beside the connector's key and base URL. What a preset or the
//! server's model list told is written here once, and the user may change any of it.

use std::collections::BTreeMap;

pub use alpaa_connectors::{CacheStyle, Protocol};
use serde::{Deserialize, Serialize};

/// What a server speaks, and what it adds to the connector's key and base URL.
// Clone: part of `ConnectorConfig`, copied out of the settings' lock for each reader.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerSettings {
    /// The preset it was made from (`servers::presets`); None: set up from nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset: Option<String>,
    #[serde(default, with = "protocol")]
    pub protocol: Protocol,
    /// Headers of the user's own, sent with every request.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub headers: BTreeMap<String, String>,
    /// Seconds a response may stay silent before it is asked again; None: the default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout: Option<u32>,
    /// Its models, in the server's order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub models: Vec<ServerModelSettings>,
}

/// A model of a server and what it can do; None: nobody told (`servers` fills it with safe
/// values when a request is made).
// Clone: part of `ServerSettings`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerModelSettings {
    pub id: String,
    /// Its context window, in tokens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<u64>,
    /// The most tokens it writes in one response.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_output: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vision: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tools: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<bool>,
    /// The efforts it takes, least first, as its server names them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub efforts: Vec<String>,
    /// The speeds it runs at beyond its normal one, as its server names them (`fast`,
    /// `ultrafast`, a tier of its own): set by hand, never read from a list.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub speeds: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "cache")]
    pub cache: Option<CacheStyle>,
}

/// The protocol as the file writes it: `chat`, `responses`, `messages`.
mod protocol {
    use super::Protocol;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(p: &Protocol, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(match p {
            Protocol::Chat => "chat",
            Protocol::Responses => "responses",
            Protocol::Messages => "messages",
        })
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Protocol, D::Error> {
        // Owned: the TOML reader lends no text (one short word).
        let word = String::deserialize(d)?;
        match word.as_str() {
            "chat" => Ok(Protocol::Chat),
            "responses" => Ok(Protocol::Responses),
            "messages" => Ok(Protocol::Messages),
            other => Err(serde::de::Error::custom(format!("no protocol {other}"))),
        }
    }
}

/// A model's cache as the file writes it: `implicit`, `explicit`.
mod cache {
    use super::CacheStyle;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(c: &Option<CacheStyle>, s: S) -> Result<S::Ok, S::Error> {
        match c {
            Some(CacheStyle::Explicit) => s.serialize_str("explicit"),
            Some(CacheStyle::Implicit) => s.serialize_str("implicit"),
            None => s.serialize_none(),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<CacheStyle>, D::Error> {
        // A word this version does not know (a newer one's) reads as unknown: safe values.
        // Owned: the TOML reader lends no text (one short word).
        let word = Option::<String>::deserialize(d)?;
        Ok(match word.as_deref() {
            Some("explicit") => Some(CacheStyle::Explicit),
            Some("implicit") => Some(CacheStyle::Implicit),
            _ => None,
        })
    }
}
