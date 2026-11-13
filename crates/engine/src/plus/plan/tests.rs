use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use alpaa_core::{Kind, Mode};
use parking_lot::Mutex;

use super::{Did, PlanWait, did, on_mode, run_mode, within};
use crate::EngineEvent;
use crate::demo;
use crate::fresh::tests::start;
use crate::review::turn::turn_of;

/// A turn in Plan as the user turned it on, answered without a file changed, is the plan:
/// run, the conversation goes back to the mode before Plan and the message that asks for it
/// is logged as the user's, once, naming the plan's message; the draft stays as it is.
#[test]
fn a_plan_answered_runs_once_in_the_mode_before_it() {
    let dir = tempfile::tempdir().unwrap();
    let asks = Arc::new(Mutex::new(Vec::new()));
    let reply = Arc::new(Mutex::new("1. Move the job queue.".to_string()));
    let (rt, e, mut rx) = start(dir.path(), &asks, &reply);
    e.add_connector(demo::connector());
    let folder = dir.path().join("work");
    std::fs::create_dir_all(&folder).unwrap();
    let id = e.create_in(vec![folder]).id;
    e.set_mode(&id, Some(Mode::Edits));
    e.set_mode(&id, Some(Mode::Plan));
    let plan = |e: &crate::Engine| {
        e.conversations()
            .into_iter()
            .find(|m| m.id == id)
            .and_then(|m| m.plan)
    };
    let waits = |ready| {
        Some(PlanWait {
            back: Some(Mode::Edits),
            ready,
        })
    };
    assert_eq!(plan(&e), waits(None));
    let words = "Carry out the plan (message {id}).";
    assert!(!e.run_plan(&id, words, None), "nothing answered yet");
    e.send(&id, "Plan the worker".into());
    let ready = rt.block_on(async {
        for _ in 0..400 {
            if let Some(PlanWait {
                ready: Some(at), ..
            }) = plan(&e)
            {
                return Some(at);
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        None
    });
    assert_eq!(ready, Some(1), "the reply is the plan");
    // Drain what the turn told; a draft typed meanwhile.
    while rx.try_recv().is_ok() {}
    e.set_draft(&id, "and the tests".into());
    assert!(e.run_plan(&id, words, None));
    assert!(!e.run_plan(&id, words, None), "once");
    let meta = e.conversations().into_iter().find(|m| m.id == id).unwrap();
    assert_eq!((meta.mode, meta.plan), (Some(Mode::Edits), None));
    assert_eq!(meta.draft, "and the tests");
    let sent = rt.block_on(async {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
        while let Ok(Some(ev)) = tokio::time::timeout_at(deadline, rx.recv()).await {
            if let EngineEvent::Logged { id: of, roots } = ev
                && of == id
                && let Some(r) = roots.into_iter().find(|r| r.kind == Kind::User)
            {
                return r.text;
            }
        }
        String::new()
    });
    assert_eq!(sent, "Carry out the plan (message 1).");
}

/// With Plan as the settings' mode, a conversation that follows them gets its plan offered
/// too: run as it is, supervised; asked in another mode, there. The settings' mode changed
/// away from Plan, the plans that followed it go.
#[test]
fn a_plan_in_the_settings_mode_runs_supervised_or_as_asked() {
    use crate::setting_list::Change;
    let dir = tempfile::tempdir().unwrap();
    let asks = Arc::new(Mutex::new(Vec::new()));
    let reply = Arc::new(Mutex::new("1. Move the job queue.".to_string()));
    let (rt, e, _rx) = crate::fresh::tests::start_with(dir.path(), &asks, &reply, true);
    e.add_connector(demo::connector());
    e.apply_setting(Change::DefaultMode(Mode::Plan));
    let folder = dir.path().join("work");
    std::fs::create_dir_all(&folder).unwrap();
    let meta =
        |e: &crate::Engine, id: &str| e.conversations().into_iter().find(|m| m.id == id).unwrap();
    let planned = |e: &crate::Engine, id: &str| {
        e.send(id, "Plan the worker".into());
        rt.block_on(async {
            for _ in 0..400 {
                if meta(e, id).plan.is_some_and(|p| p.ready.is_some()) {
                    return true;
                }
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
            false
        })
    };
    let words = "Carry out the plan (message {id}).";
    let one = e.create_in(vec![folder.clone()]).id;
    assert!(planned(&e, &one), "offered with no mode of its own");
    assert_eq!(meta(&e, &one).mode, None);
    assert!(e.run_plan(&one, words, None));
    assert_eq!(meta(&e, &one).mode, Some(Mode::Supervised));
    let two = e.create_in(vec![folder.clone()]).id;
    assert!(planned(&e, &two));
    assert!(e.run_plan(&two, words, Some(Mode::Full)));
    assert_eq!(meta(&e, &two).mode, Some(Mode::Full));
    // A chat (no folder) never plans.
    let chat = e.create_in(Vec::new()).id;
    e.send(&chat, "Hello".into());
    let three = e.create_in(vec![folder]).id;
    assert!(planned(&e, &three));
    assert_eq!(meta(&e, &chat).plan, None);
    // Changed by the settings page itself, as by the command.
    e.set_config(|c| c.default_mode = Mode::Full);
    assert_eq!(meta(&e, &three).plan, None, "gone with the settings' Plan");
}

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
