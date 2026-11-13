//! The ready-made agents in words, in French and in English (AGENTS.md §9), the same in every
//! interface (`phone::web` gives them under `ready.`). The agents read their notes in English
//! (`Agent::note`); these are what the user reads.

use super::{Agent, Rule};

/// The texts of this module, as functions in the interface's language, and the same table by name
/// for the phone's page.
macro_rules! words {
    ($($(#[$meta:meta])* $name:ident { fr: $fr:expr, en: $en:expr $(,)? })*) => {
        $(
            $(#[$meta])*
            pub fn $name() -> &'static str {
                match crate::lang::current() {
                    crate::lang::Lang::Fr => $fr,
                    crate::lang::Lang::En => $en,
                }
            }
        )*

        /// Every text by name, in French and in English.
        pub const WORDS: &[(&str, &str, &str)] = &[$((stringify!($name), $fr, $en)),*];
    };
}

words! {
    /// The card's title in the settings (Agents), and what its rows are.
    ready_title { fr: "Agents tout faits", en: "Ready-made agents" }
    ready_about {
        fr: "Ce qu'un agent lance par son nom pour une sous-conversation. Leur modèle suit tes connecteurs.",
        en: "What an agent starts by its name for a sub-conversation. Their model follows your connectors.",
    }
    name_explorer { fr: "Explorateur", en: "Explorer" }
    name_planner { fr: "Planificateur", en: "Planner" }
    name_reviewer { fr: "Relecteur", en: "Reviewer" }
    name_worker { fr: "Exécutant", en: "Worker" }
    note_explorer {
        fr: "Trouver dans le code ou les docs, lire et résumer, sans rien changer\u{a0}; rapide.",
        en: "Find in the code or the docs, read and sum up, changing nothing; fast.",
    }
    note_planner {
        fr: "Concevoir un plan, chercher la cause d'un bug, peser une architecture, sans rien changer.",
        en: "Design a plan, find a bug's cause, weigh an architecture, changing nothing.",
    }
    note_reviewer {
        fr: "Relire un diff, un plan ou une affirmation d'un œil neuf, sur un autre fournisseur quand tu en as un.",
        en: "Review a diff, a plan or a claim with fresh eyes, on another provider when you have one.",
    }
    note_worker {
        fr: "Mener un travail délimité qui change des fichiers.",
        en: "Carry out a bounded piece of work that changes files.",
    }
    /// Its model when the user fixed none: the rule, then what it takes now (`{model}`).
    automatic { fr: "Automatique", en: "Automatic" }
    automatic_now { fr: "Automatique\u{a0}: {model}", en: "Automatic: {model}" }
    rule_light {
        fr: "Le modèle léger du connecteur de la conversation, sinon son intermédiaire",
        en: "The light model of the conversation's connector, else its middle one",
    }
    rule_best {
        fr: "Le meilleur modèle du connecteur de la conversation",
        en: "The best model of the conversation's connector",
    }
    rule_other {
        fr: "Le meilleur modèle d'un autre fournisseur, sinon du sien",
        en: "The best model of another provider, else its own",
    }
    rule_own { fr: "Le modèle de la conversation", en: "The conversation's model" }
    /// No connector can run it now.
    none_can { fr: "Aucun connecteur ne peut le lancer", en: "No connector can run it" }
    /// Its effort and mode when the user set none.
    effort_auto { fr: "Le sien", en: "Its own" }
    /// Its model takes no effort level (the phone keeps the line in its place).
    effort_none { fr: "Aucun", en: "None" }
    mode_conversation { fr: "Celui de la conversation", en: "The conversation's" }
    /// The lines of an agent opened in the settings.
    field_model { fr: "Modèle", en: "Model" }
    field_effort { fr: "Effort", en: "Effort" }
    field_mode { fr: "Mode", en: "Mode" }
    field_when { fr: "Quand l'utiliser", en: "When to use it" }
    field_offered { fr: "Proposé aux agents", en: "Offered to the agents" }
    hidden { fr: "Masqué aux agents", en: "Hidden from the agents" }
    back_default { fr: "Revenir au défaut", en: "Back to default" }
    /// The notice after one went back to a1pa's, with its Undo.
    back_done { fr: "« {name} » revenu au défaut", en: "\"{name}\" back to default" }
    back_done_many { fr: "{n} agents revenus au défaut", en: "{n} agents back to default" }
    /// The palette's entry that opens it in the settings.
    palette_entry { fr: "Agent tout fait : {name}", en: "Ready-made agent: {name}" }
}

/// An agent's name, in the interface's language.
pub fn name(agent: Agent) -> &'static str {
    match agent {
        Agent::Explorer => name_explorer(),
        Agent::Planner => name_planner(),
        Agent::Reviewer => name_reviewer(),
        Agent::Worker => name_worker(),
    }
}

/// a1pa's note of an agent, in the interface's language.
pub fn note(agent: Agent) -> &'static str {
    match agent {
        Agent::Explorer => note_explorer(),
        Agent::Planner => note_planner(),
        Agent::Reviewer => note_reviewer(),
        Agent::Worker => note_worker(),
    }
}

/// How an agent's model is found, in the interface's language.
pub fn rule(rule: Rule) -> &'static str {
    match rule {
        Rule::Light => rule_light(),
        Rule::Best => rule_best(),
        Rule::OtherBest => rule_other(),
        Rule::Own => rule_own(),
    }
}
