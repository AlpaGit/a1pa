//! In production or in development (item 54 of the list of reprises): what the user said of a
//! project (`ProjectState::dev`) and of a conversation (`Meta::unreleased`), never guessed; the
//! conversation's word narrows a cutover to its feature in a project in production. It decides
//! which hard cutover skill each turn takes (`skills::Cutover`), and the calm reminder the
//! interfaces show while one is on, the same words in each.

use std::path::{Path, PathBuf};

use crate::Engine;
use crate::conversations::Meta;
use crate::projects::{ProjectState, Projects};
use crate::skills::Cutover;

/// What is in production for a conversation in folders `folders` whose feature is not yet in
/// production (`unreleased`, its own word or that of the conversation that launched it): every
/// folder's project in development, all of it a hard cutover; else its feature, in what it
/// works on; else nothing. A project in development speaks over the conversation's word, which
/// only narrows a cutover in a project in production. Without folders there is no project, and
/// nothing is a hard cutover: the skills speak of a project and its main branch.
pub fn of(projects: &Projects, folders: &[PathBuf], unreleased: bool) -> Cutover {
    if folders.is_empty() {
        return Cutover::None;
    }
    let dev = folders
        .iter()
        .all(|f| projects.states.get(projects.of(f)).is_some_and(|s| s.dev));
    match (dev, unreleased) {
        (true, _) => Cutover::Project,
        (false, true) => Cutover::Feature,
        (false, false) => Cutover::None,
    }
}

/// Whether conversation `m` or one of those that launched it, up its chain, is marked as a
/// feature not yet in production: the work it was given is that feature's.
pub(crate) fn launched_unreleased(convs: &crate::conversations::Conversations, m: &Meta) -> bool {
    unreleased_in(|id| convs.get(id), m)
}

impl Engine {
    /// Conversation `id`'s feature is not yet in production (`on`), or as its project: from its
    /// agent's next call on, the hard cutover's skill follows.
    pub fn set_unreleased(&self, id: &str, on: bool) {
        self.inner.convs.lock().update(id, |m| m.unreleased = on);
        self.inner.emit_conversations();
    }

    /// The project of folder `key` (or project `key` itself) in development (`dev`), or in
    /// production: the rest of what was said of it stays as the engine has it, whatever copy the
    /// front end that asks holds (a phone that has not heard of it yet).
    pub fn set_project_dev(&self, key: &Path, dev: bool) {
        let projects = self.inner.projects.get();
        // Owned: the key outlives the copy of the projects it is read from.
        let key = projects.of(key).to_path_buf();
        let state = ProjectState {
            dev,
            ..projects.state(&key)
        };
        self.set_project(&key, state);
    }
}

/// What is in production for a conversation, as each interface's menus and reminder say it.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Production {
    /// Its distinct projects, each with whether it is in development (`projects_of`).
    pub projects: Vec<(PathBuf, bool)>,
    pub cut: Cutover,
    /// Its own mark, and whether a mark comes from a conversation that launched it (shown, not
    /// turned there).
    pub own: bool,
    pub inherited: bool,
}

/// What is in production for conversation `m` (None: none shown), the conversations found by
/// `get` (a front end's list), as `skills_of` judges it for its turns.
pub fn production<'a>(
    projects: &Projects,
    get: impl Fn(&str) -> Option<&'a Meta>,
    m: Option<&'a Meta>,
) -> Production {
    let Some(m) = m else {
        return Production::default();
    };
    let unreleased = unreleased_in(get, m);
    Production {
        projects: projects_of(projects, &m.folders),
        cut: of(projects, &m.folders, unreleased),
        own: m.unreleased,
        inherited: unreleased && !m.unreleased,
    }
}

/// The distinct projects of `folders`, in their order, each with whether the user said it is in
/// development: the menus offer each its own two rows. Allocated: a few keys, once per menu.
pub fn projects_of(projects: &Projects, folders: &[PathBuf]) -> Vec<(PathBuf, bool)> {
    let mut out: Vec<(PathBuf, bool)> = Vec::new();
    for f in folders {
        let key = projects.of(f);
        if !out.iter().any(|(k, _)| k == key) {
            let dev = projects.states.get(key).is_some_and(|s| s.dev);
            // Owned: the menu keeps the key a gesture acts on.
            out.push((key.to_path_buf(), dev));
        }
    }
    out
}

/// Whether conversation `m` or one of those that launched it, up its chain, is marked as a
/// feature not yet in production, the conversations found by `get` (a front end's list): what
/// the engine's skills go by (`launched_unreleased`), for the reminder and the menus.
pub fn unreleased_in<'a>(get: impl Fn(&str) -> Option<&'a Meta>, m: &'a Meta) -> bool {
    let mut at = Some(m);
    // A few steps at most: a chain of launches is short, and a loop never runs forever.
    for _ in 0..16 {
        let Some(m) = at else { return false };
        if m.unreleased {
            return true;
        }
        at = m.launched_by.as_deref().and_then(&get);
    }
    false
}

/// The words, in French and in English (AGENTS.md §9), the same in each interface (the phone's
/// page has them under `cutover.`).
pub mod said {
    /// The texts of this module, as functions in the interface's language, and the same table
    /// by name for the phone's page.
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
        /// The project's two states, in the folder's menu and the palettes.
        in_production { fr: "En production", en: "In production" }
        in_development { fr: "En développement", en: "In development" }
        /// The conversation's choice, in the folder's menu under its heading.
        unreleased { fr: "Feature pas encore en production", en: "Feature not yet in production" }
        /// Its mark when it comes from the conversation that launched it: shown, not toggled.
        inherited { fr: "Suit la conversation qui l'a lancée", en: "Follows the conversation that launched it" }
        this_conversation { fr: "Cette conversation", en: "This conversation" }
        /// The gestures, found by their words in the palettes.
        mark_dev { fr: "Marquer le projet en développement", en: "Mark the project as in development" }
        mark_prod { fr: "Marquer le projet en production", en: "Mark the project as in production" }
        mark_as_project { fr: "Conversation comme le projet", en: "Conversation as the project" }
        /// Where the hard cutover's skills show in the skills' settings: no mode of their own.
        follows { fr: "Suit le projet et la conversation", en: "Follows the project and the conversation" }
        /// The calm reminder near the composer while one is on.
        reminder_dev { fr: "Projet en développement : changements en hardcutover", en: "Project in development: changes by hardcutover" }
        reminder_feature { fr: "Feature pas encore en production : hardcutover pour ce qu'elle a introduit", en: "Feature not yet in production: hardcutover for what it introduced" }
    }
}

/// The reminder for `cut` (None: nothing is said).
pub fn reminder(cut: Cutover) -> Option<&'static str> {
    match cut {
        Cutover::None => None,
        Cutover::Project => Some(said::reminder_dev()),
        Cutover::Feature => Some(said::reminder_feature()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::projects::ProjectState;

    #[test]
    fn the_conversation_speaks_over_a_project_in_production() {
        let folder = PathBuf::from("D:/work/shop");
        let mut projects = Projects::default();
        let folders = std::slice::from_ref(&folder);
        assert_eq!(
            of(&projects, folders, false),
            Cutover::None,
            "in production at first"
        );
        assert_eq!(of(&projects, folders, true), Cutover::Feature);
        assert_eq!(
            of(&projects, &[], true),
            Cutover::None,
            "no project, no cutover"
        );
        // Cloned: the test's map keeps its key.
        projects.states.insert(
            folder.clone(),
            ProjectState {
                dev: true,
                ..ProjectState::default()
            },
        );
        assert_eq!(of(&projects, folders, false), Cutover::Project);
        assert_eq!(of(&projects, folders, true), Cutover::Project, "all of it");
        // Another folder whose project is in production keeps its compatibility.
        let both = [folder.clone(), PathBuf::from("D:/work/api")];
        assert_eq!(of(&projects, &both, false), Cutover::None);
        assert_eq!(of(&projects, &both, true), Cutover::Feature);
    }

    /// A conversation launched by one whose feature is not yet in production follows it, shown
    /// as such; a second folder's project is offered on its own, with its own word.
    #[test]
    fn a_launched_conversation_follows_and_each_project_says_its_own() {
        let meta = |json: serde_json::Value| -> Meta {
            let mut base = serde_json::json!({"id": "c", "created": 1, "updated": 1});
            if let (Some(b), Some(extra)) = (base.as_object_mut(), json.as_object()) {
                b.extend(extra.clone());
            }
            serde_json::from_value(base).expect("a meta")
        };
        let parent =
            meta(serde_json::json!({"id": "p", "folders": ["D:/w/shop"], "unreleased": true}));
        let child = meta(
            serde_json::json!({"id": "k", "folders": ["D:/w/shop", "D:/w/api"], "launched_by": "p"}),
        );
        let mut projects = Projects::default();
        projects.states.insert(
            PathBuf::from("D:/w/api"),
            ProjectState {
                dev: true,
                ..ProjectState::default()
            },
        );
        let get = |id: &str| [&parent, &child].into_iter().find(|m| m.id == id);
        let p = production(&projects, get, Some(&child));
        assert_eq!(
            p,
            Production {
                projects: vec![
                    (PathBuf::from("D:/w/shop"), false),
                    (PathBuf::from("D:/w/api"), true)
                ],
                cut: Cutover::Feature,
                own: false,
                inherited: true,
            }
        );
        assert!(!production(&projects, get, Some(&parent)).inherited);
    }

    #[test]
    fn both_languages_carry_the_same_placeholders() {
        for (name, fr, en) in said::WORDS {
            let holes = |s: &str| s.matches('{').count();
            assert_eq!(holes(fr), holes(en), "{name}");
        }
    }
}
