//! What each action of the window is called in the Shortcuts section and the keys file
//! (`actions::listed`), whatever the moment ("Pin or unpin", never the state of now), and the
//! titles of its cards; the actions the palette already names neutrally keep its words. Kept apart
//! from `texts` only for the files' length.

alpaa_engine::texts! {
    keys_group_conversations { fr: "Conversations", en: "Conversations" }
    keys_group_thread { fr: "Fil", en: "Thread" }
    keys_group_composer { fr: "Champ de saisie", en: "Composer" }
    keys_group_model { fr: "Modèle", en: "Model" }
    keys_group_agent { fr: "Agent", en: "Agent" }
    keys_group_git { fr: "Git et chantiers", en: "Git and work lists" }
    keys_group_window { fr: "Fenêtre et volets", en: "Window and panes" }
    keys_group_pages { fr: "Pages", en: "Pages" }
    keys_group_lists { fr: "Listes", en: "Lists" }

    does_open_nth { fr: "Ouvrir la conversation {n} de la liste", en: "Open conversation {n} of the list" }
    does_pin { fr: "Épingler ou désépingler la conversation", en: "Pin or unpin the conversation" }
    does_show_track { fr: "Voir les sous-conversations", en: "Show the sub-conversations" }
    does_tidy_children { fr: "Ranger les sous-conversations finies", en: "Tidy the finished sub-conversations" }
    does_stop_children {
        fr: "Arrêter la conversation et ses sous-conversations",
        en: "Stop the conversation and its sub-conversations",
    }
    does_detach { fr: "Détacher la sous-conversation", en: "Detach the sub-conversation" }

    does_find_older { fr: "Résultat plus ancien de la recherche", en: "Older search result" }
    does_find_newer { fr: "Résultat plus récent de la recherche", en: "Newer search result" }
    does_page_up { fr: "Remonter d'une page", en: "Page up" }
    does_page_down { fr: "Descendre d'une page", en: "Page down" }
    does_copy_selection { fr: "Copier le texte choisi", en: "Copy the selected text" }
    does_previous_image { fr: "Image précédente", en: "Previous image" }
    does_next_image { fr: "Image suivante", en: "Next image" }

    does_focus_composer { fr: "Aller au champ de saisie", en: "Go to the composer" }
    does_send_now { fr: "Envoyer maintenant, même pendant un tour", en: "Send now, even during a turn" }
    does_stop { fr: "Fermer ce qui est ouvert, sinon arrêter", en: "Close what is open, else stop" }
    does_stop_reply { fr: "Arrêter la réponse en cours", en: "Stop the reply being written" }
    does_paste { fr: "Coller dans le champ de saisie", en: "Paste into the composer" }
    does_add_menu { fr: "Menu « + » du champ de saisie", en: "The composer's \"+\" menu" }
    does_folder_menu { fr: "Menu du dossier", en: "Folder menu" }
    does_dictation_settings { fr: "Réglages de la dictée", en: "Dictation settings" }
    does_open_file { fr: "Ouvrir le fichier joint", en: "Open the attached file" }
    does_remove_file { fr: "Retirer le fichier joint", en: "Remove the attached file" }
    does_file_left { fr: "Déplacer le fichier joint vers la gauche", en: "Move the attached file left" }
    does_file_right { fr: "Déplacer le fichier joint vers la droite", en: "Move the attached file right" }

    does_next_model { fr: "Modèle suivant du connecteur", en: "Next model of the connector" }
    does_previous_model { fr: "Modèle précédent du connecteur", en: "Previous model of the connector" }
    does_effort_up { fr: "Effort plus haut", en: "Higher effort" }
    does_effort_down { fr: "Effort plus bas", en: "Lower effort" }
    does_next_speed { fr: "Vitesse suivante", en: "Next speed" }
    does_model_defaults { fr: "Revenir aux défauts du modèle", en: "Back to the model's defaults" }
    does_next_connector {
        fr: "Connecteur suivant dans la liste des modèles",
        en: "Next connector in the model list",
    }
    does_previous_connector {
        fr: "Connecteur précédent dans la liste des modèles",
        en: "Previous connector in the model list",
    }
    does_favorite { fr: "Ajouter aux favoris ou en retirer", en: "Star or unstar" }

    does_mode_menu { fr: "Menu des permissions", en: "Permissions menu" }
    does_agent_menu { fr: "Menu Agent", en: "Agent menu" }
    does_allow { fr: "Autoriser la demande en attente", en: "Allow the waiting request" }
    does_allow_turn { fr: "Autoriser la demande pour ce tour", en: "Allow the request for this turn" }
    does_deny { fr: "Refuser la demande en attente", en: "Deny the waiting request" }
    does_take_recommended { fr: "Prendre le choix recommandé", en: "Take the recommended choice" }
    does_leave_decision { fr: "Quitter les décisions", en: "Leave the decisions" }
    does_auto_answers {
        fr: "Décisions auto : allumer ou couper pour cette conversation",
        en: "Auto decisions: on or off for this conversation",
    }
    does_toggle_goal { fr: "Ouvrir ou fermer la ligne de l'objectif", en: "Open or close the goal's line" }
    does_smart_flip {
        fr: "Smart-Compact : allumer ou couper pour cette conversation",
        en: "Smart-Compact: on or off for this conversation",
    }
    does_review_flip {
        fr: "Revue adversariale : allumer ou couper pour cette conversation",
        en: "Adversarial review: on or off for this conversation",
    }
    does_web_flip {
        fr: "Recherche web : allumer ou couper pour cette conversation",
        en: "Web search: on or off for this conversation",
    }
    does_project_dev { fr: "Projet en production ou en développement", en: "Project in production or in development" }
    does_unreleased {
        fr: "Feature pas encore en production, ou comme son projet",
        en: "Feature not yet in production, or as its project",
    }
    does_prepare_copy { fr: "Préparer la copie de travail", en: "Prepare the working copy" }
    does_optimize { fr: "Optimiser les instructions", en: "Optimize the instructions" }

    does_git_panel { fr: "Panneau Git", en: "Git panel" }
    does_unfinished { fr: "Ce qui reste à faire dans le dossier", en: "What is left to do in the folder" }
    does_item_up { fr: "Monter le point du chantier", en: "Move the work list item up" }
    does_item_down { fr: "Descendre le point du chantier", en: "Move the work list item down" }

    does_palette { fr: "Palette de commandes", en: "Command palette" }
    does_next_zone { fr: "Zone suivante de la fenêtre", en: "Next zone of the window" }
    does_previous_zone { fr: "Zone précédente de la fenêtre", en: "Previous zone of the window" }
    does_context_menu { fr: "Menu de ce qui a le focus", en: "Menu of what has the focus" }
    does_dismiss { fr: "Fermer la palette, le menu ou le dialogue", en: "Close the palette, menu or dialog" }
    does_flip_panes { fr: "Changer de rangée le volet seul", en: "Move the lone pane to the other row" }
    does_next_theme { fr: "Thème suivant", en: "Next theme" }
    does_redo { fr: "Rétablir ce qui a été annulé", en: "Redo what was undone" }
    does_reopen_pane { fr: "Rouvrir le dernier volet fermé", en: "Reopen the last closed pane" }
    does_full_screen { fr: "Plein écran", en: "Full screen" }
    does_text_larger { fr: "Agrandir le texte", en: "Larger text" }
    does_text_smaller { fr: "Réduire le texte", en: "Smaller text" }
    does_text_reset { fr: "Texte à sa taille par défaut", en: "Text at its default size" }
    /// The palette's entry while a redo waits: what it does again, said by its notice's line.
    redo_line { fr: "Rétablir : {line}", en: "Redo: {line}" }
    /// The palette's way to the first message of the conversation shown (Home in the thread).
    thread_start { fr: "Aller au début de la conversation", en: "Go to the start of the conversation" }
    /// The palette's entry of full screen, as it is now.
    full_screen_leave { fr: "Quitter le plein écran", en: "Leave full screen" }
    /// The keyboard's own Back and Forward keys, as the hints name them.
    key_back { fr: "Précédent", en: "Back" }
    key_forward { fr: "Suivant", en: "Forward" }
    does_quit { fr: "Quitter a1pa", en: "Quit a1pa" }

    does_next_item { fr: "Élément suivant", en: "Next item" }
    does_previous_item { fr: "Élément précédent", en: "Previous item" }
    does_confirm_item { fr: "Choisir l'élément", en: "Choose the item" }
    does_toggle_item { fr: "Cocher ou décocher l'élément", en: "Tick or untick the item" }
    does_complete_item { fr: "Compléter la commande", en: "Complete the command" }
    does_expand_item { fr: "Déplier", en: "Unfold" }
    does_collapse_item { fr: "Replier", en: "Fold" }
    does_extend_next { fr: "Étendre la sélection vers le bas", en: "Extend the selection down" }
    does_extend_previous { fr: "Étendre la sélection vers le haut", en: "Extend the selection up" }
    does_edit_item { fr: "Modifier l'élément", en: "Edit the item" }
    does_copy_item { fr: "Copier l'élément", en: "Copy the item" }
    does_drop_item { fr: "Retirer l'élément", en: "Remove the item" }
    does_cell_left { fr: "Case à gauche", en: "Cell to the left" }
    does_cell_right { fr: "Case à droite", en: "Cell to the right" }
    does_cell_up { fr: "Case au-dessus", en: "Cell above" }
    does_cell_down { fr: "Case en dessous", en: "Cell below" }
    does_to_start { fr: "Aller au début", en: "Go to the start" }
    does_to_end { fr: "Aller à la fin", en: "Go to the end" }
    does_scroll_left { fr: "Défiler vers la gauche", en: "Scroll left" }
    does_scroll_right { fr: "Défiler vers la droite", en: "Scroll right" }

    /// The row's keys while the second key of a sequence may still come ("Ctrl+K puis…").
    shortcuts_then { fr: "{keys} puis…", en: "{keys} then…" }
    /// Under a row whose change the keys file did not take.
    shortcuts_not_text {
        fr: "keys.toml n'est pas du texte UTF-8 : rien n'y est écrit",
        en: "keys.toml is not UTF-8 text: nothing was written to it",
    }
    shortcuts_not_written { fr: "keys.toml n'a pas pu être écrit : {why}", en: "keys.toml could not be written: {why}" }
    /// Under a row whose new keys begin another action's two keys in a row: they wait a moment
    /// for the second before they run this one.
    shortcuts_waits {
        fr: "Attend un instant la suite de « {action} », qui commence par ces touches",
        en: "Waits a moment for the rest of \"{action}\", which starts with these keys",
    }
    shortcuts_waits_other {
        fr: "Attend un instant la suite d'une autre action, qui commence par ces touches",
        en: "Waits a moment for the rest of another action, which starts with these keys",
    }
    /// Under a row whose new two keys begin with another action's key (`{first}`): that one
    /// now waits a moment for a second key before it runs.
    shortcuts_delays {
        fr: "« {action} » attend un instant après {first}, qui commence ces touches",
        en: "\"{action}\" waits a moment after {first}, which starts these keys",
    }
    shortcuts_delays_other {
        fr: "Une autre action attend un instant après {first}, qui commence ces touches",
        en: "Another action waits a moment after {first}, which starts these keys",
    }
}
