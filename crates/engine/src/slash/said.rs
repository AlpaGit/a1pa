//! What each of a1pa's `/` commands does, in French and in English (AGENTS.md §9), the same in
//! every interface.

use super::Cmd;

/// What `cmd` does.
pub fn about(cmd: Cmd) -> &'static str {
    match cmd {
        Cmd::Model => cmd_model(),
        Cmd::Effort => cmd_effort(),
        Cmd::Fast => cmd_fast(),
        Cmd::Ultrafast => cmd_ultrafast(),
        Cmd::Normal => cmd_normal(),
        Cmd::Mode => cmd_mode(),
        Cmd::Side => cmd_side(),
        Cmd::New => cmd_new(),
        Cmd::Folder => cmd_folder(),
        Cmd::Attach => cmd_attach(),
        Cmd::Quote => cmd_quote(),
        Cmd::Rename => cmd_rename(),
        Cmd::Snooze => cmd_snooze(),
        Cmd::Settle => cmd_settle(),
        Cmd::Usage => cmd_usage(),
        Cmd::Settings => cmd_settings(),
        Cmd::Theme => cmd_theme(),
        Cmd::Lang => cmd_lang(),
        Cmd::Phone => cmd_phone(),
        Cmd::Import => cmd_import(),
        Cmd::Stop => cmd_stop(),
        Cmd::Goal => cmd_goal(),
        Cmd::Wake => cmd_wake(),
        Cmd::Schedule => cmd_schedule(),
        Cmd::Issue => cmd_issue(),
        Cmd::Copy => cmd_copy(),
        Cmd::Help => cmd_help(),
    }
}

/// The name of the text that says what `cmd` does, as the phone's page finds it in `WORDS`.
pub fn key(cmd: Cmd) -> &'static str {
    match cmd {
        Cmd::Model => "cmd_model",
        Cmd::Effort => "cmd_effort",
        Cmd::Fast => "cmd_fast",
        Cmd::Ultrafast => "cmd_ultrafast",
        Cmd::Normal => "cmd_normal",
        Cmd::Mode => "cmd_mode",
        Cmd::Side => "cmd_side",
        Cmd::New => "cmd_new",
        Cmd::Folder => "cmd_folder",
        Cmd::Attach => "cmd_attach",
        Cmd::Quote => "cmd_quote",
        Cmd::Rename => "cmd_rename",
        Cmd::Snooze => "cmd_snooze",
        Cmd::Settle => "cmd_settle",
        Cmd::Usage => "cmd_usage",
        Cmd::Settings => "cmd_settings",
        Cmd::Theme => "cmd_theme",
        Cmd::Lang => "cmd_lang",
        Cmd::Phone => "cmd_phone",
        Cmd::Import => "cmd_import",
        Cmd::Stop => "cmd_stop",
        Cmd::Goal => "cmd_goal",
        Cmd::Wake => "cmd_wake",
        Cmd::Schedule => "cmd_schedule",
        Cmd::Issue => "cmd_issue",
        Cmd::Copy => "cmd_copy",
        Cmd::Help => "cmd_help",
    }
}

/// What a line of the list says of where it comes from, after what it does: nothing for a1pa's
/// own, the CLI's name for its commands.
pub fn tag(kind: &super::Kind) -> Option<&str> {
    match kind {
        super::Kind::A1pa(_) => None,
        super::Kind::Template => Some(saved_prompt()),
        super::Kind::Cli(name) => Some(name),
    }
}

/// The texts, as functions in the interface's language, and the same table by name for the
/// phone's page (`phone::web`).
macro_rules! said {
    ($($name:ident { fr: $fr:expr, en: $en:expr $(,)? })*) => {
        $(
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

said! {
    saved_prompt { fr: "Prompt enregistré", en: "Saved prompt" }
    cmd_model { fr: "Changer de modèle", en: "Change the model" }
    cmd_effort { fr: "Changer l'effort de raisonnement", en: "Change the reasoning effort" }
    cmd_fast { fr: "Passer en vitesse rapide", en: "Switch to fast speed" }
    cmd_ultrafast { fr: "Passer en vitesse ultrarapide", en: "Switch to ultrafast speed" }
    cmd_normal { fr: "Revenir à la vitesse normale", en: "Back to normal speed" }
    cmd_mode { fr: "Changer le mode de l'agent", en: "Change the agent's mode" }
    cmd_side { fr: "Poser une question à côté", en: "Ask a side question" }
    cmd_new { fr: "Nouvelle conversation, dans les mêmes dossiers", en: "New conversation, in the same folders" }
    cmd_folder { fr: "Lier un dossier à la conversation", en: "Link a folder to the conversation" }
    cmd_attach { fr: "Joindre un fichier", en: "Attach a file" }
    cmd_quote { fr: "Citer la réponse", en: "Quote the reply" }
    cmd_rename { fr: "Renommer la conversation", en: "Rename the conversation" }
    cmd_snooze { fr: "Mettre la conversation en veille", en: "Snooze the conversation" }
    cmd_settle { fr: "Ranger la conversation", en: "Settle the conversation" }
    cmd_usage { fr: "Voir l'usage des comptes", en: "See the accounts' usage" }
    cmd_settings { fr: "Ouvrir les réglages", en: "Open the settings" }
    cmd_theme { fr: "Changer le thème", en: "Change the theme" }
    cmd_lang { fr: "Changer la langue", en: "Change the language" }
    cmd_phone { fr: "Connecter un téléphone", en: "Connect a phone" }
    cmd_import { fr: "Importer des conversations", en: "Import conversations" }
    cmd_stop { fr: "Arrêter la réponse", en: "Stop the reply" }
    cmd_goal {
        fr: "Un objectif que l'agent poursuit jusqu'à ce qu'il soit atteint (pause, reprendre, effacer)",
        en: "A goal the agent works toward until it is met (pause, resume, clear)",
    }
    cmd_wake {
        fr: "Réveiller la conversation à une cadence : /reveil 10 min [3 fois] [jusqu'à 18h] ce qu'elle doit faire",
        en: "Wake the conversation up at a cadence: /wake 10m [3 times] [until 18:00] what it should do",
    }
    cmd_schedule {
        fr: "Planifier une tâche, une conversation neuve à son heure : /planifier chaque jour à 9h [10 fois] [jusqu'au 31/12] ce qu'elle doit faire",
        en: "Schedule a task, a new chat at its time: /schedule every day at 9:00 [10 times] [until 2026-12-31] what it should do",
    }
    cmd_issue {
        fr: "Joindre une issue ou une PR du dépôt par son numéro : /issue 12",
        en: "Attach an issue or a PR of the repository by its number: /issue 12",
    }
    cmd_copy {
        fr: "Travailler dans une copie du dépôt : /copie, /copie une-branche ou /copie #12 pour une PR",
        en: "Work in a copy of the repository: /copy, /copy a-branch or /copy #12 for a PR",
    }
    cmd_help { fr: "Voir les touches et les commandes", en: "See the keys and the commands" }
}
