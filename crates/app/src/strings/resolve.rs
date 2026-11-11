//! The texts of conflicts a model resolves from the git panel, in French and in English
//! (AGENTS.md §9): its button, its steps, how it ended.

alpaa_engine::texts! {
    /// The main action while the repository is in conflict, and what it does.
    git_resolve { fr: "Résoudre les conflits", en: "Resolve conflicts" }
    git_resolve_hint {
        fr: "Un modèle résout les conflits, puis l'opération continue. Annuler rend l'état d'avant.",
        en: "A model resolves the conflicts, then the operation goes on. Undo brings back the state before.",
    }
    /// The main button while it runs.
    git_resolving { fr: "Résolution…", en: "Resolving…" }
    git_resolving_file {
        fr: "Résolution de {file}… ({at} sur {of})",
        en: "Resolving {file}… ({at} of {of})",
    }
    git_resolve_continuing { fr: "Suite de l'opération…", en: "Continuing…" }
    git_resolve_stop { fr: "Arrêter la résolution", en: "Stop resolving" }
    /// An Undo refused: the repository moved since (a commit made elsewhere).
    git_moved {
        fr: "Le dépôt a changé depuis : rien n'est repris.",
        en: "The repository changed since: nothing is taken back.",
    }
    /// An Undo refused: a branch the operation moved was moved again since.
    git_branch_moved {
        fr: "La branche {branch} a changé depuis : rien n'est repris.",
        en: "The branch {branch} changed since: nothing is taken back.",
    }
    /// An Undo refused: what the operation left could not be read once it went on.
    git_unread {
        fr: "Git n'a pas pu relire le dépôt après la suite de l'opération : rien n'est repris.",
        en: "Git could not read the repository once the operation went on: nothing is taken back.",
    }
    /// An Undo refused: another git held the index a while.
    git_locked {
        fr: "Un autre git travaille dans ce dépôt : rien n'est repris. Réessaie dans un instant.",
        en: "Another git is at work in this repository: nothing is taken back. Try again in a moment.",
    }
    /// An Undo running.
    git_restoring { fr: "Retour à l'état d'avant…", en: "Restoring…" }
    /// How it ended, in the panel and the notice.
    git_resolved_one { fr: "1 conflit résolu par {model}", en: "1 conflict resolved by {model}" }
    git_resolved_many {
        fr: "{n} conflits résolus par {model}",
        en: "{n} conflicts resolved by {model}",
    }
    git_resolve_left_one {
        fr: "1 fichier reste en conflit : l'opération attend.",
        en: "1 file is still in conflict: the operation waits.",
    }
    git_resolve_left_many {
        fr: "{n} fichiers restent en conflit : l'opération attend.",
        en: "{n} files are still in conflict: the operation waits.",
    }
    /// Each file left, and why; past a few, the others counted.
    git_resolve_left_file { fr: "{file} : {why}", en: "{file}: {why}" }
    git_resolve_left_more { fr: "Et {n} autres.", en: "And {n} more." }
    git_left_binary { fr: "fichier binaire", en: "binary file" }
    git_left_encoding { fr: "texte qui n'est pas en UTF-8", en: "text that is not UTF-8" }
    git_left_unreadable { fr: "illisible", en: "could not be read" }
    git_left_no_blocks {
        fr: "sans bloc de conflit, à régler à la main",
        en: "no conflict block, yours to settle",
    }
    git_left_too_large {
        fr: "trop grand pour les modèles disponibles",
        en: "too large for the models at hand",
    }
    git_left_unresolved { fr: "laissé par le modèle", en: "left by the model" }
    git_left_changed {
        fr: "modifié entre-temps, laissé tel quel",
        en: "changed meanwhile, left as it is",
    }
    git_left_stopped { fr: "pas traité", en: "not reached" }
    git_left_refused { fr: "refusé par le modèle : {why}", en: "declined by the model: {why}" }
    git_left_refused_plain { fr: "refusé par le modèle", en: "declined by the model" }
    git_resolve_stopped { fr: "Résolution arrêtée.", en: "Resolving stopped." }
    git_resolve_none { fr: "Aucun conflit résolu.", en: "No conflict resolved." }
    git_resolve_no_connector {
        fr: "Aucun connecteur pour résoudre les conflits : ajoute-en un dans les réglages.",
        en: "No connector to resolve the conflicts: add one in settings.",
    }
    git_resolve_signed_out {
        fr: "{account} est déconnecté : reconnecte-le pour résoudre les conflits.",
        en: "{account} is signed out: sign in again to resolve the conflicts.",
    }
    /// Under the files resolved: they open in the changed lines' view.
    git_resolved_open { fr: "Voir les lignes de {file}", en: "See the lines of {file}" }
    /// A file's word in the changed lines' view, opened from a resolution.
    diff_kind_resolved { fr: "Résolu", en: "Resolved" }
}
