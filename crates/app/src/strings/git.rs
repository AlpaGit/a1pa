//! The texts of the commit message a quick model writes, in French and in English (AGENTS.md
//! §9): the field's button, the state while it writes, why it could not, and its setting. Kept
//! apart from `texts` only for the files' length.

alpaa_engine::texts! {
    git_write_message { fr: "Générer le message", en: "Generate the message" }
    git_write_stop { fr: "Arrêter", en: "Stop" }
    git_writing { fr: "Écriture du message…", en: "Writing the message…" }
    git_write_retrying { fr: "Nouvel essai…", en: "Trying again…" }
    /// Asked while the field holds what the user typed, which is never replaced.
    git_write_kept {
        fr: "Ton message reste là : vide le champ pour en faire générer un.",
        en: "Your message stays: clear the field to have one generated.",
    }
    /// A long action's step, in its button while it runs.
    git_staging { fr: "Préparation des fichiers…", en: "Staging the files…" }
    git_committing { fr: "Validation…", en: "Committing…" }
    git_pushing { fr: "Envoi…", en: "Pushing…" }
    git_pulling { fr: "Récupération…", en: "Pulling…" }
    /// The palette's entry.
    git_write_palette { fr: "Générer le message de commit", en: "Generate the commit message" }
    git_write_no_connector {
        fr: "Aucun connecteur pour écrire le message : ajoute-en un dans les réglages.",
        en: "No connector to write the message: add one in settings.",
    }
    git_write_nothing { fr: "Rien à valider.", en: "Nothing to commit." }
    git_write_limit_in {
        fr: "Limite d'usage atteinte, de retour dans {in}.",
        en: "Usage limit reached, back in {in}.",
    }
    git_write_limit { fr: "Limite d'usage atteinte.", en: "Usage limit reached." }
    git_write_signed_out {
        fr: "{account} est déconnecté : reconnecte-le pour écrire le message.",
        en: "{account} is signed out: sign in again to write the message.",
    }
    git_write_credit {
        fr: "La clé {account} n'a plus de crédit.",
        en: "The {account} key is out of credit.",
    }
    git_write_refused { fr: "Le modèle a refusé : {why}", en: "The model declined: {why}" }
    git_write_refused_plain { fr: "Le modèle a refusé.", en: "The model declined." }
    git_write_down {
        fr: "Aucun modèle ne répond pour l'instant : réessaie dans un moment.",
        en: "No model answers for now: try again in a moment.",
    }
    /// Why the main action waits, on hover and on keyboard focus.
    git_writing_reason {
        fr: "Le message s'écrit : Échap ou Arrêter l'interrompt.",
        en: "The message is being written: Escape or Stop ends it.",
    }
    git_conflicts_reason {
        fr: "Des fichiers sont encore en conflit : résous-les pour valider.",
        en: "Some files are still in conflict: resolve them to commit.",
    }
    /// What just went through, in the main button a moment.
    git_done_commit { fr: "Validé", en: "Committed" }
    git_done_commit_push { fr: "Validé et poussé", en: "Committed and pushed" }
    git_done_push { fr: "Poussé", en: "Pushed" }
    git_done_pull { fr: "Récupéré", en: "Pulled" }
    /// The settings' section of the model that writes commit messages.
    commit_model { fr: "Modèle des messages de commit", en: "Commit message model" }
    commit_model_body {
        fr: "Il écrit le message à partir des changements quand le champ est vide.",
        en: "It writes the message from the changes when the field is empty.",
    }
    commit_model_auto {
        fr: "Automatique (un modèle intermédiaire)",
        en: "Automatic (a middle model)",
    }
    /// The settings' section of the model that reviews goals.
    goal_judge { fr: "Modèle du juge d'objectif", en: "Goal reviewer model" }
    goal_judge_body {
        fr: "À la fin de chaque tour, il vérifie si l'objectif de la conversation est atteint.",
        en: "At the end of each turn, it checks whether the conversation's goal is met.",
    }
    goal_judge_auto {
        fr: "Automatique (un modèle intermédiaire)",
        en: "Automatic (a middle model)",
    }
    /// The settings' section of the model that reviews a turn's work.
    review_model { fr: "Modèle du relecteur", en: "Work reviewer model" }
    review_model_body {
        fr: "Il relit le travail d'un tour qui a modifié des fichiers ou lancé des commandes.",
        en: "It reviews the work of a turn that changed files or ran commands.",
    }
    review_model_auto {
        fr: "Automatique (le modèle de la conversation)",
        en: "Automatic (the conversation's model)",
    }
}
