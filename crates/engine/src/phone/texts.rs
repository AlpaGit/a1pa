//! The phone's texts (docs/MOBILE.md §2), in both languages, from the same kind of source as
//! the window's and the terminal's (`texts!`): the engine sends the web app the whole table
//! (`web::boot_js`), and the app picks its language itself, as the settings say.
//!
//! Placeholders are `{name}`, the same in both languages; no middle dot (AGENTS.md §4).

/// Every text by name: `(name, French, English)`.
macro_rules! web_texts {
    ($($(#[doc = $doc:literal])* $name:ident { fr: $fr:expr, en: $en:expr $(,)? })*) => {
        pub(crate) const ALL: &[(&str, &str, &str)] = &[$((stringify!($name), $fr, $en)),*];
    };
}

web_texts! {
    /// The app's name, on the home screen and in the title.
    app { fr: "a1pa", en: "a1pa" }

    // The link to the PC, in the header and the thread.
    link_connecting { fr: "Connexion…", en: "Connecting…" }
    link_offline { fr: "PC hors ligne", en: "PC offline" }
    /// In the thread while no link holds: what is written waits on the phone.
    link_offline_body {
        fr: "PC hors ligne : tes messages partiront tout seuls à son retour.",
        en: "PC offline: your messages will go on their own once it is back.",
    }
    /// A message typed while the PC is out of reach, kept on the phone.
    waiting_pc { fr: "En attente du PC", en: "Waiting for the PC" }
    first_connecting { fr: "Connexion au PC…", en: "Connecting to the PC…" }
    /// This phone spent the PC's code: the user accepts it there, with a click.
    asking_title { fr: "Accepte la connexion sur ton PC", en: "Accept the connection on your PC" }
    asking_body {
        fr: "a1pa demande sur le PC si ce téléphone peut se connecter. Un clic sur « Accepter », et c'est fait.",
        en: "a1pa asks on the PC whether this phone may connect. One click on \"Accept\" and it's done.",
    }
    /// A first start with the PC out of reach: nothing kept on the phone yet.
    first_offline_body {
        fr: "Ouvre a1pa sur le PC : le téléphone le retrouve tout seul dès qu'il répond.",
        en: "Open a1pa on the PC: the phone finds it on its own as soon as it answers.",
    }

    // The calm states that take the whole screen.
    unpaired_title { fr: "Connecte ce téléphone", en: "Connect this phone" }
    unpaired_body {
        fr: "Sur le PC, ouvre « Connecter un téléphone » dans a1pa, puis scanne le QR code avec l'appareil photo.",
        en: "On the PC, open “Connect a phone” in a1pa, then scan the QR code with the camera.",
    }
    refused_title { fr: "Ce téléphone n'est plus reconnu", en: "This phone is no longer recognized" }
    rescan_title { fr: "Le PC ne reconnaît pas ce téléphone", en: "The PC does not recognize this phone" }
    rescan_body {
        fr: "Scanne de nouveau le QR code de « Connecter un téléphone » sur le PC.",
        en: "Scan the QR code of “Connect a phone” on the PC again.",
    }
    other_build_title { fr: "a1pa a été mis à jour sur le PC", en: "a1pa was updated on the PC" }
    other_build_body { fr: "La page se recharge pour suivre.", en: "The page reloads to follow." }
    /// The PC runs a version whose app the relay's host does not serve yet (docs/MOBILE.md §2.1).
    relay_lacks_body {
        fr: "Le relais n'a pas encore l'app de cette version : redéploie-le, ou scanne le QR code du PC sur son réseau local.",
        en: "The relay doesn't have this version's app yet: redeploy it, or scan the PC's QR code on its local network.",
    }
    reload { fr: "Recharger", en: "Reload" }

    // The list.
    untitled { fr: "Nouvelle conversation", en: "New conversation" }
    today_group { fr: "Aujourd'hui", en: "Today" }
    yesterday_group { fr: "Hier", en: "Yesterday" }
    week_group { fr: "7 derniers jours", en: "Previous 7 days" }
    month_group { fr: "30 derniers jours", en: "Previous 30 days" }
    older_group { fr: "Plus ancien", en: "Older" }
    no_conversations { fr: "Aucune conversation pour l'instant.", en: "No conversations yet." }
    no_conversations_body {
        fr: "Écris un premier message : il ouvre une conversation qui n'oublie rien.",
        en: "Write a first message: it opens a conversation that forgets nothing.",
    }
    action_new { fr: "Nouvelle conversation", en: "New conversation" }
    action_search { fr: "Rechercher", en: "Search" }
    action_back { fr: "Retour", en: "Back" }
    action_more { fr: "Plus d'actions", en: "More actions" }
    action_rename { fr: "Renommer", en: "Rename" }
    action_trash { fr: "Mettre à la corbeille", en: "Move to the trash" }
    trashed { fr: "Conversation mise à la corbeille.", en: "Conversation moved to the trash." }
    undo { fr: "Annuler", en: "Undo" }
    rename_placeholder { fr: "Titre de la conversation", en: "Conversation title" }
    /// A conversation with messages kept on the phone until the PC is back.
    row_waiting { fr: "Messages en attente du PC", en: "Messages waiting for the PC" }

    // The thread.
    composer_placeholder { fr: "Écrire un message…", en: "Write a message…" }
    /// The `/` commands' list above the field, as a screen reader names it.
    slash_title { fr: "Commandes", en: "Commands" }
    /// One of a1pa's `/` commands the phone cannot run: nothing is sent.
    slash_on_pc { fr: "Cette commande se lance depuis le PC.", en: "This command runs from the PC." }
    empty_title { fr: "De quoi veux-tu parler ?", en: "What do you want to talk about?" }
    empty_body {
        fr: "Cette conversation ne finit jamais : elle se souvient de tout.",
        en: "This conversation never ends: it remembers everything.",
    }
    no_connector_title { fr: "Connecte un modèle pour commencer", en: "Connect a model to start" }
    no_connector_body {
        fr: "Ajoute un compte ou une clé d'API dans les réglages d'a1pa sur le PC : il apparaît ici tout seul.",
        en: "Add an account or an API key in a1pa's settings on the PC: it shows here on its own.",
    }
    steps_one { fr: "Mémoire consultée", en: "Memory looked up" }
    steps_many { fr: "Mémoire consultée en {n} étapes", en: "Memory looked up in {n} steps" }
    /// Steps of a coding agent (files, commands): how many calls they made.
    calls_one { fr: "1 étape", en: "1 step" }
    calls_many { fr: "{n} étapes", en: "{n} steps" }
    /// Steps that only made images (`generate_image`): how many, as the window says them.
    images_one { fr: "1 image", en: "1 image" }
    images_many { fr: "{n} images", en: "{n} images" }
    thinking { fr: "Réflexion…", en: "Thinking…" }
    image { fr: "Image", en: "Image" }
    /// An image an agent showed (`show_image`), opened large on a tap, and its buttons there.
    image_open { fr: "Voir l'image", en: "View the image" }
    image_previous { fr: "Image précédente", en: "Previous image" }
    image_next { fr: "Image suivante", en: "Next image" }
    image_close { fr: "Fermer", en: "Close" }
    note_kind { fr: "Note", en: "Note" }
    ai_kind { fr: "Autre IA", en: "Other AI" }
    work_kind { fr: "Rapport", en: "Report" }
    switched { fr: "Passé de {from} à {to} : {why}", en: "Moved from {from} to {to}: {why}" }
    why_signed_out { fr: "déconnecté", en: "signed out" }
    why_limit { fr: "limite d'usage atteinte", en: "usage limit reached" }
    why_credit { fr: "crédit épuisé", en: "out of credit" }
    why_threshold { fr: "seuil d'usage atteint", en: "usage threshold reached" }
    why_preferred { fr: "retour au compte préféré", en: "back to the preferred account" }
    why_home { fr: "retour au compte du projet", en: "back to the project's account" }
    why_tied { fr: "c'est le compte du projet", en: "it is the project's account" }
    why_room_again { fr: "un compte a de nouveau de la marge", en: "an account has room again" }
    why_over_short { fr: "{n} % des 5 heures utilisés", en: "{n}% of the five hours used" }
    why_over_week { fr: "{n} % de la semaine utilisés", en: "{n}% of the week used" }
    why_over_model { fr: "{n} % de la limite du modèle utilisés", en: "{n}% of the model's limit used" }
    why_line { fr: "{said}, seuil {l} %", en: "{said}, threshold {l}%" }
    why_spend { fr: "dépense du jour atteinte", en: "day's spending reached" }
    why_expires { fr: "pour finir d'abord la semaine qui se termine le plus tôt", en: "to use first the week that ends soonest" }
    why_other { fr: "indisponible", en: "unavailable" }
    /// Where the conversation changed model or account.
    pick_label { fr: "{model} sur {account}", en: "{model} on {account}" }
    ran_in {
        fr: "L'agent travaille en mode {mode} : l'accès demandé n'est pas permis ici.",
        en: "The agent works in {mode} mode: the access asked is not allowed here.",
    }
    elsewhere {
        fr: "Ouverte dans un autre a1pa : elle s'affiche ici dès qu'elle se libère.",
        en: "Open in another a1pa: it shows here as soon as it is free.",
    }
    to_bottom { fr: "Aller en bas", en: "Jump to bottom" }
    loading { fr: "Chargement…", en: "Loading…" }
    copy { fr: "Copier", en: "Copy" }
    copied { fr: "Copié", en: "Copied" }
    more_lines { fr: "{n} lignes de plus", en: "{n} more lines" }
    failure_auth { fr: "Ce compte n'est plus connecté.", en: "This account is no longer signed in." }
    failure_auth_account {
        fr: "Ce compte n'est plus connecté : reconnecte-le sur le PC, ou choisis un autre modèle.",
        en: "This account is no longer signed in: sign in again on the PC, or pick another model.",
    }
    failure_limit {
        fr: "Ce compte a atteint sa limite d'usage.",
        en: "This account reached its usage limit.",
    }
    failure_credit {
        fr: "Cette clé n'a plus de crédit : recharge-la chez le fournisseur, ou choisis un autre modèle.",
        en: "This key has no credit left: top it up with the provider, or pick another model.",
    }
    failure_down {
        fr: "Le service ne répond pas : nouvel essai automatique.",
        en: "The service is not answering: trying again on its own.",
    }
    /// A reply the output limit stopped time and again: all it wrote stands.
    failure_cut {
        fr: "La réponse a atteint plusieurs fois de suite la limite de sortie du modèle : tout ce qu'elle a écrit est gardé. Écris « continue » pour qu'elle reprenne.",
        en: "The reply reached the model's output limit several times in a row: all it wrote is kept. Write \"continue\" for it to go on.",
    }
    /// A failure nothing tells apart: retried on its own, the provider's words below.
    failure_unknown {
        fr: "Une erreur inattendue : nouvel essai automatique.",
        en: "An unexpected error: trying again on its own.",
    }
    failure_refused {
        fr: "Le fournisseur n'a pas pris ce message : un autre modèle peut y répondre.",
        en: "The provider did not take this message: another model can answer it.",
    }
    failure_no_connector { fr: "Aucun connecteur ne peut répondre.", en: "No connector can answer." }
    failure_missing {
        fr: "Ce programme n'est pas installé sur le PC : installe-le, ou change sa commande dans les réglages d'a1pa.",
        en: "This program is not installed on the PC: install it, or change its command in a1pa's settings.",
    }
    failure_disk {
        fr: "Le disque du PC refuse l'écriture pour l'instant. Rien n'est perdu : un message non enregistré revient dans le champ de saisie, le reste est réenregistré tout seul.",
        en: "The PC's disk refuses writes for now. Nothing is lost: a message not saved comes back to the input field, the rest is saved again on its own.",
    }
    failure_unreadable {
        fr: "Cette conversation ne s'ouvre pas pour l'instant : ses fichiers ne se lisent pas. Rien n'est effacé, et a1pa réessaie quand tu y reviens.",
        en: "This conversation won't open right now: its files can't be read. Nothing is deleted, and a1pa tries again when you come back to it.",
    }
    hint_add_connector {
        fr: "Ajoute un connecteur dans les réglages d'a1pa sur le PC.",
        en: "Add a connector in a1pa's settings on the PC.",
    }

    // The composer.
    running { fr: "Réponse en cours", en: "Answering" }
    settling { fr: "Mémoire…", en: "Memory…" }
    waiting_you { fr: "L'agent attend ta réponse", en: "The agent waits for your answer" }
    retrying {
        fr: "Le service ne répond pas, nouvel essai automatique…",
        en: "The service is not answering, trying again on its own…",
    }
    limit_wait {
        fr: "Limite d'usage atteinte : la file repart toute seule dans {in}.",
        en: "Usage limit reached: the queue resumes on its own in {in}.",
    }
    limit_wait_soon {
        fr: "Limite d'usage atteinte : la file repart toute seule dès que possible.",
        en: "Usage limit reached: the queue resumes on its own as soon as possible.",
    }
    send { fr: "Envoyer", en: "Send" }
    stop { fr: "Arrêter", en: "Stop" }
    queue { fr: "Mettre en file", en: "Queue" }
    /// The main button while a card waits: the message declines it and goes to the same call.
    answer_by_message { fr: "Répondre par ce message", en: "Answer with this message" }
    queue_edit { fr: "Modifier", en: "Edit" }
    queue_send_now { fr: "Envoyer maintenant", en: "Send now" }
    more_queued { fr: "et {n} de plus", en: "and {n} more" }
    /// The files joined to the draft: the paperclip, a file's removal, one being added.
    attach_files { fr: "Joindre une photo ou un fichier", en: "Attach a photo or a file" }
    file_remove { fr: "Retirer", en: "Remove" }
    file_adding { fr: "Ajout…", en: "Adding…" }
    file_removed { fr: "Fichier retiré.", en: "File removed." }
    /// A file of a sent message the store had lost when it was sent.
    file_lost { fr: "{name} n'a pas pu être lu", en: "{name} could not be read" }
    /// Under a file's words opened on a sent message, past what is drawn of them.
    file_more_line { fr: "Une ligne de plus, non affichée ici", en: "One more line, not shown here" }
    file_more_lines { fr: "{n} lignes de plus, non affichées ici", en: "{n} more lines, not shown here" }
    send_after_files { fr: "Part dès que ses fichiers sont joints.", en: "Goes once its files are attached." }
    join_failed { fr: "Un fichier n'a pas pu être joint.", en: "A file could not be attached." }

    // The coding agent's approvals.
    approval_command { fr: "Exécuter cette commande ?", en: "Run this command?" }
    approval_edit { fr: "Modifier ce fichier ?", en: "Change this file?" }
    approval_read { fr: "Lire hors du dossier ?", en: "Read outside the folder?" }
    approval_other { fr: "Autoriser cette action ?", en: "Allow this action?" }
    approval_more { fr: "+{n} en attente", en: "+{n} waiting" }
    answer_allow { fr: "Autoriser", en: "Allow" }
    answer_turn { fr: "Pour tout ce tour", en: "For this whole turn" }
    answer_deny { fr: "Refuser", en: "Deny" }

    // The model and account picker.
    pick_model { fr: "Choisir un modèle", en: "Pick a model" }
    model { fr: "Modèle", en: "Model" }
    usage_used { fr: "{used} %", en: "{used}%" }
    usage_resets { fr: "{used} %, réinitialisé dans {in}", en: "{used}%, resets in {in}" }
    usage_today { fr: "{cost} aujourd'hui", en: "{cost} today" }
    limited_until { fr: "Limite atteinte, de retour dans {in}", en: "Limit reached, back in {in}" }
    model_back_in { fr: "De retour dans {in}", en: "Back in {in}" }
    /// The speeds of the model in use, on its panel (each faster one named by the PC).
    speed_title { fr: "Vitesse", en: "Speed" }
    speed_normal { fr: "Normal", en: "Normal" }
    /// The model's panel: back to the defaults (the model's default effort, the normal speed),
    /// what it says for a model without effort levels, its model name's label, the slider's.
    panel_reset { fr: "Revenir aux défauts", en: "Back to defaults" }
    effort_none { fr: "Ce modèle n'a pas de niveau d'effort", en: "This model has no effort levels" }
    /// Under the slider, for a model that searches a conversation's memory on its own only from
    /// some effort up (`effort::recall_note`).
    effort_recall {
        fr: "En dessous de l'effort {effort}, ce modèle ne fouille pas sa mémoire de lui-même.",
        en: "Below {effort} effort, this model does not search its memory on its own.",
    }
    change_model_named { fr: "Changer de modèle : {model}", en: "Change model: {model}" }
    effort_title { fr: "Effort", en: "Effort" }
    speed_now { fr: "Vitesse : {speed}", en: "Speed: {speed}" }
    /// The agent's own profiles (Kiro's agents, another agent's modes), beside the model.
    profile_title { fr: "Profil de l'agent", en: "Agent profile" }
    profile_named { fr: "Profil de l'agent : {profile}", en: "Agent profile: {profile}" }
    disconnected { fr: "Déconnecté", en: "Disconnected" }
    /// An account's CLI, or an agent's command, not on this computer.
    not_installed { fr: "Non installé", en: "Not installed" }
    kind_chatgpt_account { fr: "Compte ChatGPT", en: "ChatGPT account" }
    kind_openai_api { fr: "API OpenAI", en: "OpenAI API" }
    kind_anthropic_account { fr: "Compte Anthropic", en: "Anthropic account" }
    kind_anthropic_api { fr: "API Anthropic", en: "Anthropic API" }
    demo { fr: "Démo", en: "Demo" }
    action_mode { fr: "Permissions", en: "Permissions" }
    mode_plan { fr: "Plan", en: "Plan" }
    mode_supervised { fr: "Supervisé", en: "Supervised" }
    mode_edits { fr: "Modifications acceptées", en: "Edits accepted" }
    mode_auto { fr: "Auto", en: "Auto" }
    mode_full { fr: "Accès complet", en: "Full access" }
    mode_plan_detail {
        fr: "lit et propose un plan, sans rien modifier",
        en: "reads and proposes a plan, changes nothing",
    }
    mode_supervised_detail {
        fr: "demande avant les commandes et les modifications",
        en: "asks before commands and file changes",
    }
    mode_edits_detail {
        fr: "modifie les fichiers, demande avant le reste",
        en: "changes files, asks before anything else",
    }
    mode_auto_detail {
        fr: "la routine est approuvée, le reste est demandé",
        en: "routine actions are approved, the rest is asked",
    }
    mode_full_detail { fr: "rien n'est demandé", en: "nothing is asked" }
    mode_as_settings { fr: "Comme dans les réglages ({mode})", en: "As in settings ({mode})" }

    // Search.
    search_placeholder { fr: "Rechercher", en: "Search" }
    search_conversations { fr: "Conversations", en: "Conversations" }
    search_messages { fr: "Dans les messages", en: "In messages" }
    search_nothing { fr: "Rien ne correspond.", en: "Nothing matches." }
    search_indexing {
        fr: "Les messages sont en cours d'indexation.",
        en: "Messages are being indexed.",
    }
    search_offline {
        fr: "La recherche dans les messages revient avec le PC.",
        en: "Searching the messages comes back with the PC.",
    }

    // Numbers and durations, as each language writes them.
    cost { fr: "{amount}\u{a0}$", en: "${amount}" }
    dur_min { fr: "{m} min", en: "{m} min" }
    dur_h { fr: "{h} h", en: "{h} h" }
    dur_hm { fr: "{h} h {m}", en: "{h} h {m} min" }
    dur_d { fr: "{d} j", en: "{d} d" }
    dur_dh { fr: "{d} j {h} h", en: "{d} d {h} h" }
}

#[cfg(test)]
mod tests {
    use super::ALL;

    fn holes(s: &str) -> Vec<&str> {
        let mut v: Vec<&str> = s
            .split('{')
            .skip(1)
            .filter_map(|p| p.split_once('}').map(|(h, _)| h))
            .collect();
        v.sort_unstable();
        v
    }

    /// Each text is said in both languages, with the same placeholders, once.
    #[test]
    fn each_text_has_both_languages_and_the_same_holes() {
        let mut names = std::collections::HashSet::new();
        for (name, fr, en) in ALL {
            assert!(names.insert(name), "{name} twice");
            assert!(
                !fr.is_empty() && !en.is_empty(),
                "{name}: a language is missing"
            );
            assert_eq!(holes(fr), holes(en), "{name}: the placeholders differ");
        }
    }
}
