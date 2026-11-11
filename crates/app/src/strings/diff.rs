//! The texts of a changed file's lines, opened from the git panel, in French and in English
//! (AGENTS.md §9).

alpaa_engine::texts! {
    /// Before each part, when the file has both.
    diff_part_staged { fr: "Indexé", en: "Staged" }
    diff_part_loose { fr: "Non indexé", en: "Not staged" }
    /// A row where git shows no lines.
    diff_binary {
        fr: "Fichier binaire : git ne montre pas ses lignes.",
        en: "Binary file: git shows no lines for it.",
    }
    /// After a line that ends its file without a line end.
    diff_no_newline {
        fr: "Pas de retour à la ligne en fin de fichier",
        en: "No newline at end of file",
    }
    /// Under the file's name.
    diff_renamed { fr: "Renommé depuis {from}", en: "Renamed from {from}" }
    diff_kind_new { fr: "Nouveau", en: "New" }
    diff_kind_deleted { fr: "Supprimé", en: "Deleted" }
    diff_kind_conflict { fr: "En conflit", en: "In conflict" }
    /// In place of the lines.
    diff_no_lines { fr: "Aucune ligne ne change dans ce fichier.", en: "No line changes in this file." }
    diff_only_name { fr: "Seul le nom change.", en: "Only the name changes." }
    diff_empty_new { fr: "Un fichier nouveau, vide.", en: "A new, empty file." }
    diff_empty_deleted { fr: "Un fichier vide, supprimé.", en: "An empty file, deleted." }
    /// A file of a new folder git could not read (a repository of its own, a file gone).
    diff_unread { fr: "Git n'a pas pu lire ce fichier.", en: "Git could not read this file." }
    /// A read that takes a moment.
    diff_reading { fr: "Lecture des lignes…", en: "Reading the lines…" }
    diff_gone {
        fr: "Ce fichier n'a plus de changement.",
        en: "This file has no changes any more.",
    }
    /// Past the files of a new folder read.
    diff_more_file { fr: "Un fichier de plus, non affiché ici", en: "One more file, not shown here" }
    diff_more_files {
        fr: "{n} fichiers de plus, non affichés ici",
        en: "{n} more files, not shown here",
    }
    /// The view's quiet button, and its tooltip.
    diff_open { fr: "Ouvrir le fichier", en: "Open the file" }
    /// Review comments on the lines (`model::feedback`): the file they go to the agent as.
    feedback_file_name { fr: "Commentaires de revue.md", en: "Review comments.md" }
    /// A line's quiet button in the margin, and its tooltip.
    comment_line { fr: "Commenter cette ligne", en: "Comment on this line" }
    comment_lines { fr: "Commenter ces lignes", en: "Comment on these lines" }
    /// The palette: the comments sent.
    comments_send_palette {
        fr: "Envoyer les commentaires de revue à l'agent",
        en: "Send the review comments to the agent",
    }
    /// Where a comment is, before its words and over its field.
    comment_at_line { fr: "Ligne {n}", en: "Line {n}" }
    comment_at_lines { fr: "Lignes {a} à {b}", en: "Lines {a} to {b}" }
    comment_at_removed { fr: "Ligne retirée {n}", en: "Removed line {n}" }
    comment_at_removed_lines { fr: "Lignes retirées {a} à {b}", en: "Removed lines {a} to {b}" }
    comment_head { fr: "{lines} de {file}", en: "{lines} of {file}" }
    comment_placeholder { fr: "Ce qu'il faut changer ici…", en: "What should change here…" }
    comment_add { fr: "Ajouter", en: "Add" }
    comment_save { fr: "Enregistrer", en: "Save" }
    comment_edit { fr: "Modifier le commentaire", en: "Edit the comment" }
    comment_remove { fr: "Retirer le commentaire", en: "Remove the comment" }
    /// The notice of a comment taken out, and of several in a row.
    comment_removed { fr: "Commentaire retiré", en: "Comment removed" }
    comments_removed_many { fr: "{n} commentaires retirés", en: "{n} comments removed" }
    /// The bar of the draft's comments, at the page's foot.
    comments_one { fr: "1 commentaire", en: "1 comment" }
    comments_many { fr: "{n} commentaires", en: "{n} comments" }
    comments_elsewhere_one {
        fr: "{n}, dont 1 sur un autre fichier",
        en: "{n}, 1 of them on another file",
    }
    comments_elsewhere_many {
        fr: "{n}, dont {k} sur d'autres fichiers",
        en: "{n}, {k} of them on other files",
    }
    comments_send { fr: "Envoyer à l'agent", en: "Send to the agent" }
    /// The quiet button beside it, and a conversation of its menu at work.
    comments_send_other {
        fr: "Envoyer à une autre conversation",
        en: "Send to another conversation",
    }
    comments_to_working { fr: "{title} (au travail)", en: "{title} (at work)" }
    /// The bar's count opens every comment of the draft, a line each.
    comment_menu_line { fr: "{file}, {lines} : {words}", en: "{file}, {lines}: {words}" }
    /// After a comment whose line is no longer in the diff.
    comment_gone_line { fr: "ligne disparue", en: "line gone" }
    comments_sending { fr: "Envoi…", en: "Sending…" }
    comments_sent { fr: "Envoyé à {title}", en: "Sent to {title}" }
    comments_sent_kept_one {
        fr: "Envoyé à {title} ; 1 commentaire changé entre-temps reste",
        en: "Sent to {title}; 1 comment changed meanwhile stays",
    }
    comments_sent_kept_many {
        fr: "Envoyé à {title} ; {n} commentaires changés entre-temps restent",
        en: "Sent to {title}; {n} comments changed meanwhile stay",
    }
    comments_unsent_gone {
        fr: "Pas envoyé : cette conversation est à la corbeille. Les commentaires restent.",
        en: "Not sent: that conversation is in the trash. The comments stay.",
    }
    comments_unsent_kept {
        fr: "Pas envoyé : le fichier des commentaires n'a pas pu être écrit. Les commentaires restent.",
        en: "Not sent: the comments' file could not be written. The comments stay.",
    }
}
