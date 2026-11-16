//! Shared words and count input for the three interfaces' simultaneous subagent controls.

use std::num::NonZeroU32;

use super::Status;

words! {
    title { fr: "Sous-agents", en: "Subagents" }
    settings { fr: "Limites des sous-agents", en: "Subagent limits" }
    total { fr: "Au total", en: "In total" }
    each { fr: "Par agent", en: "Per agent" }
    unlimited { fr: "Sans limite", en: "Unlimited" }
    inherit { fr: "Suivre le parent et les réglages", en: "Follow parent and settings" }
    inherited { fr: "Suit le parent et les réglages", en: "Following parent and settings" }
    own { fr: "Choix de cette conversation", en: "This conversation's choice" }
    only { fr: "Déléguer par a1pa seulement", en: "Delegate through a1pa only" }
    about {
        fr: "Deux limites de travail simultané : toute la famille, petits-enfants compris, et les enfants directs de chaque agent. Les limites des parents restent applicables.",
        en: "Two simultaneous work limits: the whole family, including grandchildren, and each agent's direct children. Ancestor limits still apply.",
    }
    routed {
        fr: "Une limite active fait déléguer par a1pa : chaque enfant est une conversation avec sa mémoire. Les sous-agents propres au CLI sont coupés.",
        en: "An active limit routes delegation through a1pa: each child is a conversation with its own memory. The CLI's native subagents are disabled.",
    }
    next_call {
        fr: "Les limites portent sur les nouveaux départs. Un appel du CLI déjà ouvert finit avec ses outils ; le suivant utilise les nouveaux réglages.",
        en: "Limits apply to new starts. An already open CLI call finishes with its tools; the next call uses the new settings.",
    }
    only_about {
        fr: "Sans limite aussi, remplacer les sous-agents propres au CLI par des conversations a1pa.",
        en: "Even without a limit, replace the CLI's native subagents with a1pa conversations.",
    }
    invalid { fr: "Un nombre entier positif, ou le champ vide pour Sans limite.", en: "A positive whole number, or leave empty for Unlimited." }
    reading { fr: "Lecture des limites…", en: "Reading limits…" }
    effective { fr: "Au travail : {total} au total, {each} par cet agent", en: "Working: {total} in total, {each} for this agent" }
    bounded { fr: "{active} sur {limit}", en: "{active} of {limit}" }
    unbounded { fr: "{active}, sans limite", en: "{active}, unlimited" }
    track { fr: "Sous-agents : {total}, par agent : {each}", en: "Subagents: {total}, per agent: {each}" }
}

/// An empty field means unlimited. The engine's integer type determines the accepted range.
pub fn parse(text: &str) -> Result<Option<NonZeroU32>, &'static str> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    text.parse::<NonZeroU32>().map(Some).map_err(|_| invalid())
}

/// A count and its actual inherited bound, never a guessed capacity.
pub fn count(active: usize, limit: Option<NonZeroU32>) -> String {
    // Owned: one short status line, drawn or sent to an interface.
    let active = active.to_string();
    match limit {
        Some(n) => bounded()
            .replace("{active}", &active)
            .replace("{limit}", &n.to_string()),
        None => unbounded().replace("{active}", &active),
    }
}

/// A quiet track line only when a bound is active.
pub fn line(status: Status) -> Option<String> {
    (status.limits.total.is_some() || status.limits.each.is_some()).then(|| {
        // Owned: the two counts composed into the single track label.
        track()
            .replace("{total}", &count(status.total_active, status.limits.total))
            .replace("{each}", &count(status.each_active, status.limits.each))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positive_counts_and_empty_unlimited_have_no_preset_ceiling() {
        assert_eq!(parse("  "), Ok(None));
        assert_eq!(parse("70000"), Ok(NonZeroU32::new(70000)));
        assert!(parse("0").is_err());
        assert!(parse("-1").is_err());
        assert!(parse("1.5").is_err());
    }
}
