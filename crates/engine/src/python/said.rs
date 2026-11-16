//! The three interfaces' words for the Python-only tool set.

macro_rules! words {
    ($($name:ident { fr: $fr:literal, en: $en:literal $(,)? })*) => {
        crate::texts! { $($name { fr: $fr, en: $en })* }
        pub const WORDS: &[(&str, &str, &str)] = &[$((stringify!($name), $fr, $en)),*];
    };
}

words! {
    unsupported { fr: "Aucun paquet Python portable pour cette plateforme.", en: "No portable Python package for this platform." }
    package_size { fr: "Le paquet Python n’a pas la taille publiée. Le téléchargement sera réessayé.", en: "The Python package does not have its published size. The download will be retried." }
    package_digest { fr: "Le paquet Python ne correspond pas à son empreinte publiée. Le téléchargement sera réessayé.", en: "The Python package does not match its published fingerprint. The download will be retried." }
    package_unusable { fr: "Le Python portable ne peut pas charger sa bibliothèque standard. Son installation sera réessayée.", en: "The portable Python cannot load its standard library. Its installation will be retried." }
    downloading { fr: "Téléchargement de Python : {got} octets sur {of}", en: "Downloading Python: {got} bytes of {of}" }
    unpacking { fr: "Installation de Python", en: "Installing Python" }
    options { fr: "Agent", en: "Agent" }
    title { fr: "Python seul", en: "Python only" }
    usual { fr: "Outils habituels", en: "Usual tools" }
    codex_transport {
        fr: "Codex peut garder exec et wait comme outils de transport. Les actions passent par Python.",
        en: "Codex may keep exec and wait as transport tools. Actions go through Python.",
    }
    enter { fr: "Continuer avec Python seul", en: "Continue with Python only" }
    leave { fr: "Continuer avec les outils habituels", en: "Continue with the usual tools" }
    enter_about {
        fr: "Python en accès complet, mémoire conservée avec zoom et date. Une branche si la conversation contient des messages, avec un noyau neuf.",
        en: "Python with full access, keeping memory with zoom and date. A branch if the conversation has messages, with a fresh kernel.",
    }
    leave_about {
        fr: "Reprendre les outils habituels dans une branche si la conversation contient des messages.",
        en: "Resume the usual tools in a branch if the conversation has messages.",
    }
    full {
        fr: "Accès complet, mémoire Smart-Compact active. Un noyau Python par conversation, neuf après un redémarrage, sans rejouer le code passé.",
        en: "Full access, Smart-Compact memory active. One Python kernel per conversation, fresh after a restart, without replaying past code.",
    }
    failed {
        fr: "La conversation n’a pas pu être ouverte. Réessayez depuis le menu Agent.",
        en: "The conversation could not be opened. Try again from the Agent menu.",
    }
}

/// The command's name is the same in the palette and the menu.
pub fn action(python_only: bool) -> &'static str {
    if python_only { enter() } else { leave() }
}

pub fn about(python_only: bool) -> &'static str {
    if python_only {
        enter_about()
    } else {
        leave_about()
    }
}
