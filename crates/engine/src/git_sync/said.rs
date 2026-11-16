//! What a sync came to, in words, in French and in English (AGENTS.md §9), the same in every
//! interface: the git panel's line, and the line under the composer of the repository's
//! conversations, in the window and the terminal.

use serde::{Deserialize, Serialize};

/// What a sync came to, as every interface says it (`line`). Cloned into the event that tells
/// every interface (`EngineEvent::Synced`), which the panel's end keeps too.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SyncSaid {
    /// It went through: integrated or not, pushed or not (the branch's first push: published),
    /// with the conflicts a model resolved, the files kept both ways, and those one side had
    /// deleted, kept as the other had them.
    Synced {
        integrated: bool,
        pushed: bool,
        published: bool,
        resolved: usize,
        both: Vec<String>,
        kept: Vec<String>,
    },
    /// The remote moved on, but changes to followed files are under way: integrated once they
    /// are committed.
    Changes,
    /// The branch was rewritten since it went to the remote: pushing it over the remote's waits
    /// for the user.
    Rewritten,
    /// The repository signs its commits: integrating waits for the user's own Pull.
    Signs,
    /// The last commit is unusually large: it is pushed on the user's gesture.
    Unusual,
    /// What would go holds conflict markers: it is pushed on the user's gesture.
    Markers,
    /// A hook of the user's said no (its name): sent back to the agent of the conversation, or
    /// to nobody (no agent to fix it).
    Hook { hook: String, sent: bool },
    /// The remote asks the user to sign in: their own push does, with their windows.
    SignIn,
    /// The network stopped it (git's words): tried again a while later.
    Offline(String),
    /// The conflicts could not all be settled (why, in a few words): the integration was taken
    /// back, nothing is left halfway.
    Unsettled(String),
    /// The integration stays under way, as it is: giving it up would have lost what was written
    /// since (a conflict resolved by hand), or git refused (its words in the detail). The user
    /// finishes it or gives it up; the sync waits for that.
    Halfway,
    /// The user stopped it: its integration, when one was halfway, taken back.
    Stopped,
    /// Files someone wrote while giving the integration up held them (a1pa closed halfway, then
    /// an editor saved them): theirs stayed, the version held went beside each (the file, where
    /// its held version is).
    Beside(Vec<(String, String)>),
    /// What giving the integration up held is not all written back yet (this file): its copy
    /// waits in the git folder, written back at the next look.
    NotBack(String),
    /// Not synced, in git's words.
    Failed(String),
    /// Taken back by the user.
    Undone,
}

impl SyncSaid {
    /// Whether nothing was done (a branch that follows a local one, nothing to send): said
    /// nowhere, what was said before stays.
    pub fn did_nothing(&self) -> bool {
        matches!(
            self,
            SyncSaid::Synced {
                integrated: false,
                pushed: false,
                published: false,
                resolved: 0,
                both,
                kept,
            } if both.is_empty() && kept.is_empty()
        )
    }

    /// Whether it is worth a line under the composer: a plain push says nothing there, nor the
    /// user's own Stop (the panel they stopped it from says it).
    pub fn worth_a_line(&self) -> bool {
        !matches!(
            self,
            SyncSaid::Synced {
                integrated: false,
                published: false,
                resolved: 0,
                both,
                kept,
                ..
            } if both.is_empty() && kept.is_empty()
        ) && *self != SyncSaid::Stopped
    }

    /// Whether it asks something of the user (said with its action, never as a passing line).
    pub fn asks(&self) -> bool {
        matches!(
            self,
            SyncSaid::Rewritten
                | SyncSaid::Signs
                | SyncSaid::Unusual
                | SyncSaid::Markers
                | SyncSaid::SignIn
                | SyncSaid::Hook { sent: false, .. }
                | SyncSaid::Unsettled(_)
                | SyncSaid::Halfway
                | SyncSaid::Beside(_)
                | SyncSaid::NotBack(_)
                | SyncSaid::Failed(_)
        )
    }
}

crate::texts! {
    copy_changed {
        fr: "La copie a changé depuis la demande d'intégration. Rien de nouveau n'a été intégré ; relance Intégrer pour prendre son nouvel état.",
        en: "The copy changed since the integration request. No new work was integrated; run Integrate again to use its new state.",
    }
    /// The setting, in the git panel's menu and the palettes.
    setting { fr: "Synchroniser après chaque commit", en: "Sync after each commit" }
    /// The palettes' gesture that turns it off.
    stop_syncing {
        fr: "Ne plus synchroniser après chaque commit",
        en: "Stop syncing after each commit",
    }
    /// The main button of the panel while a sync works.
    fetching { fr: "Récupération…", en: "Fetching…" }
    pushing { fr: "Envoi…", en: "Pushing…" }
    integrating { fr: "Intégration…", en: "Integrating…" }
    resolving {
        fr: "Résolution de {file}… ({at} sur {of})",
        en: "Resolving {file}… ({at} of {of})",
    }
    integrated_pushed { fr: "Intégré et poussé", en: "Integrated and pushed" }
    integrated { fr: "Intégré", en: "Integrated" }
    pushed { fr: "Poussé", en: "Pushed" }
    published { fr: "Branche publiée", en: "Branch published" }
    one_resolved { fr: "1 conflit résolu", en: "1 conflict resolved" }
    many_resolved { fr: "{n} conflits résolus", en: "{n} conflicts resolved" }
    one_both {
        fr: "{file} gardé des deux côtés",
        en: "{file} kept both ways",
    }
    many_both {
        fr: "{n} fichiers gardés des deux côtés",
        en: "{n} files kept both ways",
    }
    one_kept {
        fr: "{file} gardé, supprimé de l'autre côté",
        en: "{file} kept, deleted on the other side",
    }
    many_kept {
        fr: "{n} fichiers gardés, supprimés de l'autre côté",
        en: "{n} files kept, deleted on the other side",
    }
    /// Between the parts of one line.
    apart { fr: ", ", en: ", " }
    changes {
        fr: "Le distant a avancé : intégré une fois les modifications commitées.",
        en: "The remote moved on: integrated once the changes are committed.",
    }
    rewritten {
        fr: "Branche réécrite : la pousser remplacerait celle du distant.",
        en: "Branch rewritten: pushing it would replace the remote's.",
    }
    signs {
        fr: "Les commits de ce dépôt sont signés : intègre avec Pull, puis pousse.",
        en: "This repository signs its commits: integrate with Pull, then push.",
    }
    unusual {
        fr: "Dernier commit inhabituel : il part sur ton geste, avec Push.",
        en: "Unusual last commit: it goes on your gesture, with Push.",
    }
    markers {
        fr: "Des marques de conflit dans ce qui partirait : il part sur ton geste, avec Push.",
        en: "Conflict markers in what would go: it goes on your gesture, with Push.",
    }
    /// The gesture that pushes a rewritten branch over the remote's.
    push_over { fr: "Pousser par-dessus", en: "Push over it" }
    hook_sent {
        fr: "Le crochet {hook} a refusé : renvoyé à l'agent.",
        en: "The {hook} hook said no: sent back to the agent.",
    }
    hook_kept {
        fr: "Le crochet {hook} a refusé, rien n'est poussé.",
        en: "The {hook} hook said no, nothing was pushed.",
    }
    sign_in {
        fr: "Le distant demande une connexion : ton propre push la fait.",
        en: "The remote asks you to sign in: your own push does it.",
    }
    offline {
        fr: "Distant injoignable, nouvel essai dans quelques minutes.",
        en: "The remote is out of reach, trying again in a few minutes.",
    }
    unsettled {
        fr: "Conflits non résolus, rien n'est intégré : {why}",
        en: "Conflicts not resolved, nothing was integrated: {why}",
    }
    unsettled_plain {
        fr: "Conflits non résolus, rien n'est intégré.",
        en: "Conflicts not resolved, nothing was integrated.",
    }
    halfway {
        fr: "Intégration laissée en cours, pour ne rien perdre de ce qui a été écrit depuis.",
        en: "Integration left under way, so nothing written since is lost.",
    }
    stopped { fr: "Synchronisation arrêtée", en: "Sync stopped" }
    one_beside {
        fr: "{file} a changé entre-temps, l'ancienne version est dans {beside}.",
        en: "{file} changed meanwhile, the earlier version is in {beside}.",
    }
    many_beside {
        fr: "{n} fichiers ont changé entre-temps, l'ancienne version de chacun est à côté.",
        en: "{n} files changed meanwhile, the earlier version of each is beside it.",
    }
    /// Git past its time and ended (a status of a very large repository, a network drive).
    git_too_long {
        fr: "git a mis trop de temps à répondre",
        en: "git took too long to answer",
    }
    not_back {
        fr: "{file} pas encore remis en place, il attend dans .git/a1pa-sync-held.",
        en: "{file} not put back yet, it waits in .git/a1pa-sync-held.",
    }
    /// The gesture that stops a sync at work, over the panel's main button and in the palette.
    stop { fr: "Arrêter la synchronisation", en: "Stop the sync" }
    failed { fr: "Pas synchronisé : {why}", en: "Not synced: {why}" }
    undone { fr: "Synchronisation annulée", en: "Sync undone" }
    /// The gesture, in the panel's line and the palette.
    undo { fr: "Annuler la synchronisation", en: "Undo the sync" }
    /// What it does once the sync pushed, said beside the gesture.
    undo_pushed {
        fr: "Un commit par-dessus remet le distant comme avant : ce qui y est parti en est retiré.",
        en: "A commit on top puts the remote back as it was: what went there is taken off.",
    }
    /// The detail's heads.
    resolved_by { fr: "Résolus par {model}", en: "Resolved by {model}" }
    beside { fr: "{file}, la version distante dans {beside}", en: "{file}, the remote's in {beside}" }
    kept_one_side { fr: "{file}, la version qui restait", en: "{file}, the version left" }
    /// Why the conflicts were not settled, in a few words.
    why_left { fr: "{file} est resté en conflit", en: "{file} stayed in conflict" }
    no_model { fr: "aucun modèle pour les résoudre", en: "no model to resolve them" }
    models_at_limit {
        fr: "les modèles sont à leur limite d'usage",
        en: "the models are at their usage limit",
    }
    signed_out { fr: "{name} est déconnecté", en: "{name} is signed out" }
    no_credit { fr: "{name} n'a plus de crédit", en: "{name} is out of credit" }
    models_down {
        fr: "aucun modèle ne répond pour l'instant",
        en: "no model answers for now",
    }
    too_long { fr: "trop long pour les modèles", en: "too long for the models" }
}

/// Why no model resolved the conflicts, in a few words.
pub fn failure_words(f: &crate::commit_msg::Failure) -> String {
    use crate::commit_msg::Failure;
    match f {
        Failure::NoConnector | Failure::Nothing => no_model().to_string(),
        Failure::Limit(_) => models_at_limit().to_string(),
        Failure::SignedOut(name) => signed_out().replace("{name}", name),
        Failure::Credit(name) => no_credit().replace("{name}", name),
        Failure::Down => models_down().to_string(),
        Failure::Cut => too_long().to_string(),
        // Owned: the line keeps them.
        Failure::Refused(words) | Failure::Git(words) => words.clone(),
    }
}

/// The line that says it, in the interface's language.
pub fn line(said: &SyncSaid) -> String {
    let fill = |text: &str, key: &str, value: &str| text.replace(key, value);
    match said {
        SyncSaid::Synced {
            integrated,
            pushed,
            published,
            resolved,
            both,
            kept,
        } => {
            let head = match (*published, *integrated, *pushed) {
                (true, ..) => self::published(),
                (_, true, true) => integrated_pushed(),
                (_, true, false) => self::integrated(),
                _ => self::pushed(),
            };
            // Allocated: the line, a few parts once.
            let mut parts = vec![head.to_string()];
            match resolved {
                0 => {}
                1 => parts.push(one_resolved().to_string()),
                n => parts.push(many_resolved().replace("{n}", &n.to_string())),
            }
            match both.as_slice() {
                [] => {}
                // Its name: the detail gives its path.
                [file] => {
                    let name = file.rsplit('/').next().unwrap_or(file);
                    parts.push(fill(one_both(), "{file}", name));
                }
                many => parts.push(many_both().replace("{n}", &many.len().to_string())),
            }
            match kept.as_slice() {
                [] => {}
                [file] => {
                    let name = file.rsplit('/').next().unwrap_or(file);
                    parts.push(fill(one_kept(), "{file}", name));
                }
                many => parts.push(many_kept().replace("{n}", &many.len().to_string())),
            }
            parts.join(apart())
        }
        SyncSaid::Changes => changes().to_string(),
        SyncSaid::Rewritten => rewritten().to_string(),
        SyncSaid::Signs => signs().to_string(),
        SyncSaid::Unusual => unusual().to_string(),
        SyncSaid::Markers => markers().to_string(),
        SyncSaid::Hook { hook, sent: true } => fill(hook_sent(), "{hook}", hook),
        SyncSaid::Hook { hook, sent: false } => fill(hook_kept(), "{hook}", hook),
        SyncSaid::SignIn => sign_in().to_string(),
        SyncSaid::Offline(_) => offline().to_string(),
        SyncSaid::Unsettled(why) if why.is_empty() => unsettled_plain().to_string(),
        SyncSaid::Unsettled(why) => fill(unsettled(), "{why}", &crate::words::plain(why)),
        SyncSaid::Halfway => halfway().to_string(),
        SyncSaid::Stopped => stopped().to_string(),
        SyncSaid::Beside(files) => match files.as_slice() {
            [(file, beside)] => one_beside()
                .replace("{file}", file)
                .replace("{beside}", beside),
            many => many_beside().replace("{n}", &many.len().to_string()),
        },
        SyncSaid::NotBack(file) => fill(not_back(), "{file}", file),
        SyncSaid::Failed(why) => fill(failed(), "{why}", &crate::words::plain(first(why))),
        SyncSaid::Undone => undone().to_string(),
    }
}

/// The first line of git's words that says what happened (not the remote's address a push
/// starts with, nor one of git's hints).
fn first(words: &str) -> &str {
    words
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with("To ") && !l.starts_with("hint:"))
        .unwrap_or(words)
}

/// A file kept both ways, as the detail says it.
pub fn kept(file: &str, beside: Option<&str>) -> String {
    match beside {
        Some(b) => self::beside()
            .replace("{file}", file)
            .replace("{beside}", b),
        None => kept_one_side().replace("{file}", file),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sync says what it did in one line, its parts in order; a plain push is worth no line
    /// under the composer.
    #[test]
    fn a_sync_says_what_it_did_in_one_line() {
        crate::lang::tests_here(Some(crate::lang::Lang::En));
        let synced = |integrated, resolved, both: &[&str], kept: &[&str]| SyncSaid::Synced {
            integrated,
            pushed: true,
            published: false,
            resolved,
            both: both.iter().map(|b| b.to_string()).collect(),
            kept: kept.iter().map(|k| k.to_string()).collect(),
        };
        assert_eq!(line(&synced(true, 0, &[], &[])), "Integrated and pushed");
        assert_eq!(
            line(&synced(true, 2, &["logo.png"], &["src/old.rs"])),
            "Integrated and pushed, 2 conflicts resolved, logo.png kept both ways, old.rs kept, \
             deleted on the other side"
        );
        assert!(!synced(false, 0, &[], &[]).worth_a_line());
        assert!(synced(true, 0, &[], &[]).worth_a_line());
        assert!(!SyncSaid::Stopped.worth_a_line(), "the user's own Stop");
        assert_eq!(
            line(&SyncSaid::Failed("non-fast-forward\nhint".into())),
            "Not synced: non-fast-forward"
        );
    }

    #[test]
    fn both_languages_carry_the_same_placeholders() {
        let holes = |s: &str| -> Vec<String> {
            let mut v: Vec<String> = s
                .split('{')
                .skip(1)
                .filter_map(|p| p.split_once('}').map(|(h, _)| h.to_string()))
                .collect();
            v.sort();
            v
        };
        for (name, fr, en) in super::ALL {
            assert_eq!(holes(fr), holes(en), "{name}");
        }
    }
}
