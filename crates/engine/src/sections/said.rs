//! The list's words, in French and in English (AGENTS.md §9), the same in the window, the
//! terminal and the phone: its sections, its projects, a conversation snoozed or settled. The
//! phone's page gets them by name with its own texts (`phone::web`).

/// The texts, as functions in the interface's language, and the same table by name.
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

        /// Every word by name, in French and in English, for the phone's page.
        pub const WORDS: &[(&str, &str, &str)] = &[$((stringify!($name), $fr, $en)),*];
    };
}

words! {
    /// The sections (`sections::Section`).
    pinned_group { fr: "Épinglées", en: "Pinned" }
    rooms_group { fr: "Salons", en: "Rooms" }
    projects_group { fr: "Projets", en: "Projects" }
    conversations_group { fr: "Conversations", en: "Conversations" }
    active_group { fr: "Actives", en: "Active" }
    working_group { fr: "En cours", en: "Working" }
    snoozed_group { fr: "En veille", en: "Snoozed" }
    settled_group { fr: "Rangées", en: "Settled" }
    /// A project whose conversations wait for the user.
    project_waiting_one { fr: "1 attend", en: "1 waiting" }
    project_waiting_many { fr: "{n} attendent", en: "{n} waiting" }
    /// A project's menu.
    project_new_conversation { fr: "Nouvelle conversation dans ce projet", en: "New conversation in this project" }
    project_pin { fr: "Épingler le projet", en: "Pin project" }
    project_unpin { fr: "Désépingler le projet", en: "Unpin project" }
    project_open_folder { fr: "Ouvrir le dossier", en: "Open folder" }
    project_name_placeholder { fr: "Nom du dossier", en: "Folder name" }
    project_unpinned { fr: "Projet désépinglé", en: "Project unpinned" }
    projects_unpinned_many { fr: "{n} projets désépinglés", en: "{n} projects unpinned" }
    /// A conversation put out of the way, and what says so.
    snooze { fr: "Mettre en veille", en: "Snooze" }
    wake { fr: "Réveiller", en: "Wake" }
    settle { fr: "Ranger", en: "Settle" }
    unsettle { fr: "Sortir des rangées", en: "Bring back" }
    snooze_hour { fr: "Dans 1 h", en: "In 1 hour" }
    snooze_evening { fr: "Ce soir", en: "This evening" }
    snooze_morning { fr: "Demain matin", en: "Tomorrow morning" }
    snooze_monday { fr: "Lundi", en: "Monday" }
    /// A snooze's preset as a palette says it, whole.
    snooze_for_hour { fr: "Mettre en veille 1 h", en: "Snooze for an hour" }
    snooze_until_evening { fr: "Mettre en veille jusqu'à ce soir", en: "Snooze until this evening" }
    snooze_until_morning { fr: "Mettre en veille jusqu'à demain matin", en: "Snooze until tomorrow morning" }
    snooze_until_monday { fr: "Mettre en veille jusqu'à lundi", en: "Snooze until Monday" }
    snoozed_line { fr: "Conversation en veille", en: "Conversation snoozed" }
    woken_line { fr: "Conversation réveillée", en: "Conversation woken" }
    settled_line { fr: "Conversation rangée", en: "Conversation settled" }
    unsettled_line { fr: "Conversation sortie des rangées", en: "Conversation brought back" }
    rested_many { fr: "{n} conversations mises de côté", en: "{n} conversations put aside" }
    /// At a row's end: its turn ended while the interface showed another conversation
    /// (`unseen`); opening it takes the mark away.
    unseen_finished { fr: "Terminé, pas encore vu", en: "Finished, not seen yet" }
    /// At a row's end: a turn at work, the agent waiting on the user.
    mark_working { fr: "Réponse en cours", en: "Answering" }
    mark_waiting { fr: "L'agent attend ta réponse", en: "The agent waits for your answer" }
    unseen_failed { fr: "Échoué, pas encore vu", en: "Failed, not seen yet" }
    /// A conversation's menu, the palettes: its mark back, until it is opened (`unseen`).
    mark_unread { fr: "Marquer comme non lue", en: "Mark as unread" }
}

/// A snooze's preset, as menus say it.
pub fn snooze_label(preset: super::Snooze) -> &'static str {
    match preset {
        super::Snooze::Hour => snooze_hour(),
        super::Snooze::Evening => snooze_evening(),
        super::Snooze::Morning => snooze_morning(),
        super::Snooze::Monday => snooze_monday(),
    }
}

/// A snooze's preset as a palette says it, whole.
pub fn snooze_action(preset: super::Snooze) -> &'static str {
    match preset {
        super::Snooze::Hour => snooze_for_hour(),
        super::Snooze::Evening => snooze_until_evening(),
        super::Snooze::Morning => snooze_until_morning(),
        super::Snooze::Monday => snooze_until_monday(),
    }
}

/// A section's name in the list.
pub fn section_label(section: super::Section) -> &'static str {
    use super::Section;
    match section {
        Section::Pinned => pinned_group(),
        Section::Rooms => rooms_group(),
        Section::Projects => projects_group(),
        Section::Conversations => conversations_group(),
        Section::Active => active_group(),
        Section::Working => working_group(),
        Section::Snoozed => snoozed_group(),
        Section::Settled => settled_group(),
    }
}

/// What a project says when conversations inside wait for the user (none: nothing).
pub fn project_waiting(n: usize) -> Option<String> {
    match n {
        0 => None,
        // Owned: the row keeps it.
        1 => Some(project_waiting_one().to_string()),
        n => Some(project_waiting_many().replace("{n}", &n.to_string())),
    }
}
