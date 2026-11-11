//! What the git panel says of a forge (`forge`), in French and in English (AGENTS.md §9); and an
//! issue or a pull request as it joins a message, in English for the model.

use super::{CheckState, ForgeError, ForgeKind, Item, Pr, PrState};

crate::texts! {
    /// The action that creates the branch's pull request.
    pr_create { fr: "Créer la PR", en: "Create the PR" }
    /// Its field's head, while the title and the words under it are written.
    pr_new { fr: "Nouvelle PR, son titre en première ligne", en: "New PR, its title on the first line" }
    pr_send { fr: "Créer", en: "Create" }
    pr_cancel { fr: "Annuler", en: "Cancel" }
    pr_creating { fr: "Création de la PR…", en: "Creating the PR…" }
    pr_writing { fr: "Écriture de la PR…", en: "Writing the PR…" }
    /// `{n}`: its number; `{title}`: its title.
    pr_line { fr: "PR #{n} : {title}", en: "PR #{n}: {title}" }
    pr_open { fr: "ouverte", en: "open" }
    pr_draft { fr: "brouillon", en: "draft" }
    pr_merged { fr: "fusionnée", en: "merged" }
    pr_closed { fr: "fermée", en: "closed" }
    pr_failed_checks { fr: "{n} en échec", en: "{n} failed" }
    pr_running_checks { fr: "{n} en cours", en: "{n} running" }
    pr_passed_checks { fr: "{n} réussis", en: "{n} passed" }
    pr_passed_one { fr: "1 réussi", en: "1 passed" }
    pr_no_checks { fr: "aucun check", en: "no checks" }
    pr_check_failed { fr: "en échec", en: "failed" }
    pr_check_running { fr: "en cours", en: "running" }
    pr_check_passed { fr: "réussi", en: "passed" }
    pr_check_skipped { fr: "ignoré", en: "skipped" }
    pr_open_page { fr: "Ouvrir la PR", en: "Open the PR" }
    /// A check of the pull request: `{name}`, then where it stands.
    pr_check_line { fr: "{name} : {state}", en: "{name}: {state}" }
    /// The button that copies the command which installs or signs in the forge's CLI.
    forge_copy { fr: "Copier la commande", en: "Copy the command" }
    /// `{forge}`: GitHub, GitLab, Gitea; `{command}`: the line that installs its CLI.
    forge_missing { fr: "Pour les issues et les PR, installe le CLI de {forge} : {command}", en: "For issues and PRs, install {forge}'s CLI: {command}" }
    /// `{program}`: the CLI's name, where no one line installs it.
    forge_missing_plain { fr: "Pour les issues et les PR, installe le CLI de {forge} ({program}).", en: "For issues and PRs, install {forge}'s CLI ({program})." }
    forge_signed_out { fr: "Connecte le CLI de {forge} : {command}", en: "Sign {forge}'s CLI in: {command}" }
    forge_too_long { fr: "Le CLI de la forge n'a pas répondu à temps.", en: "The forge's CLI took too long to answer." }
    forge_unreadable { fr: "Le CLI de la forge a répondu sous une forme qu'a1pa ne lit pas.", en: "The forge's CLI answered in a form a1pa does not read." }
    forge_none { fr: "Ce dépôt n'est sur aucune forge connue.", en: "This repository is on no known forge." }
    forge_not_found { fr: "Aucune issue ni PR n°{n}.", en: "No issue or PR #{n}." }
    /// The model had no commit to write a pull request from.
    pr_nothing { fr: "Aucun commit à proposer depuis la branche par défaut.", en: "No commit to propose since the default branch." }
    /// A pull request's text with nothing on its first line.
    pr_no_title { fr: "Écris le titre sur la première ligne.", en: "Write the title on the first line." }
    /// While an issue or a pull request is read to join the draft (`/issue`).
    forge_reading { fr: "Lecture de l'issue ou de la PR n°{n}…", en: "Reading issue or PR #{n}…" }
    /// `/issue` without a number, or with no folder to read it in.
    forge_which { fr: "Donne son numéro : /issue 12", en: "Give its number: /issue 12" }
    forge_no_folder { fr: "Lie un dossier de dépôt à la conversation pour joindre ses issues.", en: "Link a repository's folder to the conversation to attach its issues." }
}

/// Where a pull request stands, in a word.
pub fn state(s: PrState) -> &'static str {
    match s {
        PrState::Open => pr_open(),
        PrState::Draft => pr_draft(),
        PrState::Merged => pr_merged(),
        PrState::Closed => pr_closed(),
    }
}

/// Where a check stands, in a word.
pub fn check(s: CheckState) -> &'static str {
    match s {
        CheckState::Failed => pr_check_failed(),
        CheckState::Running => pr_check_running(),
        CheckState::Passed => pr_check_passed(),
        CheckState::Skipped => pr_check_skipped(),
    }
}

/// A check's line: its name and where it stands. Allocated: made where it is drawn.
pub fn check_line(c: &super::Check) -> String {
    pr_check_line()
        .replace("{name}", &crate::words::plain(&c.name))
        .replace("{state}", check(c.state))
}

/// A pull request's line: its number and title. Allocated: made where it is drawn.
pub fn line(pr: &Pr) -> String {
    pr_line()
        .replace("{n}", &pr.number.to_string())
        .replace("{title}", &crate::words::plain(&pr.title))
}

/// Its state and its checks, said at a glance ("ouverte, 2 en échec, 5 réussis"), the failed
/// first. Allocated: made where it is drawn.
pub fn summary(pr: &Pr) -> String {
    let mut parts = vec![state(pr.state).to_string()];
    let (failed, running, passed) = (
        pr.count(CheckState::Failed),
        pr.count(CheckState::Running),
        pr.count(CheckState::Passed),
    );
    if failed > 0 {
        parts.push(pr_failed_checks().replace("{n}", &failed.to_string()));
    }
    if running > 0 {
        parts.push(pr_running_checks().replace("{n}", &running.to_string()));
    }
    match passed {
        0 => {}
        1 => parts.push(pr_passed_one().to_string()),
        n => parts.push(pr_passed_checks().replace("{n}", &n.to_string())),
    }
    if pr.checks.is_empty() && matches!(pr.state, PrState::Open | PrState::Draft) {
        parts.push(pr_no_checks().to_string());
    }
    parts.join(", ")
}

/// The number `/issue` was given (`12`, `#12`, GitLab's `!12`); None: none.
pub fn number_in(words: &str) -> Option<u64> {
    words.trim().trim_start_matches(['#', '!']).parse().ok()
}

/// Why the forge could not be asked, said with what to do. Allocated: made where it is drawn.
pub fn error(e: &ForgeError) -> String {
    match e {
        ForgeError::NoForge => forge_none().to_string(),
        ForgeError::Missing(kind) => match kind.install() {
            Some(command) => forge_missing()
                .replace("{forge}", kind.name())
                .replace("{command}", command),
            None => forge_missing_plain()
                .replace("{forge}", kind.name())
                .replace("{program}", kind.program()),
        },
        ForgeError::SignedOut(kind) => forge_signed_out()
            .replace("{forge}", kind.name())
            .replace("{command}", kind.sign_in()),
        ForgeError::NotFound(n) => forge_not_found().replace("{n}", &n.to_string()),
        ForgeError::TooLong => forge_too_long().to_string(),
        ForgeError::Unreadable => forge_unreadable().to_string(),
        ForgeError::NoTitle => pr_no_title().to_string(),
        // The CLI's own words, made plain (AGENTS.md §4).
        ForgeError::Failed(why) => crate::words::plain(why),
    }
}

/// An issue or a pull request as it joins a message (English, for the model): its name, then its
/// words. The file's name, then its text.
pub fn joined(kind: ForgeKind, item: &Item) -> (String, String) {
    let what = if item.pr { "PR" } else { "Issue" };
    // Allocated: the file's name and text, once per item joined.
    let name = format!("{what} {}, {}.md", item.number, file_safe(&item.title));
    let text = format!(
        "{what} #{} on {} ({}): {}\n{}\n\n{}\n",
        item.number,
        kind.name(),
        item.state,
        item.title.trim(),
        item.url,
        item.body.trim()
    );
    (name, text)
}

/// A title as a file's name can hold it: no separator nor character a system refuses, 60
/// characters at most.
fn file_safe(title: &str) -> String {
    // Collected, then trimmed into the name kept (once per item joined).
    let clean: String = title
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => ' ',
            c if c.is_control() => ' ',
            c => c,
        })
        .take(60)
        .collect();
    clean.trim().trim_end_matches('.').to_string()
}

#[cfg(test)]
mod tests {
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
        for (name, fr, en) in super::ALL {
            assert_eq!(holes(fr), holes(en), "{name}");
        }
    }
}
