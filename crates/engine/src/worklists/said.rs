//! What the interfaces say of work lists, in French and in English (AGENTS.md §9), the same in
//! the window, the terminal and the phone (`phone::web` gives them under `worklists.`).

use super::list::{Item, List, Phase, QUIET, State};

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
    /// The panel's heading, the palette's entries' head.
    title { fr: "Chantiers", en: "Work lists" }
    one { fr: "Chantier", en: "Work list" }
    untitled { fr: "Chantier sans titre", en: "Untitled work list" }
    new_list { fr: "Nouveau chantier", en: "New work list" }
    /// The panel while the project has no list: what to do next, in one sentence.
    empty {
        fr: "Ajoute des points : a1pa les fait mener par des agents, quelques-uns à la fois, et chacun est relu avant d'être vérifié.",
        en: "Add items: a1pa has agents work on them, a few at a time, and each one is reviewed before it counts as verified."
    }
    /// A list with no item yet.
    no_items { fr: "Aucun point pour l'instant.", en: "No item yet." }
    add_hint { fr: "Ajouter un point", en: "Add an item" }
    what_hint { fr: "Quoi", en: "What" }
    done_when_hint { fr: "Fini quand", en: "Done when" }
    rules_hint {
        fr: "Règles du chantier (vide : le fichier d'instructions du projet). Ctrl+Entrée enregistre.",
        en: "The list's rules (empty: the project's instructions file). Ctrl+Enter saves."
    }
    title_hint { fr: "Titre du point", en: "The item's title" }
    /// The notice's lines of the list's own changes.
    renamed { fr: "Chantier renommé", en: "Work list renamed" }
    rules_changed { fr: "Règles du chantier modifiées", en: "Work list's rules changed" }
    profiles_changed { fr: "Préréglages du chantier changés", en: "Work list's presets changed" }
    /// `{why}`: the system's words.
    export_failed { fr: "Export impossible : {why}", en: "Could not export: {why}" }
    import_failed { fr: "Import impossible : {why}", en: "Could not import: {why}" }
    /// The list's last handoff and its rules, in the panel's summary.
    handoff_line { fr: "Dernière passation : {text}", en: "Last handoff: {text}" }
    more { fr: "Autres actions du chantier", en: "More for this work list" }
    state_todo { fr: "À faire", en: "To do" }
    state_doing { fr: "En cours", en: "In progress" }
    state_done { fr: "Fait", en: "Done" }
    state_verified { fr: "Vérifié", en: "Verified" }
    state_dropped { fr: "Écarté", en: "Dropped" }
    reviewing { fr: "En relecture", en: "Under review" }
    answering { fr: "Répond à la relecture", en: "Answering its review" }
    /// Its review stopped before it ended: not reviewed again on its own.
    review_stopped { fr: "Relecture arrêtée", en: "Review stopped" }
    /// The gesture that asks a stopped review again.
    review_again { fr: "Relire", en: "Review again" }
    review_asked { fr: "Relecture demandée", en: "Review asked" }
    /// The same, the list paused: its reviews wait for it to run.
    review_asked_paused { fr: "Relecture demandée, au lancement du chantier", en: "Review asked, once the list runs" }
    /// `{title}`: the conversation that holds an item.
    held_by { fr: "Tenu par « {title} »", en: "Held by “{title}”" }
    /// `{title}`: the conversation that did a finished item (after its state, which says done).
    done_by { fr: "par « {title} »", en: "by “{title}”" }
    /// `{n}`: its holder's turns without news.
    quiet { fr: "Pas de nouvelles depuis {n} tours", en: "No news for {n} turns" }
    waits_answer { fr: "Attend ta réponse", en: "Waits for your answer" }
    /// `{ids}`: the items it waits for.
    after { fr: "Après {ids}", en: "After {ids}" }
    run { fr: "Lancer", en: "Start" }
    pause { fr: "Mettre en pause", en: "Pause" }
    resume { fr: "Reprendre", en: "Resume" }
    /// The line under the title while a1pa leads the work, and while it does not.
    running { fr: "a1pa mène le travail", en: "a1pa leads the work" }
    paused { fr: "En pause", en: "Paused" }
    /// `{n}`: how many items a1pa's chats work on at once.
    parallel { fr: "{n} à la fois", en: "{n} at a time" }
    executor { fr: "Exécutant", en: "Executor" }
    reviewer { fr: "Relecteur", en: "Reviewer" }
    /// The executor's preset not chosen: the coordinator's model.
    profile_default { fr: "Choix de la conversation", en: "The conversation's choice" }
    /// The reviewer's preset not chosen: the reviewer model of the settings.
    reviewer_default { fr: "Modèle du relecteur des réglages", en: "The settings' reviewer model" }
    /// A profile's line in the list's menu: `{head}` the executor or the reviewer, `{name}` its
    /// preset.
    profile_line { fr: "{head} : {name}", en: "{head}: {name}" }
    rules { fr: "Règles", en: "Rules" }
    handoff { fr: "Dernière passation", en: "Last handoff" }
    notes { fr: "Notes", en: "Notes" }
    export { fr: "Exporter en Markdown", en: "Export as Markdown" }
    import { fr: "Importer un chantier", en: "Import a work list" }
    /// The palette's gestures on list `{title}`.
    palette_run { fr: "Lancer le chantier : {title}", en: "Run the work list: {title}" }
    palette_pause { fr: "Mettre en pause le chantier : {title}", en: "Pause the work list: {title}" }
    palette_resume { fr: "Reprendre le chantier : {title}", en: "Resume the work list: {title}" }
    palette_export { fr: "Exporter le chantier en Markdown : {title}", en: "Export the work list as Markdown: {title}" }
    /// `{file}`: where the export went.
    exported { fr: "Exporté dans {file}", en: "Exported to {file}" }
    import_empty { fr: "Ce texte ne contient aucun point.", en: "This text holds no item." }
    imported { fr: "Chantier importé", en: "Work list imported" }
    rename { fr: "Renommer", en: "Rename" }
    trash { fr: "Mettre à la corbeille", en: "Move to the trash" }
    trashed { fr: "Chantier mis à la corbeille", en: "Work list moved to the trash" }
    /// `{title}`: a list in the trash, brought back from the lists' menu.
    restore_list { fr: "Rétablir : {title}", en: "Bring back: {title}" }
    restored { fr: "Chantier rétabli", en: "Work list brought back" }
    edit { fr: "Modifier", en: "Edit" }
    save { fr: "Enregistrer", en: "Save" }
    cancel { fr: "Annuler", en: "Cancel" }
    move_up { fr: "Monter", en: "Move up" }
    move_down { fr: "Descendre", en: "Move down" }
    drop { fr: "Écarter", en: "Drop" }
    dropped { fr: "Point écarté", en: "Item dropped" }
    added { fr: "Point ajouté", en: "Item added" }
    moved { fr: "Point déplacé", en: "Item moved" }
    changed { fr: "Point modifié", en: "Item changed" }
    release { fr: "Retirer à son agent", en: "Take back from its agent" }
    released { fr: "Point retiré à son agent", en: "Item taken back from its agent" }
    mark_todo { fr: "Remettre à faire", en: "Back to to do" }
    mark_done { fr: "Marquer fait", en: "Mark done" }
    mark_verified { fr: "Marquer vérifié", en: "Mark verified" }
    open_holder { fr: "Ouvrir sa conversation", en: "Open its conversation" }
    open_coordinator { fr: "Ouvrir la coordinatrice", en: "Open the coordinator" }
    /// The palette's entry that opens or closes the panel.
    show_panel { fr: "Panneau des chantiers", en: "Work lists panel" }
    /// `{title}`: a list of the project, shown in the panel.
    show_list { fr: "Chantier : {title}", en: "Work list: {title}" }
    /// The notice's line of several changes undone together.
    changed_many { fr: "{n} changements du chantier", en: "{n} changes to the work list" }
    /// `{n}`, `{title}`: an item finished, said calmly.
    finished { fr: "Point {n} fini : {title}", en: "Item {n} finished: {title}" }
    /// The panel's summary of a list: items by state, those with none left out.
    count_todo { fr: "{n} à faire", en: "{n} to do" }
    count_doing { fr: "{n} en cours", en: "{n} in progress" }
    count_done { fr: "{n} faits", en: "{n} done" }
    count_verified { fr: "{n} vérifiés", en: "{n} verified" }
    /// One item in the state: French agrees in number.
    count_done_one { fr: "1 fait", en: "1 done" }
    count_verified_one { fr: "1 vérifié", en: "1 verified" }
    /// The terminal's keys: what adds an item, names a new list, renames the one shown, opens
    /// the next list.
    key_add { fr: "Ajouter", en: "Add" }
    key_new { fr: "Nouveau", en: "New" }
    key_next_list { fr: "Chantier suivant", en: "Next list" }
    moved_key { fr: "Déplacer", en: "Move" }
    /// The terminal's field naming a new list.
    name_hint { fr: "Nom du chantier", en: "The list's name" }
    /// The terminal's keys: the highlighted item's texts edited, the list's other actions.
    key_more { fr: "Plus", en: "More" }
    /// The terminal's fields of the list's rules (Enter saves) and of the file an export goes
    /// to.
    rules_field {
        fr: "Règles du chantier (vide : le fichier d'instructions du projet)",
        en: "The list's rules (empty: the project's instructions file)"
    }
    export_field { fr: "Fichier du chantier en Markdown", en: "The list's Markdown file" }
    /// The notice's line of how many items at once changed.
    parallel_changed { fr: "Nombre de points à la fois changé", en: "Items at once changed" }
}

/// An item's state in the interface's language.
pub fn state(s: State) -> &'static str {
    match s {
        State::Todo => state_todo(),
        State::Doing => state_doing(),
        State::Done => state_done(),
        State::Verified => state_verified(),
        State::Dropped => state_dropped(),
    }
}

/// What an item's line says beside its state: its review, a question that waits, its holder's
/// silence. None: nothing to add.
pub fn status(i: &Item) -> Option<String> {
    if i.open_questions() > 0 {
        return Some(waits_answer().to_string());
    }
    match i.review {
        Phase::Running(_) => return Some(reviewing().to_string()),
        Phase::Answering => return Some(answering().to_string()),
        Phase::Stopped => return Some(review_stopped().to_string()),
        Phase::None => {}
    }
    (i.state == State::Doing && i.quiet >= QUIET)
        .then(|| quiet().replace("{n}", &i.quiet.to_string()))
}

/// A list's items by state, in a line ("2 in progress, 3 to do, 1 verified"), the empty states
/// left out; dropped ones are not counted.
pub fn summary(l: &List) -> String {
    let c = l.counts();
    let (done, verified) = (c[State::Done as usize], c[State::Verified as usize]);
    let parts = [
        (c[State::Doing as usize], count_doing()),
        (c[State::Todo as usize], count_todo()),
        (
            done,
            if done == 1 {
                count_done_one()
            } else {
                count_done()
            },
        ),
        (
            verified,
            if verified == 1 {
                count_verified_one()
            } else {
                count_verified()
            },
        ),
    ];
    // Allocated: the line, once per list drawn.
    let words: Vec<String> = parts
        .iter()
        .filter(|(n, _)| *n > 0)
        .map(|(n, w)| w.replace("{n}", &n.to_string()))
        .collect();
    words.join(", ")
}
