//! The texts of the files joined to messages, in French and in English (AGENTS.md §9).

alpaa_engine::texts! {
    attach_files { fr: "Joindre des fichiers", en: "Attach files" }
    file_remove { fr: "Retirer", en: "Remove" }
    file_removed { fr: "{name} retiré", en: "{name} removed" }
    files_removed_many { fr: "{n} fichiers retirés", en: "{n} files removed" }
    /// A chip while its file is read, kept or fetched.
    file_joining { fr: "Ajout…", en: "Adding…" }
    join_failed {
        fr: "Un fichier n'a pas pu être joint : il a peut-être été déplacé, ou l'adresse ne répond pas.",
        en: "A file could not be attached: it may have moved, or its address does not answer.",
    }
    /// Under the composer: a message sent while its files were still being added.
    send_after_files { fr: "Part dès que ses fichiers sont joints.", en: "Goes once its files are attached." }
    image_open { fr: "Voir l'image", en: "View the image" }
    preview_close { fr: "Fermer", en: "Close" }
    /// The image before and after the one opened whole, among those shown with it.
    preview_previous { fr: "Image précédente", en: "Previous image" }
    preview_next { fr: "Image suivante", en: "Next image" }
    /// An image opened whole that cannot be drawn.
    preview_failed { fr: "Cette image ne peut pas être affichée.", en: "This image cannot be shown." }
    /// A file of a sent message the store had lost when it was sent.
    file_lost { fr: "{name} n'a pas pu être lu", en: "{name} could not be read" }
    /// Under a text file opened whole past what is drawn of it.
    preview_more_line { fr: "Une ligne de plus, non affichée ici", en: "One more line, not shown here" }
    preview_more_lines {
        fr: "{n} lignes de plus, non affichées ici",
        en: "{n} more lines, not shown here",
    }
}
