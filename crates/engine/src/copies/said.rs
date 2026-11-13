//! A conversation's copy in words, in French and in English (AGENTS.md §9), the same in every
//! interface (`phone::web` gives them under `copies.`).

use super::{CopyFailed, CopyFrom, Made, StepFailed, StepWhy};

/// The texts of this module, as functions in the interface's language, and the same table by name
/// for the phone's page.
macro_rules! words {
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

words! {
    /// The gesture, in the folder's menu and the palettes.
    work_in_copy { fr: "Travailler dans une copie", en: "Work in a copy" }
    /// What it does, beside the gesture.
    work_in_copy_about { fr: "Sa propre branche", en: "Its own branch" }
    /// Said while the copy is made.
    making { fr: "Copie du dépôt…", en: "Copying the repository…" }
    /// Said once it is made.
    made { fr: "Dans une copie, sur {branch}", en: "In a copy, on {branch}" }
    /// Why it could not be made.
    not_repo {
        fr: "Ce dossier n'est pas dans un dépôt git.",
        en: "This folder is in no git repository.",
    }
    no_commit {
        fr: "Ce dépôt n'a encore aucun commit à copier.",
        en: "This repository has no commit to copy yet.",
    }
    said_already {
        fr: "Une copie se fait avant le premier message de la conversation.",
        en: "A copy is made before the conversation's first message.",
    }
    no_git { fr: "git n'est pas installé.", en: "git is not installed." }
    no_branch {
        fr: "Aucune branche {branch}, ni ici ni sur le distant.",
        en: "No branch {branch}, here or on the remote.",
    }
    /// A copy's setup steps that failed, under the composer.
    setup_failed {
        fr: "La préparation de la copie n'a pas tout fait : {steps}",
        en: "The copy's setup did not do everything: {steps}",
    }
    /// A pull request from a fork: its setup waits.
    held {
        fr: "Cette pull request vient d'un fork : sa préparation attend ton accord.",
        en: "This pull request comes from a fork: its setup waits for your word.",
    }
    /// The action that gives it.
    prepare { fr: "Préparer", en: "Prepare" }
    /// Said while it runs.
    preparing { fr: "Préparation de la copie…", en: "Preparing the copy…" }
    /// Said once it ran with no failure.
    prepared { fr: "Copie préparée.", en: "Copy prepared." }
    /// The setting.
    tidy { fr: "Ranger une copie après sa fusion", en: "Tidy a copy once merged" }
    tidy_body {
        fr: "Une copie dont la pull request est fusionnée, ou qui vient d'être intégrée, et qui ne garde rien de plus, part : la conversation revient au dépôt et va dans les Rangées.",
        en: "A copy whose pull request is merged, or that was just integrated, and that holds nothing more, goes: the conversation comes back to the repository and to the settled ones.",
    }
    /// The setting, in the terminal's palette.
    tidy_on { fr: "Ranger les copies après leur fusion", en: "Tidy copies once merged" }
    tidy_off {
        fr: "Ne plus ranger les copies après leur fusion",
        en: "Stop tidying copies once merged",
    }
    /// A copy left behind with work in it, in the palette.
    left { fr: "Copie laissée : {name}", en: "Copy left behind: {name}" }
    /// The slash command's words, when they name nothing.
    which {
        fr: "Écris /copie, /copie une-branche ou /copie #12.",
        en: "Type /copy, /copy a-branch or /copy #12.",
    }
    failed { fr: "La copie n'a pas pu être faite : {why}", en: "The copy could not be made: {why}" }
    /// Why a setup step did not go through.
    step_exit { fr: "{line} : sortie {code}", en: "{line}: exit {code}" }
    step_ended { fr: "{line} : arrêtée", en: "{line}: ended" }
    step_too_long { fr: "{line} : trop longue, arrêtée", en: "{line}: ran too long, ended" }
    step_start { fr: "{line} : ne démarre pas ({why})", en: "{line}: did not start ({why})" }
    step_unreadable { fr: "{line} illisible ({why})", en: "{line} could not be read ({why})" }
    step_lost { fr: "la préparation s'est arrêtée en route", en: "the setup stopped on its way" }
    /// A step's reason and the last line it wrote.
    step_said { fr: "{step} ({said})", en: "{step} ({said})" }
    /// Between two steps.
    steps_apart { fr: " ; ", en: "; " }
    failed_plain { fr: "La copie n'a pas pu être faite.", en: "The copy could not be made." }
    /// A copy given back that could not be made again (git's words): the next start tries again.
    not_made_again {
        fr: "La copie n'a pas pu être refaite : {why}",
        en: "The copy could not be made again: {why}",
    }
}

/// What the line says of a copy's work nobody asked for (Undo, the start).
pub fn aside_line(a: &super::Aside) -> String {
    match a {
        super::Aside::Setup(failed) => prepared_line(&Ok(failed.clone())),
        // Allocated: the line, once.
        super::Aside::NotMadeAgain(why) => {
            not_made_again().replace("{why}", &crate::words::plain(why))
        }
    }
}

/// What the line under the composer says of a copy made: its setup's failures first, else its
/// branch (a held setup has its own line, with Prepare).
pub fn made_line(m: &Made) -> String {
    if !m.failed.is_empty() {
        // Allocated: the line, once.
        return setup_failed().replace("{steps}", &steps(&m.failed));
    }
    // Allocated: as above.
    made().replace("{branch}", &m.copy.branch)
}

/// What the line says once a held setup ran: its failures, or that it went through.
pub fn prepared_line(ran: &Result<Vec<StepFailed>, CopyFailed>) -> String {
    match ran {
        // Owned: as above.
        Ok(failed) if failed.is_empty() => prepared().to_string(),
        // Allocated: as above.
        Ok(failed) => setup_failed().replace("{steps}", &steps(failed)),
        Err(why) => failure(why),
    }
}

/// The steps that failed, one after the other.
fn steps(failed: &[StepFailed]) -> String {
    // Allocated: each step's words, joined once.
    let each: Vec<String> = failed.iter().map(step).collect();
    each.join(steps_apart())
}

/// A step that failed, in words: its line, why, and the last line it wrote.
pub fn step(f: &StepFailed) -> String {
    // Allocated: the words, once per step that failed.
    let what = match &f.why {
        StepWhy::Exit(Some(code)) => step_exit()
            .replace("{line}", &f.line)
            .replace("{code}", &code.to_string()),
        StepWhy::Exit(None) => step_ended().replace("{line}", &f.line),
        StepWhy::TooLong => step_too_long().replace("{line}", &f.line),
        StepWhy::Start(why) => step_start()
            .replace("{line}", &f.line)
            .replace("{why}", &crate::words::plain(why)),
        StepWhy::Unreadable(why) => step_unreadable()
            .replace("{line}", &f.line)
            .replace("{why}", &crate::words::plain(why)),
        // Owned: as above.
        StepWhy::Lost => step_lost().to_string(),
    };
    match &f.said {
        // Allocated: as above.
        Some(said) => step_said()
            .replace("{step}", &what)
            .replace("{said}", &crate::words::plain(said)),
        None => what,
    }
}

/// A copy left behind, as the palette names it: its repository's name and its own
/// (`copies/<repository>-<hash>/<name>`), "shop (calm-heron)".
pub fn left_line(path: &std::path::Path) -> String {
    fn name(p: Option<&std::path::Path>) -> std::borrow::Cow<'_, str> {
        p.and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy())
            .unwrap_or_default()
    }
    let group = name(path.parent());
    // The group's name less its hash (eight hex digits after the last hyphen).
    let repo = match group.rsplit_once('-') {
        Some((repo, hash)) if hash.len() == 8 && hash.chars().all(|c| c.is_ascii_hexdigit()) => {
            repo
        }
        _ => &group,
    };
    // Allocated: the entry's words, once per palette opened.
    left().replace("{name}", &format!("{repo} ({})", name(Some(path))))
}

/// What `/copy` makes from its words: nothing, a new branch; `#12`, a pull request; a word, a
/// branch that exists. None: more than one word.
pub fn from_words(words: &str) -> Option<CopyFrom> {
    let w = words.trim();
    if w.is_empty() {
        return Some(CopyFrom::New);
    }
    if w.split_whitespace().nth(1).is_some() {
        return None;
    }
    // `#12` names a pull request; a word, digits too, a branch.
    Some(match w.strip_prefix('#').map(str::parse::<u64>) {
        Some(Ok(number)) => CopyFrom::Pr(number),
        // Owned: the command carries it.
        _ => CopyFrom::Branch(w.to_string()),
    })
}

/// Why a copy could not be made, in a line.
pub fn failure(f: &CopyFailed) -> String {
    match f {
        // Owned: the line the interface shows.
        CopyFailed::NotRepo => not_repo().to_string(),
        CopyFailed::NoCommit => no_commit().to_string(),
        CopyFailed::Said => said_already().to_string(),
        // Allocated: the line, once.
        CopyFailed::NoBranch(b) => no_branch().replace("{branch}", b),
        CopyFailed::Forge(e) => crate::forge::said::error(e),
        // No words: no answer came.
        CopyFailed::Git(why) if why.trim().is_empty() => failed_plain().to_string(),
        // Allocated: the line, once.
        // Git's words, made plain (AGENTS.md §4).
        CopyFailed::Git(why) => failed().replace("{why}", &crate::words::plain(why.trim())),
    }
}
