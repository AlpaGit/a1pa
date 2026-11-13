//! A project's scripts in words, in French and in English (AGENTS.md §9), the same in every
//! interface (`phone::web` gives them under `scripts.`).

use super::{Run, State, Unoffered};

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
    /// The section's title, in the git panel and the terminal's dialog.
    title { fr: "Scripts", en: "Scripts" }
    /// No script declared: what to do, in a line (an empty state teaches).
    none {
        fr: "Aucun script : déclare-les dans .a1pa/worktree.toml ([scripts.test] run = \"…\").",
        en: "No scripts: declare them in .a1pa/worktree.toml ([scripts.test] run = \"…\").",
    }
    no_folder {
        fr: "Les scripts viennent du dossier de la conversation : elle n'en a pas.",
        en: "Scripts come from the conversation's folder: it has none.",
    }
    held {
        fr: "Prépare d'abord la copie : son code n'a pas encore le droit de tourner.",
        en: "Prepare the copy first: its code may not run yet.",
    }
    unreadable { fr: ".a1pa/worktree.toml illisible ({why})", en: ".a1pa/worktree.toml could not be read ({why})" }
    no_script { fr: "Aucun script nommé {name}.", en: "No script named {name}." }
    not_now {
        fr: "a1pa n'a pas pu lire les scripts maintenant : réessaie dans un instant.",
        en: "a1pa could not read the scripts now: try again in a moment.",
    }
    /// The gestures.
    start { fr: "Lancer", en: "Run" }
    stop { fr: "Arrêter", en: "Stop" }
    output { fr: "Sortie", en: "Output" }
    start_named { fr: "Lancer le script : {name}", en: "Run script: {name}" }
    stop_named { fr: "Arrêter le script : {name}", en: "Stop script: {name}" }
    output_named { fr: "Sortie du script : {name}", en: "Script output: {name}" }
    /// A service, beside its name.
    service { fr: "service", en: "service" }
    /// Where a run stands.
    running { fr: "En cours", en: "Running" }
    starting { fr: "Démarrage…", en: "Starting…" }
    healthy { fr: "En marche, port {port}", en: "Up, port {port}" }
    unhealthy { fr: "Ne répond plus, port {port}", en: "Not answering, port {port}" }
    no_answer { fr: "En cours, ne répond pas sur le port {port}", en: "Running, not answering on port {port}" }
    done { fr: "Fini", en: "Done" }
    failed_code { fr: "Échec (code {code})", en: "Failed (code {code})" }
    ended { fr: "Arrêté par le système", en: "Ended by the system" }
    stopped { fr: "Arrêté", en: "Stopped" }
    did_not_start { fr: "Ne démarre pas : {why}", en: "Did not start: {why}" }
    /// The output page while nothing came yet.
    no_output { fr: "Rien d'écrit pour l'instant.", en: "Nothing written yet." }
    /// The list while it is read.
    reading { fr: "Lecture des scripts…", en: "Reading the scripts…" }
}

/// Where run `r` stands, in words.
pub fn state(r: &Run) -> String {
    let port = || r.port.map_or_else(String::new, |p| p.to_string());
    // Allocated: the words, once per run drawn.
    match &r.state {
        State::Running if r.service => starting().to_string(),
        State::Running => running().to_string(),
        State::Healthy => healthy().replace("{port}", &port()),
        State::Unhealthy => unhealthy().replace("{port}", &port()),
        State::NoAnswer => no_answer().replace("{port}", &port()),
        State::Exited(Some(0)) => done().to_string(),
        State::Exited(Some(code)) => failed_code().replace("{code}", &code.to_string()),
        State::Exited(None) => ended().to_string(),
        State::Stopped => stopped().to_string(),
        State::Failed(why) => did_not_start().replace("{why}", &crate::words::plain(why)),
    }
}

/// Why no scripts are offered, in a line.
pub fn unoffered(u: &Unoffered) -> String {
    // Allocated: as above.
    match u {
        Unoffered::NoFolder => no_folder().to_string(),
        Unoffered::Held => held().to_string(),
        Unoffered::Unreadable(why) => unreadable().replace("{why}", &crate::words::plain(why)),
        Unoffered::NoScript(name) => no_script().replace("{name}", name),
        Unoffered::NotNow => not_now().to_string(),
    }
}
