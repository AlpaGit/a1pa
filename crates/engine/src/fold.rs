//! A thread read by its turns (the setting "Thread": full, the default, or turns folded): a
//! finished turn reads as its user message and its final reply, the texts and steps between them
//! behind "View turn details". The turn at work stays whole. One rule for every interface: each
//! maps its rows to `Part`s, and `place` says what each row shows; the turns the user opened stay
//! open (each interface keeps them in memory: zero bytes).

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

crate::texts! {
    /// The line in place of a folded turn's details, and the one over them once opened.
    turn_details { fr: "Voir le détail du tour", en: "View turn details" }
    turn_details_hide { fr: "Masquer le détail du tour", en: "Hide turn details" }
    /// The setting, its two values, and what it does.
    thread_setting { fr: "Fil", en: "Thread" }
    thread_full { fr: "Complet", en: "Full" }
    thread_turns { fr: "Tours repliés", en: "Turns folded" }
    thread_help {
        fr: "Complet : chaque message et chaque étape. Tours repliés : un tour fini se lit en son message et sa réponse finale, le reste derrière « Voir le détail du tour ».",
        en: "Full: every message and every step. Turns folded: a finished turn reads as its message and its final reply, the rest behind \"View turn details\".",
    }
}

/// How a thread shows its turns (`Config::thread_view`). Copy: a plain tag.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThreadView {
    /// Every message and every step.
    #[default]
    Full,
    /// A finished turn as its user message and its final reply.
    Turns,
}

/// What a row of a thread is, for folding. Copy: a plain tag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// A message that opens a turn (`part`).
    Opens,
    /// A reply of the agent.
    Reply,
    /// Anything else: steps, a note.
    Other,
}

/// What the row of a message of kind `kind` (its first page's `text`) is: a turn opens with the
/// user's message, a `work` message (a report of another conversation, a wake-up, a scheduled
/// run, a goal's report) or the note of a turn resumed after a restart (`waiting::opens`).
pub fn part(kind: alpaa_core::Kind, text: &str) -> Part {
    match kind {
        alpaa_core::Kind::Agent => Part::Reply,
        alpaa_core::Kind::Work => Part::Opens,
        k if crate::waiting::opens(k, text) => Part::Opens,
        _ => Part::Other,
    }
}

/// The first turn kept whole while a thread shows: `was`, or the opener of the turn at work
/// (`Began::opener`) if earlier. Every turn from it on stays whole until the thread is shown
/// again: the turn at work, and those that end in front of the reader, so nothing moves under
/// their eyes (AGENTS.md §3.5).
pub fn whole_from(was: Option<u64>, at_work: Option<u64>) -> Option<u64> {
    match (was, at_work) {
        (Some(w), Some(a)) => Some(w.min(a)),
        (w, a) => w.or(a),
    }
}

/// What a folded turn hides: its rows from the one starting at message `from` to the one before
/// its final reply (starting at `to`), and the turn's user message (`turn`), which names it.
/// Copy: three numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fold {
    pub turn: u64,
    pub from: u64,
    pub to: u64,
}

/// The folds of a thread's rows (`parts`, each with the message it starts at, in order): one per
/// turn that ends with its reply and has more than one row between its opener and that reply
/// (a lone line of steps is as short as the fold's own line), but those from `whole_from` on
/// (`whole_from`). Rows before the first opener stay; a turn stopped, failed or cut before its
/// reply stays whole.
pub fn folds(parts: &[(u64, Part)], whole_from: Option<u64>) -> Vec<Fold> {
    // The openers' places: each starts a turn, which ends at the next. Built once per change of
    // the rows, a few.
    let starts: Vec<usize> = parts
        .iter()
        .enumerate()
        .filter(|(_, (_, p))| *p == Part::Opens)
        .map(|(k, _)| k)
        .collect();
    // A fold per finished turn: a few, once per change of the rows.
    let mut out = Vec::new();
    for (n, &u) in starts.iter().enumerate() {
        if whole_from.is_some_and(|w| parts[u].0 >= w) {
            break;
        }
        let end = starts.get(n + 1).copied().unwrap_or(parts.len());
        let r = end - 1;
        let hidden = r.saturating_sub(u + 1);
        let worth = hidden > 1 || (hidden == 1 && parts[u + 1].1 == Part::Reply);
        if r > u && parts[r].1 == Part::Reply && worth {
            out.push(Fold {
                turn: parts[u].0,
                from: parts[u + 1].0,
                to: parts[r].0,
            });
        }
    }
    out
}

/// What the row starting at message `first` shows. Copy: a tag and a number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// Itself.
    Shown,
    /// Nothing: its turn is folded.
    Hidden,
    /// The line of its turn's details (`turn`), first of them: alone while folded, over the row
    /// itself once `open`.
    Line { turn: u64, open: bool },
}

/// The fold whose details hold message `index` (any message of a row, its first or not),
/// folded or opened.
pub fn hiding(folds: &[Fold], index: u64) -> Option<Fold> {
    let k = folds.partition_point(|f| f.from <= index).checked_sub(1)?;
    folds.get(k).copied().filter(|f| index < f.to)
}

/// What the row starting at `first` shows, among `folds`, the turns in `open` unfolded.
pub fn place(folds: &[Fold], open: &HashSet<u64>, first: u64) -> Place {
    match hiding(folds, first) {
        None => Place::Shown,
        Some(f) if first == f.from => Place::Line {
            turn: f.turn,
            open: open.contains(&f.turn),
        },
        Some(f) if open.contains(&f.turn) => Place::Shown,
        Some(_) => Place::Hidden,
    }
}

/// The fold of the turn the row starting at `first` belongs to, from its user message to its
/// final reply: what the keys fold or unfold from anywhere in it.
pub fn turn_of(folds: &[Fold], first: u64) -> Option<Fold> {
    let k = folds.partition_point(|f| f.turn <= first).checked_sub(1)?;
    folds.get(k).copied().filter(|f| first <= f.to)
}

#[cfg(test)]
mod tests {
    use super::*;
    use Part::{Opens, Other, Reply};

    const PARTS: [(u64, Part); 15] = [
        (0, Other),
        (1, Opens),
        (2, Reply),
        (3, Other),
        (4, Reply),
        (5, Opens),
        (6, Other),
        (7, Reply),
        (8, Opens),
        (9, Reply),
        (10, Other),
        (11, Opens),
        (12, Other),
        (13, Other),
        (14, Reply),
    ];

    /// A finished turn hides what lies between its opener and its reply; a turn with a lone line
    /// of steps there, or that did not end with its reply (a stop, a cut), stays whole; from the
    /// first turn kept whole on (the turn at work, those that ended in front of the reader),
    /// every turn stays whole; what comes before the first opener stays.
    #[test]
    fn a_finished_turn_folds_between_its_opener_and_its_reply() {
        let f = folds(&PARTS, None);
        assert_eq!(
            f,
            [
                Fold {
                    turn: 1,
                    from: 2,
                    to: 4
                },
                Fold {
                    turn: 11,
                    from: 12,
                    to: 14
                },
            ]
        );
        assert_eq!(folds(&PARTS, Some(11)), f[..1], "kept whole from 11 on");
        assert_eq!(folds(&PARTS, Some(1)), [], "kept whole from the first");
        assert_eq!(whole_from(Some(11), Some(5)), Some(5));
        assert_eq!(whole_from(None, Some(5)), Some(5));
        assert_eq!(whole_from(Some(5), None), Some(5));
    }

    /// A turn opens with the user's message, a work message or a resumed turn's note; a reply
    /// is the agent's; the rest is neither.
    #[test]
    fn a_turn_opens_where_the_engine_says_one_does() {
        use alpaa_core::Kind;
        assert_eq!(part(Kind::User, "hi"), Opens);
        assert_eq!(part(Kind::Work, "[Task] Chat c1 finished its turn."), Opens);
        assert_eq!(part(Kind::Note, crate::resume::NOTE), Opens);
        assert_eq!(part(Kind::Note, "another note"), Other);
        assert_eq!(part(Kind::Agent, "done"), Reply);
        assert_eq!(part(Kind::Tool, "Bash {}"), Other);
    }

    /// A folded turn shows its line in place of its first hidden row and nothing of the others;
    /// opened, the line over that row and the others shown; the turn's opener and its reply
    /// always show.
    #[test]
    fn a_row_shows_its_place_in_its_turn() {
        let f = folds(&PARTS, None);
        let closed = HashSet::new();
        let at = |open: &HashSet<u64>| {
            [1, 2, 3, 4, 6, 12, 13, 14]
                .map(|first| place(&f, open, first))
                .to_vec()
        };
        let line = |turn, open| Place::Line { turn, open };
        assert_eq!(
            at(&closed),
            [
                Place::Shown,
                line(1, false),
                Place::Hidden,
                Place::Shown,
                Place::Shown,
                line(11, false),
                Place::Hidden,
                Place::Shown,
            ]
        );
        let open = HashSet::from([1]);
        assert_eq!(at(&open)[..3], [Place::Shown, line(1, true), Place::Shown]);
        assert_eq!(turn_of(&f, 1).map(|t| t.turn), Some(1));
        assert_eq!(turn_of(&f, 4).map(|t| t.turn), Some(1));
        assert_eq!(turn_of(&f, 5), None, "a turn that does not fold");
        assert_eq!(turn_of(&f, 0), None);
        assert_eq!(hiding(&f, 13).map(|t| t.turn), Some(11));
    }

    #[test]
    fn both_languages_say_every_word() {
        for (name, fr, en) in super::ALL {
            assert!(!fr.trim().is_empty() && !en.trim().is_empty(), "{name}");
        }
    }
}
