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
    projects_group { fr: "Projets", en: "Projects" }
    conversations_group { fr: "Conversations", en: "Conversations" }
    working_group { fr: "Au travail", en: "Working" }
    /// The sections by status.
    yours_group { fr: "À toi", en: "Needs you" }
    failed_group { fr: "Échecs", en: "Failed" }
    review_group { fr: "À relire", en: "To review" }
    done_group { fr: "Fini", en: "Done" }
    /// A project's "Show more", and once open.
    show_more { fr: "Voir plus ({n})", en: "Show more ({n})" }
    show_less { fr: "Voir moins", en: "Show less" }
    /// When a conversation was last active, at its row's end: compact (nothing under a minute),
    /// then in a sentence (its card). `{n}` minutes, hours, days.
    ago_minutes { fr: "{n} min", en: "{n}m" }
    ago_hours { fr: "{n} h", en: "{n}h" }
    ago_days { fr: "{n} j", en: "{n}d" }
    /// Past a week, its date: `{day}` its number, `{month}` its short name.
    row_date { fr: "{day} {month}", en: "{month} {day}" }
    ago_now_prose { fr: "à l'instant", en: "just now" }
    ago_prose { fr: "il y a {ago}", en: "{ago} ago" }
    snoozed_group { fr: "En veille", en: "Snoozed" }
    settled_group { fr: "Rangées", en: "Settled" }
    /// A project's menu.
    project_new_conversation { fr: "Nouvelle conversation dans ce projet", en: "New conversation in this project" }
    project_pin { fr: "Épingler le projet", en: "Pin project" }
    project_unpin { fr: "Désépingler le projet", en: "Unpin project" }
    project_open_folder { fr: "Ouvrir le dossier", en: "Open folder" }
    project_name_placeholder { fr: "Nom du dossier", en: "Folder name" }
    project_unpinned { fr: "Projet désépinglé", en: "Project unpinned" }
    /// Several gestures on projects undone together (unpinned, an icon taken away).
    projects_changed_many { fr: "{n} projets modifiés", en: "{n} projects changed" }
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
    mark_failure { fr: "Échec : à toi d'agir", en: "Failed: needs you" }
    /// At a row's end: a failure a1pa repairs or retries on its own; nothing calls the user.
    mark_trouble { fr: "Échec passager, a1pa s'en occupe", en: "Passing failure, a1pa handles it" }
    /// A conversation's card: what its repository changed. `{n}` files, `{add}` lines added,
    /// `{del}` removed.
    card_files_one { fr: "1 fichier modifié, +{add} −{del}", en: "1 file changed, +{add} −{del}" }
    card_files_many { fr: "{n} fichiers modifiés, +{add} −{del}", en: "{n} files changed, +{add} −{del}" }
    /// What else runs for it: `{n}` background works, sub-conversations at work.
    card_jobs { fr: "En arrière-plan : {n}", en: "In the background: {n}" }
    card_kids { fr: "Sous-conversations au travail : {n}", en: "Sub-conversations at work: {n}" }
    unseen_failed { fr: "Échoué, pas encore vu", en: "Failed, not seen yet" }
    /// A conversation's menu, the palettes: its mark back, until it is opened (`unseen`).
    mark_unread { fr: "Marquer comme non lue", en: "Mark as unread" }
    /// A project's menu: its icon picked, or the pick taken away (`project_icon`).
    pick_icon { fr: "Choisir une icône…", en: "Choose an icon…" }
    drop_icon { fr: "Retirer l'icône", en: "Remove the icon" }
    icon_dropped { fr: "Icône du projet retirée", en: "Project icon removed" }
    icon_too_large { fr: "Cette image dépasse 16 Mo.", en: "This image is over 16 MB." }
    svg_too_large { fr: "Ce SVG dépasse 512 Ko.", en: "This SVG is over 512 KB." }
    icon_unreadable { fr: "Cette image ne se lit pas.", en: "This image cannot be read." }
    not_an_icon {
        fr: "Cette image n'est pas en PNG, SVG, JPEG, GIF, WebP ni ICO.",
        en: "This image is not a PNG, SVG, JPEG, GIF, WebP or ICO.",
    }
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
        Section::Projects => projects_group(),
        Section::Conversations => conversations_group(),
        Section::Yours => yours_group(),
        Section::Failed => failed_group(),
        Section::Review => review_group(),
        Section::Working => working_group(),
        Section::Done => done_group(),
        Section::Snoozed => snoozed_group(),
        Section::Settled => settled_group(),
    }
}

/// What a conversation's card says its repository changed: `n` files, lines added and removed.
pub fn card_files(n: usize, add: u32, del: u32) -> String {
    let text = match n {
        1 => card_files_one(),
        _ => card_files_many(),
    };
    // Allocated: the card's line, once per frame it shows.
    text.replace("{n}", &n.to_string())
        .replace("{add}", &add.to_string())
        .replace("{del}", &del.to_string())
}

/// A count on a conversation's card: `text` with its `{n}`.
pub fn card_count(text: &str, n: usize) -> String {
    // Allocated: the card's line, once per frame while it shows.
    text.replace("{n}", &n.to_string())
}

/// A project's "Show more" line: how many it hides, or "Show less" once they show.
pub fn more_label(hidden: usize, open: bool) -> String {
    match open {
        // Owned: the row keeps it.
        true => show_less().to_string(),
        false => show_more().replace("{n}", &hidden.to_string()),
    }
}

/// What a project's corner says of the most pressing of what it holds, as its tooltip names it.
pub fn urgent_label(u: super::Urgent) -> &'static str {
    match u {
        super::Urgent::Waiting => mark_waiting(),
        super::Urgent::Failed => unseen_failed(),
        super::Urgent::Working => mark_working(),
        super::Urgent::Unseen => unseen_finished(),
    }
}

/// When a conversation last active at `updated` was, at `now` (ms since the epoch), at its
/// row's end: nothing under a minute (the row reads as just now, and a long word would cut its
/// title), then minutes, hours, days, then its date past a week ("12 nov.", "Nov 12"), which
/// never changes again.
pub fn row_time(updated: i64, now: i64) -> String {
    let minutes = (now - updated).max(0) / 60_000;
    // Allocated: the few characters, made only when the text changes.
    match minutes {
        0 => String::new(),
        1..=59 => ago_minutes().replace("{n}", &minutes.to_string()),
        60..=1439 => ago_hours().replace("{n}", &(minutes / 60).to_string()),
        1440..=10079 => ago_days().replace("{n}", &(minutes / 1440).to_string()),
        _ => date_of(updated),
    }
}

/// The same moment in a sentence, for a card: "il y a 5 min", "5m ago", "just now", its date.
pub fn row_time_sentence(updated: i64, now: i64) -> String {
    let compact = row_time(updated, now);
    // Allocated: the card's words, once per frame it shows.
    match now - updated {
        ..60_000 => ago_now_prose().to_string(),
        // A date says itself, without "ago".
        604_800_000.. => compact,
        _ => ago_prose().replace("{ago}", &compact),
    }
}

/// The day of `at` (ms since the epoch), in local time: "12 nov." in French, "Nov 12" in
/// English (the months' short names of the Analytics, `tally::said::month_short`).
fn date_of(at: i64) -> String {
    use chrono::Datelike;
    // A time out of chrono's range (none a1pa writes): no date rather than an invented one.
    let Some(day) = chrono::DateTime::from_timestamp_millis(at)
        .map(|d| d.with_timezone(&chrono::Local).date_naive())
    else {
        return String::new();
    };
    // Allocated: a few characters, made only when the text changes.
    row_date()
        .replace("{day}", &day.day().to_string())
        .replace("{month}", crate::tally::said::month_short(day.month0()))
}
