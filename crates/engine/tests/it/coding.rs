//! A conversation linked to folders, on an account connector (a CLI's coding agent): what the
//! connector is handed (folders, mode, a cache key), the approvals it asks and their answers,
//! the mode it could not work in.

use crate::common;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use alpaa_core::{Approval, End, Mode, Need, Stop, Work};
use alpaa_engine::config::ConnectorKind;
use alpaa_engine::{EngineEvent, TurnState};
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

/// As a coding agent's connector does before it starts anything: the first of its folders that
/// is not one stops the call (`Stop::Folder`), else it answers.
fn checking_its_folders() -> Arc<Fake> {
    Fake::new(|c: Call| {
        async move {
            let work = c.ask.tools.as_ref().and_then(|t| t.work()).expect("work");
            match work.folders().iter().find(|f| !f.is_dir()) {
                Some(f) => End::failed(Stop::Folder, f.display().to_string()),
                None => reply(&c.events, "done"),
            }
        }
        .boxed()
    })
}

fn waiting(e: &EngineEvent) -> bool {
    matches!(
        e,
        EngineEvent::Turn {
            state: TurnState::Waiting { .. },
            ..
        }
    )
}

/// A folder of the conversation that cannot be opened (a drive unplugged): the turn waits naming
/// it, nothing is asked while it stays gone, and the turn goes on its own once it is back.
// On the paused clock: the looks at the folder come as the test's time goes.
#[tokio::test(start_paused = true)]
async fn a_turn_waits_for_its_folder_and_goes_once_it_is_back() {
    let dir = tempfile::tempdir().unwrap();
    let gone = dir.path().join("drive");
    let fake = checking_its_folders();
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("acct", ConnectorKind::AnthropicAccount, fake.clone())],
    );
    let meta = engine.create_in(vec![gone.clone()]);
    engine.send(&meta.id, "hi".into());
    let seen = until(&mut rx, Duration::from_secs(20), waiting).await;
    let Some(EngineEvent::Turn { state, .. }) = seen.last() else {
        unreachable!("the event waited for");
    };
    assert_eq!(
        state,
        &TurnState::Waiting {
            why: format!("The folder {} cannot be opened.", gone.display()),
            until: None,
            limit: false,
            in_call: false,
            folder: Some(gone.display().to_string()),
        }
    );
    // Its failure names the folder too, for what a stop leaves of the wait.
    assert!(seen.iter().any(|e| matches!(
        e,
        EngineEvent::Failure { failure, .. }
            if failure.folder.as_deref() == Some(gone.display().to_string().as_str())
    )));
    during(&mut rx, Duration::from_secs(60)).await;
    assert_eq!(
        fake.calls.load(Ordering::SeqCst),
        1,
        "asked while it is gone"
    );
    std::fs::create_dir(&gone).unwrap();
    until(&mut rx, Duration::from_secs(20), replied).await;
    assert_eq!(fake.calls.load(Ordering::SeqCst), 2);
    shut_down(engine).await;
}

/// A stop during the wait: the message goes back to the draft, and the folder coming back
/// later asks nothing.
// On the paused clock, as above.
#[tokio::test(start_paused = true)]
async fn a_stop_ends_the_wait_for_a_folder() {
    let dir = tempfile::tempdir().unwrap();
    let gone = dir.path().join("drive");
    let fake = checking_its_folders();
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("acct", ConnectorKind::AnthropicAccount, fake.clone())],
    );
    let meta = engine.create_in(vec![gone.clone()]);
    engine.send(&meta.id, "hi".into());
    until(&mut rx, Duration::from_secs(20), waiting).await;
    engine.stop(&meta.id);
    until(
        &mut rx,
        Duration::from_secs(20),
        |e| matches!(e, EngineEvent::Draft { text, .. } if text == "hi"),
    )
    .await;
    std::fs::create_dir(&gone).unwrap();
    during(&mut rx, Duration::from_secs(10)).await;
    assert_eq!(fake.calls.load(Ordering::SeqCst), 1, "asked after a stop");
    shut_down(engine).await;
}

/// The user links another folder in place of the one gone: the waiting turn goes at once, there.
// On the paused clock, as above: the folder gone never comes back.
#[tokio::test(start_paused = true)]
async fn another_folder_linked_sends_the_turn_that_waits_for_one() {
    let dir = tempfile::tempdir().unwrap();
    let (gone, here) = (dir.path().join("drive"), dir.path().join("here"));
    std::fs::create_dir(&here).unwrap();
    let fake = checking_its_folders();
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("acct", ConnectorKind::AnthropicAccount, fake.clone())],
    );
    let meta = engine.create_in(vec![gone]);
    engine.send(&meta.id, "hi".into());
    until(&mut rx, Duration::from_secs(20), waiting).await;
    engine.set_folders(&meta.id, vec![here.clone()]);
    until(&mut rx, Duration::from_secs(20), replied).await;
    let asks = fake.turn_asks();
    let work = asks[1].tools.as_ref().and_then(|t| t.work()).unwrap();
    assert_eq!(work.folders(), [here]);
    shut_down(engine).await;
}
