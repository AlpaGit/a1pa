//! The texts of what turns left heavy in a repository and of an unusual commit, in the git panel
//! (`alpaa_engine::heavy`), in French and in English (AGENTS.md §9). Kept apart from `texts` only
//! for the files' length.

alpaa_engine::texts! {
    /// The block's head, folded or not.
    heavy_title { fr: "Fichiers lourds ({n})", en: "Heavy files ({n})" }
    /// The same with only entries the system's trash would not take (their line says how many).
    heavy_title_plain { fr: "Fichiers lourds", en: "Heavy files" }
    /// Past the rows drawn.
    heavy_more { fr: "{n} de plus", en: "{n} more" }
    /// A folder the walk could not weigh whole.
    heavy_at_least { fr: "au moins {size}", en: "at least {size}" }
    /// What a row is, after its size.
    heavy_archive { fr: "archive", en: "archive" }
    heavy_dump { fr: "dump", en: "dump" }
    heavy_crash { fr: "trace de plantage", en: "crash report" }
    heavy_log { fr: "journal", en: "log" }
    heavy_backup { fr: "copie de sauvegarde", en: "backup copy" }
    heavy_repo_copy { fr: "copie d'un dépôt", en: "copy of a repository" }
    /// The conversation one of whose calls names it.
    heavy_by { fr: "par « {title} »", en: "by \u{201c}{title}\u{201d}" }
    /// The row's action, on hover and on the cursor; and the palette's.
    heavy_trash { fr: "Mettre à la corbeille", en: "Move to the trash" }
    heavy_palette { fr: "Fichiers lourds du dépôt", en: "Heavy files of the repository" }
    /// The notice once put aside, with its Undo.
    heavy_trashed { fr: "{name} mis à la corbeille", en: "{name} moved to the trash" }
    /// What stays where entries put aside wait, out of the system's trash: what it would not
    /// take, what could not go back, what is late and not gone yet.
    heavy_kept {
        fr: "{n} restés de côté, {size}, hors de la corbeille",
        en: "{n} left aside, {size}, out of the trash",
    }
    heavy_kept_one {
        fr: "1 resté de côté, {size}, hors de la corbeille",
        en: "1 left aside, {size}, out of the trash",
    }
    /// Its Undo, once it went on to the system's trash.
    heavy_already_trashed {
        fr: "Déjà dans la corbeille du système : il se restaure de là.",
        en: "Already in the system's trash: restore it from there.",
    }
    /// Its Undo, once something else took its place.
    heavy_place_taken {
        fr: "Quelque chose a pris sa place depuis : rien n'est remis.",
        en: "Something took its place since: nothing is put back.",
    }
    /// A path that is no entry of the repository.
    heavy_not_an_entry {
        fr: "{path} n'est pas dans le dépôt : rien n'est déplacé.",
        en: "{path} is not in the repository: nothing was moved.",
    }
    /// An entry git came to follow before it was moved.
    heavy_tracked {
        fr: "Git suit maintenant {path} : il reste à sa place.",
        en: "Git follows {path} now: it stays where it is.",
    }
    /// A move or a write the system refused, in its words.
    git_system {
        fr: "Le système a refusé : {why}",
        en: "The system refused: {why}",
    }
    /// The last commit, when it carries far more than usual.
    /// Short: on one line in the panel's width (GPUI 0.2.2 may break before the unit's space,
    /// even a no-break one).
    unusual_line {
        fr: "Dernier commit : {files} fichiers, {size}.",
        en: "Last commit: {files} files, {size}.",
    }
    /// The same for a commit of one file (a large one).
    unusual_line_one {
        fr: "Dernier commit : 1 fichier, {size}.",
        en: "Last commit: 1 file, {size}.",
    }
    unusual_undo { fr: "Annuler le commit", en: "Undo the commit" }
    unusual_undo_hint {
        fr: "Le commit quitte la branche ; ses fichiers restent, non ajoutés.",
        en: "The commit leaves the branch; its files stay, no longer added.",
    }
    unusual_undo_pushed_hint {
        fr: "Le distant l'a déjà : un nouveau commit le défait.",
        en: "The remote has it already: a new commit undoes it.",
    }
    /// The notice once taken back, with its Undo.
    unusual_undone { fr: "Commit annulé, ses fichiers restent", en: "Commit undone, its files stay" }
    unusual_reverted { fr: "Commit défait par un nouveau commit", en: "Commit undone by a new commit" }
}
