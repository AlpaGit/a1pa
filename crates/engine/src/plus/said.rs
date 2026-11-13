//! The "+" menu, the context of another conversation and the folder chip in words, in French and
//! in English (AGENTS.md §9), the same in every interface, the phone's page included (`WORDS`).

/// The texts, as functions in the interface's language, and the same table by name for the
/// phone's page (`phone::web`).
macro_rules! said {
    ($($(#[$meta:meta])* $name:ident { fr: $fr:expr, en: $en:expr $(,)? })*) => {
        $(
            $(#[$meta])*
            pub fn $name() -> &'static str {
                match crate::lang::current() {
                    crate::lang::Lang::Fr => $fr,
                    crate::lang::Lang::En => $en,
                }
            }
        )*

        /// Every text by name, in French and in English.
        pub const WORDS: &[(&str, &str, &str)] = &[$((stringify!($name), $fr, $en)),*];
    };
}

said! {
    /// The "+" button's name, and its menu's title.
    plus_title { fr: "Ajouter", en: "Add" }
    plus_files { fr: "Fichiers", en: "Files" }
    plus_context { fr: "Contexte d'une autre conversation", en: "Context from another conversation" }
    plus_folder { fr: "Travailler dans un dossier", en: "Work in a folder" }
    plus_plan { fr: "Mode Plan", en: "Plan mode" }
    /// Over the composer once a turn in Plan mode has answered (`plan`).
    plan_ready { fr: "Le plan est prêt", en: "The plan is ready" }
    plan_run { fr: "Exécuter le plan", en: "Run the plan" }
    /// The mode the plan runs in, named (`{mode}`); the menu of the other modes, its title.
    plan_run_in { fr: "Exécuter le plan en mode {mode}", en: "Run the plan in {mode} mode" }
    plan_run_other { fr: "Exécuter le plan dans un autre mode", en: "Run the plan in another mode" }
    /// The message that carries the plan out: the user's words, in their language.
    /// `{id}`: the plan's message, which the model may open whole (`zoom`).
    plan_run_message {
        fr: "Exécute le plan que tu viens de proposer (message {id}).",
        en: "Carry out the plan you just proposed (message {id}).",
    }
    /// The conversations to take context from, filtered as typed.
    context_filter { fr: "Choisir une conversation", en: "Pick a conversation" }
    context_nothing { fr: "Aucune conversation trouvée", en: "No conversation found" }
    /// The two forms of a conversation's context, each with what it holds.
    context_points { fr: "Points clés", en: "Key points" }
    context_points_body {
        fr: "Les résumés les plus larges, quelques Ko",
        en: "The broadest summaries, a few KB",
    }
    context_view { fr: "Toute la vue", en: "Whole view" }
    context_view_body {
        fr: "Ce que la mémoire en garde, de 64 à 128 Ko",
        en: "What the memory keeps of it, 64 to 128 KB",
    }
    /// The context's file, as its chip names it: the conversation's title, then its form.
    context_points_name { fr: "{title}, points clés.md", en: "{title}, key points.md" }
    context_view_name { fr: "{title}, vue.md", en: "{title}, view.md" }
    context_untitled { fr: "Conversation sans titre", en: "Untitled conversation" }
    /// Under the composer: the conversation picked has nothing summarized to give yet.
    context_empty {
        fr: "Rien de résumé dans cette conversation pour l'instant.",
        en: "Nothing summarized in that conversation yet.",
    }
    /// Under the composer while the context is read.
    context_reading { fr: "Lecture de la conversation…", en: "Reading the conversation…" }
    /// The folder chip over the field, and its menu.
    folder_none { fr: "Sans dossier", en: "No folder" }
    folder_more { fr: "+{n}", en: "+{n}" }
    folder_recent { fr: "Dossiers récents", en: "Recent folders" }
    /// Before the folders a CLI last worked in, on an empty conversation without a folder
    /// (`import::worked`).
    folder_worked { fr: "Travailler dans", en: "Work in" }
    folder_choose { fr: "Choisir un dossier…", en: "Choose a folder…" }
    folder_add { fr: "Ajouter un dossier…", en: "Add a folder…" }
    folder_remove { fr: "Retirer {name}", en: "Remove {name}" }
    folder_removed { fr: "{name} retiré", en: "{name} removed" }
    folder_replaced_by { fr: "{new} à la place de {name}", en: "{new} in place of {name}" }
    folder_typed { fr: "Ajouter un dossier par son chemin…", en: "Add a folder by its path…" }
    folder_not_found { fr: "{path} n'est pas un dossier de ce PC.", en: "{path} is not a folder on this PC." }
    folder_on_pc { fr: "Choisis un dossier sur le PC : il sera proposé ici ensuite.", en: "Pick a folder on the PC: it will be offered here next." }
    /// The chip's tooltip and the palette's name for its menu.
    folder_title { fr: "Dossier de travail", en: "Working folder" }
}
