//! Every text the user reads in the window, in French and in English (AGENTS.md §9). The
//! language follows the system unless the user picks one (`alpaa_engine::lang`).

alpaa_engine::texts! {
    app { fr: "a1pa", en: "a1pa" }
    new_conversation { fr: "Nouvelle conversation", en: "New conversation" }
    untitled { fr: "Nouvelle conversation", en: "New conversation" }
    search { fr: "Rechercher", en: "Search" }
    trash { fr: "Corbeille", en: "Trash" }
    /// The palette's entry that opens the user's own keys.
    edit_keys { fr: "Modifier les raccourcis clavier", en: "Edit the keyboard shortcuts" }
    /// The user's keys file: the lines left out when it changed, said once, calmly.
    keys_left_out_one {
        fr: "keys.toml : la ligne {line} n'est pas prise en compte ({why})",
        en: "keys.toml: line {line} is left out ({why})",
    }
    keys_left_out {
        fr: "keys.toml : les lignes {lines} ne sont pas prises en compte",
        en: "keys.toml: lines {lines} are left out",
    }
    /// After the first lines left out, how many more (the line stays short).
    keys_and_more { fr: "{lines} et {n} autres", en: "{lines} and {n} more" }
    /// Why a line of the keys file is left out.
    keys_why_shape { fr: "pas une action et ses touches", en: "not an action and its keys" }
    keys_why_key { fr: "touche inconnue : {key}", en: "unknown key: {key}" }
    keys_why_action { fr: "action inconnue : {action}", en: "unknown action: {action}" }
    keys_unread {
        fr: "keys.toml n'est pas pris en compte : ce n'est pas du texte UTF-8",
        en: "keys.toml is left out: it is not UTF-8 text",
    }
    /// Opens the user's keys file, from the line that says some of its lines are left out.
    keys_open { fr: "Ouvrir", en: "Open" }
    /// The head of the keys file, written the first time it is opened (each line a comment).
    keys_file_header {
        fr: "# Les raccourcis clavier d'a1pa, pour la fenêtre : chaque ligne, une action et toutes ses\n\
             # touches. Enlève le # devant une ligne et change ses touches : elles remplacent toutes\n\
             # celles qu'a1pa donne à cette action, et [] la laisse sans touche :\n\
             #   NewConversation = [\"ctrl-shift-y\"]\n\
             #   TrashConversation = []\n\
             # Les touches : ctrl, alt, shift, cmd (Cmd sous macOS, Windows ailleurs) et secondary\n\
             # (Cmd sous macOS, Ctrl ailleurs), puis une lettre, un chiffre, f1 à f35, enter, escape,\n\
             # tab, space, backspace, delete, up, down, left, right, home, end, pageup, pagedown ;\n\
             # ctrl-shift-y comme ctrl+shift+y. Deux touches l'une après l'autre s'écrivent séparées\n\
             # par une espace (\"alt-g alt-p\"). Enregistré, le fichier s'applique dès que tu reviens\n\
             # dans a1pa ; une ligne qui ne se lit pas est laissée de côté, et a1pa te dit laquelle.\n",
        en: "# a1pa's keyboard shortcuts, for the window: each line an action and all its keys.\n\
             # Remove the # before a line and change its keys: they replace all the keys a1pa gives\n\
             # that action, and [] leaves it without any:\n\
             #   NewConversation = [\"ctrl-shift-y\"]\n\
             #   TrashConversation = []\n\
             # The keys: ctrl, alt, shift, cmd (Cmd on macOS, Windows elsewhere) and secondary (Cmd\n\
             # on macOS, Ctrl elsewhere), then a letter, a digit, f1 to f35, enter, escape, tab,\n\
             # space, backspace, delete, up, down, left, right, home, end, pageup, pagedown;\n\
             # ctrl-shift-y as ctrl+shift+y. Two keystrokes one after the other are written with a\n\
             # space between them (\"alt-g alt-p\"). Saved, the file applies as soon as you come\n\
             # back to a1pa; a line that does not read is left out, and a1pa tells you which.\n",
    }
    stash_put_bare { fr: "Brouillon mis de côté", en: "Draft put aside" }
    stash_empty_bare { fr: "Aucun brouillon mis de côté", en: "No draft put aside" }
    trash_empty {
        fr: "La corbeille est vide : ce que tu supprimes y attend 30 jours, prêt à revenir.",
        en: "The trash is empty: what you delete waits here for 30 days, ready to come back.",
    }
    trash_keeps {
        fr: "Ce qui est ici depuis 30 jours est supprimé pour de bon.",
        en: "What has been here for 30 days is deleted for good.",
    }
    /// The trash page's action and the palette's; the notice once it is done, with Undo.
    empty_trash { fr: "Vider la corbeille", en: "Empty trash" }
    trash_emptied_one {
        fr: "1 conversation va être supprimée pour de bon",
        en: "1 conversation is about to be deleted for good",
    }
    trash_emptied_many {
        fr: "{n} conversations vont être supprimées pour de bon",
        en: "{n} conversations are about to be deleted for good",
    }
    trash_emptied_notices { fr: "Corbeille vidée {n} fois", en: "Trash emptied {n} times" }
    /// The palette's action: every settled conversation to the trash, with Undo.
    trash_settled_action {
        fr: "Mettre les rangées à la corbeille",
        en: "Move settled conversations to the trash",
    }
    settled_trashed_one {
        fr: "1 conversation rangée mise à la corbeille",
        en: "1 settled conversation moved to the trash",
    }
    settled_trashed_many {
        fr: "{n} conversations rangées mises à la corbeille",
        en: "{n} settled conversations moved to the trash",
    }
    restore { fr: "Restaurer", en: "Restore" }
    minimize { fr: "Réduire", en: "Minimize" }
    maximize { fr: "Agrandir", en: "Maximize" }
    close_window { fr: "Fermer la fenêtre", en: "Close window" }
    undo { fr: "Annuler", en: "Undo" }
    rename_conversation { fr: "Renommer la conversation", en: "Rename conversation" }
    trash_conversation { fr: "Supprimer la conversation", en: "Delete conversation" }
    copy_last_reply { fr: "Copier la dernière réponse", en: "Copy last reply" }
    copy_diagnostic { fr: "Copier le diagnostic", en: "Copy diagnostics" }
    cleanup_report { fr: "Rapport de nettoyage du disque", en: "Disk cleanup report" }
    cleanup_nothing {
        fr: "Nettoyage : rien à faire depuis le démarrage",
        en: "Cleanup: nothing to do since the start",
    }
    cleanup_done_one {
        fr: "Nettoyage : 1 segment recompressé, {freed} libérés",
        en: "Cleanup: 1 segment recompressed, {freed} freed",
    }
    cleanup_done {
        fr: "Nettoyage : {n} segments recompressés, {freed} libérés",
        en: "Cleanup: {n} segments recompressed, {freed} freed",
    }
    cleanup_failed {
        fr: ", {k} laissés tels quels ({why})",
        en: ", {k} left as they were ({why})",
    }
    cleanup_later { fr: ", {later} de plus à la prochaine ouverture", en: ", {later} more at the next opening" }
    cleanup_kept {
        fr: " ; gardé : {sealed} compressés, {raw} en écriture",
        en: "; kept: {sealed} compressed, {raw} being written",
    }
    cleanup_index { fr: " ; index de recherche : {size}", en: "; search index: {size}" }
    cleanup_index_freed { fr: " ({freed} rendus)", en: " ({freed} given back)" }
    diagnostic_copied {
        fr: "Diagnostic copié, sans clé ni jeton",
        en: "Diagnostics copied, no key or token in it",
    }
    next_conversation { fr: "Conversation suivante", en: "Next conversation" }
    previous_conversation { fr: "Conversation précédente", en: "Previous conversation" }
    git_pull_action { fr: "Git : Pull", en: "Git: Pull" }
    git_push_action { fr: "Git : Push", en: "Git: Push" }
    copy { fr: "Copier", en: "Copy" }
    copied { fr: "Copié", en: "Copied" }
    copy_code { fr: "Copier le code", en: "Copy code" }
    key_ctrl { fr: "Ctrl", en: "Ctrl" }
    key_alt { fr: "Alt", en: "Alt" }
    key_shift { fr: "Maj", en: "Shift" }
    key_enter { fr: "Entrée", en: "Enter" }
    key_backspace { fr: "Retour arrière", en: "Backspace" }
    key_delete { fr: "Suppr", en: "Del" }
    key_escape { fr: "Échap", en: "Esc" }
    key_tab { fr: "Tab", en: "Tab" }
    key_space { fr: "Espace", en: "Space" }
    key_page_up { fr: "Pg préc", en: "PgUp" }
    key_page_down { fr: "Pg suiv", en: "PgDn" }
    key_home { fr: "Début", en: "Home" }
    key_end { fr: "Fin", en: "End" }
    key_insert { fr: "Inser", en: "Ins" }
    key_menu { fr: "Menu", en: "Menu" }
    edit { fr: "Modifier", en: "Edit" }
    regenerate { fr: "Relancer", en: "Regenerate" }
    send { fr: "Envoyer", en: "Send" }
    stop { fr: "Arrêter", en: "Stop" }
    close { fr: "Fermer", en: "Close" }
    remove { fr: "Retirer", en: "Remove" }
    toggle_sidebar { fr: "Afficher ou masquer la barre latérale", en: "Show or hide the sidebar" }
    model { fr: "Modèle", en: "Model" }
    /// A theme made from two colors of one's own: its two fields.
    theme_background { fr: "Fond", en: "Background" }
    theme_accent { fr: "Actions", en: "Actions" }
    theme_moved {
        fr: "Fond ajusté en {color} pour que chaque texte se lise.",
        en: "Background moved to {color} so that every text reads.",
    }
    previous_branch { fr: "Version précédente", en: "Previous version" }
    next_branch { fr: "Version suivante", en: "Next version" }
    branches { fr: "Branches", en: "Branches" }
    show_branches { fr: "Afficher les branches de la conversation", en: "Show conversation branches" }
    filter_branches { fr: "Filtrer les branches", en: "Filter branches" }
    branch_original { fr: "Originale", en: "Original" }
    branch_number { fr: "Branche {n}", en: "Branch {n}" }
    branch_shown { fr: "Affichée", en: "Current" }
    branch_waiting { fr: "En attente", en: "Waiting" }
    branch_unavailable { fr: "Indisponible", en: "Unavailable" }
    trash_branch { fr: "Mettre la branche à la corbeille", en: "Move branch to trash" }
    branch_trashed { fr: "Branche mise à la corbeille", en: "Branch moved to trash" }
    copy_message { fr: "Copier le message", en: "Copy message" }
    version { fr: "{k}/{n}", en: "{k}/{n}" }
    composer_placeholder { fr: "Écrire un message…", en: "Write a message…" }
    /// A long paste, folded in the composer (`composer::folds`): its number, its size.
    pasted_lines { fr: "Texte collé, {lines} lignes", en: "Pasted text, {lines} lines" }
    pasted_chars { fr: "Texte collé, {chars} caractères", en: "Pasted text, {chars} characters" }
    editing {
        fr: "Modification : l'envoi crée une branche. Échap pour annuler.",
        en: "Editing: sending makes a branch. Escape to cancel.",
    }
    jump_to_bottom { fr: "Aller en bas", en: "Jump to bottom" }
    /// The user's requests, from the thread's top line and the keys (`thread::request`).
    request_up { fr: "Remonter à ma demande", en: "Up to my request" }
    request_down { fr: "Descendre à ma demande suivante", en: "Down to my next request" }
    /// A request of images or files alone, on the line at the top.
    request_untitled { fr: "Ma demande", en: "My request" }
    undo_last { fr: "Annuler la dernière action", en: "Undo the last action" }
    edit_last_message { fr: "Modifier le dernier message", en: "Edit the last message" }
    regenerate_last { fr: "Relancer la dernière réponse", en: "Regenerate the last reply" }
    queue_edit_first { fr: "Modifier le message en file", en: "Edit the queued message" }
    queue_send_first { fr: "Envoyer maintenant le message en file", en: "Send the queued message now" }
    switch_account { fr: "Changer de compte", en: "Switch account" }
    empty_title { fr: "De quoi veux-tu parler ?", en: "What do you want to talk about?" }
    empty_body {
        fr: "Cette conversation ne finit jamais : elle se souvient de tout.",
        en: "This conversation never ends: it remembers everything.",
    }
    no_connector_title { fr: "Connecte un modèle pour commencer", en: "Connect a model to start" }
    no_connector_body {
        fr: "Un compte ChatGPT ou Claude, ou une clé d'API : c'est toi qui choisis.",
        en: "A ChatGPT or Claude account, or an API key: your choice.",
    }
    add_connector { fr: "Ajouter un connecteur", en: "Add a connector" }
    no_conversations { fr: "Aucune conversation pour l'instant.", en: "No conversations yet." }
    today_group { fr: "Aujourd'hui", en: "Today" }
    yesterday_group { fr: "Hier", en: "Yesterday" }
    week_group { fr: "7 derniers jours", en: "Previous 7 days" }
    month_group { fr: "30 derniers jours", en: "Previous 30 days" }
    older_group { fr: "Plus ancien", en: "Older" }
    /// The main button while a turn runs and something is written.
    queue { fr: "Mettre en file", en: "Queue" }
    /// The main button while a card waits on the user: the message declines it and goes to the
    /// same call (docs/CONNECTORS.md §6.3).
    answer_by_message { fr: "Répondre par ce message", en: "Answer with this message" }
    /// The main button while a message is being edited: sending it makes a branch at once.
    send_edit { fr: "Envoyer sur une nouvelle branche", en: "Send on a new branch" }
    queue_edit { fr: "Modifier", en: "Edit" }
    queue_cancel { fr: "Annuler l'envoi et reprendre le message", en: "Cancel sending and restore message" }
    side_tree_open { fr: "Afficher les sous-agents", en: "Show subagents" }
    side_tree_close { fr: "Replier les sous-agents", en: "Collapse subagents" }
    side_tree_toggle { fr: "Replier ou déplier les sous-agents dans la liste", en: "Collapse or expand subagents in the sidebar" }
    failure_credit {
        fr: "Plus de crédit sur ce connecteur : recharge-le chez le fournisseur, ou choisis un autre modèle.",
        en: "No credit left on this connector: top it up with the provider, or pick another model.",
    }
    connector_removed { fr: "Connecteur retiré", en: "Connector removed" }
    queue_send_now { fr: "Envoyer maintenant", en: "Send now" }
    thinking { fr: "Réflexion", en: "Thinking" }
    retrying {
        fr: "Le service ne répond pas, nouvel essai automatique…",
        en: "The service is not answering, trying again on its own…",
    }
    switched { fr: "Passé de {from} à {to} : {why}", en: "Moved from {from} to {to}: {why}" }
    pick_changed { fr: "Passé de {from} à {to}", en: "Moved from {from} to {to}" }
    stashed_title { fr: "Brouillons mis de côté", en: "Drafts put aside" }
    stashed_hint { fr: "Brouillons mis de côté : {key}", en: "Drafts put aside: {key}" }
    stash_put {
        fr: "Brouillon mis de côté : {key} dans un champ vide le reprend",
        en: "Draft put aside: {key} in an empty field takes it back",
    }
    stash_put_for_command {
        fr: "Brouillon mis de côté : une fois le champ vidé, {key} le reprend",
        en: "Draft put aside: once the field is empty again, {key} takes it back",
    }
    stash_empty {
        fr: "Aucun brouillon mis de côté : {key} met de côté ce que tu écris",
        en: "No draft put aside: {key} puts aside what you are writing",
    }
    stash_dropped { fr: "Brouillon mis de côté supprimé", en: "Draft put aside deleted" }
    stash_dropped_many { fr: "{n} brouillons mis de côté supprimés", en: "{n} drafts put aside deleted" }
    edit_left { fr: "Modification abandonnée", en: "Edit discarded" }
    branch_not_made {
        fr: "La branche n'a pas pu être créée : ta modification est revenue",
        en: "The branch could not be made: your edit is back",
    }
    branch_not_made_again {
        fr: "La branche n'a pas pu être créée : la réponse n'a pas été redemandée",
        en: "The branch could not be made: the answer was not asked again",
    }
    edit_left_many { fr: "{n} modifications abandonnées", en: "{n} edits discarded" }
    stash_drop { fr: "Supprimer", en: "Delete" }
    take_back_draft { fr: "Reprendre un brouillon mis de côté", en: "Take back a draft put aside" }
    pin_conversation { fr: "Épingler la conversation", en: "Pin conversation" }
    pin { fr: "Épingler", en: "Pin" }
    unpin { fr: "Désépingler", en: "Unpin" }
    rename { fr: "Renommer", en: "Rename" }
    delete { fr: "Supprimer", en: "Delete" }
    unpin_conversation { fr: "Désépingler la conversation", en: "Unpin conversation" }
    unpinned { fr: "Conversation désépinglée", en: "Conversation unpinned" }
    unpinned_many { fr: "{n} conversations désépinglées", en: "{n} conversations unpinned" }
    navigate_back { fr: "Conversation précédente vue", en: "Previous conversation seen" }
    navigate_forward { fr: "Conversation suivante vue", en: "Next conversation seen" }
    stash_draft { fr: "Mettre le brouillon de côté", en: "Put the draft aside" }
    ago { fr: "il y a {d}", en: "{d} ago" }
    just_now { fr: "à l'instant", en: "just now" }
    find_placeholder { fr: "Chercher dans la conversation", en: "Find in the conversation" }
    find_count { fr: "{k} sur {n}", en: "{k} of {n}" }
    find_none { fr: "Aucun message", en: "No message" }
    find_older { fr: "Message précédent", en: "Previous message" }
    find_newer { fr: "Message suivant", en: "Next message" }
    find_close { fr: "Fermer la recherche", en: "Close find" }
    find_in_thread { fr: "Chercher dans la conversation", en: "Find in the conversation" }
    failure_auth {
        fr: "Ce compte n'est plus connecté.",
        en: "This account is no longer signed in.",
    }
    failure_limit {
        fr: "Ce compte a atteint sa limite d'usage.",
        en: "This account reached its usage limit.",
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
    failure_no_connector {
        fr: "Aucun connecteur ne peut répondre.",
        en: "No connector can answer.",
    }
    /// A conversation another a1pa process holds: a window or a terminal of another version, one
    /// letting the data go. What is sent meanwhile waits here, and goes once it opens here.
    elsewhere {
        fr: "Ouverte dans un autre a1pa : elle s'affiche ici dès qu'elle se libère. Tes messages attendent et partiront tout seuls.",
        en: "Open in another a1pa: it shows here as soon as it is free. Your messages wait and will go on their own.",
    }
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
    /// While a turn waits at a usage limit: true whether messages wait in the queue or not
    /// (the answer to the last message waits too), so it never speaks of a queue not shown.
    limit_wait {
        fr: "Limite d'usage atteinte : la conversation reprend toute seule dans {in}.",
        en: "Usage limit reached: the conversation picks up on its own in {in}.",
    }
    limit_wait_soon {
        fr: "Limite d'usage atteinte : la conversation reprend toute seule dès que possible.",
        en: "Usage limit reached: the conversation picks up on its own as soon as possible.",
    }
    limited_until { fr: "Limite atteinte, de retour dans {in}", en: "Limit reached, back in {in}" }
    /// A model at its own usage limit (its account's other models still answer): its wait.
    model_limit_wait {
        fr: "Limite d'usage de {model} : reprise toute seule dans {in}.",
        en: "{model} reached its usage limit: back on its own in {in}.",
    }
    failure_model_limit {
        fr: "Ce modèle a atteint sa limite d'usage : un autre modèle peut répondre tout de suite.",
        en: "This model reached its usage limit: another model can answer right away.",
    }
    /// A usage limit that stopped the conversation is over (its reset, an answer since).
    failure_limit_over {
        fr: "La limite d'usage est levée : le message peut repartir.",
        en: "The usage limit has lifted: the message can go again.",
    }
    /// On a model's row of the picker, when that model (not its account) is at its limit.
    model_back_in { fr: "De retour dans {in}", en: "Back in {in}" }
    reconnect { fr: "Se reconnecter", en: "Sign in again" }
    use_other_account { fr: "Utiliser un autre compte", en: "Use another account" }
    pick_model { fr: "Choisir un modèle", en: "Pick a model" }
    pick_label { fr: "{model} sur {account}", en: "{model} on {account}" }
    usage_used { fr: "{used} %", en: "{used}%" }
    usage_today { fr: "{cost} aujourd'hui", en: "{cost} today" }
    deleted { fr: "Conversation supprimée", en: "Conversation deleted" }
    deleted_many { fr: "{n} conversations supprimées", en: "{n} conversations deleted" }
    connectors_removed_many { fr: "{n} connecteurs retirés", en: "{n} connectors removed" }
    folders_removed_many { fr: "{n} dossiers retirés", en: "{n} folders removed" }
    git_actions_many { fr: "{n} actions git", en: "{n} git actions" }
    palette_placeholder {
        fr: "Rechercher une action, une conversation ou un message",
        en: "Search for an action, a conversation or a message",
    }
    palette_nothing { fr: "Rien ne correspond.", en: "Nothing matches." }
    palette_messages { fr: "Dans les messages", en: "In messages" }
    /// The palette opened empty: the actions the moment makes likely, then all the rest.
    palette_suggested { fr: "Suggestions", en: "Suggested" }
    palette_everything { fr: "Tout", en: "Everything" }
    /// The palette's entry that opens the settings on one of them.
    palette_setting_open { fr: "Réglages : {what}", en: "Settings: {what}" }
    palette_indexing {
        fr: "Les messages sont en cours d'indexation.",
        en: "Messages are being indexed.",
    }
    connectors { fr: "Connecteurs", en: "Connectors" }
    disconnected { fr: "Déconnecté", en: "Disconnected" }
    /// An account's CLI, or an agent's command, not on this computer.
    not_installed { fr: "Non installé", en: "Not installed" }
    today { fr: "aujourd'hui", en: "today" }
    resets_in { fr: "réinitialisé dans", en: "resets in" }
    key_placeholder { fr: "Colle ta clé d'API", en: "Paste your API key" }
    add { fr: "Ajouter", en: "Add" }
    account_claude { fr: "Compte Claude", en: "Claude account" }
    account_chatgpt { fr: "Compte ChatGPT", en: "ChatGPT account" }
    account_google { fr: "Compte Google", en: "Google account" }
    api_anthropic { fr: "API Anthropic", en: "Anthropic API" }
    api_openai { fr: "API OpenAI", en: "OpenAI API" }
    demo { fr: "Démo", en: "Demo" }
    instructions { fr: "Instructions", en: "Instructions" }
    instructions_placeholder {
        fr: "Qui tu es, comment tu travailles, ce que l'agent doit savoir…",
        en: "Who you are, how you work, what the agent should know…",
    }
    auto_switch_body {
        fr: "Quand un compte approche de sa limite, la conversation passe sur un autre, sans rien perdre.",
        en: "When an account nears its limit, the conversation moves to another one, losing nothing.",
    }
    on { fr: "Activée", en: "On" }
    off { fr: "Désactivée", en: "Off" }
    git { fr: "Git", en: "Git" }
    git_no_folder {
        fr: "Lie cette conversation à un dossier pour voir son dépôt git.",
        en: "Tie this conversation to a folder to see its git repository.",
    }
    git_choose_folder { fr: "Choisir un dossier", en: "Choose a folder" }
    git_change_folder { fr: "Choisir un autre dossier", en: "Choose another folder" }
    git_folders { fr: "Dossiers de la conversation", en: "Conversation's folders" }
    git_add_folder { fr: "Ajouter un dossier", en: "Add a folder" }
    git_remove_folder { fr: "Retirer ce dossier", en: "Remove this folder" }
    git_folder_removed {
        fr: "« {name} » n'est plus lié à la conversation.",
        en: "“{name}” is no longer tied to the conversation.",
    }
    /// The folder chip's choice took another folder's place, offered back.
    folder_replaced {
        fr: "La conversation travaille dans « {new} » au lieu de « {name} ».",
        en: "The conversation works in “{new}” instead of “{name}”.",
    }
    /// A folder's state in a word, beside its name in the folders menu.
    git_missing_short { fr: "introuvable", en: "missing" }
    git_not_repo_short { fr: "pas de dépôt", en: "no repository" }
    git_error_short { fr: "illisible", en: "unreadable" }
    git_missing { fr: "Ce dossier n'existe plus.", en: "This folder no longer exists." }
    git_not_installed {
        fr: "git n'est pas installé sur cet ordinateur.",
        en: "git is not installed on this computer.",
    }
    git_not_repo {
        fr: "Ce dossier n'est pas un dépôt git.",
        en: "This folder is not a git repository.",
    }
    git_init { fr: "Initialiser un dépôt", en: "Initialize a repository" }
    git_refresh { fr: "Actualiser", en: "Refresh" }
    git_pull { fr: "Pull", en: "Pull" }
    git_push { fr: "Push", en: "Push" }
    git_commit { fr: "Commit", en: "Commit" }
    git_commit_push { fr: "Commit et push", en: "Commit and push" }
    git_publish { fr: "Publier", en: "Publish" }
    git_more { fr: "Autres actions", en: "More actions" }
    git_switching { fr: "Changement de branche", en: "Switching branch" }
    git_commit_hint {
        fr: "Enregistre les modifications dans un commit",
        en: "Records the changes in a commit",
    }
    git_commit_push_hint {
        fr: "Fait le commit, puis l'envoie sur le remote",
        en: "Commits, then sends it to the remote",
    }
    git_push_hint { fr: "Envoie les commits sur le remote", en: "Sends the commits to the remote" }
    git_publish_hint {
        fr: "Crée la branche sur le remote et la suit",
        en: "Creates the branch on the remote and tracks it",
    }
    git_pull_hint { fr: "Récupère les commits du remote", en: "Gets the remote's commits" }
    /// A working copy's branch merged into its repository's branch (`alpaa_engine::copies`).
    git_integrate { fr: "Intégrer", en: "Integrate" }
    git_integrate_into { fr: "Intégrer dans {branch}", en: "Integrate into {branch}" }
    git_integrate_hint {
        fr: "Fusionne cette copie dans la branche du dépôt",
        en: "Merges this copy into the repository's branch",
    }
    git_other_branch {
        fr: "Le dépôt est sur {branch} : rien n'est intégré.",
        en: "The repository is on {branch}: nothing was integrated.",
    }
    open_in {
        fr: "Ouvrir dans {name}",
        en: "Open in {name}",
    }
    /// An editor that did not start (`alpaa_engine::editors`), under the composer: the system's
    /// words after it, when it said any.
    editor_did_not_start {
        fr: "{name} n'a pas démarré : {why}",
        en: "{name} did not start: {why}",
    }
    editor_did_not_start_plain {
        fr: "{name} n'a pas démarré.",
        en: "{name} did not start.",
    }
    git_not_a_copy {
        fr: "Ce dossier n'est pas une copie sur une branche : rien n'est intégré.",
        en: "This folder is no copy on a branch: nothing was integrated.",
    }
    git_main_changed {
        fr: "Le dépôt a des modifications : valide-les ou mets-les de côté, puis intègre.",
        en: "The repository has changes: commit or stash them, then integrate.",
    }
    /// Integrate, or an unusual commit taken back or put back, during a merge, a rebase…
    git_mid_operation {
        fr: "Une opération git est en cours dans le dépôt : termine-la, puis recommence.",
        en: "A git operation is under way in the repository: finish it, then try again.",
    }
    /// The remote out of reach, then git's words.
    git_offline {
        fr: "Le distant est injoignable :\n{why}",
        en: "The remote is out of reach:\n{why}",
    }
    /// What unfolds and folds the detail of how the last sync ended.
    git_synced_more { fr: "Voir le détail", en: "Show the detail" }
    git_synced_less { fr: "Replier le détail", en: "Fold the detail" }
    /// A hook of the user's said no (its name), then what git and it wrote.
    git_hook {
        fr: "Le crochet {hook} a refusé :\n{why}",
        en: "The {hook} hook said no:\n{why}",
    }
    git_not_integrated {
        fr: "Rien n'est intégré, des conflits dans : {files}",
        en: "Nothing was integrated, conflicts in: {files}",
    }
    git_busy { fr: "{op}…", en: "{op}…" }
    git_changes { fr: "Modifications", en: "Changes" }
    git_clean {
        fr: "Rien à committer : tout est enregistré.",
        en: "Nothing to commit: everything is saved.",
    }
    git_branch_filter {
        fr: "Changer de branche ou en créer une",
        en: "Switch branch or create one",
    }
    git_create_branch { fr: "Créer la branche « {name} »", en: "Create branch “{name}”" }
    /// The notice after a branch was created: its undo goes back where HEAD was.
    git_branch_created { fr: "Branche « {name} » créée", en: "Branch “{name}” created" }
    git_no_branch_match {
        fr: "Tape un nom pour créer une branche.",
        en: "Type a name to create a branch.",
    }
    git_detached { fr: "HEAD détachée", en: "Detached HEAD" }
    git_up_to_date { fr: "À jour", en: "Up to date" }
    git_nothing_pending { fr: "rien en attente", en: "nothing pending" }
    git_no_remote {
        fr: "Ce dépôt n'a pas de remote : ajoute-en un pour pousser et récupérer.",
        en: "This repository has no remote: add one to push and pull.",
    }
    git_no_upstream {
        fr: "Cette branche n'existe pas encore sur le remote : Publier la crée.",
        en: "This branch is not on the remote yet: Publish creates it.",
    }
    git_not_pushed {
        fr: "Commit fait, mais le push n'est pas passé : {why}",
        en: "Committed, but the push did not go through: {why}",
    }
    /// A sync's integration left under way rather than lose what was written since; then
    /// git's words when it refused to give it up.
    git_stays {
        fr: "L'intégration reste en cours, pour ne rien perdre.",
        en: "The integration stays under way, so nothing is lost.",
    }
    git_stays_words {
        fr: "L'intégration reste en cours, git refuse de l'abandonner :\n{why}",
        en: "The integration stays under way, git refuses to give it up:\n{why}",
    }
    git_stopped { fr: "Arrêté.", en: "Stopped." }
    /// Why the commit a sync's Undo made was not pushed yet.
    git_next_sync {
        fr: "il partira avec la prochaine synchronisation",
        en: "it goes with the next sync",
    }
    git_conflicts {
        fr: "{n} en conflit : « Résoudre les conflits » les règle, puis l'opération continue.",
        en: "{n} in conflict: Resolve conflicts settles them, then the operation goes on.",
    }
    git_conflicts_error {
        fr: "Des fichiers sont encore en conflit : règle-les avant de committer.",
        en: "Some files are still in conflict: resolve them before committing.",
    }
    git_merging { fr: "Merge en cours", en: "Merge in progress" }
    git_rebasing { fr: "Rebase en cours", en: "Rebase in progress" }
    git_cherry_picking { fr: "Cherry-pick en cours", en: "Cherry-pick in progress" }
    git_reverting { fr: "Revert en cours", en: "Revert in progress" }
    git_abort { fr: "Abandonner", en: "Abort" }
    /// The title bar's chip: the branch and what is left to do ([`git_summary`]).
    git_chip { fr: "{branch} : {summary}", en: "{branch}: {summary}" }
    /// One line per folder when the conversation has several.
    git_chip_line { fr: "{folder}, {branch} : {summary}", en: "{folder}, {branch}: {summary}" }
    git_chip_no_repo { fr: "{folder} : pas de dépôt git", en: "{folder}: no git repository" }
    /// A commit message written for the user from the files it carries (a commit log's language).
    git_default_message { fr: "Update {files}", en: "Update {files}" }
    git_default_message_more {
        fr: "Update {files} and {n} more",
        en: "Update {files} and {n} more",
    }
    git_timeout {
        fr: "git n'a pas répondu à temps : nouvel essai possible.",
        en: "git did not answer in time: you can try again.",
    }
    dismiss { fr: "Masquer", en: "Hide" }
    /// A setting in the palette: "Theme: Dark".
    palette_setting { fr: "{what} : {value}", en: "{what}: {value}" }
    /// Conversations from other apps: the palette's action and the settings' section.
    import_title { fr: "Importer des conversations", en: "Import conversations" }
    import_claude_code { fr: "Claude Code", en: "Claude Code" }
    import_codex { fr: "Codex", en: "Codex" }
    import_antigravity { fr: "Antigravity", en: "Antigravity" }
    /// The JSONL memory format (`~/.unii`).
    import_jsonl { fr: "Mémoire JSONL", en: "JSONL memory" }
    import_export { fr: "Export ChatGPT ou Claude", en: "ChatGPT or Claude export" }
    import_export_body {
        fr: "Le .zip reçu par e-mail, ou son conversations.json.",
        en: "The .zip they email you, or its conversations.json.",
    }
    import_choose { fr: "Choisir un export…", en: "Choose an export…" }
    import_action { fr: "Importer", en: "Import" }
    import_up_to_date { fr: "À jour", en: "Up to date" }
    import_waiting { fr: "En attente", en: "Waiting" }
    import_none_found {
        fr: "Aucune conversation Claude Code, Codex, Antigravity ou JSONL sur cet ordinateur : un export s'importe ci-dessous.",
        en: "No Claude Code, Codex, Antigravity or JSONL conversations on this computer: an export imports below.",
    }
    import_found_one { fr: "1 conversation", en: "1 conversation" }
    import_found_many { fr: "{n} conversations", en: "{n} conversations" }
    import_all_done { fr: "toutes importées", en: "all imported" }
    import_pending { fr: "{n} à importer", en: "{n} to import" }
    /// Antigravity's older conversations, which it keeps encrypted: no import reads them.
    import_locked_one { fr: "1 ancienne chiffrée, illisible", en: "1 older one encrypted, unreadable" }
    import_locked_many { fr: "{n} anciennes chiffrées, illisibles", en: "{n} older ones encrypted, unreadable" }
    /// The same, when they are all the source holds.
    import_locked_only_one { fr: "1 ancienne conversation, chiffrée : illisible", en: "1 older conversation, encrypted: unreadable" }
    import_locked_only_many { fr: "{n} anciennes conversations, chiffrées : illisibles", en: "{n} older conversations, encrypted: unreadable" }
    import_messages_one { fr: "1 message", en: "1 message" }
    import_messages_many { fr: "{n} messages", en: "{n} messages" }
    /// Progress, in place of the source's counts.
    import_progress { fr: "Import : {done} sur {total}, {messages}", en: "Importing: {done} of {total}, {messages}" }
    import_progress_open { fr: "Import : {done}, {messages}", en: "Importing: {done}, {messages}" }
    import_made_one { fr: "1 conversation importée", en: "1 conversation imported" }
    import_made_many { fr: "{n} conversations importées", en: "{n} conversations imported" }
    import_updated_one { fr: "1 mise à jour", en: "1 updated" }
    import_updated_many { fr: "{n} mises à jour", en: "{n} updated" }
    import_nothing_new {
        fr: "Rien de nouveau : tout est déjà importé.",
        en: "Nothing new: everything is already imported.",
    }
    import_stopped {
        fr: "Arrêté : ce qui est importé reste, la suite vient au prochain import.",
        en: "Stopped: what was imported stays, the rest comes with the next import.",
    }
    import_not_export {
        fr: "Ce fichier n'est pas un export ChatGPT ou Claude.",
        en: "This file is not a ChatGPT or Claude export.",
    }
    import_unreadable { fr: "Lecture impossible : {why}", en: "Could not read it: {why}" }
    import_disk {
        fr: "Le disque a refusé une écriture : {why}. Ce qui est écrit reste, le prochain import reprend.",
        en: "The disk refused a write: {why}. What was written stays; the next import goes on.",
    }
    import_undo { fr: "Annuler l'import", en: "Undo import" }
    import_trashed_one {
        fr: "1 conversation importée mise à la corbeille",
        en: "1 imported conversation moved to the trash",
    }
    import_trashed_many {
        fr: "{n} conversations importées mises à la corbeille",
        en: "{n} imported conversations moved to the trash",
    }
    progress_title { fr: "Avancement", en: "Progress" }
    progress_latest { fr: "Les 3 dernières captures", en: "Latest 3 screenshots" }
    progress_all { fr: "Toutes les captures", en: "All screenshots" }
    progress_refresh { fr: "Actualiser les captures", en: "Refresh screenshots" }
    progress_new { fr: "Voir les nouvelles captures", en: "Show new screenshots" }
    progress_partial { fr: "Les 200 captures les plus récentes trouvées. Le parcours de ce grand dossier reste partiel.", en: "The latest 200 screenshots found. This large folder was only partly scanned." }
    progress_scan_error { fr: "Certains dossiers ne sont pas lisibles. Actualiser pour réessayer.", en: "Some folders could not be read. Refresh to retry." }
    progress_empty { fr: "Les captures du projet apparaîtront ici. Enregistre-les dans .a1pa/screenshots/ ou un sous-dossier.", en: "Project screenshots appear here. Save them in .a1pa/screenshots/ or a subfolder." }
    progress_loading { fr: "Chargement des captures…", en: "Loading screenshots…" }
    progress_unavailable { fr: "Cette capture ne peut pas être ouverte.", en: "This screenshot cannot be opened." }
    progress_previous { fr: "Capture précédente", en: "Previous screenshot" }
    progress_next { fr: "Capture suivante", en: "Next screenshot" }
    timeline_position { fr: "Position {n} sur {total}", en: "Position {n} of {total}" }
    timeline_help { fr: "Parcourir la conversation. Flèches pour choisir, Entrée pour ouvrir. Ctrl+G pour rechercher un message.", en: "Browse the conversation. Arrow keys to choose, Enter to open. Ctrl+G to find a message." }
    timeline_unavailable { fr: "Aperçu indisponible. Cliquer pour ouvrir ce passage.", en: "Preview unavailable. Click to open this passage." }
    timeline_loading { fr: "Chargement de l’aperçu…", en: "Loading preview…" }
    browser_wider { fr: "Élargir le navigateur", en: "Widen browser" }
    list_wider { fr: "Élargir la liste des conversations", en: "Widen the conversation list" }
    list_narrower { fr: "Rétrécir la liste des conversations", en: "Narrow the conversation list" }
    browser_narrower { fr: "Rétrécir le navigateur", en: "Narrow browser" }
    browser_use_yours { fr: "Ouvrir les pages des agents dans ton navigateur", en: "Open the agents' pages in your own browser" }
    browser_use_own { fr: "Ouvrir les pages des agents dans le navigateur d'a1pa", en: "Open the agents' pages in a1pa's own browser" }
    import_tools { fr: "Étapes d'outils", en: "Tool steps" }
    import_tools_include { fr: "Inclure", en: "Include" }
    import_tools_body {
        fr: "Importer aussi les appels d'outils et leurs résultats. Cela prend plus de place sur le disque.",
        en: "Also import tool calls and their results. This uses more disk space.",
    }
    /// The words of the badge on a1pa's button in the taskbar (`badge`): conversations of the
    /// list, never their sub-agents.
    badge_waiting_one { fr: "1 conversation attend ta réponse", en: "1 conversation waits for your answer" }
    badge_waiting_many { fr: "{n} conversations attendent ta réponse", en: "{n} conversations wait for your answer" }
    requests_title { fr: "Demandes", en: "Requests" }
    requests_show_panel { fr: "Demandes en attente", en: "Pending requests" }
    requests_refresh { fr: "Actualiser les demandes", en: "Refresh requests" }
    requests_settings { fr: "Configurer la source", en: "Configure source" }
    requests_empty { fr: "Aucune demande en attente pour ce projet.", en: "No pending requests for this project." }
    requests_unconfigured { fr: "Aucune source configurée. Ajoute [requests] dans .a1pa/worktree.toml ou renseigne l'adresse ci-dessous.", en: "No source configured. Add [requests] in .a1pa/worktree.toml or enter the URL below." }
    requests_auto_source { fr: "Source automatique via .a1pa/worktree.toml", en: "Automatic source via .a1pa/worktree.toml" }
    requests_url_hint { fr: "Adresse de l'API (ex. https://play-bubble.net/api/v1/staff/projects/stasis/tasks)", en: "API URL (e.g. https://play-bubble.net/api/v1/staff/projects/stasis/tasks)" }
    requests_token_hint { fr: "Jeton local (Bearer, gardé hors Git)", en: "Local bearer token (kept outside Git)" }
    requests_token_from_file { fr: "Jeton lu depuis le fichier local configuré", en: "Token read from configured local file" }
    requests_save { fr: "Enregistrer", en: "Save" }
    requests_saved { fr: "Source des demandes enregistrée", en: "Requests source saved" }
    requests_orchestrator { fr: "Orchestrateur", en: "Orchestrator" }
    requests_no_orchestrator { fr: "Aucun orchestrateur lié", en: "No orchestrator linked" }
    requests_link_current { fr: "Lier cette conversation", en: "Link current conversation" }
    requests_set_orchestrator { fr: "Définir comme orchestrateur du projet", en: "Set as project orchestrator" }
    requests_unset_orchestrator { fr: "Retirer comme orchestrateur", en: "Unset as orchestrator" }
    requests_orchestrator_set { fr: "Orchestrateur défini pour {project}", en: "Orchestrator set for {project}" }
    requests_orchestrator_cleared { fr: "Orchestrateur retiré pour {project}", en: "Orchestrator cleared for {project}" }
    requests_auto_relay_on { fr: "Relais auto actif", en: "Auto-relay on" }
    requests_auto_relay_off { fr: "Relais auto coupé", en: "Auto-relay off" }
    requests_pending_section { fr: "En attente ({n})", en: "Pending ({n})" }
    requests_doing_section { fr: "En cours ({n})", en: "In progress ({n})" }
    requests_model_label { fr: "Modèle", en: "Model" }
    requests_model_default { fr: "Modèle de l'orchestrateur", en: "Orchestrator model" }
    requests_prepare { fr: "Préparer", en: "Prepare" }
    requests_send { fr: "Envoyer", en: "Send" }
    requests_rephrase { fr: "Reformuler techniquement", en: "Rephrase technically" }
    requests_rephrasing { fr: "Reformulation en cours", en: "Rephrasing" }
    requests_stop { fr: "Arrêter", en: "Stop" }
    requests_drop { fr: "Abandonner", en: "Drop" }
    requests_open_discord { fr: "Voir sur Discord", en: "Open on Discord" }
    requests_sent_notice { fr: "Demande #{id} envoyée et passée en cours", en: "Request #{id} sent and marked in progress" }
    requests_prepared_notice { fr: "Demande #{id} prête dans le champ (images et contexte possibles)", en: "Request #{id} ready in composer (you can add images or context)" }
    requests_dropped_notice { fr: "Demande #{id} abandonnée", en: "Request #{id} dropped" }
    requests_arrived_one { fr: "Nouvelle demande #{id} : {title}", en: "New request #{id}: {title}" }
    requests_arrived_many { fr: "{n} nouvelles demandes (dont #{id} : {title})", en: "{n} new requests (including #{id}: {title})" }
    requests_project_badge { fr: "{n} demande(s) en attente", en: "{n} pending request(s)" }
}
