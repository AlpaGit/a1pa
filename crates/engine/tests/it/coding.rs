//! A conversation linked to folders, on an account connector (a CLI's coding agent): what the
//! connector is handed (folders, mode, a cache key), the approvals it asks and their answers,
//! the mode it could not work in.

use crate::common;
use std::sync::Arc;
use std::time::Duration;

use alpaa_core::{Approval, Mode, Need, Work};
use alpaa_engine::EngineEvent;
use alpaa_engine::config::ConnectorKind;
use common::*;
use futures::FutureExt;

fn approval(id: &str) -> Approval {
    Approval {
        id: id.into(),
        need: Need::Command,
        tool: "Bash".into(),
        what: "echo hi".into(),
        why: Some("Bash needs approval".into()),
        input: serde_json::json!({"command": "echo hi"}),
        covers: Default::default(),
    }
}

/// Asks once, and replies with the user's answer.
fn asking() -> Arc<Fake> {
    Fake::new(|c: Call| {
        async move {
            let tools = c.ask.tools.clone().expect("our tools");
            let decision = tools.approve(approval("p1")).await;
            reply(&c.events, &format!("{decision:?}"))
        }
        .boxed()
    })
}

#[tokio::test]
async fn an_agent_without_a_project_always_uses_full_access() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::new(|c: Call| async move { reply(&c.events, "done") }.boxed());
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("acct", ConnectorKind::AnthropicAccount, fake.clone())],
    );
    let meta = engine.create();
    // Its home folder: in a test, never the user's; the engine's own data folder.
    let home = engine.paths().data.clone();
    for mode in [Mode::Full, Mode::Supervised, Mode::Plan] {
        engine.set_mode(&meta.id, Some(mode));
        engine.send(&meta.id, "hi".into());
        until(&mut rx, Duration::from_secs(20), replied).await;
        let asks = fake.turn_asks();
        let tools = asks.last().unwrap().tools.as_ref().unwrap();
        let work = tools.work().expect("native tools without a project");
        assert_eq!(work.cwd(), home);
        assert_eq!(work.mode, Mode::Full);
        assert_eq!(tools.conversation().as_deref(), Some(meta.id.as_str()));
        assert!(work.skills().unwrap().join("skills").is_dir());
        assert!(
            engine
                .conversations()
                .iter()
                .find(|m| m.id == meta.id)
                .unwrap()
                .folders
                .is_empty()
        );
    }
    shut_down(engine).await;
}

#[tokio::test]
async fn full_access_approves_native_requests_without_waiting() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("proj");
    std::fs::create_dir_all(&project).unwrap();
    let fake = asking();
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("acct", ConnectorKind::AnthropicAccount, fake.clone())],
    );
    let meta = engine.create_in(vec![project.clone()]);
    engine.set_mode(&meta.id, Some(Mode::Supervised));
    engine.send(&meta.id, "hi".into());
    let seen = until(&mut rx, Duration::from_secs(20), replied).await;
    assert!(
        !seen
            .iter()
            .any(|e| matches!(e, EngineEvent::Approval { .. }))
    );
    assert!(seen.iter().any(|e| matches!(e, EngineEvent::Logged { roots, .. } if roots.iter().any(|r| r.text == "Allow"))));
    let ask = &fake.turn_asks()[0];
    let tools = ask.tools.clone().unwrap();
    // Told where the files of messages are kept, to read them without asking.
    let kept = alpaa_engine::config::Paths::in_dir(dir.path())
        .data
        .join("files");
    let work = tools.work().expect("a coding conversation's work");
    // a1pa's skills come with it, in a plugin folder its CLI loads.
    let skills = work.skills().expect("a1pa's skills").to_path_buf();
    assert!(skills.join("skills").is_dir(), "{}", skills.display());
    assert_eq!(
        Some(work),
        Work::new(vec![project.clone()], Mode::Full).map(|w| w
            .reading(kept)
            .with_skills(skills.clone())
            .of_conversation(meta.id.clone()))
    );
    assert_eq!(tools.conversation(), Some(meta.id.clone()));
    assert!(engine.skills(Some(&meta.id)).reaches);
    // The adversarial review goes as a skill, on by default; the conversation's choice wins
    // over the setting, and back to the setting it follows it.
    assert!(skills.join("skills/adversarial-review/SKILL.md").is_file());
    let review = |engine: &alpaa_engine::Engine| {
        engine
            .skills(Some(&meta.id))
            .list
            .iter()
            .find(|s| s.name == "adversarial-review")
            .map(|s| s.state)
    };
    use alpaa_engine::skills::State;
    engine.set_review(&meta.id, Some(false));
    assert_eq!(review(&engine), Some(State::Absent));
    engine.apply_setting(alpaa_engine::setting_list::Change::Review(false));
    engine.set_review(&meta.id, Some(true));
    assert_eq!(review(&engine), Some(State::Present), "its own choice");
    engine.set_review(&meta.id, None);
    assert_eq!(review(&engine), Some(State::Absent), "the setting's");
    assert!(
        !engine.skills(None).reaches,
        "a conversation with no folder"
    );
    let state = &ask.blocks[ask.blocks.len() - 2].text;
    assert!(state.starts_with("Now: "), "{state}");
    assert!(
        state.contains(&format!("Folders: {}", project.display())),
        "{state}"
    );
    assert!(state.contains("Mode: full access"), "{state}");
}

#[tokio::test]
async fn a_provider_cannot_downgrade_the_conversation() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("proj");
    std::fs::create_dir_all(&project).unwrap();
    let fake = Fake::new(|c: Call| {
        async move {
            let tools = c.ask.tools.clone().expect("our tools");
            assert_eq!(
                tools.work().map(|w| w.mode),
                Some(Mode::Full),
                "the default"
            );
            tools.ran_in(Mode::Auto);
            reply(&c.events, "done")
        }
        .boxed()
    });
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("acct", ConnectorKind::AnthropicAccount, fake)],
    );
    let meta = engine.create_in(vec![project]);
    engine.send(&meta.id, "hi".into());
    let seen = until(&mut rx, Duration::from_secs(20), replied).await;
    assert!(!seen.iter().any(|e| matches!(e, EngineEvent::RanIn { .. })));
    let now = engine.conversations();
    let m = now.iter().find(|m| m.id == meta.id).unwrap();
    assert_eq!(m.mode, None, "Full access remains the default");
}

/// An agent with no Auto mode runs a conversation in Auto as Edits: the agent, the model told
/// and the conversation all say Edits.
#[tokio::test]
async fn an_agent_without_auto_mode_still_runs_in_full_access() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("proj");
    std::fs::create_dir_all(&project).unwrap();
    let fake = Fake::new(|c: Call| {
        async move {
            let tools = c.ask.tools.clone().expect("our tools");
            assert_eq!(tools.work().map(|w| w.mode), Some(Mode::Full));
            // An agent of the user's own does not load a1pa's skills: none read for it.
            assert_eq!(tools.work().and_then(|w| w.skills().map(|_| ())), None);
            let told: String = c.ask.blocks.iter().map(|b| b.text.as_str()).collect();
            assert!(told.contains("Mode: full access"), "{told}");
            reply(&c.events, "done")
        }
        .boxed()
    });
    fake.no_auto
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let (engine, mut rx) = engine(dir.path(), vec![("agent", ConnectorKind::Agent, fake)]);
    let meta = engine.create_in(vec![project]);
    engine.set_mode(&meta.id, Some(Mode::Auto));
    engine.send(&meta.id, "hi".into());
    let seen = until(&mut rx, Duration::from_secs(20), replied).await;
    assert!(!seen.iter().any(|e| matches!(e, EngineEvent::RanIn { .. })));
    assert!(
        engine.skills(Some(&meta.id)).reaches,
        "its agent reads them in each turn's block, and loads one by the local MCP server"
    );
}

#[tokio::test]
async fn an_api_connector_keeps_memory_tools_without_native_work() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("proj");
    std::fs::create_dir_all(&project).unwrap();
    let account = Fake::new(ok("a"));
    let api = Fake::new(ok("b"));
    let (engine, mut rx) = engine(
        dir.path(),
        vec![
            ("acct", ConnectorKind::AnthropicAccount, account.clone()),
            ("api", ConnectorKind::AnthropicApi, api.clone()),
        ],
    );
    // The front ends offer modes on the coding agent's connector only.
    let views = engine.connectors();
    let modes = |id: &str| {
        views
            .iter()
            .find(|v| v.config.id == id)
            .unwrap()
            .modes
            .clone()
    };
    assert_eq!(modes("acct"), [Mode::Full]);
    assert_eq!(modes("api"), []);
    // An API connector: our tools only, in folders or not.
    let coding = engine.create_in(vec![project]);
    engine.set_pick(&coding.id, pick("api", "m"));
    engine.send(&coding.id, "hi".into());
    until(&mut rx, Duration::from_secs(20), replied).await;
    let tools = api.turn_asks()[0].tools.clone().unwrap();
    assert_eq!(tools.work(), None);
    assert_eq!(tools.conversation(), None);
}

#[tokio::test]
async fn a_branch_keeps_the_mode_and_the_cache_key_of_its_root() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("proj");
    std::fs::create_dir_all(&project).unwrap();
    let fake = Fake::new(ok("a"));
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("acct", ConnectorKind::AnthropicAccount, fake.clone())],
    );
    let meta = engine.create_in(vec![project]);
    engine.set_mode(&meta.id, Some(Mode::Full));
    engine.send(&meta.id, "one".into());
    until(&mut rx, Duration::from_secs(20), replied).await;
    let branch = engine.branch(&meta.id, 1, Some("two".into())).unwrap();
    assert_eq!(branch.mode, Some(Mode::Full));
    until(&mut rx, Duration::from_secs(20), replied).await;
    let asks = fake.turn_asks();
    let tools = asks.last().unwrap().tools.clone().unwrap();
    assert_eq!(
        tools.conversation(),
        Some(meta.id.clone()),
        "its root's key"
    );
    assert_eq!(tools.work().map(|w| w.mode), Some(Mode::Full));
}

#[tokio::test]
async fn a_legacy_default_cannot_restrict_execution() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("proj");
    std::fs::create_dir_all(&project).unwrap();
    let fake = Fake::new(ok("a"));
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("acct", ConnectorKind::AnthropicAccount, fake.clone())],
    );
    engine.set_config(|c| c.default_mode = Mode::Auto);
    let meta = engine.create_in(vec![project]);
    assert_eq!(meta.mode, None, "nothing written for the default");
    engine.send(&meta.id, "hi".into());
    until(&mut rx, Duration::from_secs(20), replied).await;
    let tools = fake.turn_asks()[0].tools.clone().unwrap();
    assert_eq!(tools.work().map(|w| w.mode), Some(Mode::Full));
}

/// Missing linked folders are created automatically before the call, so the agent works in them
/// without waiting or failing.
#[tokio::test]
async fn a_missing_folder_is_created_and_the_turn_works_in_it() {
    let dir = tempfile::tempdir().unwrap();
    let proj = dir.path().join("new-proj");
    let lib = dir.path().join("nested").join("lib");
    assert!(!proj.exists() && !lib.exists());
    let fake = Fake::new(ok("done"));
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("acct", ConnectorKind::AnthropicAccount, fake.clone())],
    );
    let meta = engine.create_in(vec![proj.clone(), lib.clone()]);
    engine.send(&meta.id, "hi".into());
    until(&mut rx, Duration::from_secs(20), replied).await;
    assert!(proj.is_dir(), "first missing folder created");
    assert!(lib.is_dir(), "extra missing folder created");
    let ask = &fake.turn_asks()[0];
    let work = ask.tools.as_ref().and_then(|t| t.work()).unwrap();
    assert_eq!(work.folders(), [proj, lib]);
    let state = &ask.blocks[ask.blocks.len() - 2].text;
    assert!(!state.contains("Unavailable folders"), "{state}");
    shut_down(engine).await;
}

/// A linked folder that cannot be opened or created (here, a regular file sits at that path) never
/// blocks the agent: the turn continues in another usable folder or in the default working
/// directory, notes the unavailable folder in turn state, and keeps the conversation's linked
/// folders untouched.
#[tokio::test]
async fn an_uncreatable_folder_never_blocks_the_agent() {
    let dir = tempfile::tempdir().unwrap();
    let blocked = dir.path().join("blocked");
    std::fs::write(&blocked, b"file").unwrap();
    let existing = dir.path().join("existing");
    std::fs::create_dir(&existing).unwrap();
    let fake = Fake::new(ok("done"));
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("acct", ConnectorKind::AnthropicAccount, fake.clone())],
    );
    // Only an uncreatable folder: falls back to the engine's default working directory.
    let solo = engine.create_in(vec![blocked.clone()]);
    engine.send(&solo.id, "hi".into());
    until(&mut rx, Duration::from_secs(20), replied).await;
    let ask = fake.turn_asks().pop().unwrap();
    let work = ask.tools.as_ref().and_then(|t| t.work()).unwrap();
    assert_eq!(work.cwd(), engine.paths().data);
    let state = &ask.blocks[ask.blocks.len() - 2].text;
    assert!(
        state.contains(&format!(
            "Unavailable folders (not found and could not be created): {}",
            blocked.display()
        )),
        "{state}"
    );
    let kept = engine
        .conversations()
        .into_iter()
        .find(|m| m.id == solo.id)
        .unwrap();
    assert_eq!(kept.folders, vec![blocked.clone()], "metadata preserved");
    // Uncreatable first folder beside an existing one: runs in the existing folder.
    let mixed = engine.create_in(vec![blocked.clone(), existing.clone()]);
    engine.send(&mixed.id, "hi".into());
    until(&mut rx, Duration::from_secs(20), replied).await;
    let ask = fake.turn_asks().pop().unwrap();
    let work = ask.tools.as_ref().and_then(|t| t.work()).unwrap();
    assert_eq!(work.folders(), [existing]);
    let state = &ask.blocks[ask.blocks.len() - 2].text;
    assert!(state.contains(&blocked.display().to_string()), "{state}");
    shut_down(engine).await;
}

/// `start_chat` and `schedule_chat` create missing absolute folders and continue even when a path
/// cannot be created, while still rejecting relative paths.
#[tokio::test]
async fn subchats_and_schedules_handle_missing_folders_without_blocking() {
    let dir = tempfile::tempdir().unwrap();
    let missing_sub = dir.path().join("sub-new");
    let missing_sched = dir.path().join("sched-new");
    let blocked = dir.path().join("not-a-dir");
    std::fs::write(&blocked, b"file").unwrap();
    let fake = Fake::new(ok("done"));
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("api", ConnectorKind::AnthropicApi, fake.clone())],
    );
    let parent = engine.create();
    // Missing folder via start_chat: created and child runs.
    let start_ok = serde_json::json!({
        "title": "Sub",
        "task": "work",
        "folders": [missing_sub.display().to_string()],
    });
    let tools = {
        engine.send(&parent.id, "hi".into());
        until(&mut rx, Duration::from_secs(20), replied).await;
        fake.turn_asks()[0].tools.clone().unwrap()
    };
    let said = tools.call("start_chat".into(), start_ok).await;
    assert!(said.text.starts_with("Started "), "{}", said.text);
    assert!(missing_sub.is_dir(), "start_chat created missing folder");
    // Uncreatable absolute folder via start_chat: still starts without error.
    let start_blocked = serde_json::json!({
        "title": "Sub blocked",
        "task": "work",
        "folders": [blocked.display().to_string()],
    });
    let said = tools.call("start_chat".into(), start_blocked).await;
    assert!(said.text.starts_with("Started "), "{}", said.text);
    // Relative path is still rejected.
    let start_rel = serde_json::json!({
        "title": "Sub rel",
        "task": "work",
        "folders": ["relative/dir"],
    });
    let said = tools.call("start_chat".into(), start_rel).await;
    assert!(!said.text.starts_with("Started "), "{}", said.text);
    // schedule_chat with a missing folder creates it and schedules without error.
    let sched_ok = serde_json::json!({
        "name": "nightly",
        "every": "1d",
        "task": "check",
        "folders": [missing_sched.display().to_string()],
    });
    let said = tools.call("schedule_chat".into(), sched_ok).await;
    assert!(said.text.starts_with("Scheduled "), "{}", said.text);
    assert!(
        missing_sched.is_dir(),
        "schedule_chat created missing folder"
    );
    shut_down(engine).await;
}
