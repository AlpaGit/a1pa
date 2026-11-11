//! The agents' shell in words, in French and in English (AGENTS.md §9), the same in the window's
//! settings and the terminal's dialog: the choice, what Codex does, and Git Bash while it is not
//! on the machine (`own_git`).

use std::borrow::Cow;

use crate::config::AgentShell;
use crate::own_git::{GitBash, Why};

crate::texts! {
    agent_shell { fr: "Shell des agents", en: "Agents' shell" }
    agent_shell_body {
        fr: "Les agents de code lancent leurs commandes dans ce shell. Bash est celui qu'ils connaissent le mieux\u{a0}; PowerShell seulement si tu le préfères.",
        en: "Coding agents run their commands in this shell. Bash is the one they know best; PowerShell only if you prefer it.",
    }
    /// What each choice is, in a few words (the terminal's dialog).
    bash_detail { fr: "Git Bash, longues commandes réparées", en: "Git Bash, long commands repaired" }
    powershell_detail { fr: "le shell de Windows", en: "Windows' own shell" }
    agent_shell_codex {
        fr: "Codex ne sait lancer ses commandes que dans PowerShell sous Windows\u{a0}: ce réglage le rejoindra dès qu'il le permettra.",
        en: "Codex can only run its commands in PowerShell on Windows: this setting will reach it as soon as it allows it.",
    }
    agent_shell_no_bash {
        fr: "Git Bash n'est pas sur cet ordinateur\u{a0}: les agents utilisent PowerShell.",
        en: "Git Bash is not on this computer: the agents use PowerShell.",
    }
    agent_shell_fetching {
        fr: "a1pa installe Git Bash ({got} sur {of} Mo)\u{a0}: les agents utilisent PowerShell en attendant.",
        en: "a1pa is installing Git Bash ({got} of {of} MB): the agents use PowerShell meanwhile.",
    }
    agent_shell_unpacking {
        fr: "a1pa installe Git Bash\u{a0}: les agents utilisent PowerShell en attendant.",
        en: "a1pa is installing Git Bash: the agents use PowerShell meanwhile.",
    }
    /// Why a try failed, when the words are a1pa's own (the network's and the system's are
    /// quoted as they are).
    failed_fingerprint { fr: "le paquet reçu n'est pas celui publié", en: "the package received is not the published one" }
    failed_unpacked { fr: "le paquet ne s'est pas extrait en entier", en: "the package did not unpack whole" }
    failed_setup { fr: "la préparation de Git for Windows ne s'est pas terminée", en: "Git for Windows' setup did not finish" }
    failed_slow { fr: "une étape a pris beaucoup trop de temps", en: "a step took far too long" }
    agent_shell_failed {
        fr: "Git Bash n'a pas pu être installé ({why})\u{a0}: a1pa réessaiera plus tard, et les agents utilisent PowerShell en attendant.",
        en: "Git Bash could not be installed ({why}): a1pa will try again later, and the agents use PowerShell meanwhile.",
    }
}

/// The line under the choice while Git Bash is not on the machine; None where it is, or where
/// PowerShell is chosen (Git Bash is then of no use to the agents).
pub fn bash_line(shell: AgentShell, state: &GitBash) -> Option<Cow<'static, str>> {
    if shell != AgentShell::Bash {
        return None;
    }
    // Whole megabytes, built for the one line shown: it moves about once a second, not with
    // every piece.
    let mb = |n: u64| (n / 1_000_000).to_string();
    Some(match state {
        GitBash::Ready => return None,
        GitBash::Fetching { got, of } => agent_shell_fetching()
            .replace("{got}", &mb(*got))
            .replace("{of}", &mb(*of))
            .into(),
        GitBash::Unpacking => agent_shell_unpacking().into(),
        GitBash::Failed { why } => agent_shell_failed().replace("{why}", &why_said(why)).into(),
        GitBash::Missing => agent_shell_no_bash().into(),
    })
}

/// Why a try failed, in words: a1pa's own in the interface's language, or the network's and the
/// system's, without the characters that read as machine text. Allocated: the words of the line.
fn why_said(why: &Why) -> String {
    match why {
        Why::Network(words) | Why::System(words) => crate::words::plain(words),
        Why::Fingerprint => failed_fingerprint().into(),
        Why::Unpacked => failed_unpacked().into(),
        Why::Setup => failed_setup().into(),
        Why::Slow => failed_slow().into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_text_has_both_languages_and_the_same_holes() {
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

    #[test]
    fn the_line_under_the_choice_says_what_git_bash_is_doing_only_for_bash() {
        let fetching = GitBash::Fetching {
            got: 23_500_000,
            of: 60_087_472,
        };
        let line = bash_line(AgentShell::Bash, &fetching).unwrap();
        assert!(line.contains("23") && line.contains("60"), "{line}");
        assert_eq!(bash_line(AgentShell::PowerShell, &fetching), None);
        assert_eq!(bash_line(AgentShell::Bash, &GitBash::Ready), None);
        let failed = GitBash::Failed {
            why: Why::Network("timed out".into()),
        };
        assert!(
            bash_line(AgentShell::Bash, &failed)
                .unwrap()
                .contains("timed out")
        );
    }
}
