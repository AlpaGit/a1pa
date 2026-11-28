//! Branches (docs/MEMORY.md §8): a conversation forked before one of its messages, an edit or a
//! new answer on it, or the same message answered by another model (`fan`).

use std::sync::Arc;

use alpaa_core::Pick;

use crate::conversations::{self, Meta, Parent};
use crate::drafts::Writer;
use crate::{Edited, EngineEvent, Inner, attach, chat};

/// Where a continuation branch leaves the conversation it forks, for what follows it there.
#[derive(Clone, Copy)] // Copied into the task that moves the ties: a number at most.
pub(crate) enum Cut {
    /// Before message `at` (an edit, a new answer): what came after the message before it stays.
    Before(u64),
    /// After its end as the caller saw it, a turn adding to it meanwhile (Python only): all goes.
    End,
}

impl Inner {
    /// A branch of `id` cut before message `at` (`Engine::branch_as`); its opening told to front
    /// end `w` (None: to none, a branch nobody shows yet). With `fan`, it is a message sent to
    /// several models at once (`fan`): answered by that model, the change marked where the branch
    /// starts so its thread says which model answers, with no goal of its own (the conversation
    /// keeps working on it), and in its folders read only (Plan): the conversation's own model is
    /// the one that changes its files.
    pub(crate) fn branch_on(
        self: &Arc<Self>,
        w: Option<Writer>,
        id: &str,
        at: u64,
        edit: Option<Edited>,
        fan: Option<Pick>,
    ) -> Option<Meta> {
        let parent = self.convs.lock().get(id).cloned()?;
        // A room is never forked: an edit or a relaunch there would start a turn where none
        // ever runs (docs/MEMORY.md §7.8).
        if parent.room.is_some() {
            return None;
        }
        // Cloned: the branch keeps its own pick (a connector's id and a model's name).
        let own = fan.clone().or_else(|| parent.pick.clone());
        let meta = self.convs.lock().create(
            own,
            Some(Parent {
                id: id.to_string(),
                at,
            }),
            parent.title.clone(),
            // A branch works in the same folders as the conversation it forks.
            parent.folders.clone(),
        );
        let meta = self.inherit_marks(meta, &parent.marks, at);
        // Before the message on the other model, or before its new answer.
        let meta = match (&parent.pick, &fan) {
            (Some(from), Some(to)) => self.mark_branch(meta, at, from, to, edit.is_none()),
            _ => meta,
        };
        // And its Smart-Compact: its choice, and where it changed before the cut.
        let meta = self.inherit_smart(meta, &parent, at);
        // And in its mode, its agent's profile, and its goal (not one met): the branch's first
        // turn is reviewed at its end.
        let goal = parent
            .goal
            .as_ref()
            .filter(|g| g.state != crate::goal::GoalState::Done && fan.is_none())
            .map(|g| crate::goal::Goal {
                checking: false,
                // Cloned: the branch keeps its own copy of the objective.
                ..g.clone()
            });
        let mode = match fan {
            Some(_) if !parent.folders.is_empty() => Some(alpaa_core::Mode::Full),
            _ => parent.mode,
        };
        // A branch the user goes on in keeps Plan as the user turned it on, the mode it goes
        // back to with it; a message's answer on another model is in Plan by a1pa's doing.
        let plan = match fan {
            None if mode == Some(alpaa_core::Mode::Plan) => {
                parent.plan.map(|p| crate::plus::plan::PlanWait {
                    back: p.back,
                    ready: None,
                })
            }
            _ => None,
        };
        let meta = if mode.is_some()
            || parent.profile.is_some()
            || goal.is_some()
            || parent.review.is_some()
            || parent.web.is_some()
            || parent.unreleased
            || parent.subagents.is_some()
            || parent.python_only
        {
            self.convs
                .lock()
                .update(&meta.id, |m| {
                    m.mode = mode;
                    m.plan = plan;
                    m.review = parent.review;
                    m.subagents = parent.subagents;
                    m.python_only = parent.python_only;
                    // The user's word on the provider's web search: the branch keeps its
                    // parent's tools, and so its cache.
                    m.web = parent.web;
                    m.unreleased = parent.unreleased;
                    // Cloned: the branch keeps its own (a connector's id and a profile's).
                    m.profile = parent.profile.clone();
                    m.goal = goal;
                })
                .unwrap_or(meta)
        } else {
            meta
        };
        // Its wake-ups, scheduled tasks, and pre-cut children go with a branch the user goes on
        // in (an edit, a new answer): the conversation it forks stops waking in the background. A
        // message's answer on another model leaves them, the user staying where the message was
        // sent (decision of 2026-11-11).
        let meta = match fan.is_none() {
            true => self
                .handoff_branch(id, &meta.id, Cut::Before(at))
                .unwrap_or(meta),
            false => meta,
        };
        self.emit_conversations();
        let regenerate = edit.is_none();
        let out = match edit {
            None => None,
            Some(Edited::Out(out)) => Some(out),
            Some(Edited::Words(text)) => {
                // Words alone: the message's images stay with it (read in the conversation it
                // forks, open since the user edits one of its messages).
                let images = self.images_of(id, at);
                let files = attach::back(&self.files, &images);
                Some(conversations::Out { text, files })
            }
        };
        if let Some(out) = out {
            self.post(&meta.id, out, None);
        }
        // A message's answer on another model: listed with its conversation's last message, so a
        // stop of the conversation reaches it (`fan`).
        let fanned = fan.is_some() && regenerate;
        if fanned && let Some(list) = self.fanned.lock().get_mut(id) {
            // Copied: the list names the branch until the conversation's next message.
            list.push(meta.id.clone());
        }
        // Owned: the opening's task checks the list under the parent's id.
        let parent_id = id.to_string();
        // Shared with the opening's task, which outlives this call; the branch's id copied for it.
        let (inner, bid) = (Arc::clone(self), meta.id.clone());
        self.rt.spawn(async move {
            if let Some(chat) = inner.chat(&bid).await
                && let Some(w) = w
            {
                inner.events.send_to(
                    w,
                    EngineEvent::Opened {
                        id: bid.clone(),
                        count: chat.mem.count(),
                    },
                );
            }
            // Stopped before it began (`take_fanned`): it stays unanswered.
            let stopped = fanned
                && !inner
                    .fanned
                    .lock()
                    .get(&parent_id)
                    .is_some_and(|l| l.contains(&bid));
            if regenerate && !stopped {
                chat::regenerate(&inner, &bid).await;
            }
        });
        Some(meta)
    }

    /// Moves ongoing background ties from `from` to continuation branch `to`, cut at `cut`:
    /// wake-ups now, then (`handoff_ties`) agent-owned scheduled tasks and live non-reviewer
    /// children started before the cut, so their reports reach the branch the user moved to
    /// instead of waking the old one. Children and tasks move only when both branches sit at the
    /// same place in the launch tree (both started by the user, or by the same agent): a
    /// sub-agent's branch is no child of its launcher, and what moved under it would leave that
    /// launcher's reach and limits.
    pub(crate) fn handoff_branch(self: &Arc<Self>, from: &str, to: &str, cut: Cut) -> Option<Meta> {
        let (updated, same_tree) = {
            let mut convs = self.convs.lock();
            let same_tree =
                convs.get(from).map(|m| &m.launched_by) == convs.get(to).map(|m| &m.launched_by);
            // Cloned: wake-ups leave `from` and move to `to` under the same lock.
            let wakes = convs
                .get(from)
                .filter(|m| !m.wakes.is_empty())
                .map(|m| m.wakes.clone());
            let updated = if let Some(mut wakes) = wakes {
                convs.update(from, |m| m.wakes.clear());
                for w in &mut wakes {
                    w.waiting = false;
                }
                convs.update(to, |m| m.wakes = wakes)
            } else {
                None
            };
            (updated, same_tree)
        };
        if same_tree {
            // Off the caller's thread (the window's, for an edit): the cut's date is a journal
            // read. Shared with that task, which outlives this call; the ids copied for it.
            let (inner, from, to) = (Arc::clone(self), from.to_string(), to.to_string());
            self.rt
                .spawn_blocking(move || inner.handoff_ties(&from, &to, cut));
        }
        updated
    }

    /// The tasks and the children of `handoff_branch`: a child moves when it was made at the
    /// latest when the last message before the cut was, all of them for a cut past the end.
    fn handoff_ties(self: &Arc<Self>, from: &str, to: &str, cut: Cut) {
        // Shared: the chat's handle, out of the registry's lock before its journal is read.
        let cut_before = match cut {
            Cut::End => Some(i64::MAX),
            Cut::Before(0) => None,
            Cut::Before(at) => {
                let chat = self.chats.lock().get(from).map(Arc::clone);
                chat.and_then(|chat| match at >= chat.mem.count() {
                    true => Some(i64::MAX),
                    false => chat.mem.message(at - 1).map(|r| r.date),
                })
            }
        };
        // Held in the order of a scheduled run (`schedules_due`, then `start_run`): no run copied
        // before the move starts a child under `from` after it, and no child is launched under
        // `from` between the scan of its children and the move of its tasks.
        let running = self.schedules.running.lock();
        let launch = self.subchats.launching.lock();
        let kids_moved = match cut_before {
            Some(before) => {
                let all_answers = before == i64::MAX;
                let mut convs = self.convs.lock();
                // Owned: a few ids of live children or peers to re-point after scanning `convs`.
                let move_kids: Vec<(String, bool, bool)> = convs
                    .iter()
                    .filter(|m| m.trashed.is_none() && !m.ended && !m.reviewer)
                    .filter_map(|m| {
                        let reparent =
                            m.launched_by.as_deref() == Some(from) && m.created <= before;
                        let retarget_answer =
                            (reparent || all_answers) && m.answer_to.iter().any(|w| w == from);
                        (reparent || retarget_answer)
                            .then(|| (m.id.clone(), reparent, retarget_answer))
                    })
                    .collect();
                let moved = !move_kids.is_empty();
                for (cid, reparent, retarget_answer) in move_kids {
                    convs.update(&cid, |m| {
                        if reparent {
                            // Owned: the child now reports to the continuation branch.
                            m.launched_by = Some(to.to_string());
                        }
                        if retarget_answer {
                            m.answer_to.retain(|w| w != from);
                            if !m.answer_to.iter().any(|w| w == to)
                                && m.launched_by.as_deref() != Some(to)
                            {
                                // Owned: the continuation branch keeps expecting this reply.
                                m.answer_to.push(to.to_string());
                            }
                        }
                    });
                }
                moved
            }
            None => false,
        };
        let tasks_moved = self.handoff_schedules(from, to);
        drop(launch);
        drop(running);
        // Told after the locks: telling needs neither, and a run waiting on them goes on sooner.
        if kids_moved {
            self.emit_conversations();
        }
        if tasks_moved {
            self.emit_schedules();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use alpaa_core::Kind;
    use alpaa_memory::NewMsg;

    use crate::conversations::now_ms;

    /// A continuation branch (`fan = None`) takes over wake-ups, agent-owned schedules, and live
    /// non-reviewer children created before the cut, leaving post-cut children, reviewers, and
    /// ended children untouched; a fan-out branch (`fan = Some`) leaves everything on the parent,
    /// and a sub-agent's branch leaves its children and tasks under it. `list_chats` also omits the caller's own branch family and deduplicates other families.
    #[test]
    fn continuation_branch_hands_off_background_ties_and_list_chats_hides_sibling_branches() {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let (e, _rx) = crate::Engine::start_on(
            rt.handle().clone(),
            crate::Options {
                paths: crate::config::Paths::in_dir(dir.path()),
                factory: Arc::new(|_, _| None),
                pricer: Arc::new(|_, _| 0),
                features: Default::default(),
            },
        );
        e.add_connector(crate::demo::connector());
        let parent = e.create().id;
        let inner = &e.inner;

        // Open `parent` and log two messages with controlled timestamps so the cut at message 1
        // separates pre-cut children from post-cut children deterministically.
        let chat = rt.block_on(inner.chat(&parent)).expect("parent opens");
        let t0 = now_ms() - 10_000;
        let mut msg0 = NewMsg::new(Kind::User, "first");
        msg0.date = Some(t0);
        let mut msg1 = NewMsg::new(Kind::User, "second");
        msg1.date = Some(t0 + 5_000);
        chat.logged(|mem| mem.push(vec![msg0, msg1])).unwrap();

        let make_child = |title: &str, created: i64, reviewer: bool, ended: bool| -> String {
            let id = e.create().id;
            inner.convs.lock().update(&id, |m| {
                m.title = title.into();
                m.launched_by = Some(parent.clone());
                m.created = created;
                m.reviewer = reviewer;
                m.ended = ended;
            });
            id
        };
        let pre_kid = make_child("Pre", t0 - 1_000, false, false);
        let post_kid = make_child("Post", t0 + 2_000, false, false);
        let reviewer_kid = make_child("Review", t0 - 1_000, true, false);
        let ended_kid = make_child("Ended", t0 - 1_000, false, true);

        // Agent-owned wake-up and schedule on `parent`.
        let set = serde_json::json!({ "name": "ci", "every": "10m", "instruction": "Look." });
        inner.wake_tool(&parent, crate::wake::prompt::SET, &set);
        let plan = serde_json::json!({ "name": "nightly", "every": "1d", "task": "Check." });
        rt.block_on(inner.schedule_tool(&parent, crate::schedules::prompt::SCHEDULE, &plan));

        // Fan-out branch (`fan = Some`): parent keeps wakes, schedules, and all children.
        let pick = inner.pick_of(&parent).unwrap();
        let fan = inner
            .branch_on(None, &parent, 1, None, Some(pick))
            .expect("fan branch");
        assert_eq!(inner.convs.lock().get(&parent).unwrap().wakes.len(), 1);
        assert_eq!(
            inner
                .convs
                .lock()
                .get(&pre_kid)
                .unwrap()
                .launched_by
                .as_deref(),
            Some(parent.as_str())
        );
        assert_eq!(
            e.schedules()[0].by.as_deref(),
            Some(parent.as_str()),
            "fan-out keeps schedule on parent"
        );

        // Continuation branch (`fan = None`) cut at message 1: takes wakes, schedule, and pre_kid.
        let edited = Some(crate::Edited::Words("second edited".into()));
        let cont = inner
            .branch_on(None, &parent, 1, edited, None)
            .expect("continuation branch");
        let launcher = |cid: &str| inner.convs.lock().get(cid).unwrap().launched_by.clone();
        assert_eq!(inner.convs.lock().get(&parent).unwrap().wakes.len(), 0);
        assert_eq!(inner.convs.lock().get(&cont.id).unwrap().wakes.len(), 1);
        // The tasks move last, off the caller's thread, under the locks the children move under.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while e.schedules()[0].by.as_deref() != Some(cont.id.as_str()) {
            assert!(
                std::time::Instant::now() < deadline,
                "the continuation never took the task over"
            );
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert_eq!(launcher(&pre_kid).as_deref(), Some(cont.id.as_str()));
        assert_eq!(launcher(&post_kid).as_deref(), Some(parent.as_str()));
        assert_eq!(launcher(&reviewer_kid).as_deref(), Some(parent.as_str()));
        assert_eq!(launcher(&ended_kid).as_deref(), Some(parent.as_str()));

        // A sub-agent's continuation is no child of its launcher: its own children and tasks
        // stay under it, inside the launcher's reach and limits.
        let sub = e.create().id;
        inner
            .convs
            .lock()
            .update(&sub, |m| m.launched_by = Some(cont.id.clone()));
        let sub_chat = rt.block_on(inner.chat(&sub)).expect("sub-agent opens");
        let mut msg0 = NewMsg::new(Kind::User, "task");
        msg0.date = Some(t0);
        let mut msg1 = NewMsg::new(Kind::User, "more");
        msg1.date = Some(t0 + 5_000);
        sub_chat.logged(|mem| mem.push(vec![msg0, msg1])).unwrap();
        let grand = e.create().id;
        inner.convs.lock().update(&grand, |m| {
            m.launched_by = Some(sub.clone());
            m.created = t0 - 1_000;
        });
        let plan = serde_json::json!({ "name": "hourly", "every": "1h", "task": "Poll." });
        rt.block_on(inner.schedule_tool(&sub, crate::schedules::prompt::SCHEDULE, &plan));
        let edited = Some(crate::Edited::Words("more edited".into()));
        let sub_cont = inner
            .branch_on(None, &sub, 1, edited, None)
            .expect("sub-agent continuation");
        assert_eq!(launcher(&sub_cont.id), None);
        assert_eq!(launcher(&grand).as_deref(), Some(sub.as_str()));
        let hourly = e.schedules().into_iter().find(|s| s.name == "hourly");
        assert_eq!(hourly.unwrap().by.as_deref(), Some(sub.as_str()));

        // Another unrelated family with two branches: `list_chats` lists it once (newest branch)
        // and hides `parent` and `fan` (the caller's own branch family).
        let other_root = e.create().id;
        let other_branch = e.create().id;
        inner.convs.lock().update(&other_root, |m| {
            m.title = "Other".into();
            m.updated = t0 + 100;
        });
        inner.convs.lock().update(&other_branch, |m| {
            m.title = "Other".into();
            m.parent = Some(crate::conversations::Parent {
                id: other_root.clone(),
                at: 0,
            });
            m.updated = t0 + 200;
        });
        // A child the user went on in a branch of: named by that branch, as started by the caller.
        let asked = e.create().id;
        let asked_on = e.create().id;
        inner.convs.lock().update(&asked, |m| {
            m.title = "Asked".into();
            m.launched_by = Some(cont.id.clone());
        });
        inner.convs.lock().update(&asked_on, |m| {
            m.title = "Asked".into();
            m.parent = Some(crate::conversations::Parent {
                id: asked.clone(),
                at: 1,
            });
            m.updated = now_ms() + 60_000;
        });
        let listed = rt.block_on(inner.subchat_tool(
            &cont.id,
            crate::subchats::prompt::LIST,
            &serde_json::json!({}),
        ));
        assert!(!listed.contains(&parent), "parent hidden: {listed}");
        assert!(!listed.contains(&fan.id), "sibling fan hidden: {listed}");
        assert!(
            listed.contains(&format!("{pre_kid} \"Pre\"")) && listed.contains("(started by you)"),
            "re-parented child listed as started by continuation branch: {listed}"
        );
        let asked_line = listed.lines().find(|l| l.contains("\"Asked\""));
        assert!(
            asked_line.is_some_and(|l| l.contains(&asked_on) && l.contains("(started by you)")),
            "a child's continuation stands for it: {listed}"
        );
        assert!(
            !listed.contains(&asked),
            "its first version omitted: {listed}"
        );
        assert!(
            listed.contains(&other_branch),
            "latest branch of other family shown: {listed}"
        );
        assert!(
            !listed.contains(&other_root),
            "superseded branch of other family omitted: {listed}"
        );
        e.shutdown();
    }
}
