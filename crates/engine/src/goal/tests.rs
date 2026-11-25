use super::judge::{Verdict, verdict};
use super::said::{self, Shown};
use super::{Asked, By, Goal, GoalState, asked, prompt};
use crate::TurnState;

fn goal(state: GoalState) -> Goal {
    Goal {
        state,
        ..Goal::new("ship it".into(), By::User)
    }
}

#[test]
fn a_verdict_is_read_inside_what_wraps_it() {
    let v = verdict(
        "Here it is:\n```json\n{\"verdict\":\"continue\",\"reason\":\"no test\",\"next_step\":\"add one\"}\n```",
    );
    assert_eq!(
        v,
        Some(Verdict::Continue("no test".into(), "add one".into()))
    );
    assert_eq!(
        verdict("{\"verdict\":\"done\",\"reason\":\"passes\"}"),
        Some(Verdict::Done("passes".into()))
    );
    assert_eq!(verdict("not json"), None);
    assert_eq!(verdict("{\"verdict\":\"later\"}"), None);
}

#[test]
fn goal_words_are_read_in_either_language() {
    assert_eq!(asked(""), Asked::Panel);
    assert_eq!(asked(" Reprendre "), Asked::Resume);
    assert_eq!(asked("effacer"), Asked::Clear);
    assert_eq!(asked("pause"), Asked::Pause);
    assert_eq!(
        asked("make the tests pass"),
        Asked::Set("make the tests pass")
    );
}

/// The block names the goal as data, by who set it, and is gone once it is met; a paused or
/// blocked goal is said in one line.
#[test]
fn the_block_follows_the_goals_state() {
    let on = prompt::block(&goal(GoalState::On), true).unwrap();
    assert!(on.contains("<objective>\nship it\n</objective>"));
    assert!(on.contains("Call goal \"complete\""));
    let agent = Goal {
        by: By::Agent,
        ..goal(GoalState::On)
    };
    assert!(prompt::block(&agent, false).unwrap().contains("set by you"));
    assert!(
        prompt::block(&goal(GoalState::Paused), true)
            .unwrap()
            .starts_with("Goal (paused by the user)")
    );
    assert_eq!(prompt::block(&goal(GoalState::Done), true), None);
}

/// The line's state and its one action follow the goal and the turn.
#[test]
fn the_line_says_where_the_goal_stands() {
    let waiting = TurnState::Waiting {
        why: String::new(),
        until: Some(1),
        limit: true,
        in_call: false,
        folder: None,
    };
    let on = goal(GoalState::On);
    assert_eq!(
        said::shown(&on, Some(&waiting), false),
        Shown::Waiting {
            until: Some(1),
            limit: true
        }
    );
    let gone = TurnState::Waiting {
        why: String::new(),
        until: None,
        limit: false,
        in_call: false,
        folder: Some("H:\\gone".into()),
    };
    assert_eq!(said::shown(&on, Some(&gone), false), Shown::Folder);
    assert_eq!(said::shown(&on, None, true), Shown::Approval);
    let checking = Goal {
        checking: true,
        ..on.clone()
    };
    assert_eq!(said::shown(&checking, None, false), Shown::Checking);
    assert_eq!(
        said::action(said::shown(&on, None, false)),
        said::Action::Pause
    );
    let paused = goal(GoalState::Paused);
    assert_eq!(
        said::action(said::shown(&paused, None, false)),
        said::Action::Resume
    );
    let blocked = goal(GoalState::Blocked);
    assert_eq!(
        said::action(said::shown(&blocked, None, false)),
        said::Action::Reply
    );
}

#[test]
fn a_report_of_the_reviewer_reads_as_one_line() {
    use alpaa_core::Kind;
    let line = said::report_line(
        Kind::Work,
        "[Goal] Not met yet: no test\nNext step: add one",
    );
    assert!(line.is_some_and(|l| l.contains("no test") && l.contains("add one")));
    assert_eq!(said::report_line(Kind::User, "[Goal] Met: x"), None);
    assert_eq!(said::report_line(Kind::Work, "[Builder] done"), None);
}

#[test]
fn both_languages_carry_the_same_placeholders() {
    let holes = |s: &str| {
        let mut v: Vec<String> = s
            .split('{')
            .skip(1)
            .filter_map(|p| p.split_once('}').map(|(h, _)| h.to_string()))
            .collect();
        v.sort();
        v
    };
    for (name, fr, en) in said::WORDS {
        assert_eq!(holes(fr), holes(en), "{name}");
    }
}
