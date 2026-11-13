//! The agent's own list of what it does in the turn at work (`alpaa_core::todos`): told to the
//! interfaces as `EngineEvent::Todos`, shown as a discreet card checked as it goes, the same
//! words in each interface (`phone::web` gives them under `todos.`).

use std::ops::Range;

use alpaa_core::{Todo, TodoState};

/// The most steps an unfolded card shows: a long list keeps the reply in sight.
pub const MOST: usize = 6;

/// The steps a card shows, and how many follow unshown, the same in each interface. Folded:
/// the step at work, else the next to do (none once all are done). Unfolded: every step up to
/// `MOST`; past it, `MOST` steps from the last one done before the first left to do (those done
/// before it are in the head's count), and how many come after.
pub fn shown(todos: &[Todo], open: bool) -> (Range<usize>, usize) {
    if !open {
        let at = todos
            .iter()
            .position(|t| t.state == TodoState::Doing)
            .or_else(|| todos.iter().position(|t| t.state == TodoState::Pending));
        return (at.map_or(0..0, |k| k..k + 1), 0);
    }
    if todos.len() <= MOST {
        return (0..todos.len(), 0);
    }
    let first = todos
        .iter()
        .position(|t| t.state != TodoState::Done)
        .unwrap_or(todos.len());
    let start = first.saturating_sub(1).min(todos.len() - MOST);
    (start..start + MOST, todos.len() - start - MOST)
}

/// The card's words, in French and in English (AGENTS.md §9).
pub mod said {
    /// The texts of this module, as functions in the interface's language, and the same table
    /// by name for the phone's page.
    macro_rules! words {
        ($($name:ident { fr: $fr:expr, en: $en:expr $(,)? })*) => {
            $(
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
        todos_head { fr: "Tâches, {done} sur {all}", en: "Tasks, {done} of {all}" }
        todos_fold { fr: "Replier la liste", en: "Fold the list" }
        todos_unfold { fr: "Déplier la liste", en: "Unfold the list" }
        todos_more { fr: "et {n} de plus", en: "and {n} more" }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_shows_its_step_at_work_and_keeps_a_long_list_short() {
        let list = |states: &[TodoState]| -> Vec<Todo> {
            states
                .iter()
                .map(|&state| Todo {
                    text: "x".into(),
                    state,
                    doing: None,
                })
                .collect()
        };
        use TodoState::{Doing, Done, Pending};
        let short = list(&[Done, Doing, Pending]);
        assert_eq!(shown(&short, false), (1..2, 0));
        assert_eq!(shown(&short, true), (0..3, 0));
        assert_eq!(shown(&list(&[Done, Done]), false), (0..0, 0), "all done");
        let long = list(&[
            Done, Done, Done, Doing, Pending, Pending, Pending, Pending, Pending, Pending,
        ]);
        assert_eq!(
            shown(&long, true),
            (2..8, 2),
            "the last one done, then five"
        );
        let late = list(&[Done, Done, Done, Done, Done, Done, Done, Done, Done, Doing]);
        assert_eq!(shown(&late, true), (4..10, 0), "the end in sight");
    }

    #[test]
    fn both_languages_carry_the_same_placeholders() {
        let holes = |s: &str| -> Vec<String> {
            s.split('{')
                .skip(1)
                .filter_map(|r| r.split('}').next().map(str::to_string))
                .collect()
        };
        for (name, fr, en) in super::said::WORDS {
            assert_eq!(holes(fr), holes(en), "{name}");
        }
    }
}
