//! The automatic switch's settings (`[switch]`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// The automatic switch (docs/CONNECTORS.md §4): off unless the user turns it on. Once on, it
/// goes back to the preferred connector when its window resets, unless the user says otherwise.
/// A field missing from the file takes its value from `Default`: there is one default each.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SwitchConfig {
    pub enabled: bool,
    /// Connector ids, preferred first.
    pub order: Vec<String>,
    /// Per account: its own line, a share of its window (0.5..1), in place of the five hours'
    /// line: its five hours' line, and every window's while the week has no line of its own.
    pub window: BTreeMap<String, f32>,
    /// Per API key: switch once this many micro-USD are spent today.
    pub daily_micros: BTreeMap<String, u64>,
    /// Go back to the preferred connector when its window resets (the user's order only).
    pub return_to_preferred: bool,
    /// How the switch chooses (`policy::Strategy`): the most room by default. One a newer
    /// version wrote reads as the default here. A file written before there was a choice reads
    /// as the user's order, the rule it ran on (`Config::from_table`).
    #[serde(deserialize_with = "lenient_strategy")]
    pub strategy: crate::chat::Strategy,
    /// The line of the five hours, a share of the window (`policy::LINE` by default), and the
    /// ruler every account's room is measured on; the week's line (the account's week, a
    /// model's own window), None: the five hours' line holds for every window, the default. An
    /// account's own line (`window`) stands for the five hours' one.
    pub short_line: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub week_line: Option<f32>,
    /// The week's line as files wrote it before it could follow the five hours' (`long_line`,
    /// always written, 97 % by default): read once into `week_line`, never written again.
    #[serde(rename = "long_line", skip_serializing)]
    pub(crate) older_week_line: Option<f32>,
    /// Connectors the switch never takes: kept, picked by hand only.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub out: Vec<String>,
    /// API keys the user lets into the most room and what expires first (they cost money):
    /// none by default; the user's order takes those it lists.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub paid: Vec<String>,
}

impl SwitchConfig {
    /// A switch written before there was a choice ran on the user's order, and turning it on
    /// wrote 90 % for every account, which the lines now stand for: it keeps its rule and loses
    /// those. `file` is the whole file as read.
    pub(super) fn older(&mut self, file: &toml::Table) {
        // Only a switch that was on ran on a rule.
        let older = file
            .get("switch")
            .and_then(toml::Value::as_table)
            .is_some_and(|t| {
                !t.contains_key("strategy")
                    && t.get("enabled").and_then(toml::Value::as_bool) == Some(true)
            });
        if older {
            self.strategy = crate::chat::Strategy::MyOrder;
            self.window.retain(|_, v| (*v - 0.9).abs() > 0.0005);
        }
        // 97 % was the week's line by default, always written under its former name: one line
        // for every window is the default now, and the week follows the five hours'. Another
        // value was the user's: it stays. Read once: the former name is never written again.
        if let Some(l) = self.older_week_line.take()
            && self.week_line.is_none()
            && (l - 0.97).abs() > 0.0005
        {
            self.week_line = Some(l);
        }
        // A line outside what the settings offer (a hand edit) is brought back into it.
        self.short_line = self.short_line.clamp(LINE_MIN, LINE_MAX);
        self.week_line = self.week_line.map(|l| l.clamp(LINE_MIN, LINE_MAX));
        for v in self.window.values_mut() {
            *v = v.clamp(LINE_MIN, LINE_MAX);
        }
    }
}

/// The range of a switch's line, as shares of a window: from half of it to just under all of it.
pub const LINE_MIN: f32 = 0.5;
pub const LINE_MAX: f32 = 0.999;

/// A strategy as this version names it; another (a newer version's) reads as the default.
fn lenient_strategy<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<crate::chat::Strategy, D::Error> {
    let v = toml::Value::deserialize(d)?;
    Ok(v.try_into().unwrap_or_default())
}

impl Default for SwitchConfig {
    fn default() -> SwitchConfig {
        SwitchConfig {
            enabled: false,
            order: Vec::new(),
            window: BTreeMap::new(),
            daily_micros: BTreeMap::new(),
            return_to_preferred: true,
            strategy: crate::chat::Strategy::default(),
            short_line: crate::chat::LINE,
            week_line: None,
            older_week_line: None,
            out: Vec::new(),
            paid: Vec::new(),
        }
    }
}
