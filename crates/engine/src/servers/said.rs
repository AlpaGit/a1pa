//! Why a connector's models could not be read, when a1pa says it rather than the server or the
//! agent: in French and in English (AGENTS.md §9), the same in every interface.

use super::{Listing, Unfetched};

crate::texts! {
    agent_missing {
        fr: "Pas installé sur cet ordinateur",
        en: "Not installed on this computer"
    }
    agent_version {
        fr: "Il parle la version {v} du protocole, et a1pa la version 1.",
        en: "It speaks version {v} of the protocol, and a1pa version 1."
    }
    agent_silent {
        fr: "Il s'est arrêté sans dire ce qu'il propose.",
        en: "It stopped without telling what it offers."
    }
    agent_sign_in {
        fr: "Il attend une connexion : Se reconnecter.",
        en: "It waits for a sign-in: Sign in again."
    }
    agent_fetching { fr: "Téléchargement de l'agent…", en: "Downloading the agent…" }
    agent_fetching_part { fr: "Téléchargement de l'agent… {n} %", en: "Downloading the agent… {n}%" }
    agent_unpacking { fr: "Préparation de l'agent…", en: "Unpacking the agent…" }
    agent_unfetched {
        fr: "Le téléchargement de l'agent n'a pas abouti : {why}",
        en: "Downloading the agent did not finish: {why}"
    }
    unfetched_digest {
        fr: "l'archive n'est pas celle que nomme le registre",
        en: "the archive is not the one the registry names"
    }
    unfetched_no_program {
        fr: "l'archive ne contient pas le programme annoncé",
        en: "the archive holds no such program"
    }
    unfetched_not_listed {
        fr: "le registre ne propose pas cet agent pour cet ordinateur",
        en: "the registry offers no such agent for this computer"
    }
    unfetched_registry { fr: "le registre est illisible", en: "the registry cannot be read" }
    unfetched_scenario { fr: "un scénario ne télécharge rien", en: "a scenario downloads nothing" }
    agent_no_terminal {
        fr: "Aucun terminal ne s'ouvre pour sa connexion : lance sa commande dans un terminal, puis Relire l'agent.",
        en: "No terminal opens for its sign-in: run its command in a terminal, then Read the agent again."
    }
}

impl Unfetched {
    /// Why, in the language of the moment; the network's or the disk's words as they are, their
    /// machine separators made punctuation.
    pub fn said(&self) -> String {
        // Owned: a sentence for the line that says it.
        match self {
            Unfetched::Network(why) | Unfetched::Disk(why) => crate::words::plain(why),
            Unfetched::Registry(Some(why)) => crate::words::plain(why),
            Unfetched::Digest => unfetched_digest().to_string(),
            Unfetched::NoProgram => unfetched_no_program().to_string(),
            Unfetched::NotListed => unfetched_not_listed().to_string(),
            Unfetched::Registry(None) => unfetched_registry().to_string(),
            Unfetched::Scenario => unfetched_scenario().to_string(),
        }
    }
}

impl Listing {
    /// Whether a1pa words this listing (`said` gives words): none while reading, nor for a
    /// failure the server's or the agent's own words say.
    pub fn worded(&self) -> bool {
        !matches!(self, Listing::Reading | Listing::Failed(_))
    }

    /// What a1pa says of this failure or this fetch, in the language of the moment; None: still
    /// reading, or the server's or the agent's own words say it (`Failed`).
    pub fn said(&self) -> Option<String> {
        // Owned: a text with its hole filled, or a table's text, shown as it is.
        match self {
            Listing::Reading | Listing::Failed(_) => None,
            Listing::Missing => Some(agent_missing().to_string()),
            Listing::Version(v) => Some(agent_version().replace("{v}", &v.to_string())),
            Listing::Silent => Some(agent_silent().to_string()),
            Listing::SignIn => Some(agent_sign_in().to_string()),
            Listing::NoTerminal => Some(agent_no_terminal().to_string()),
            Listing::Fetching(None) => Some(agent_fetching().to_string()),
            Listing::Fetching(Some(n)) => {
                Some(agent_fetching_part().replace("{n}", &n.to_string()))
            }
            Listing::Unpacking => Some(agent_unpacking().to_string()),
            Listing::Unfetched(why) => Some(agent_unfetched().replace("{why}", &why.said())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_languages_carry_the_same_placeholders() {
        fn holes(s: &str) -> Vec<&str> {
            let mut v: Vec<&str> = s
                .split('{')
                .skip(1)
                .filter_map(|p| p.split_once('}').map(|(h, _)| h))
                .collect();
            v.sort_unstable();
            v
        }
        for (name, fr, en) in ALL {
            assert!(!fr.trim().is_empty() && !en.trim().is_empty(), "{name}");
            assert_eq!(holes(fr), holes(en), "{name}: placeholders differ");
        }
    }
}
