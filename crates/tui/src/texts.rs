//! Every text the terminal shows, in French and in English (AGENTS.md §9). The language follows
//! the system unless the settings say otherwise (`alpaa_engine::lang`). Below the texts, what a
//! sentence or a number needs beyond a fixed text: durations, costs, model names.

use alpaa_engine::lang::{self, Lang};

mod instance;
mod lists;
mod models;
mod settings;
/// Dictation's line, the same in every interface.
pub use alpaa_engine::dictation::said::*;
/// The editor's selection, the same in every interface.
pub use alpaa_engine::editor::said::*;
/// The list's words, the same in every interface.
pub use alpaa_engine::sections::said::*;
pub use instance::*;
pub use lists::*;
pub use models::*;
pub use settings::*;

alpaa_engine::texts! {
    untitled { fr: "Nouvelle conversation", en: "New conversation" }
    today_group { fr: "Aujourd'hui", en: "Today" }
    yesterday_group { fr: "Hier", en: "Yesterday" }
    week_group { fr: "7 derniers jours", en: "Previous 7 days" }
    month_group { fr: "30 derniers jours", en: "Previous 30 days" }
    older_group { fr: "Plus ancien", en: "Older" }
    no_conversations { fr: "Aucune conversation pour l'instant.", en: "No conversations yet." }
    composer_placeholder { fr: "Écrire un message…", en: "Write a message…" }
    empty_title { fr: "De quoi veux-tu parler ?", en: "What do you want to talk about?" }
    empty_body {
        fr: "Cette conversation ne finit jamais : elle se souvient de tout.",
        en: "This conversation never ends: it remembers everything.",
    }
    no_connector_title { fr: "Connecte un modèle pour commencer", en: "Connect a model to start" }
    no_connector_body {
        fr: "Ajoute un compte ou une clé d'API dans les réglages d'a1pa, ou un serveur ici (Ctrl+K, Ajouter un serveur) : il apparaît tout seul.",
        en: "Add an account or an API key in a1pa's settings, or a server here (Ctrl+K, Add a server): it shows on its own.",
    }
    /// A conversation another a1pa process holds: a window or a terminal of another version, one
    /// letting the data go.
    elsewhere {
        fr: "Ouverte dans un autre a1pa : elle s'affiche ici dès qu'elle se libère.",
        en: "Open in another a1pa: it shows here as soon as it is free.",
    }
    /// Messages typed meanwhile wait, and go once it opens here.
    elsewhere_held {
        fr: "Tes messages attendent : ils partiront tout seuls.",
        en: "Your messages wait: they will go on their own.",
    }
    /// The front end running the engine on this data is another build of a1pa: this one waits.
    other_build {
        fr: "Un autre a1pa, d'une autre version, tient ces données : le terminal s'y branchera tout seul dès qu'il sera fermé ou à jour.",
        en: "Another a1pa, of another version, holds this data: the terminal connects on its own once it is closed or updated.",
    }
    more_queued { fr: "et {n} de plus", en: "and {n} more" }
    /// Dictation with no model here: `{model}` the one offered, `{size}` its size.
    dictation_offer_key {
        fr: "Alt+D télécharge le modèle de dictée {model} ({size}). Échap annule",
        en: "Alt+D downloads the dictation model {model} ({size}). Escape cancels",
    }
    megabytes { fr: "{n} Mo", en: "{n} MB" }
    /// The files joined to the draft, above the field; the one being added; one that could not be.
    files_joined { fr: "Joints :", en: "Attached:" }
    files_adding { fr: "ajout…", en: "adding…" }
    files_failed { fr: "un fichier n'a pas pu être joint", en: "a file could not be attached" }
    /// A file taken out of the draft, a moment before Ctrl+Z can bring it back no more.
    file_removed { fr: "Fichier retiré", en: "File removed" }
    /// A message sent while its files were still being added.
    files_send_after { fr: "part dès que ses fichiers sont joints", en: "goes once its files are attached" }
    /// The keys of the files, in the list of keys (F1).
    help_attach { fr: "joindre l'image du presse-papiers", en: "attach the clipboard's image" }
    help_editor { fr: "joindre la sélection de l'éditeur", en: "attach the editor's selection" }
    help_detach { fr: "retirer le dernier fichier joint (champ vide)", en: "remove the last attached file (empty field)" }
    /// The terminal's tab (`tab`): its title, and a notification of the terminal (what happened,
    /// then the conversation).

    tab_title { fr: "a1pa : {title}", en: "a1pa: {title}" }
    tab_call { fr: "{said} ({title})", en: "{said} ({title})" }
    /// The draft written in the user's own editor (Alt+E, `own_editor`): the action, its key's
    /// line (F1), the line left on the terminal while it is open, a file left open there, and
    /// why nothing came back.
    own_editor_action { fr: "Écrire le brouillon dans ton éditeur", en: "Write the draft in your editor" }
    help_own_editor { fr: "écrire le brouillon dans ton éditeur", en: "write the draft in your editor" }
    own_editor_waiting { fr: "a1pa attend que ton éditeur se ferme…", en: "a1pa waits for your editor to close…" }
    own_editor_open {
        fr: "Le brouillon est ouvert dans ton éditeur : Alt+E reprend son texte une fois enregistré.",
        en: "The draft is open in your editor: Alt+E takes its text back once saved.",
    }
    own_editor_failed_wrote {
        fr: "Ton éditeur s'est fermé sur un échec : son texte est dans le champ, l'ancien brouillon dans l'historique (Ctrl+R).",
        en: "Your editor closed on a failure: its text is in the field, the former draft in the history (Ctrl+R).",
    }
    own_editor_unwritten {
        fr: "Le brouillon n'a pas pu être écrit pour ton éditeur : {why}",
        en: "The draft could not be written for your editor: {why}",
    }
    own_editor_unstarted {
        fr: "Ton éditeur n'a pas démarré ({program}) : {why}. VISUAL ou EDITOR en choisit un autre.",
        en: "Your editor did not start ({program}): {why}. VISUAL or EDITOR picks another.",
    }
    own_editor_failed {
        fr: "Ton éditeur s'est fermé sur un échec : le brouillon reste tel quel.",
        en: "Your editor closed on a failure: the draft stays as it was.",
    }
    own_editor_unread {
        fr: "Le texte de ton éditeur n'a pas pu être relu : {why}",
        en: "Your editor's text could not be read back: {why}",
    }
    own_editor_unknown {
        fr: "Le texte de ton éditeur n'est pas en UTF-8 : il reste dans {path}",
        en: "Your editor's text is not UTF-8: it stays in {path}",
    }
    settling { fr: "Mémoire…", en: "Memory…" }
    running { fr: "Réponse en cours", en: "Answering" }
    /// The coding agent waits for an approval.
    waiting_you { fr: "L'agent attend ta réponse", en: "The agent waits for your answer" }
    /// What Escape does while a reply is written (after the key).
    stop { fr: "arrêter", en: "stop" }
    /// The keys of a fresh start's brief (`fresh`), after each key.
    key_shift_enter { fr: "Maj+Entrée", en: "Shift+Enter" }
    fresh_start_key { fr: "commencer", en: "start" }
    /// The keys of the messages to go to, and of the edit of one (`goto`).
    goto_go_key { fr: "aller", en: "go" }
    goto_copy_key { fr: "copier", en: "copy" }
    goto_edit_key { fr: "modifier", en: "edit" }
    edit_title { fr: "Modifier le message", en: "Edit the message" }
    edit_send_key { fr: "envoyer dans une branche", en: "send on a branch" }
    edit_hint {
        fr: "L'envoi crée une branche à partir de ce message ; l'original reste tel quel.",
        en: "Sending makes a branch from this message; the original stays as it is.",
    }
    edit_sending { fr: "Envoi dans une branche…", en: "Sending on a branch…" }
    edit_refused {
        fr: "Aucune branche n'a été faite : cette conversation n'en prend pas.",
        en: "No branch was made: this conversation takes none.",
    }
    edit_missed {
        fr: "Aucune branche n'est venue : a1pa change d'hôte. Entrée la redemande.",
        en: "No branch came: a1pa is changing hosts. Enter asks again.",
    }
    new_line { fr: "nouvelle ligne", en: "new line" }
    fresh_again_key { fr: "réécrire", en: "write again" }
    mcp_off_key { fr: "couper", en: "turn off" }
    mcp_on_key { fr: "activer", en: "turn on" }
    script_run_key { fr: "lancer", en: "run" }
    script_stop_key { fr: "arrêter", en: "stop" }
    fresh_not_made { fr: "La nouvelle conversation n'est pas encore venue : Entrée la redemande.", en: "The new conversation has not come yet: Enter asks for it again." }
    fresh_starting { fr: "Ouverture de la nouvelle conversation…", en: "Opening the new conversation…" }
    close { fr: "fermer", en: "close" }
    scroll { fr: "défiler", en: "scroll" }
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
    thought_label { fr: "Réflexion :", en: "Thinking:" }
    image { fr: "Image", en: "Image" }
    /// A file of a sent message the store had lost when it was sent.
    file_lost { fr: "{name} non lu", en: "{name} not read" }
    images { fr: "{n} images", en: "{n} images" }
    note_kind { fr: "Note", en: "Note" }
    ai_kind { fr: "Autre IA", en: "Other AI" }
    work_kind { fr: "Rapport", en: "Report" }
    switched { fr: "Passé de {from} à {to} : {why}", en: "Moved from {from} to {to}: {why}" }
    jump_to_bottom { fr: "Aller en bas (Ctrl+Fin)", en: "Jump to bottom (Ctrl+End)" }
    /// Under a window around a far message, the messages that follow it, not loaded.
    newer_one { fr: "Un message plus récent en dessous", en: "One newer message below" }
    newer_many { fr: "{n} messages plus récents en dessous", en: "{n} newer messages below" }
    failure_auth { fr: "Ce compte n'est plus connecté.", en: "This account is no longer signed in." }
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
    /// A connector's program not on this machine; the program's name shows below it.
    failure_missing {
        fr: "Ce programme n'est pas installé sur cet ordinateur : installe-le, ou change sa commande dans les réglages.",
        en: "This program is not installed on this computer: install it, or change its command in the settings.",
    }
    failure_no_connector { fr: "Aucun connecteur ne peut répondre.", en: "No connector can answer." }
    failure_disk {
        fr: "Le disque refuse l'écriture pour l'instant. Rien n'est perdu : un message non enregistré revient dans le champ de saisie, le reste est réenregistré tout seul.",
        en: "The disk refuses writes for now. Nothing is lost: a message not saved comes back to the input field, the rest is saved again on its own.",
    }
    /// A conversation whose files could not be read to open it: nothing was written, and it
    /// opens again when it is shown again.
    failure_unreadable {
        fr: "Cette conversation ne s'ouvre pas pour l'instant : ses fichiers ne se lisent pas. Rien n'est effacé, et a1pa réessaie quand tu y reviens.",
        en: "This conversation won't open right now: its files can't be read. Nothing is deleted, and a1pa tries again when you come back to it.",
    }
    /// The hints' words, each after its key ("Ctrl+P  pick a model").
    hint_pick { fr: "choisir un modèle", en: "pick a model" }
    hint_reconnect { fr: "se reconnecter", en: "sign in again" }
    hint_add_connector {
        fr: "Ajoute un connecteur dans les réglages d'a1pa.",
        en: "Add a connector in a1pa's settings.",
    }
    hint_send_now { fr: "envoyer maintenant", en: "send now" }
    hint_queue { fr: "mettre en file", en: "queue" }
    /// Enter while a card waits: the message declines it and goes to the same call.
    hint_by_message { fr: "répondre par ce message", en: "answer with this message" }
    hint_commands { fr: "commandes", en: "commands" }
    hint_choose { fr: "choisir", en: "choose" }
    hint_change { fr: "changer", en: "change" }
    hint_open_folder { fr: "ouvrir le dossier", en: "open the folder" }
    hint_limit { fr: "limite", en: "limit" }
    key_shift_arrows { fr: "Maj+↑↓", en: "Shift+↑↓" }
    key_left_right { fr: "← →", en: "← →" }
    hint_confirm { fr: "valider", en: "confirm" }
    /// A form of several fields: the key that goes to the next one.
    hint_next_field { fr: "champ suivant", en: "next field" }
    /// An approval waits while the composer holds text: the key that reaches it.
    hint_answer { fr: "répondre", en: "answer" }
    key_esc { fr: "Échap", en: "Esc" }
    key_enter { fr: "Entrée", en: "Enter" }
    key_backspace { fr: "Retour arrière", en: "Backspace" }
    key_delete { fr: "Suppr", en: "Delete" }
    key_shift_tab { fr: "Maj+Tab", en: "Shift+Tab" }
    key_ctrl_end { fr: "Ctrl+Fin", en: "Ctrl+End" }
    key_newline { fr: "Maj+Entrée, Ctrl+J", en: "Shift+Enter, Ctrl+J" }
    key_send_now { fr: "Ctrl+S, Ctrl+Entrée", en: "Ctrl+S, Ctrl+Enter" }
    key_scroll { fr: "PgPréc, PgSuiv, Maj+↑↓", en: "PgUp, PgDn, Shift+↑↓" }
    action_new { fr: "Nouvelle conversation", en: "New conversation" }
    action_mode { fr: "Mode de l'agent", en: "Agent mode" }
    recent_model_next { fr: "Modèle récent suivant", en: "Next recent model" }
    recent_model_previous { fr: "Modèle récent précédent", en: "Previous recent model" }
    key_alt_shift_m { fr: "Alt+Maj+M", en: "Alt+Shift+M" }
    action_list { fr: "Afficher ou masquer les conversations", en: "Show or hide the conversations" }
    action_previous { fr: "Conversation précédente", en: "Previous conversation" }
    action_next { fr: "Conversation suivante", en: "Next conversation" }
    action_bottom { fr: "Aller en bas", en: "Jump to bottom" }
    /// The turns' steps, each call and what it changed (Ctrl+O).
    action_unfold_steps { fr: "Déplier les étapes", en: "Unfold the steps" }
    action_fold_steps { fr: "Replier les étapes", en: "Fold the steps" }
    help_unfold { fr: "déplier ou replier les étapes des tours", en: "unfold or fold the turns' steps" }
    help_recall {
        fr: "reconnecter un compte quand une carte le demande, sinon l'historique des messages",
        en: "reconnect an account when a card asks, else the history of the messages",
    }
    action_copy_reply { fr: "Copier la dernière réponse", en: "Copy the last reply" }
    action_open_links { fr: "Ouvrir un lien", en: "Open a link" }
    links_title { fr: "Liens", en: "Links" }
    help_copy { fr: "copier la dernière réponse ; une sélection à la souris se copie en lâchant le bouton", en: "copy the last reply; a selection made with the mouse is copied as the button is let go" }
    copied { fr: "Copié", en: "Copied" }
    help_more { fr: "Les autres raccourcis", en: "The other shortcuts" }
    /// Under the rows of where the context goes that do not all fit.
    spread_more { fr: "Le reste", en: "The rest" }
    /// A side question beside the conversation (`side`): its dialog and its keys.
    side_ask { fr: "demander", en: "ask" }
    side_bring { fr: "ramener dans la conversation", en: "bring back to the conversation" }
    side_clear { fr: "effacer", en: "clear" }
    action_reconnect { fr: "Se reconnecter", en: "Sign in again" }
    action_help { fr: "Raccourcis clavier", en: "Keyboard shortcuts" }
    action_quit { fr: "Quitter", en: "Quit" }
    /// A server of the user's own (docs/CONNECTORS.md §1.3): the palette's action, its dialog.
    action_providers { fr: "Fournisseurs", en: "Providers" }
    /// The setting "Thread" from the palette: its other value.
    action_thread_turns { fr: "Fil : tours repliés", en: "Thread: turns folded" }
    action_thread_full { fr: "Fil : complet", en: "Thread: full" }
    /// The providers' dialog's foot: the key that shows what a1pa sees of a program.
    seen_key { fr: "Ctrl+D : diagnostic du programme", en: "Ctrl+D: program diagnostic" }
    action_next_unseen { fr: "Prochaine conversation terminée", en: "Next finished conversation" }
    /// At a row's end: its turn ended while another conversation showed, until it is shown. A
    /// word, where the window and the phone show an icon with the list's words.
    unseen_finished_word { fr: "fini", en: "done" }
    unseen_failed_word { fr: "échec", en: "failed" }
    action_add_server { fr: "Ajouter un serveur", en: "Add a server" }
    action_add_agent { fr: "Ajouter un agent", en: "Add an agent" }
    /// An agent to add from a preset, its name in place of `{name}`.
    action_add_agent_named { fr: "Ajouter un agent : {name}", en: "Add an agent: {name}" }
    server_title { fr: "Ajouter un serveur", en: "Add a server" }
    server_custom { fr: "Personnalisé", en: "Custom" }
    server_local { fr: "sur cette machine", en: "on this machine" }
    server_address { fr: "Adresse (jusqu'à la version : …/v1)", en: "Address (up to the version: …/v1)" }
    server_key { fr: "Clé", en: "Key" }
    server_key_optional { fr: "Clé (facultative)", en: "Key (optional)" }
    server_hint {
        fr: "Tab : suivant  Entrée : ajouter  Échap : retour",
        en: "Tab: next  Enter: add  Esc: back",
    }
    /// On the protocol's line.
    server_hint_protocol {
        fr: "← → : protocole  Entrée : ajouter  Échap : retour",
        en: "← →: protocol  Enter: add  Esc: back",
    }
    server_protocol { fr: "Protocole :", en: "Protocol:" }
    /// The protocols' own names, the same in both languages.
    protocol_chat { fr: "Chat Completions", en: "Chat Completions" }
    protocol_responses { fr: "Responses", en: "Responses" }
    protocol_messages { fr: "Messages", en: "Messages" }
    server_reading { fr: "Lecture des modèles…", en: "Reading the models…" }
    /// The server's own words in place of `{why}`.
    server_failed { fr: "Modèles illisibles : {why}", en: "Could not read the models: {why}" }
    action_terminal_colors { fr: "Utiliser les couleurs du terminal", en: "Use the terminal's colors" }
    action_own_colors { fr: "Utiliser les couleurs d'a1pa", en: "Use a1pa's colors" }
    action_inline {
        fr: "Écrire dans le défilement du terminal (mode en ligne)",
        en: "Write in the terminal's scrollback (inline mode)",
    }
    action_full_screen { fr: "Passer en plein écran", en: "Use the full screen" }
    /// Inline, the reply being written started over (a retry): what was written of it stays
    /// above.
    reply_started_over { fr: "La réponse repart du début", en: "The reply started over" }
    /// Inline, the message a search brought, written again under the thread.
    found_by_search { fr: "Trouvé par la recherche", en: "Found by the search" }
    /// Inline, a conversation shown writes its latest messages only.
    earlier_left_out {
        fr: "{n} messages plus anciens ne sont pas écrits ici : le plein écran les montre.",
        en: "{n} earlier messages are not written here: the full screen shows them.",
    }
    /// `--help`'s head: the terminal itself, before the commands (`command_line::help`).
    help_screen {
        fr: "a1pa dans un terminal, et depuis un shell.\n\nUsage : a1pa-tui [--inline | --full-screen] [--continue | --conversation <id>]\n      Ouvre a1pa dans ce terminal : --inline écrit dans son défilement, --continue ouvre la dernière conversation, --conversation celle-ci.",
        en: "a1pa in a terminal, and from a shell.\n\nUsage: a1pa-tui [--inline | --full-screen] [--continue | --conversation <id>]\n      Opens a1pa in this terminal: --inline writes in its own scrollback, --continue opens the conversation used last, --conversation that one.",
    }
    usage_line {
        fr: "Usage : a1pa-tui [--inline | --full-screen] [--continue | --conversation <id>]
        a1pa-tui run | send | ls | wait | logs | stop (une commande, sans écran)",
        en: "Usage: a1pa-tui [--inline | --full-screen] [--continue | --conversation <id>]
       a1pa-tui run | send | ls | wait | logs | stop (a command, no screen)",
    }
    /// Said on quitting: the conversation shown, and the command that opens it again.
    resume_line { fr: "{title}, reprendre : {command}", en: "{title}, resume: {command}" }
    /// Under the field, when the launch options named a conversation the list does not hold.
    no_such_conversation {
        fr: "Aucune conversation n'a cet identifiant : {id}",
        en: "No conversation has this id: {id}",
    }
    nothing_to_resume { fr: "Aucune conversation à reprendre.", en: "No conversation to resume." }
    conversation_in_trash {
        fr: "Cette conversation est dans la corbeille : {id}",
        en: "This conversation is in the trash: {id}",
    }
    unknown_option { fr: "Option inconnue : {arg}", en: "Unknown option: {arg}" }
    option_needs_id { fr: "L'option {arg} attend un identifiant", en: "Option {arg} needs an id" }
    /// Smart-Compact (docs/MEMORY.md §9 bis): the conversation shown's own choice, and the
    /// setting, from the palette; the same name in both languages.
    action_smart_off_here {
        fr: "Smart-Compact : couper pour cette conversation",
        en: "Smart-Compact: turn off for this conversation",
    }
    action_smart_on_here {
        fr: "Smart-Compact : activer pour cette conversation",
        en: "Smart-Compact: turn on for this conversation",
    }
    action_smart_as_settings {
        fr: "Smart-Compact : comme dans les réglages pour cette conversation",
        en: "Smart-Compact: as in settings for this conversation",
    }
    action_smart_off_everywhere {
        fr: "Smart-Compact : couper dans les réglages",
        en: "Smart-Compact: turn off in settings",
    }
    action_smart_on_everywhere {
        fr: "Smart-Compact : activer dans les réglages",
        en: "Smart-Compact: turn on in settings",
    }
    /// Where Smart-Compact went off or on: a quiet line of the thread.
    smart_turned_off {
        fr: "Smart-Compact coupé : l'agent gère son propre contexte",
        en: "Smart-Compact off: the agent manages its own context",
    }
    smart_turned_on {
        fr: "Smart-Compact actif : a1pa résume la conversation",
        en: "Smart-Compact on: a1pa summarizes the conversation",
    }
    palette { fr: "Commandes", en: "Commands" }
    palette_placeholder {
        fr: "Une commande, une conversation, un message",
        en: "A command, a conversation, a message",
    }
    palette_actions { fr: "Actions", en: "Actions" }
    picker_placeholder { fr: "Filtrer les modèles", en: "Filter the models" }
    picker_nothing { fr: "Aucun modèle ne correspond.", en: "No model matches." }
    help_send { fr: "envoyer (en file pendant une réponse)", en: "send (queued while a reply is written)" }
    help_newline { fr: "nouvelle ligne", en: "new line" }
    help_unqueue {
        fr: "reprendre le dernier message en file",
        en: "take back the last queued message",
    }
    help_stop { fr: "arrêter la réponse", en: "stop the reply" }
    help_scroll { fr: "défiler (molette aussi)", en: "scroll (the wheel too)" }
    help_tab { fr: "conversations, ou la demande en attente", en: "conversations, or the approval waiting" }
    help_palette { fr: "commandes et recherche", en: "commands and search" }
    help_steps { fr: "conversation précédente, suivante", en: "previous, next conversation" }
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
    /// Back to the settings' mode, which follows them as they change.
    mode_as_settings { fr: "Comme dans les réglages ({mode})", en: "As in settings ({mode})" }
    /// The coding agent could not work in the conversation's mode and works in another.
    ran_in {
        fr: "L'agent travaille en mode {mode} : l'accès demandé n'est pas permis ici.",
        en: "The agent works in {mode} mode: the access asked is not allowed here.",
    }
    approval_command { fr: "Exécuter cette commande ?", en: "Run this command?" }
    approval_edit { fr: "Modifier ce fichier ?", en: "Change this file?" }
    approval_read { fr: "Lire hors du dossier ?", en: "Read outside the folder?" }
    approval_other { fr: "Autoriser cette action ?", en: "Allow this action?" }
    approval_more { fr: "+{n} en attente", en: "+{n} waiting" }
    answer_allow { fr: "Autoriser", en: "Allow" }
    answer_turn { fr: "Pour tout ce tour", en: "For this whole turn" }
    answer_deny { fr: "Refuser", en: "Deny" }
    more_lines { fr: "{n} lignes de plus", en: "{n} more lines" }
    pick_model { fr: "Choisir un modèle", en: "Pick a model" }
    pick_label { fr: "{model} sur {account}", en: "{model} on {account}" }
    model { fr: "Modèle", en: "Model" }
    usage_used { fr: "{used} %", en: "{used}%" }
    usage_resets { fr: "{used} %, réinitialisé dans {in}", en: "{used}%, resets in {in}" }
    usage_today { fr: "{cost} aujourd'hui", en: "{cost} today" }
    limited_until { fr: "Limite atteinte, de retour dans {in}", en: "Limit reached, back in {in}" }
    /// A model at its own usage limit (the account's other models still answer).
    model_back_in { fr: "De retour dans {in}", en: "Back in {in}" }
    disconnected { fr: "Déconnecté", en: "Disconnected" }
    /// An account's CLI, or an agent's command, not on this computer.
    not_installed { fr: "Non installé", en: "Not installed" }
    hint_other_account { fr: "utiliser un autre compte", en: "use another account" }
    search_conversations { fr: "Conversations", en: "Conversations" }
    search_messages { fr: "Dans les messages", en: "In messages" }
    search_nothing { fr: "Rien ne correspond.", en: "Nothing matches." }
    search_indexing {
        fr: "Les messages sont en cours d'indexation.",
        en: "Messages are being indexed.",
    }
    demo { fr: "Démo", en: "Demo" }
    could_not_start {
        fr: "a1pa n'a pas pu démarrer dans ce terminal : {why}",
        en: "a1pa could not start in this terminal: {why}",
    }
}

/// A number with the language's decimals: `1,5` in French, `1.5` in English.
fn decimal_in(l: Lang, x: f64, digits: usize) -> String {
    let text = format!("{x:.digits$}");
    match l {
        Lang::Fr => text.replace('.', ","),
        Lang::En => text,
    }
}

/// A cost in micro-dollars.
pub fn dollars(micros: u64) -> String {
    dollars_in(lang::current(), micros)
}

fn dollars_in(l: Lang, micros: u64) -> String {
    let amount = decimal_in(l, micros as f64 / 1e6, 2);
    match l {
        Lang::Fr => format!("{amount} $"),
        Lang::En => format!("${amount}"),
    }
}

/// The messages past a window around a far message, said in a line. Allocated: the line's words.
pub fn newer_below(n: u64) -> String {
    match n {
        1 => newer_one().to_string(),
        n => newer_many().replace("{n}", &n.to_string()),
    }
}

/// A wait, the way one says it: "3 min", "2 h 10", "4 j 6 h" (minutes rounded up: never
/// "0 min" for a wait under a minute).
pub fn duration(ms: i64) -> String {
    duration_in(lang::current(), ms)
}

fn duration_in(l: Lang, ms: i64) -> String {
    let min = (ms.max(0) + 59_999) / 60_000;
    let (d, h, m) = (min / 1440, min % 1440 / 60, min % 60);
    let day = match l {
        Lang::Fr => "j",
        Lang::En => "d",
    };
    match (d, h, m, l) {
        (0, 0, m, _) => format!("{m} min"),
        (0, h, 0, _) => format!("{h} h"),
        (0, h, m, Lang::Fr) => format!("{h} h {m:02}"),
        (0, h, m, Lang::En) => format!("{h} h {m:02} min"),
        (d, 0, _, _) => format!("{d} {day}"),
        (d, h, _, _) => format!("{d} {day} {h} h"),
    }
}

/// Words shown as they came (a provider's, the system's), without the separators banned from
/// the interface (AGENTS.md §4): `alpaa_engine::words::plain`.
pub fn clean(text: &str) -> String {
    alpaa_engine::words::plain(text)
}

pub use alpaa_engine::marks::switch_why;

/// A model's id as people read it (`alpaa_engine::connect::model_label`).
pub fn model_label(id: &str) -> String {
    alpaa_engine::connect::model_label(id, demo())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_read_in_each_language() {
        assert_eq!(dollars_in(Lang::Fr, 1_230_000), "1,23 $");
        assert_eq!(dollars_in(Lang::En, 1_230_000), "$1.23");
        assert_eq!(duration_in(Lang::Fr, 30_000), "1 min");
        assert_eq!(duration_in(Lang::Fr, 130 * 60_000), "2 h 10");
        assert_eq!(duration_in(Lang::En, 130 * 60_000), "2 h 10 min");
        assert_eq!(
            duration_in(Lang::Fr, 3 * 86_400_000 + 6 * 3_600_000),
            "3 j 6 h"
        );
    }

    #[test]
    fn model_names_read_well() {
        assert_eq!(model_label("claude-opus-5-5"), "Opus 5.5");
        assert_eq!(model_label("gpt-6.1-sol"), "GPT-6.1 Sol");
        assert_eq!(model_label("opus"), "Opus");
    }

    #[test]
    fn the_middle_dot_never_shows() {
        let dot = char::from(0xB7_u8);
        let words = format!("Invalid API key {dot} Please run /login");
        assert_eq!(clean(&words), "Invalid API key. Please run /login");
    }

    /// Each text exists in both languages, with the same placeholders.
    #[test]
    fn both_languages_carry_the_same_placeholders() {
        let holes = |s: &str| {
            let mut v: Vec<String> = s
                .split('{')
                .skip(1)
                .filter_map(|p| p.split_once('}').map(|(h, _)| h.to_string()))
                .collect();
            v.sort();
            v
        };
        for (name, fr, en) in ALL
            .iter()
            .chain(lists::ALL)
            .chain(models::ALL)
            .chain(instance::ALL)
            .chain(settings::ALL)
        {
            assert!(!fr.trim().is_empty() && !en.trim().is_empty(), "{name}");
            assert_eq!(holes(fr), holes(en), "{name}: placeholders differ");
        }
    }
}
