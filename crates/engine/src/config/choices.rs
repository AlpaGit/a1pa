//! The settings that are a choice among a few: the shell the agents run in, the theme and
//! the colors of one's own.

use serde::{Deserialize, Serialize};

/// The shell coding agents run their commands in, on Windows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AgentShell {
    /// Git Bash, where it is (else the agent's CLI takes PowerShell on its own).
    #[default]
    Bash,
    PowerShell,
}

impl AgentShell {
    pub fn is_default(&self) -> bool {
        *self == AgentShell::Bash
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeChoice {
    #[default]
    Dark,
    Light,
    System,
    /// A theme made from two colors of the user's (`Config::theme_colors`).
    Custom,
}

/// The two colors a theme of one's own is made from, as written (`#rrggbb`); one left out
/// reads as empty (the theme then waits for it). Cloned with the settings it is part of.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThemeColors {
    #[serde(default)]
    pub background: String,
    #[serde(default)]
    pub accent: String,
}

/// The colors as this version reads them; a value of another shape (a newer version's) reads
/// as none, and the rest of the file still reads.
pub(super) fn lenient_colors<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<ThemeColors>, D::Error> {
    let v = toml::Value::deserialize(d)?;
    Ok(v.try_into().ok())
}
