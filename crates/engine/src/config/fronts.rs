//! The phone's and the terminal's own settings (`[phone]`, `[tui]`).

use serde::{Deserialize, Serialize};

/// How phones reach this PC (`[phone]`, docs/MOBILE.md §3). Nothing here holds a secret: it
/// travels to the other front ends with the rest of the settings.
// Clone: part of `Config`, which is copied out of its lock for each reader.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PhoneConfig {
    /// The end-to-end relay (docs/MOBILE.md §3.1): off until the user turns it on.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub relay: bool,
    /// The relay's address; None: the default one (`PhoneConfig::relay_address`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub relay_address: Option<String>,
    /// The local network route; None: on once a phone is paired, off before.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lan: Option<bool>,
    /// The address the local route listens on (a VPN's, Tailscale's); None: every interface.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub listen: Option<String>,
}

impl PhoneConfig {
    pub fn is_default(&self) -> bool {
        *self == PhoneConfig::default()
    }

    /// The relay phones meet this PC on.
    pub fn relay_address(&self) -> &str {
        self.relay_address
            .as_deref()
            .map(str::trim)
            .filter(|a| !a.is_empty())
            .unwrap_or(alpaa_relay::wire::DEFAULT_RELAY)
    }

    /// Whether the local network route is open, with `paired` phones.
    pub fn lan_on(&self, paired: bool) -> bool {
        self.lan.unwrap_or(paired)
    }
}

/// The terminal's own settings. Dark or light follows `Config::theme`, as in the window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TuiConfig {
    pub theme: TuiTheme,
    /// Whether the links on the terminal's screen carry their address for the terminal's own
    /// click (OSC 8: `links = true` or `false`); absent: as the terminal announces itself. Ctrl
    /// and a click opens one in any terminal all the same. Followed while the terminal runs. A
    /// value this version cannot read stays in the file (`Unknown`) and counts as absent.
    #[serde(
        skip_serializing_if = "Option::is_none",
        deserialize_with = "links_value"
    )]
    pub links: Option<bool>,
    /// The terminal draws in its own scrollback (`inline = true`): the thread written there for
    /// good, a live foot under it, no screen of its own; absent, the full screen. A launch
    /// option (`--inline`, `--full-screen`) wins for its run. A value this version cannot read
    /// stays in the file (`Unknown`) and counts as absent.
    #[serde(
        skip_serializing_if = "std::ops::Not::not",
        deserialize_with = "inline_value"
    )]
    pub inline: bool,
}

/// `[tui] links`: a boolean, else nothing (a value from a newer version, kept by `Unknown`).
fn links_value<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<bool>, D::Error> {
    Ok(toml::Value::deserialize(d)?.as_bool())
}

/// `[tui] inline`: a boolean, else the full screen (a value from a newer version, kept by
/// `Unknown`).
fn inline_value<'de, D: serde::Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    Ok(toml::Value::deserialize(d)?.as_bool().unwrap_or(false))
}

impl TuiConfig {
    pub fn is_default(&self) -> bool {
        *self == TuiConfig::default()
    }
}

/// The terminal's colors: a1pa's own palettes (the default), or shades of the terminal's own
/// background and text. A value this version does not know (a newer one's) reads as the
/// default, and is kept in the file (`Unknown`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum TuiTheme {
    #[default]
    A1pa,
    Terminal,
}

impl TuiTheme {
    /// The theme a value of the file names, if this version knows it.
    pub fn known(value: &str) -> Option<TuiTheme> {
        match value {
            "a1pa" => Some(TuiTheme::A1pa),
            "terminal" => Some(TuiTheme::Terminal),
            _ => None,
        }
    }
}

impl<'de> Deserialize<'de> for TuiTheme {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let value = toml::Value::deserialize(d)?;
        Ok(value.as_str().and_then(TuiTheme::known).unwrap_or_default())
    }
}
