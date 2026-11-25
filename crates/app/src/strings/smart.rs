//! The texts of Smart-Compact, in French and in English (AGENTS.md §9): its setting, the
//! conversation's own choice, and the quiet line where it changed (docs/MEMORY.md §9 bis). Its
//! name is the same in both languages.

alpaa_engine::texts! {
    /// Under the setting, word for word as docs/MEMORY.md §9 bis says it.
    smart_compact_body {
        fr: "a1pa résume la conversation au fil de l'eau : elle ne se remplit jamais et n'oublie rien. Coupé, l'agent gère son propre contexte, comme le font par défaut les modèles GPT.",
        en: "a1pa summarizes the conversation as it goes: it never fills up and forgets nothing. Off, the agent manages its own context, as GPT models do by default.",
    }
    smart_on { fr: "Actif", en: "On" }
    smart_off { fr: "Coupé", en: "Off" }
    /// The composer menu's row for the conversation shown: its state in place of `{state}`,
    /// said as the settings' (`smart_here_settings`), its own (`smart_here_own`) or its model's
    /// (`smart_here_model`: a GPT model manages its own context).
    smart_here { fr: "Smart-Compact : {state}", en: "Smart-Compact: {state}" }
    smart_here_settings { fr: "{state} (réglages)", en: "{state} (settings)" }
    smart_here_own { fr: "{state} ici", en: "{state} here" }
    smart_here_model { fr: "{state} pour ce modèle", en: "{state} for this model" }
    smart_on_word { fr: "actif", en: "on" }
    smart_off_word { fr: "coupé", en: "off" }
    /// The palette's actions for the conversation shown.
    smart_turn_off_here {
        fr: "Smart-Compact : couper pour cette conversation",
        en: "Smart-Compact: turn off for this conversation",
    }
    smart_turn_on_here {
        fr: "Smart-Compact : activer pour cette conversation",
        en: "Smart-Compact: turn on for this conversation",
    }
    smart_follow_settings {
        fr: "Smart-Compact : comme dans les réglages pour cette conversation",
        en: "Smart-Compact: as in settings for this conversation",
    }
    /// The quiet line of the thread where it changed.
    smart_turned_off {
        fr: "Smart-Compact coupé : l'agent gère son propre contexte",
        en: "Smart-Compact off: the agent manages its own context",
    }
    smart_turned_on {
        fr: "Smart-Compact actif : a1pa résume la conversation",
        en: "Smart-Compact on: a1pa summarizes the conversation",
    }
}

/// On or off, in a word, as a button says it.
pub fn smart_state(on: bool) -> &'static str {
    if on { smart_on() } else { smart_off() }
}

/// On or off, as a sentence says it.
pub fn smart_word(on: bool) -> &'static str {
    if on {
        smart_on_word()
    } else {
        smart_off_word()
    }
}
