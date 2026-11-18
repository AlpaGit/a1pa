use super::*;
use crate::Options;
use crate::config::Paths;
use crate::conversations::{Mail, Out, Queued};

fn engine() -> (tokio::runtime::Runtime, tempfile::TempDir, Engine) {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (e, _rx) = Engine::start_on(
        rt.handle().clone(),
        Options {
            paths: Paths::in_dir(dir.path()),
            factory: Arc::new(|_, _| None),
            pricer: Arc::new(|_, _| 0),
            features: Default::default(),
        },
    );
    e.tests_without_search_index();
    (rt, dir, e)
}

fn child(e: &Engine, parent: &str, title: &str) -> String {
    let mut convs = e.inner.convs.lock();
    let child = convs.create(None, None, title.into(), Vec::new());
    convs.update(&child.id, |m| {
        m.launched_by = Some(parent.into());
        m.mail.push(Mail::new("A task".into()));
    });
    child.id
}

#[test]
fn successful_children_are_archived_but_stopped_or_pending_children_are_kept() {
    let (rt, _dir, e) = engine();
    let parent = e.create().id;
    for (stopped, pending) in [(false, false), (true, false), (false, true)] {
        let id = child(&e, &parent, "Worker");
        e.inner.convs.lock().update(&id, |m| {
            if !pending {
                m.mail.clear();
            }
        });
        let chat = rt.block_on(e.inner.chat(&id)).unwrap();
        e.inner
            .turn_ended(&chat, stopped, &crate::TurnState::Idle, None);
        let m = e.conversations().into_iter().find(|m| m.id == id).unwrap();
        assert_eq!(m.settled, !stopped && !pending);
        assert!(!m.ended, "archiving keeps the child reusable");
    }
    let coordinator = child(&e, &parent, "Coordinator");
    let descendant = child(&e, &coordinator, "Worker");
    e.inner
        .convs
        .lock()
        .update(&coordinator, |m| m.mail.clear());
    let chat = rt.block_on(e.inner.chat(&coordinator)).unwrap();
    e.inner
        .turn_ended(&chat, false, &crate::TurnState::Idle, None);
    assert!(
        !e.conversations()
            .iter()
            .find(|m| m.id == coordinator)
            .unwrap()
            .settled
    );
    // The descendant's task is done, but a new coordinator turn won admission meanwhile.
    e.inner.convs.lock().update(&descendant, |m| m.mail.clear());
    chat.st.lock().busy = true;
    e.inner
        .turn_ended(&chat, false, &crate::TurnState::Idle, None);
    assert!(
        !e.conversations()
            .iter()
            .find(|m| m.id == coordinator)
            .unwrap()
            .settled
    );
    chat.st.lock().busy = false;
    let worker = child(&e, &parent, "Branched worker");
    e.inner.convs.lock().update(&worker, |m| m.mail.clear());
    let worker_chat = rt.block_on(e.inner.chat(&worker)).unwrap();
    worker_chat
        .mem
        .push(vec![
            alpaa_memory::NewMsg::new(alpaa_core::Kind::User, "Task"),
            alpaa_memory::NewMsg::new(alpaa_core::Kind::Agent, "Done"),
        ])
        .unwrap();
    let branch = e.create().id;
    e.inner.convs.lock().update(&branch, |m| {
        m.parent = Some(crate::conversations::Parent {
            id: worker.clone(),
            at: 1,
        })
    });
    let chat = rt.block_on(e.inner.chat(&branch)).unwrap();
    e.inner
        .turn_ended(&chat, false, &crate::TurnState::Idle, None);
    assert!(
        e.conversations()
            .iter()
            .filter(|m| m.id == branch || m.id == worker)
            .all(|m| m.settled)
    );
    e.shutdown();
}

fn limits(total: u32, each: u32) -> Limits {
    Limits {
        total: NonZeroU32::new(total),
        each: NonZeroU32::new(each),
        a1pa_only: false,
    }
}

#[test]
fn each_ancestor_counts_the_whole_family_and_a_rest_returns_its_slot() {
    let (_rt, _dir, e) = engine();
    let root = e.create().id;
    e.set_subagents(&root, Some(limits(2, 0)));
    let a = child(&e, &root, "Read files");
    let b = child(&e, &a, "Check parser");
    // A child may tighten its own scope, but cannot loosen its ancestor's whole-family cap.
    e.set_subagents(&a, Some(limits(10, 0)));
    let refused = e.inner.admit_subagent(&a).unwrap_err();
    assert!(refused.contains("total subagent limit is 2"), "{refused}");
    assert!(refused.contains(&a) && refused.contains("Read files"));
    assert!(refused.contains(&b) && refused.contains("Check parser"));
    assert!(refused.contains("No task was queued") && refused.contains("stop_chat"));
    assert_eq!(e.subagent_status(&a).total_active, 2);
    e.inner.convs.lock().update(&b, |m| m.mail.clear());
    assert!(e.inner.admit_subagent(&a).is_ok());
    assert_eq!(e.subagent_status(&root).total_active, 1);
    e.shutdown();
}

#[test]
fn a_conversation_overrides_the_settings_and_each_agent_has_its_own_children() {
    let (_rt, _dir, e) = engine();
    e.set_config(|c| c.subagents = limits(1, 1));
    let root = e.create().id;
    e.set_subagents(&root, Some(limits(0, 1)));
    let a = child(&e, &root, "Worker");
    let refused = e.inner.admit_subagent(&root).unwrap_err();
    assert!(
        refused.contains("per agent subagent limit is 1"),
        "{refused}"
    );
    assert!(e.inner.admit_subagent(&a).is_ok());
    let _b = child(&e, &a, "Reviewer");
    assert_eq!(e.subagent_status(&root).total_active, 2);
    assert_eq!(e.subagent_status(&root).each_active, 1);
    assert_eq!(e.subagent_status(&a).each_active, 1);
    e.shutdown();
}

#[test]
fn ending_a_descendant_is_durable_preserves_unsent_words_and_prevents_agent_restart() {
    let (rt, dir, e) = engine();
    let root = e.create().id;
    let a = child(&e, &root, "Worker");
    let b = child(&e, &a, "Reviewer");
    e.inner.convs.lock().update(&a, |m| m.mail.clear());
    // Exercise stop's open-chat path too: its now-empty queue must not return anything twice.
    let chat = rt.block_on(e.inner.chat(&a)).unwrap();
    e.inner.convs.lock().update(&a, |m| {
        m.draft = "Existing draft".into();
        m.sending.push(crate::conversations::Sending {
            at: None,
            out: Out::text("Already being logged".into()),
            from: None,
            returned: false,
            taken: false,
        });
        m.queue
            .push(Queued::new(Out::text("User words kept".into())));
        m.queue.push(Queued::new(Out::text("Later words".into())));
    });
    assert!(e.inner.end_child(&a, &root).is_err());
    e.inner.end_child(&root, &a).unwrap();
    let metas = e.conversations();
    let ended = metas.iter().find(|m| m.id == a).unwrap();
    assert!(ended.settled);
    let expected = "Already being logged\n\nUser words kept\n\nLater words\n\nExisting draft";
    assert!(ended.ended);
    assert_eq!(ended.draft, expected);
    assert!(ended.queue.is_empty());
    assert!(ended.sending[0].returned);
    assert!(metas.iter().find(|m| m.id == b).unwrap().ended);
    assert_eq!(e.subagent_status(&root).total_active, 0);
    assert!(
        e.inner
            .mail_chat(&root, &a, "Start again")
            .unwrap_err()
            .contains("Only a new message from the user")
    );
    e.shutdown();
    drop(chat);
    drop(e);
    let (reopened, _) = Engine::start_on(
        rt.handle().clone(),
        Options {
            paths: Paths::in_dir(dir.path()),
            factory: Arc::new(|_, _| None),
            pricer: Arc::new(|_, _| 0),
            features: Default::default(),
        },
    );
    reopened.tests_without_search_index();
    let metas = reopened.conversations();
    let ended = metas.iter().find(|m| m.id == a).unwrap();
    assert!(ended.ended && ended.queue.is_empty());
    assert_eq!(ended.draft, expected);
    assert_eq!(reopened.subagent_status(&root).total_active, 0);
    reopened.shutdown();
}

#[test]
fn simultaneous_launches_cannot_take_the_same_last_slot() {
    // No background delivery runs until these real tool calls have both returned. Thus the
    // first task cannot happen to finish and free its place before the second call arrives.
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (e, _) = Engine::start_on(
        rt.handle().clone(),
        Options {
            paths: Paths::in_dir(dir.path()),
            factory: Arc::new(|_, _| None),
            pricer: Arc::new(|_, _| 0),
            features: Default::default(),
        },
    );
    e.tests_without_search_index();
    e.add_connector(crate::demo::connector());
    let root = e.create().id;
    e.set_subagents(&root, Some(limits(1, 0)));
    let gate = std::sync::Barrier::new(2);
    let results = std::thread::scope(|scope| {
        let run = || {
            gate.wait();
            futures::executor::block_on(e.inner.start_child(
                &root,
                &serde_json::json!({"title":"Worker", "task":"Read the files"}),
            ))
        };
        let first = scope.spawn(run);
        let second = scope.spawn(run);
        [first.join().unwrap(), second.join().unwrap()]
    });
    assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 1);
    assert_eq!(e.subagent_status(&root).total_active, 1);
    e.shutdown();
}

#[test]
fn native_work_already_running_keeps_its_places_and_new_calls_use_a1pa() {
    let (_rt, _dir, e) = engine();
    let root = e.create().id;
    assert!(!e.inner.native_subagents(&root));
    e.inner.cli_agent_told(
        &root,
        alpaa_core::Subagent::Started {
            call: "native1".into(),
            what: "Read files".into(),
            kind: "Explore".into(),
            task: String::new(),
            parent: None,
            background: false,
            cli: "Claude Code",
        },
    );
    e.set_subagents(&root, Some(limits(1, 0)));
    assert!(!e.inner.native_subagents(&root));
    assert_eq!(e.subagent_status(&root).total_active, 1);
    let refusal = e.inner.admit_subagent(&root).unwrap_err();
    assert!(refusal.contains("native1") && refusal.contains("Read files"));
    e.set_subagents(
        &root,
        Some(Limits {
            a1pa_only: true,
            ..Limits::default()
        }),
    );
    assert!(!e.inner.native_subagents(&root));
    e.set_subagents(&root, Some(Limits::default()));
    assert!(!e.inner.native_subagents(&root));
    e.shutdown();
}

#[test]
fn an_automatic_continuation_without_a_slot_keeps_its_words_and_tells_its_parent() {
    let (rt, dir, e) = engine();
    let root = e.create().id;
    e.set_subagents(&root, Some(limits(1, 0)));
    let idle = child(&e, &root, "Idle worker");
    e.inner.convs.lock().update(&idle, |m| m.mail.clear());
    let _working = child(&e, &root, "Current worker");
    let chat = rt.block_on(e.inner.chat(&idle)).unwrap();
    chat.mem
        .push(vec![alpaa_memory::NewMsg::new(
            alpaa_core::Kind::Work,
            "A report kept whole",
        )])
        .unwrap();
    chat.st.lock().wait.push((0, 1));
    e.inner.waits.waiting(&idle, &[(0, 1)], &e.inner.saver);
    crate::chat::kick(&e.inner, &chat);
    let st = chat.st.lock();
    assert!(!st.busy && st.wait.is_empty());
    assert_eq!(st.carry, [(0, 1)]);
    drop(st);
    assert!(e.inner.subchats.failing.lock().contains(&idle));
    assert!(
        e.conversations()
            .iter()
            .find(|m| m.id == root)
            .unwrap()
            .mail
            .iter()
            .any(|m| m.text.contains(super::super::prompt::LIMIT_HELD))
    );
    assert_eq!(chat.mem.message(0).unwrap().text, "A report kept whole");
    e.shutdown();
    drop(chat);
    drop(e);
    let (reopened, _) = Engine::start_on(
        rt.handle().clone(),
        Options {
            paths: Paths::in_dir(dir.path()),
            factory: Arc::new(|_, _| None),
            pricer: Arc::new(|_, _| 0),
            features: Default::default(),
        },
    );
    reopened.tests_without_search_index();
    assert!(!reopened.inner.waits.ids().contains(&idle));
    let chat = rt.block_on(reopened.inner.chat(&idle)).unwrap();
    assert!(!chat.st.lock().busy);
    assert!(chat.st.lock().wait.is_empty());
    assert_eq!(chat.mem.message(0).unwrap().text, "A report kept whole");
    reopened.shutdown();
}

#[test]
fn ending_during_receipt_sync_returns_the_old_send_but_a_new_user_send_reopens() {
    let (rt, _dir, e) = engine();
    let parent = e.create().id;
    let id = child(&e, &parent, "Worker");
    e.inner.convs.lock().update(&id, |m| m.mail.clear());
    let (paused_tx, paused_rx) = tokio::sync::oneshot::channel();
    let (resume_tx, resume_rx) = tokio::sync::oneshot::channel();
    *e.inner.subchats.send_gate.lock() = Some((paused_tx, resume_rx));
    e.inner.post(&id, Out::text("Before end".into()), None);
    rt.block_on(async {
        tokio::time::timeout(std::time::Duration::from_secs(20), paused_rx).await
    })
    .unwrap()
    .unwrap();
    e.inner.end_child(&parent, &id).unwrap();
    let ended = e.conversations().into_iter().find(|m| m.id == id).unwrap();
    assert!(ended.ended);
    assert_eq!(ended.draft, "Before end");
    assert!(ended.sending[0].returned);
    // The persistent receipt itself survives encoding, while the RAM delivery bit does not.
    let disk: crate::conversations::Sending =
        serde_json::from_slice(&serde_json::to_vec(&ended.sending[0]).unwrap()).unwrap();
    assert!(disk.returned && !disk.taken);
    e.inner.post(&id, Out::text("After end".into()), None);
    resume_tx.send(()).unwrap();
    rt.block_on(async {
        tokio::time::timeout(std::time::Duration::from_secs(20), async {
            while e.inner.lanes.lock().contains_key(&id) {
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap();
    });
    let m = e.conversations().into_iter().find(|m| m.id == id).unwrap();
    assert!(!m.ended);
    assert_eq!(m.draft.matches("Before end").count(), 1);
    assert!(!m.draft.contains("After end"));
    let chat = rt.block_on(e.inner.chat(&id)).unwrap();
    assert_eq!(chat.mem.message(0).unwrap().text, "Before end");
    assert_eq!(chat.mem.message(1).unwrap().text, "After end");
    assert!(chat.st.lock().outs.iter().all(|(at, _)| *at != 0));
    e.shutdown();
}

#[test]
fn a_kick_already_on_its_way_cannot_cross_a_durable_end() {
    let (rt, _dir, e) = engine();
    let root = e.create().id;
    let id = child(&e, &root, "Worker");
    e.inner.convs.lock().update(&id, |m| m.mail.clear());
    let chat = rt.block_on(e.inner.chat(&id)).unwrap();
    chat.mem
        .push(vec![alpaa_memory::NewMsg::new(
            alpaa_core::Kind::Work,
            "Ready to wake",
        )])
        .unwrap();
    chat.st.lock().wait.push((0, 1));
    let (paused_tx, paused_rx) = std::sync::mpsc::channel();
    let (resume_tx, resume_rx) = std::sync::mpsc::channel();
    *e.inner.subchats.kick_gate.lock() = Some((paused_tx, resume_rx));
    std::thread::scope(|scope| {
        let wake = scope.spawn(|| crate::chat::kick(&e.inner, &chat));
        paused_rx
            .recv_timeout(std::time::Duration::from_secs(20))
            .unwrap();
        e.inner.end_child(&root, &id).unwrap();
        resume_tx.send(()).unwrap();
        wake.join().unwrap();
    });
    assert!(!chat.st.lock().busy);
    assert!(!e.inner.began.lock().contains_key(&id));
    assert!(e.conversations().iter().find(|m| m.id == id).unwrap().ended);
    e.shutdown();
}

#[test]
fn stop_during_send_now_logging_returns_the_message_without_starting_other_models() {
    for receipt_ready in [false, true] {
        let (rt, _dir, e) = engine();
        let id = e.create().id;
        let chat = rt.block_on(e.inner.chat(&id)).unwrap();
        let (inbox, mut inputs) = tokio::sync::mpsc::unbounded_channel();
        let halt = tokio_util::sync::CancellationToken::new();
        {
            let mut st = chat.st.lock();
            st.busy = true;
            st.calls = 1;
            st.halt = Some(halt.clone());
            st.inbox = Some(inbox);
        }
        let (paused_tx, paused_rx) = tokio::sync::oneshot::channel();
        let (resume_tx, resume_rx) = tokio::sync::oneshot::channel();
        *e.inner.subchats.send_gate.lock() = Some((paused_tx, resume_rx));
        e.send_to_models(
            &id,
            Out::text("Return after Stop".into()),
            if receipt_ready {
                Vec::new()
            } else {
                vec![alpaa_core::Pick {
                    connector: "another".into(),
                    model: "model".into(),
                    effort: None,
                    speed: None,
                }]
            },
            crate::Going::Now,
        );
        rt.block_on(async {
            // Keep the claim unpolled after its lane receipt arrives: Stop must also handle
            // this gap before the connector actually receives the admitted message.
            let mut claim = std::pin::pin!(inputs.recv().await.unwrap().claim());
            assert!(futures::poll!(claim.as_mut()).is_pending());
            tokio::time::timeout(std::time::Duration::from_secs(20), paused_rx)
                .await
                .unwrap()
                .unwrap();
            let mut resume = Some(resume_tx);
            // The running provider can append a tool result during receipt sync. The user's
            // actual root then differs from its pre-write recovery watermark.
            chat.mem
                .push(vec![alpaa_memory::NewMsg::new(
                    alpaa_core::Kind::Echo,
                    "Tool finished meanwhile",
                )])
                .unwrap();
            if receipt_ready {
                resume.take().unwrap().send(()).unwrap();
                tokio::time::timeout(std::time::Duration::from_secs(20), async {
                    while e.inner.lanes.lock().contains_key(&id) {
                        tokio::task::yield_now().await;
                    }
                })
                .await
                .unwrap();
            }
            e.inner
                .convs
                .lock()
                .update(&id, |m| m.draft = "Existing draft".into());
            e.send(&id, "Queued after".into());
            if receipt_ready {
                chat.st.lock().busy = false;
            }
            e.stop(&id);
            assert!(
                tokio::time::timeout(std::time::Duration::from_secs(20), claim)
                    .await
                    .unwrap()
                    .is_none()
            );
            // The provider can finish its stop before the disk lane finishes its old write.
            {
                let mut st = chat.st.lock();
                st.busy = false;
                st.inbox = None;
            }
            if let Some(resume) = resume {
                resume.send(()).unwrap();
            }
            tokio::time::timeout(std::time::Duration::from_secs(20), async {
                while e.inner.lanes.lock().contains_key(&id) {
                    tokio::task::yield_now().await;
                }
            })
            .await
            .unwrap();
        });
        let m = e.conversations().into_iter().find(|m| m.id == id).unwrap();
        assert_eq!(
            m.draft,
            "Return after Stop\n\nQueued after\n\nExisting draft"
        );
        assert!(chat.st.lock().sent.is_empty());
        assert!(chat.st.lock().wait.is_empty());
        assert_eq!(e.conversations().len(), 1);
        assert!(e.inner.fanned.lock().is_empty());
        e.shutdown();
    }
}

#[test]
fn an_ended_sending_receipt_is_settled_without_replay_after_a_real_reopen() {
    let (rt, dir, e) = engine();
    let root = e.create().id;
    let id = child(&e, &root, "Worker");
    e.inner.convs.lock().update(&id, |m| {
        m.mail.clear();
        m.sending.push(crate::conversations::Sending {
            at: None,
            out: Out::text("Still logging".into()),
            from: Some((17, 1)),
            returned: false,
            taken: false,
        });
    });
    e.inner.end_child(&root, &id).unwrap();
    assert_eq!(
        e.conversations().iter().find(|m| m.id == id).unwrap().draft,
        "Still logging"
    );
    e.shutdown();
    drop(e);
    let (e, _) = Engine::start_on(
        rt.handle().clone(),
        Options {
            paths: Paths::in_dir(dir.path()),
            factory: Arc::new(|_, _| None),
            pricer: Arc::new(|_, _| 0),
            features: Default::default(),
        },
    );
    e.tests_without_search_index();
    let chat = rt.block_on(e.inner.chat(&id)).unwrap();
    assert_eq!(chat.mem.count(), 0);
    let m = e.conversations().into_iter().find(|m| m.id == id).unwrap();
    assert_eq!(m.draft, "Still logging");
    assert!(m.sending.is_empty() && m.ended);
    assert!(!chat.st.lock().busy);
    e.shutdown();
}
