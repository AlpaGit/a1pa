//! The texts of the settings added for the list and the window, in French and in English
//! (AGENTS.md §9): the text size, the system notifications, the inactive conversations put away.
//! Kept apart from `texts` only for the files' length.

use alpaa_engine::lang::{self, Lang};

alpaa_engine::texts! {
    text_size { fr: "Taille du texte", en: "Text size" }
    inactive_body {
        fr: "Rangées en bas de la liste après un temps sans activité ; elles reviennent dès qu'on y écrit.",
        en: "Put away at the bottom of the list after a while without activity; they come back as soon as you write in them.",
    }
    trash_settled_body {
        fr: "Une conversation rangée depuis ce délai va à la corbeille. La corbeille garde 30 jours ce qu'elle reçoit, puis le supprime pour de bon, avec ses sessions et ses fichiers.",
        en: "A conversation settled for this long goes to the trash. The trash keeps what it gets for 30 days, then deletes it for good, with its sessions and files.",
    }
    /// The card of what a1pa keeps on the disk, by kind (`alpaa_engine::purge::measure`).
    disk_space { fr: "Espace disque", en: "Disk space" }
    disk_body {
        fr: "Ce qu'a1pa garde sur ce disque, par sorte.",
        en: "What a1pa keeps on this disk, by kind.",
    }
    disk_measuring { fr: "Mesure en cours…", en: "Measuring…" }
    disk_total { fr: "En tout", en: "In all" }
    disk_conversations { fr: "Conversations", en: "Conversations" }
    disk_trash { fr: "Corbeille", en: "Trash" }
    disk_files { fr: "Fichiers joints", en: "Attached files" }
    disk_search { fr: "Index de recherche", en: "Search index" }
    disk_accounts { fr: "Comptes ChatGPT et Claude", en: "ChatGPT and Claude accounts" }
    disk_claude { fr: "Sessions de Claude Code", en: "Claude Code sessions" }
    disk_google { fr: "Sessions de Google", en: "Google sessions" }
    disk_browser { fr: "Navigateur", en: "Browser" }
    disk_other { fr: "Autres", en: "Other" }
    list_grouping_body {
        fr: "Par projet, les conversations liées à un dossier vont sous leur projet ; par état, ce qui t'attend d'abord, puis les échecs, ce qui est à relire, ce qui travaille et ce qui est fini.",
        en: "By project, conversations linked to a folder go under their project; by status, what needs you first, then what failed, what is to review, what works and what is done.",
    }
    notifications_body {
        fr: "Quand a1pa n'est pas au premier plan, le système te dit qu'une longue réponse est finie, qu'un tour a échoué ou que l'agent attend ta réponse.",
        en: "When a1pa is not in front, the system tells you that a long reply is finished, that a turn failed or that the agent is waiting for your answer.",
    }
    resume_turns_body {
        fr: "Un tour coupé par un plantage, une fermeture ou une mise à jour reprend tout seul au démarrage suivant. S'il attendait ton accord, il te le redemande d'abord.",
        en: "A turn cut short by a crash, a quit or an update goes on by itself at the next start. If it was waiting for your approval, it asks you again first.",
    }
}

/// A share in percent, as each language writes it ("110 %", "110%").
pub fn percent(n: u32) -> String {
    match lang::current() {
        Lang::Fr => format!("{n}\u{a0}%"),
        _ => format!("{n}%"),
    }
}

/// The notifications' state, as the toggle and the palette say it.
pub fn notifications_state(on: bool) -> &'static str {
    if on {
        alpaa_engine::setting_list::words::notifications_on()
    } else {
        alpaa_engine::setting_list::words::notifications_off()
    }
}
