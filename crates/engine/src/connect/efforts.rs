//! The reasoning efforts a connector's models take: its kind's catalog's, a server's
//! settings', or an agent's as it offered them (docs/CONNECTORS.md §1.3, §1.4).

use alpaa_connectors::EFFORTS;

use super::{catalog, server_models};
use crate::config::{ConnectorConfig, ConnectorKind};

/// The efforts `model` of `c` takes, least first; none for a model it does not offer. A
/// server's model takes those its settings list. The demo connector takes them too (it only
/// answers on a demo run), so the composer's effort can be shown there.
pub fn efforts<'a>(c: &'a ConnectorConfig, model: &str) -> Vec<&'a str> {
    match listed_efforts(c, model) {
        // Borrowed from the settings: a handful of words, listed on a keystroke.
        Some(list) => list.iter().map(String::as_str).collect(),
        None if catalog(c.kind).iter().any(|m| m.id == model) => EFFORTS.to_vec(),
        None => Vec::new(),
    }
}

/// The level a model runs at when its provider documents none: "medium" where it takes it (the
/// default most documented models have), else the middle of its levels, the lower of two
/// middles. None: no level.
pub(super) fn middle_effort<'a>(levels: &[&'a str]) -> Option<&'a str> {
    if let Some(medium) = levels.iter().find(|l| **l == "medium") {
        return Some(medium);
    }
    levels.get(levels.len().checked_sub(1)? / 2).copied()
}

/// Whether `model` of `c` takes this effort.
pub fn takes_effort(c: &ConnectorConfig, model: &str, effort: &str) -> bool {
    match listed_efforts(c, model) {
        Some(list) => list.iter().any(|e| e == effort),
        None => catalog(c.kind).iter().any(|m| m.id == model) && EFFORTS.contains(&effort),
    }
}

/// Whether `model` of `c` takes any effort level, without listing them (asked on every frame
/// the composer draws).
pub fn takes_efforts(c: &ConnectorConfig, model: &str) -> bool {
    match listed_efforts(c, model) {
        Some(list) => !list.is_empty(),
        None => catalog(c.kind).iter().any(|m| m.id == model),
    }
}

/// The efforts a server's settings or an agent's (as it offered them) list for `model`; None:
/// neither, its kind's catalog says.
fn listed_efforts<'a>(c: &'a ConnectorConfig, model: &str) -> Option<&'a [String]> {
    let none: &[String] = &[];
    if let Some(list) = server_models(c) {
        return Some(
            list.iter()
                .find(|m| m.id == model)
                .map_or(none, |m| &m.efforts),
        );
    }
    if c.kind == ConnectorKind::Agent {
        let models = c.agent.iter().flat_map(|a| &a.models);
        return Some(
            models
                .into_iter()
                .find(|m| m.id == model)
                .map_or(none, |m| &m.efforts),
        );
    }
    None
}
