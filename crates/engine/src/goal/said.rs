//! A goal in words, in French and in English (AGENTS.md §9), and how it shows: the same line in
//! every interface (`shown`, `line_state`), the phone's page included (`WORDS`).

use super::{By, Goal, GoalState, Limit};
use crate::TurnState;

/// The texts, as functions in the interface's language, and the same table by name for the
/// phone's page.
macro_rules! said {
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

said! {
    /// The goal's name: the "+" menu's row, the panel's title.
    goal_title { fr: "Objectif", en: "Goal" }
    /// The line's state, `{n}` the round.
    goal_round { fr: "tour {n}", en: "round {n}" }
    goal_checking { fr: "Vérification…", en: "Checking…" }
    /// `{time}`: when the account's limit ends.
    goal_waiting_limit {
        fr: "En attente : limite du compte, reprise vers {time}",
        en: "Waiting: account limit, resumes around {time}",
    }
    goal_waiting { fr: "En attente : nouvel essai bientôt", en: "Waiting: trying again soon" }
    /// The turn waits for a folder that cannot be opened (`TurnState::Waiting::folder`).
    goal_waiting_folder { fr: "En attente : dossier introuvable", en: "Waiting: folder not found" }
    goal_approval { fr: "Attend ton accord", en: "Waiting for your approval" }
    goal_paused { fr: "En pause", en: "Paused" }
    goal_limited { fr: "En pause : limite que tu as fixée", en: "Paused: the limit you set" }
    /// `{why}`: what the agent needs.
    goal_blocked { fr: "Bloqué : {why}", en: "Blocked: {why}" }
    goal_blocked_plain { fr: "Bloqué", en: "Blocked" }
    goal_met { fr: "Atteint", en: "Met" }
    /// A blocked goal, where the list marks its conversation and in a notification.
    goal_waits_you {
        fr: "Objectif bloqué : l'agent attend ta réponse",
        en: "Goal blocked: the agent needs your answer",
    }
    goal_by_user { fr: "posé par toi", en: "set by you" }
    goal_by_agent { fr: "posé par l'agent", en: "set by the agent" }
    goal_pause { fr: "Pause", en: "Pause" }
    goal_resume { fr: "Reprendre", en: "Resume" }
    goal_reply { fr: "Répondre", en: "Reply" }
    goal_edit { fr: "Modifier", en: "Edit" }
    goal_clear { fr: "Effacer", en: "Clear" }
    /// The panel.
    goal_last_word { fr: "Dernier avis", en: "Last review" }
    goal_next_step { fr: "Prochaine étape", en: "Next step" }
    goal_round_so_far { fr: "1 tour depuis la pose", en: "1 round since it was set" }
    goal_rounds_so_far { fr: "{n} tours depuis la pose", en: "{n} rounds since it was set" }
    goal_limit_title { fr: "S'arrêter après", en: "Stop after" }
    goal_limit_rounds { fr: "{n} tours", en: "{n} rounds" }
    goal_limit_hours { fr: "{n} h", en: "{n} h" }
    goal_no_limit { fr: "Sans limite", en: "No limit" }
    /// The palette.
    goal_set { fr: "Définir un objectif", en: "Set a goal" }
    goal_show { fr: "Voir l'objectif", en: "Show the goal" }
    goal_pause_it { fr: "Mettre l'objectif en pause", en: "Pause the goal" }
    goal_resume_it { fr: "Reprendre l'objectif", en: "Resume the goal" }
    goal_clear_it { fr: "Effacer l'objectif", en: "Clear the goal" }
    /// The notice that offers Undo.
    goal_cleared { fr: "Objectif effacé", en: "Goal cleared" }
    goal_replaced { fr: "Objectif remplacé", en: "Goal replaced" }
    goal_by_agent_changed { fr: "Objectif modifié par l'agent", en: "Goal changed by the agent" }
    goal_changed_many { fr: "{n} objectifs changés", en: "{n} goals changed" }
    /// The reviewer's reports in the thread, one quiet line each; `{why}` its words.
    goal_report_met { fr: "Objectif atteint : {why}", en: "Goal met: {why}" }
    goal_report_met_plain { fr: "Objectif atteint", en: "Goal met" }
    goal_report_not_met {
        fr: "Objectif pas encore atteint : {why} Prochaine étape : {next}",
        en: "Goal not met yet: {why} Next step: {next}",
    }
    goal_report_blocked { fr: "Objectif bloqué : {why}", en: "Goal blocked: {why}" }
    goal_report_resumed { fr: "Objectif repris", en: "Goal resumed" }
}

/// How a goal shows now. Copied: a tag and a few numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shown {
    On {
        round: u32,
    },
    Checking,
    /// The turn waits to ask again: `until` (ms) for a usage limit, when known.
    Waiting {
        until: Option<i64>,
        limit: bool,
    },
    /// The turn waits for a folder that cannot be opened, until it is back.
    Folder,
    Approval,
    Paused {
        limited: bool,
    },
    Blocked,
    Met,
}

/// The one action the line offers in each state. Copied: a tag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Pause,
    Resume,
    /// Focus to the composer: the user's next message resumes it.
    Reply,
    None,
}

/// How `goal` shows with the conversation's turn in `turn` and an approval waiting (`asking`).
pub fn shown(goal: &Goal, turn: Option<&TurnState>, asking: bool) -> Shown {
    match goal.state {
        GoalState::Done => Shown::Met,
        GoalState::Paused => Shown::Paused {
            limited: goal.limited,
        },
        GoalState::Blocked => Shown::Blocked,
        GoalState::On if asking => Shown::Approval,
        GoalState::On if goal.checking => Shown::Checking,
        GoalState::On => match turn {
            Some(TurnState::Waiting {
                folder: Some(_), ..
            }) => Shown::Folder,
            Some(TurnState::Waiting { until, limit, .. }) => Shown::Waiting {
                until: *until,
                limit: *limit,
            },
            _ => Shown::On { round: goal.round },
        },
    }
}

/// The line's action in state `s`.
pub fn action(s: Shown) -> Action {
    match s {
        Shown::On { .. } | Shown::Checking | Shown::Waiting { .. } | Shown::Folder => Action::Pause,
        Shown::Paused { .. } => Action::Resume,
        Shown::Blocked => Action::Reply,
        Shown::Approval | Shown::Met => Action::None,
    }
}

/// The line's state in words; `time` writes a moment (the interface's clock format). Empty for an
/// active goal before its first round: the objective says it all.
pub fn line_state(goal: &Goal, s: Shown, time: impl Fn(i64) -> String) -> String {
    // Allocated: the words, once per drawing that changes them.
    match s {
        Shown::On { round: 0 } => String::new(),
        Shown::On { round } => goal_round().replace("{n}", &round.to_string()),
        Shown::Checking => goal_checking().to_string(),
        Shown::Waiting {
            until: Some(at),
            limit: true,
        } => goal_waiting_limit().replace("{time}", &time(at)),
        Shown::Waiting { .. } => goal_waiting().to_string(),
        Shown::Folder => goal_waiting_folder().to_string(),
        Shown::Approval => goal_approval().to_string(),
        Shown::Paused { limited: true } => goal_limited().to_string(),
        Shown::Paused { limited: false } => goal_paused().to_string(),
        Shown::Blocked => match goal.why.as_deref().map(str::trim) {
            Some(why) if !why.is_empty() => {
                goal_blocked().replace("{why}", &crate::words::plain(why))
            }
            _ => goal_blocked_plain().to_string(),
        },
        Shown::Met => goal_met().to_string(),
    }
}

/// A moment as the goal's line says it: the hour on the local clock (the same in every
/// interface).
pub fn clock(at: i64) -> String {
    // Allocated: the words, once per drawing that shows them.
    chrono::DateTime::from_timestamp_millis(at)
        .map(|t| t.with_timezone(&chrono::Local).format("%H:%M").to_string())
        .unwrap_or_default()
}

/// The limits the goal's panels offer, in their order: none, then rounds, then hours.
pub const LIMITS: [Option<Limit>; 5] = [
    None,
    Some(Limit {
        rounds: Some(10),
        minutes: None,
    }),
    Some(Limit {
        rounds: Some(25),
        minutes: None,
    }),
    Some(Limit {
        rounds: None,
        minutes: Some(60),
    }),
    Some(Limit {
        rounds: None,
        minutes: Some(240),
    }),
];

/// A limit's words in the goal's panels (`LIMITS`).
pub fn limit_words(limit: Option<Limit>) -> String {
    // Allocated: the words, once per drawing of the panel.
    match limit.map(|l| (l.rounds, l.minutes)) {
        Some((Some(r), _)) => goal_limit_rounds().replace("{n}", &r.to_string()),
        Some((None, Some(m))) => goal_limit_hours().replace("{n}", &(m / 60).to_string()),
        None | Some((None, None)) => goal_no_limit().to_string(),
    }
}

/// Who set it, in words.
pub fn by(goal: &Goal) -> &'static str {
    match goal.by {
        By::User => goal_by_user(),
        By::Agent => goal_by_agent(),
    }
}

/// An action's words.
pub fn action_words(a: Action) -> &'static str {
    match a {
        Action::Pause => goal_pause(),
        Action::Resume => goal_resume(),
        Action::Reply => goal_reply(),
        Action::None => "",
    }
}

/// The `/goal` words that do what `a` does (the panel's and the line's gestures say the same as
/// the field would).
pub fn action_command(a: Action) -> Option<&'static str> {
    match a {
        Action::Pause => Some("pause"),
        Action::Resume => Some("resume"),
        Action::Reply | Action::None => None,
    }
}

/// A report of the goal's reviewer (kind `work`, `[Goal] …`), as the thread shows it: one quiet
/// line in the interface's language, the reviewer's own words inside (made plain). None: not a
/// report.
pub fn report_line(kind: alpaa_core::Kind, text: &str) -> Option<String> {
    if kind != alpaa_core::Kind::Work {
        return None;
    }
    let rest = text.strip_prefix("[Goal] ")?;
    let plain = |s: &str| crate::words::plain(s.trim());
    // Allocated: the line, once per drawing of the row.
    Some(if rest.starts_with("Met.") {
        goal_report_met_plain().to_string()
    } else if let Some(why) = rest.strip_prefix("Met:") {
        match plain(why) {
            w if w.is_empty() => goal_report_met_plain().to_string(),
            w => goal_report_met().replace("{why}", &w),
        }
    } else if let Some(r) = rest.strip_prefix("Not met yet:") {
        let (why, next) = r.split_once("\nNext step:").unwrap_or((r, ""));
        goal_report_not_met()
            .replace("{why}", &plain(why))
            .replace("{next}", &plain(next))
    } else if let Some(why) = rest.strip_prefix("Blocked:") {
        goal_report_blocked().replace("{why}", &plain(why))
    } else if rest.starts_with("The user resumed") {
        goal_report_resumed().to_string()
    } else {
        return None;
    })
}
