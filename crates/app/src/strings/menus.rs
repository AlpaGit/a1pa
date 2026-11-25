//! The texts of the context menus (a right click, Shift+F10, the Menu key), in French and in
//! English (AGENTS.md §9).

alpaa_engine::texts! {
    menu_redo { fr: "Rétablir", en: "Redo" }
    menu_cut { fr: "Couper", en: "Cut" }
    menu_paste { fr: "Coller", en: "Paste" }
    menu_paste_plain { fr: "Coller comme texte brut", en: "Paste as plain text" }
    menu_unfold { fr: "Déplier le texte collé", en: "Unfold pasted text" }
    menu_select_all { fr: "Tout sélectionner", en: "Select all" }
    menu_open_link { fr: "Ouvrir le lien", en: "Open link" }
    menu_copy_link { fr: "Copier le lien", en: "Copy link" }
    /// An image of a message.
    menu_image_view { fr: "Agrandir", en: "View larger" }
    menu_image_copy { fr: "Copier l'image", en: "Copy image" }
    menu_image_save { fr: "Enregistrer sous…", en: "Save as…" }
    menu_image_attach { fr: "Joindre au message", en: "Attach to message" }
    /// A file of the git panel.
    menu_file_open { fr: "Ouvrir", en: "Open" }
    menu_file_reveal { fr: "Voir dans le dossier", en: "Show in folder" }
    menu_file_copy_path { fr: "Copier le chemin", en: "Copy path" }
    /// Text selected in a reply: the offer under it, and the items of its menu.
    quote { fr: "Citer", en: "Quote" }
    menu_quote { fr: "Citer dans la réponse", en: "Quote in reply" }
    menu_ask_aside { fr: "Demander à côté", en: "Ask on the side" }
    menu_search_conversations { fr: "Rechercher dans les conversations", en: "Search conversations" }
    /// A command a reply writes, put in the field (the command beside these words).
    menu_put_command { fr: "Mettre dans le champ", en: "Put in the field" }
    /// Beside the selection's own copy: the whole message.
    menu_copy_message { fr: "Copier le message", en: "Copy message" }
    /// The palette's entry, and its keys.
    quote_selection { fr: "Citer la sélection", en: "Quote the selection" }
}
