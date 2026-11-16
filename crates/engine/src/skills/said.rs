//! The skills' words, in both languages, the same in every interface.

use super::{Mode, Reason, State};

macro_rules! words {
    ($($(#[$meta:meta])* $name:ident { fr: $fr:literal, en: $en:literal $(,)? })*) => {
        crate::texts! { $($(#[$meta])* $name { fr: $fr, en: $en })* }
        pub const WORDS: &[(&str, &str, &str)] = &[$((stringify!($name), $fr, $en)),*];
    };
}

words! {
    title { fr: "Skills", en: "Skills" }
    body {
        fr: "Des consignes que l'agent suit selon la tâche : celles d'a1pa et les tiennes, dans le dossier des skills.",
        en: "Guidance the agent follows as the task calls for it: a1pa's and your own, in the skills folder.",
    }
    open_folder { fr: "Ouvrir le dossier", en: "Open the folder" }
    mode_auto { fr: "Auto", en: "Auto" }
    mode_present { fr: "Toujours", en: "Always" }
    mode_offered { fr: "Proposé", en: "Offered" }
    mode_off { fr: "Coupé", en: "Off" }
    mode_auto_about { fr: "Selon le projet et la tâche", en: "As the project and the task call for" }
    mode_present_about { fr: "Suivi dans chaque tâche", en: "Followed in every task" }
    mode_offered_about { fr: "Chargé quand la tâche s'y prête", en: "Loaded when the task calls for it" }
    mode_off_about { fr: "Jamais envoyé", en: "Never sent" }
    state_present { fr: "présent", en: "present" }
    state_offered { fr: "proposé", en: "offered" }
    state_absent { fr: "absent", en: "absent" }
    /// What made a skill present: a file in a folder of the conversation.
    reason_file { fr: "{file} dans {folder}", en: "{file} in {folder}" }
    /// What made a skill present: a folder of the conversation.
    reason_folder { fr: "dossier {folder}", en: "folder {folder}" }
    /// A state and what made it so.
    state_reason { fr: "{state} : {reason}", en: "{state}: {reason}" }
    own { fr: "à toi", en: "yours" }
    /// The conversation the states are of, whose agent gets the skills.
    states_in { fr: "État dans « {title} ».", en: "State in \"{title}\"." }
    /// The conversation the states are of, with no connector yet: nothing goes.
    states_unreached {
        fr: "État dans « {title} », qui n'a pas encore de connecteur : rien ne part.",
        en: "State in \"{title}\", which has no connector yet: nothing goes.",
    }
    /// No conversation shown: the states of a new one.
    states_new { fr: "État dans une conversation sans dossier.", en: "State in a conversation with no folder." }
    review_title { fr: "Revue adversariale", en: "Adversarial review" }
    review_body {
        fr: "Après un tour qui a modifié des fichiers ou lancé des commandes, a1pa fait relire le travail par un relecteur neuf, et l'agent corrige ou conteste chaque point. Chaque conversation peut en décider autrement.",
        en: "After a turn that changed files or ran commands, a1pa has a fresh reviewer read the work, and the agent fixes or contests each point. Each conversation can decide otherwise.",
    }
    review_on { fr: "Active", en: "On" }
    review_off { fr: "Coupée", en: "Off" }
    /// The conversation's row in the menu of its agent's mode.
    review_here_on { fr: "Active dans cette conversation", en: "On in this conversation" }
    review_here_off { fr: "Coupée dans cette conversation", en: "Off in this conversation" }
    /// The palette's entries for the conversation shown.
    review_turn_off_here { fr: "Revue adversariale : couper dans cette conversation", en: "Adversarial review: turn off in this conversation" }
    review_turn_on_here { fr: "Revue adversariale : activer dans cette conversation", en: "Adversarial review: turn on in this conversation" }
    review_follow { fr: "Revue adversariale : comme les réglages dans cette conversation", en: "Adversarial review: as in settings for this conversation" }
    /// Where the review's skill shows in the list of skills: it follows the review.
    review_follows { fr: "suit la revue adversariale", en: "follows the adversarial review" }
    /// A conversation shown with no title yet.
    untitled { fr: "Nouvelle conversation", en: "New conversation" }
    review_turn_off_settings { fr: "Revue adversariale : couper dans les réglages", en: "Adversarial review: turn off in settings" }
    review_turn_on_settings { fr: "Revue adversariale : activer dans les réglages", en: "Adversarial review: turn on in settings" }
}

pub fn mode(m: Mode) -> &'static str {
    match m {
        Mode::Auto => mode_auto(),
        Mode::Present => mode_present(),
        Mode::Offered => mode_offered(),
        Mode::Off => mode_off(),
    }
}

/// What a mode does, in a few words.
pub fn mode_about(m: Mode) -> &'static str {
    match m {
        Mode::Auto => mode_auto_about(),
        Mode::Present => mode_present_about(),
        Mode::Offered => mode_offered_about(),
        Mode::Off => mode_off_about(),
    }
}

pub fn state(s: State) -> &'static str {
    match s {
        State::Present => state_present(),
        State::Offered => state_offered(),
        State::Absent => state_absent(),
    }
}

/// A skill's state, with what made it present (« présent : Cargo.toml dans a1pa »). Allocated:
/// a line drawn, once per skill shown.
pub fn state_with(s: State, why: Option<&Reason>) -> String {
    match why {
        Some(r) => {
            let why = match &r.file {
                Some(file) => reason_file()
                    .replace("{file}", file)
                    .replace("{folder}", &r.folder),
                None => reason_folder().replace("{folder}", &r.folder),
            };
            state_reason()
                .replace("{state}", state(s))
                .replace("{reason}", &why)
        }
        None => state(s).to_string(),
    }
}

/// The line that names the conversation the states are of: `title`, None for no conversation;
/// `reaches`, whether its agent gets the skills. Allocated: a line drawn, once per listing shown.
pub fn states_of(title: Option<&str>, reaches: bool) -> String {
    match (title, reaches) {
        (Some(t), true) => states_in().replace("{title}", t),
        (Some(t), false) => states_unreached().replace("{title}", t),
        (None, _) => states_new().to_string(),
    }
}

#[cfg(test)]
mod tests {
    /// Each text in both languages, with the same placeholders.
    #[test]
    fn both_languages_say_the_same() {
        let holes = |s: &str| {
            let mut v: Vec<String> = s
                .split('{')
                .skip(1)
                .filter_map(|p| p.split_once('}').map(|(h, _)| h.to_string()))
                .collect();
            v.sort();
            v
        };
        for (name, fr, en) in super::ALL {
            assert!(!fr.is_empty() && !en.is_empty(), "{name}");
            assert_eq!(holes(fr), holes(en), "{name}");
        }
    }
}
