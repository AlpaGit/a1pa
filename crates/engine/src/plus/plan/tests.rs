use std::path::PathBuf;

use alpaa_core::{Kind, Mode};

use super::{Did, PlanWait, did, on_mode, run_mode, within};
use crate::review::turn::turn_of;

#[test]
fn plan_goes_back_to_the_mode_before_it() {
    // Turned on, it notes the mode before it; kept while in Plan; gone after.
    let wait = |back, ready| Some(PlanWait { back, ready });
    let on = on_mode(None, Some(Mode::Edits), Some(Mode::Plan));
    assert_eq!(on, wait(Some(Mode::Edits), None));
    let ready = wait(Some(Mode::Edits), Some(4));
    assert_eq!(on_mode(ready, Some(Mode::Plan), Some(Mode::Plan)), ready);
    assert_eq!(on_mode(ready, Some(Mode::Plan), Some(Mode::Full)), None);
    assert_eq!(on_mode(None, None, Some(Mode::Plan)), wait(None, None));
    // Plan chosen over the settings' Plan: the same Plan, its plan kept.
    assert_eq!(
        on_mode(wait(None, Some(4)), None, Some(Mode::Plan)),
        wait(None, Some(4))
    );
    // Back to the mode before it; the settings' when none was chosen; never Plan again.
    assert_eq!(
        run_mode(None, Some(Mode::Edits), Mode::Full),
        Some(Mode::Edits)
    );
    assert_eq!(run_mode(None, None, Mode::Full), None);
    assert_eq!(run_mode(None, None, Mode::Plan), Some(Mode::Supervised));
    // A mode asked from the menu wins, never Plan.
    let asked = |m| run_mode(Some(m), None, Mode::Plan);
    assert_eq!(asked(Mode::Full), Some(Mode::Full));
    assert_eq!(asked(Mode::Plan), Some(Mode::Supervised));
}

/// What a turn in Plan did, read in its calls as logged: the plan Claude Code writes in its
/// own folder, a read, a refused edit are a plan; an edit or a build that went through is
/// work; its plan mode left with the user's leave carried the plan out.
#[test]
fn a_turn_in_plan_is_a_plan_unless_it_carried_something_out() {
    let (plans, file) = if cfg!(windows) {
        (
            "C:\\Users\\me\\.claude\\plans",
            "C:/users/ME/.claude/plans/sunny.md",
        )
    } else {
        ("/home/me/.claude/plans", "/home/me/.claude/plans/sunny.md")
    };
    let plans = [PathBuf::from(plans)];
    let turn = |calls: &[(&str, &str)]| {
        // Allocated: the turn as logged, a few messages per case.
        let mut messages = vec![(Kind::User, "Plan the worker".to_string())];
        messages.extend(calls.iter().flat_map(|(call, result)| {
            [
                (Kind::Tool, call.to_string()),
                (Kind::Echo, result.to_string()),
            ]
        }));
        messages.push((Kind::Agent, "1. Move the queue.".to_string()));
        turn_of(messages, |_| false).unwrap()
    };
    let write = format!(r#"Write {{"file_path":"{file}","content":"plan"}}"#);
    let edit = r#"Edit {"file_path":"src/main.rs","old_string":"a","new_string":"b"}"#;
    let read = r#"Bash {"command":"ls -la"}"#;
    let build = r#"Bash {"command":"cargo build"}"#;
    let exit = r#"ExitPlanMode {"plan":"1. Move the queue."}"#;
    assert_eq!(
        did(&turn(&[(&write, "ok"), (read, "a b")]), &plans),
        Did::Planned
    );
    assert_eq!(did(&turn(&[(edit, "ok")]), &plans), Did::Worked);
    assert_eq!(did(&turn(&[(build, "done")]), &plans), Did::Worked);
    assert_eq!(
        did(&turn(&[(exit, "approved"), (edit, "ok")]), &plans),
        Did::Exited
    );
    // Refused, they did nothing.
    let no = "error: User declined";
    assert_eq!(did(&turn(&[(exit, no), (edit, no)]), &plans), Did::Planned);
    // Two calls at once, answered in their order: the refused edit is the first.
    let both = turn_of(
        vec![
            (Kind::User, "Plan".into()),
            (Kind::Tool, edit.into()),
            (Kind::Tool, write.clone()),
            (Kind::Echo, no.into()),
            (Kind::Echo, "ok".into()),
            (Kind::Agent, "1.".into()),
        ],
        |_| false,
    )
    .unwrap();
    assert_eq!(did(&both, &plans), Did::Planned);
    // Elsewhere than its plans' folder, a file is the work's; relative, too.
    assert!(!within("C:/Users/me/.claude/plansx/a.md", &plans));
    assert!(!within("src/main.rs", &plans));
}
