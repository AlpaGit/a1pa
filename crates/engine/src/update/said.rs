//! The updater's words, the same in every interface (AGENTS.md §9).

use super::{Unable, Update, Why};

crate::texts! {
    /// The notice of the window: one line, the same from its first image to its last.
    ready { fr: "Une nouvelle version d'a1pa est prête.", en: "A new version of a1pa is ready." }
    /// The discreet button of the title bar once the notice went.
    ready_short { fr: "Mise à jour prête", en: "Update ready" }
    restart { fr: "Redémarrer", en: "Restart" }
    restart_to_update { fr: "Redémarrer pour mettre à jour", en: "Restart to update" }
    check_now { fr: "Rechercher une mise à jour", en: "Check for an update" }
    /// The setting (Settings, About).
    auto { fr: "Mises à jour automatiques", en: "Automatic updates" }
    auto_hint {
        fr: "a1pa cherche une version plus récente au démarrage puis toutes les quatre heures, l'installe à côté de celle qui tourne et propose de redémarrer.",
        en: "a1pa looks for a newer version at start, then every four hours, installs it beside the one running and offers to restart.",
    }
    /// The row that says where the updates stand.
    state { fr: "État", en: "Status" }
    unavailable_dev {
        fr: "Cette version ne se met pas à jour seule : une build de développement.",
        en: "This build does not update itself: a development build.",
    }
    unavailable_portable {
        fr: "Cette copie ne se met pas à jour seule : elle n'est pas installée.",
        en: "This copy does not update itself: it is not installed.",
    }
    unavailable_system {
        fr: "Les mises à jour automatiques ne viennent que sous Windows pour l'instant.",
        en: "Automatic updates come on Windows only for now.",
    }
    checking { fr: "Recherche d'une mise à jour…", en: "Looking for an update…" }
    latest { fr: "a1pa est à jour.", en: "a1pa is up to date." }
    fetching { fr: "Téléchargement d'a1pa {version}…", en: "Downloading a1pa {version}…" }
    installing { fr: "Installation d'a1pa {version}…", en: "Installing a1pa {version}…" }
    ready_restart {
        fr: "a1pa {version} est prêt : redémarre pour l'utiliser.",
        en: "a1pa {version} is ready: restart to use it.",
    }
    ready_restart_plain {
        fr: "Une nouvelle version est prête : redémarre pour l'utiliser.",
        en: "A new version is ready: restart to use it.",
    }
    failed {
        fr: "La dernière recherche n'a pas abouti : {why}. Nouvel essai plus tard.",
        en: "The last look did not succeed: {why}. Another one comes later.",
    }
    why_limited {
        fr: "GitHub limite les demandes pour l'instant",
        en: "GitHub limits the requests for now",
    }
    why_http { fr: "GitHub a répondu {code}", en: "GitHub answered {code}" }
    why_down { fr: "GitHub ne répond pas", en: "GitHub does not answer" }
    why_fingerprint {
        fr: "le fichier reçu n'est pas celui publié",
        en: "the file received is not the one published",
    }
    why_setup {
        fr: "l'installation ne s'est pas terminée (le détail est dans a1pa.log)",
        en: "the install did not finish (the details are in a1pa.log)",
    }
    /// The terminal's line once a newer version is in place: it hosts, or the window does.
    terminal_ready {
        fr: "Nouvelle version prête : relance a1pa pour l'utiliser.",
        en: "New version ready: start a1pa again to use it.",
    }
    terminal_ready_client {
        fr: "Nouvelle version prête : redémarre la fenêtre, puis ce terminal.",
        en: "New version ready: restart the window, then this terminal.",
    }
}

/// What the state says in a line (Settings, About); None: nothing to say.
pub fn line(state: &Update) -> Option<String> {
    // Owned: each line fills its holes, once per drawing of the page.
    Some(match state {
        Update::Quiet | Update::Idle => return None,
        Update::Unavailable { why } => match why {
            Unable::Dev => unavailable_dev(),
            Unable::Portable => unavailable_portable(),
            Unable::System => unavailable_system(),
        }
        .to_owned(),
        Update::Checking => checking().to_owned(),
        Update::Latest => latest().to_owned(),
        Update::Fetching { version } => fetching().replace("{version}", version),
        Update::Installing { version } => installing().replace("{version}", version),
        Update::Ready { version: Some(v) } => ready_restart().replace("{version}", v),
        Update::Ready { version: None } => ready_restart_plain().to_owned(),
        Update::Failed { why } => failed().replace("{why}", &why_said(why)),
    })
}

fn why_said(why: &Why) -> String {
    // Owned: a few words, once per drawing.
    match why {
        // Their first line: what failed, without what follows.
        Why::Network(words) | Why::System(words) => words.lines().next().unwrap_or("").to_owned(),
        Why::Limited => why_limited().to_owned(),
        Why::Http(code) => why_http().replace("{code}", &code.to_string()),
        Why::Down => why_down().to_owned(),
        Why::Fingerprint => why_fingerprint().to_owned(),
        Why::Setup(_) => why_setup().to_owned(),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn both_languages_carry_the_same_placeholders() {
        fn holes(s: &str) -> Vec<&str> {
            // Collected: the holes of one text, sorted to compare.
            let mut v: Vec<&str> = s
                .split('{')
                .skip(1)
                .filter_map(|p| p.split_once('}').map(|(h, _)| h))
                .collect();
            v.sort_unstable();
            v
        }
        for (name, fr, en) in super::ALL {
            assert_eq!(holes(fr), holes(en), "{name}");
        }
    }
}
