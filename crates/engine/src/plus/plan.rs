//! "Run the plan" (the same in every interface): once a turn in Plan mode has answered without
//! changing a file, the conversation offers to carry its plan out, in the mode it had before
//! Plan, with one message of the user's, journaled as such.
//!
//! What it needs lives with the conversation (`Meta::plan`), so every interface offers the same,
//! after a restart too: the mode Plan goes back to, written when the user turns Plan on, and the
//! reply that is the plan, written when such a turn ends. A conversation put in Plan by a1pa
//! itself (a reviewer, the other models of a message sent to several) has none: nothing to run.

use std::path::PathBuf;

use alpaa_core::{Kind, Mode};
use alpaa_memory::Memory;
use serde::{Deserialize, Serialize};

use crate::conversations::{Meta, Out};
use crate::{Engine, Inner};

/// Plan mode as the user turned it on (`Meta::plan`): the mode it goes back to (None: the
/// settings'), and the reply of a turn in Plan that changed nothing (the plan), by its index,
/// while it is the conversation's last message. Written `[back, ready]`.
// Copy: two small values.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanWait(pub Option<Mode>, pub Option<u64>);

/// Whether a conversation shows "Run the plan": in Plan as the user turned it on, no turn at
/// work, and its last message (of `count`) the plan a turn answered.
pub fn offered(meta: &Meta, at_work: bool, count: Option<u64>) -> bool {
    meta.mode == Some(Mode::Plan)
        && !at_work
        && meta
            .plan
            .and_then(|p| p.1)
            .is_some_and(|r| count == Some(r + 1))
}

/// The mode a plan runs in: the one the conversation had before Plan (`before`, None: the
/// settings'), never Plan itself (a settings' mode of Plan runs supervised).
pub fn run_mode(before: Option<Mode>, settings: Mode) -> Option<Mode> {
    match before.unwrap_or(settings) {
        Mode::Plan => Some(Mode::Supervised),
        _ => before,
    }
}

/// The plan's record once the mode changes from `was` to `now`: kept while it stays in Plan,
/// made when Plan comes on (with the mode it goes back to), gone when Plan goes.
pub(crate) fn on_mode(
    plan: Option<PlanWait>,
    was: Option<Mode>,
    now: Option<Mode>,
) -> Option<PlanWait> {
    match (was == Some(Mode::Plan), now == Some(Mode::Plan)) {
        (true, true) => plan,
        (false, true) => Some(PlanWait(was, None)),
        _ => None,
    }
}

/// Whether the calls logged in `from..end` changed a file of `folders` (a plan carried out within
/// its turn, as an agent's own exit from its plan mode does once allowed). A file elsewhere is
/// no change of the work: Claude Code writes its plan in a file of its own folder.
fn changed(mem: &Memory, from: u64, end: u64, folders: &[PathBuf]) -> bool {
    // Allocated: each call and whether it went through, read once when a turn in Plan ends.
    let mut calls: Vec<(String, bool)> = Vec::new();
    let mut at = from;
    while at < end {
        let Some(first) = mem.message(at) else {
            break;
        };
        let mut last = at;
        while mem.message(last).is_some_and(|r| r.more) && last + 1 < end {
            last += 1;
        }
        match first.kind {
            Kind::Tool => calls.push((mem.say(at, last + 1).0, true)),
            Kind::Echo => {
                if let Some(call) = calls.last_mut() {
                    call.1 = crate::changes::went_through(&mem.say(at, last + 1).0);
                }
            }
            _ => {}
        }
        at = last + 1;
    }
    crate::changes::changes(calls.iter().map(|(c, ok)| (c.as_str(), *ok)))
        .iter()
        .any(|f| within(&f.path, folders))
}

/// Whether `path` (as a call names it: relative to the agent's folder, or whole) lies in one of
/// `folders`, letters in any case and either slash.
fn within(path: &str, folders: &[PathBuf]) -> bool {
    // Whole by either system's way (a drive, or a root): a Windows path read anywhere.
    let whole = path.starts_with(['/', '\\']) || path.get(1..2) == Some(":");
    if !whole {
        return true;
    }
    // Allocated: each path in one form, a few per turn in Plan.
    let norm = |s: &str| s.replace('\\', "/").trim_end_matches('/').to_lowercase();
    let p = norm(path);
    folders.iter().any(|f| {
        let f = norm(&f.to_string_lossy());
        p == f || p.starts_with(&format!("{f}/"))
    })
}

impl Inner {
    /// A turn of conversation `id` ended well (`from..end`): in Plan as the user turned it on, a
    /// last reply of its agent's with no file changed is the plan; anything else is none.
    pub(crate) fn plan_turn_ended(&self, id: &str, mem: &Memory, from: Option<u64>, end: u64) {
        // Copied: its folders, read off the list's lock (a few paths).
        let folders = match self.convs.lock().get(id) {
            Some(m) if m.mode == Some(Mode::Plan) && m.plan.is_some() => m.folders.clone(),
            _ => return,
        };
        let reply = end
            .checked_sub(1)
            .filter(|&i| mem.message(i).is_some_and(|r| r.kind == Kind::Agent));
        let ready = reply.filter(|_| !from.is_some_and(|from| changed(mem, from, end, &folders)));
        let changed = self.convs.lock().update(id, |m| {
            if let Some(p) = m.plan.as_mut() {
                p.1 = ready;
            }
        });
        if changed.is_some() {
            self.emit_conversations();
        }
    }
}

impl Engine {
    /// Carries out the plan of conversation `id`: the mode before Plan, then the message that
    /// asks for it, the user's, in the interface's language. The draft stays as it is (the
    /// message was never typed there). Nothing when no plan waits (another interface ran it).
    pub fn run_plan(&self, id: &str) -> bool {
        let count = self.snapshot(id).map(|s| s.count);
        let back = {
            let convs = self.inner.convs.lock();
            let Some(meta) = convs.get(id) else {
                return false;
            };
            if !offered(meta, self.inner.at_work(id), count) {
                return false;
            }
            meta.plan.and_then(|p| p.0)
        };
        let settings = self.inner.config.read().default_mode;
        self.set_mode(id, run_mode(back, settings));
        self.inner.subchats.unhold(id);
        self.inner.run_taken(id);
        // Owned: the message, the user's.
        let out = Out::text(super::plan_run_message().to_string());
        self.inner.send_or_queue(id, out, None, Vec::new());
        true
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use alpaa_core::{Kind, Mode};
    use parking_lot::Mutex;

    use super::{PlanWait, on_mode, run_mode};
    use crate::EngineEvent;
    use crate::demo;
    use crate::fresh::tests::start;

    /// A turn in Plan as the user turned it on, answered without a file changed, is the plan:
    /// run, the conversation goes back to the mode before Plan and the message that asks for it
    /// is logged as the user's, once; the draft stays as it is.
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
        assert_eq!(plan(&e), Some(PlanWait(Some(Mode::Edits), None)));
        assert!(!e.run_plan(&id), "nothing answered yet");
        e.send(&id, "Plan the worker".into());
        let ready = rt.block_on(async {
            for _ in 0..400 {
                if let Some(PlanWait(_, Some(at))) = plan(&e) {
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
        assert!(e.run_plan(&id));
        assert!(!e.run_plan(&id), "once");
        let meta = e.conversations().into_iter().find(|m| m.id == id).unwrap();
        assert_eq!((meta.mode, meta.plan), (Some(Mode::Edits), None));
        assert_eq!(meta.draft, "and the tests");
        let sent = rt.block_on(async {
            let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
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
        assert_eq!(sent, super::super::plan_run_message());
    }

    #[test]
    fn plan_goes_back_to_the_mode_before_it() {
        // Turned on, it notes the mode before it; kept while in Plan; gone after.
        let on = on_mode(None, Some(Mode::Edits), Some(Mode::Plan));
        assert_eq!(on, Some(PlanWait(Some(Mode::Edits), None)));
        let ready = Some(PlanWait(Some(Mode::Edits), Some(4)));
        assert_eq!(on_mode(ready, Some(Mode::Plan), Some(Mode::Plan)), ready);
        assert_eq!(on_mode(ready, Some(Mode::Plan), Some(Mode::Full)), None);
        assert_eq!(
            on_mode(None, None, Some(Mode::Plan)),
            Some(PlanWait(None, None))
        );
        // Back to the mode before it; the settings' when none was chosen; never Plan again.
        assert_eq!(run_mode(Some(Mode::Edits), Mode::Full), Some(Mode::Edits));
        assert_eq!(run_mode(None, Mode::Full), None);
        assert_eq!(run_mode(None, Mode::Plan), Some(Mode::Supervised));
        // A change of the work is one in its folders; Claude Code's own plan file is not.
        let folders = [std::path::PathBuf::from("C:\\Work\\App")];
        assert!(super::within("src/main.rs", &folders));
        assert!(super::within("c:/work/app/plan.txt", &folders));
        assert!(!super::within(
            "C:\\Users\\me\\.claude\\plans\\plan.md",
            &folders
        ));
        assert!(!super::within("C:\\Work\\Apple\\x.rs", &folders));
        assert!(!super::within("/home/me/.claude/plans/plan.md", &folders));
    }
}
