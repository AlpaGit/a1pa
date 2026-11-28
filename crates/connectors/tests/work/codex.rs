//! Codex in a conversation's folders, through its app server: each mode's policies, its
//! approvals, steers, limits.

use std::sync::Arc;
use std::time::Duration;

use alpaa_connectors::CodexCli;
use alpaa_core::{Decision, Event, Kind, Mode, Need, Say, Stop};

use super::{Coding, ask_in, clean, folders, recorded, same, stop_once_asked};
use crate::codex_chat::lifts_as_said;
use crate::fake_cli::work::{COMMAND, PRINTED};
use crate::{call, config, entries, sign_in};

pub async fn in_folders() {
    let cfg = config("codex-work");
    sign_in(&cfg.config_dir, "chatgpt");
    let dirs = folders("codex");
    let p = CodexCli::new(cfg.clone());
    let lib = dirs[1].display().to_string();
    for (mode, approval, reviewer, sandbox, policy) in [
        // Plan reads and proposes: nothing asked, nothing written.
        (Mode::Plan, "never", "user", "read-only", "readOnly"),
        // Supervised still asks before each command, and what it approves can write.
        (
            Mode::Supervised,
            "untrusted",
            "user",
            "workspace-write",
            "workspaceWrite",
        ),
        (
            Mode::Edits,
            "on-request",
            "user",
            "workspace-write",
            "workspaceWrite",
        ),
        (
            Mode::Auto,
            "on-request",
            "auto_review",
            "workspace-write",
            "workspaceWrite",
        ),
        (
            Mode::Full,
            "never",
            "user",
            "danger-full-access",
            "dangerFullAccess",
        ),
    ] {
        // With a1pa's skills once: their folder is an extra root of the app server's.
        let tools = match mode {
            Mode::Full => Coding::skilled(&dirs, mode, dirs[0].join("plugin")),
            _ => Coding::new(&dirs, mode, Some(Decision::Allow)),
        };
        let mut ask = ask_in("gpt-6.1-sol", "hello", &tools);
        // With a picture once: a file Codex reads, made a type the API takes.
        let pictured = mode == Mode::Full;
        if pictured {
            ask.imgs = vec![super::bitmap()];
        }
        let (end, events) = call(&p, ask, |_, _| {}).await;
        assert!(end.ok, "{mode:?}: {end:?}");
        assert_eq!(end.text, "codex reply");
        let thread = recorded(&cfg.config_dir, "thread.json");
        assert!(
            same(thread["cwd"].as_str().unwrap_or_default(), &dirs[0]),
            "it runs in the first folder: {thread}"
        );
        let params = &thread["params"];
        assert_eq!(params["ephemeral"], true, "a fresh thread, nothing saved");
        assert_eq!(params["approvalPolicy"], approval);
        assert_eq!(params["sandbox"], sandbox);
        if mode == Mode::Full {
            let roots = recorded(&cfg.config_dir, "roots.json");
            let root = roots["extraRoots"][0].as_str().unwrap_or_default();
            let tail = std::path::Path::new("plugin").join("skills");
            assert!(std::path::Path::new(root).ends_with(tail), "{roots}");
            assert_eq!(
                thread["rooted"], true,
                "the root taken before the thread opens"
            );
        }
        let turn = recorded(&cfg.config_dir, "turn.json");
        assert_eq!(turn["approvalPolicy"], approval);
        assert_eq!(turn["approvalsReviewer"], reviewer);
        assert_eq!(turn["sandboxPolicy"]["type"], policy);
        assert_eq!(turn["effort"], "low");
        if policy == "workspaceWrite" {
            assert_eq!(
                turn["sandboxPolicy"]["writableRoots"],
                serde_json::json!([lib]),
                "the other folder is writable too"
            );
        }
        assert_eq!(turn["input"][0]["text"], "hello");
        if pictured {
            assert_eq!(turn["input"][1]["type"], "localImage");
            let path = turn["input"][1]["path"].as_str().unwrap_or_default();
            assert!(path.ends_with(".png"), "{path}");
        }
        assert_eq!(
            entries(&events),
            vec![(Kind::Agent, "codex reply".to_string())]
        );
        assert!(
            events
                .iter()
                .any(|e| matches!(e, Event::Usage(u) if u.input == 20 && u.cache_read == 100))
        );
        assert!(
            events
                .iter()
                .any(|e| matches!(e, Event::Window { name, .. } if name == "five_hour")),
            "the windows, read on the call's own connection"
        );
    }
    clean(&dirs, &cfg);
}

pub async fn granted() {
    let cfg = config("codex-work-granted");
    sign_in(&cfg.config_dir, "chatgpt");
    let dirs = folders("codex-granted");
    let p = CodexCli::new(cfg.clone());
    let tools = Coding::new(&dirs, Mode::Supervised, Some(Decision::AllowTurn));
    let (end, events) = call(&p, ask_in("gpt-6.1-sol", "approve", &tools), |_, _| {}).await;
    assert!(end.ok, "{end:?}");
    assert_eq!(end.text, "codex reply (acceptForSession)");
    let logged = entries(&events);
    assert_eq!(logged.len(), 3, "{logged:?}");
    assert_eq!(logged[0].0, Kind::Tool);
    assert!(
        logged[0]
            .1
            .starts_with(&format!(r#"commandExecution {{"command":"{COMMAND}""#)),
        "{}",
        logged[0].1
    );
    assert_eq!(logged[1], (Kind::Echo, PRINTED.to_string()));
    let asked = tools.asked();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].need, Need::Command);
    assert_eq!(asked[0].what, COMMAND);
    assert_eq!(
        asked[0].why.as_deref(),
        Some("It runs outside the sandbox.")
    );
    clean(&dirs, &cfg);
}

pub async fn denied() {
    let cfg = config("codex-work-denied");
    sign_in(&cfg.config_dir, "chatgpt");
    let dirs = folders("codex-denied");
    let p = CodexCli::new(cfg.clone());
    let tools = Coding::new(&dirs, Mode::Auto, Some(Decision::Deny));
    let (end, events) = call(&p, ask_in("gpt-6.1-sol", "approve", &tools), |_, _| {}).await;
    assert!(end.ok, "the agent goes on: {end:?}");
    assert_eq!(end.text, "codex reply (decline)");
    assert_eq!(
        entries(&events)[1],
        (
            Kind::Echo,
            "error: User declined tool execution.".to_string()
        )
    );
    clean(&dirs, &cfg);
}

pub async fn stop() {
    let cfg = config("codex-work-stop");
    sign_in(&cfg.config_dir, "chatgpt");
    let dirs = folders("codex-stop");
    let p = CodexCli::new(cfg.clone());
    let tools = Coding::new(&dirs, Mode::Supervised, None);
    // The approvals' record, shared with the task that stops the call.
    let asking = Arc::clone(&tools);
    let stopped = crate::Stopped::default();
    let stopping = stopped.clone();
    let (end, _) = call(
        &p,
        ask_in("gpt-6.1-sol", "approve-hang", &tools),
        |_, stop| stop_once_asked(stop, asking, stopping),
    )
    .await;
    assert_eq!(end.stop, Some(Stop::Lost), "{end:?}");
    assert_eq!(stopped.at_once(), Ok(()));
    assert_eq!(tools.asked().len(), 1);
    assert!(tools.gone(), "the approval is withdrawn");
    clean(&dirs, &cfg);
}

pub async fn steer() {
    let cfg = config("codex-work-steer");
    sign_in(&cfg.config_dir, "chatgpt");
    let dirs = folders("codex-steer");
    let p = CodexCli::new(cfg.clone());
    let tools = Coding::new(&dirs, Mode::Full, None);
    let (end, _) = call(&p, ask_in("gpt-6.1-sol", "steer", &tools), |inbox, _| {
        inbox
            .send(Say::text("next").into())
            .expect("the inbox is open");
    })
    .await;
    assert!(end.ok, "{end:?}");
    assert_eq!(end.text, "steered: next");
    assert!(end.left.is_empty(), "the turn took it");
    clean(&dirs, &cfg);
}

pub async fn limit() {
    let cfg = config("codex-work-limit");
    sign_in(&cfg.config_dir, "chatgpt");
    let dirs = folders("codex-limit");
    let p = CodexCli::new(cfg.clone());
    let tools = Coding::new(&dirs, Mode::Full, None);
    let (end, events) = call(&p, ask_in("gpt-6.1-sol", "limit", &tools), |_, _| {}).await;
    assert_eq!(end.stop, Some(Stop::Limit), "{end:?}");
    assert!(end.text.contains("usage limit"), "{}", end.text);
    assert!(
        events
            .iter()
            .any(|e| matches!(e, Event::Window { name, .. } if name == "five_hour")),
        "{events:?}"
    );
    assert!(
        !lifts_as_said(&events),
        "the windows read say better than the words"
    );
    clean(&dirs, &cfg);
}

pub async fn limit_unread() {
    let cfg = config("codex-work-unread");
    sign_in(&cfg.config_dir, "chatgpt");
    let dirs = folders("codex-unread");
    let p = CodexCli::new(cfg.clone());
    let tools = Coding::new(&dirs, Mode::Full, None);
    let (end, events) = call(
        &p,
        ask_in("gpt-6.1-sol", "limit, unread", &tools),
        |_, _| {},
    )
    .await;
    assert_eq!(end.stop, Some(Stop::Limit), "{end:?}");
    assert!(
        lifts_as_said(&events),
        "the queue waits until then: {events:?}"
    );
    clean(&dirs, &cfg);
}

pub async fn credit() {
    let cfg = config("codex-work-credit");
    sign_in(&cfg.config_dir, "chatgpt");
    let dirs = folders("codex-credit");
    let p = CodexCli::new(cfg.clone());
    let tools = Coding::new(&dirs, Mode::Full, None);
    let (end, _) = call(&p, ask_in("gpt-6.1-sol", "credit", &tools), |_, _| {}).await;
    assert_eq!(end.stop, Some(Stop::Credit), "{end:?}");
    assert!(end.text.contains("out of credits"), "{}", end.text);
    clean(&dirs, &cfg);
}

pub async fn two() {
    let cfg = config("codex-work-two");
    sign_in(&cfg.config_dir, "chatgpt");
    let dirs = folders("codex-two");
    let p = CodexCli::new(cfg.clone());
    let tools = Coding::slow(
        &dirs,
        Mode::Supervised,
        Some(Decision::Allow),
        Duration::from_millis(500),
        Some("fileChange"),
    );
    let (end, _) = call(&p, ask_in("gpt-6.1-sol", "two", &tools), |_, _| {}).await;
    assert!(end.ok, "the command's answer came: {end:?}");
    assert_eq!(end.text, "codex reply (accept)");
    let asked = tools.asked();
    assert_eq!(asked.len(), 2);
    assert_eq!(asked[1].need, Need::Edit);
    assert_eq!(
        asked[1].what, "update a.rs\n-a\n+b",
        "the change, as it started"
    );
    assert!(tools.gone(), "the request resolved elsewhere went away");
    clean(&dirs, &cfg);
}

pub async fn again() {
    let cfg = config("codex-work-again");
    sign_in(&cfg.config_dir, "chatgpt");
    let dirs = folders("codex-again");
    let p = CodexCli::new(cfg.clone());
    let tools = Coding::new(&dirs, Mode::Edits, Some(Decision::AllowTurn));
    let (end, _) = call(&p, ask_in("gpt-6.1-sol", "again", &tools), |_, _| {}).await;
    assert!(end.ok, "{end:?}");
    assert_eq!(end.text, "codex reply (acceptForSession, acceptForSession)");
    assert_eq!(tools.asked().len(), 1, "the like of it is not asked again");
    clean(&dirs, &cfg);
}

pub async fn steer_late() {
    let cfg = config("codex-work-steer-late");
    sign_in(&cfg.config_dir, "chatgpt");
    let dirs = folders("codex-steer-late");
    let p = CodexCli::new(cfg.clone());
    let tools = Coding::new(&dirs, Mode::Full, None);
    let (end, _) = call(
        &p,
        ask_in("gpt-6.1-sol", "steer-late", &tools),
        |inbox, _| {
            inbox
                .send(Say::text("next").into())
                .expect("the inbox is open");
        },
    )
    .await;
    assert!(end.ok, "{end:?}");
    assert!(end.left.is_empty(), "taken by a next turn: {:?}", end.left);
    let turn = recorded(&cfg.config_dir, "turn.json");
    assert_eq!(
        turn["input"][0]["text"], "next",
        "the message started the next turn of the same thread"
    );
    assert_eq!(turn["threadId"], "th-1");
    clean(&dirs, &cfg);
}

/// A conversation's calls resume one thread id of their own, from a rollout holding only the
/// thread's opening (our prompt, no turn).
pub async fn resumed() {
    let cfg = config("codex-work-resumed");
    sign_in(&cfg.config_dir, "chatgpt");
    let dirs = folders("codex-resumed");
    let p = CodexCli::new(cfg.clone());
    let mut ids = Vec::new();
    for _ in 0..2 {
        let tools = Coding::of(&dirs, Mode::Full, "conversation-1");
        let (end, _) = call(&p, ask_in("gpt-6.1-sol", "hello", &tools), |_, _| {}).await;
        assert!(end.ok, "{end:?}");
        assert_eq!(end.text, "codex reply");
        let got = recorded(&cfg.config_dir, "resume.json");
        let id = got["params"]["threadId"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert_eq!(got["rollout"]["type"], "session_meta");
        assert_eq!(got["rollout"]["payload"]["id"], id.as_str());
        assert_eq!(got["rollout"]["payload"]["session_id"], id.as_str());
        assert_eq!(
            got["rollout"]["payload"]["base_instructions"]["text"],
            crate::SYSTEM
        );
        assert_eq!(got["rollout"]["payload"]["cli_version"], "0.166.0");
        assert_eq!(
            got["lines"], 1,
            "its opening only: nothing of a call before"
        );
        assert_eq!(got["params"]["approvalPolicy"], "never");
        let turn = recorded(&cfg.config_dir, "turn.json");
        assert_eq!(turn["threadId"], "th-1");
        assert_eq!(turn["input"][0]["text"], "hello");
        ids.push(id);
    }
    assert_eq!(ids[0], ids[1], "one id for the conversation's calls");
    assert!(
        !cfg.config_dir.join("thread.json").exists(),
        "no fresh thread"
    );
    let other = Coding::of(&dirs, Mode::Full, "conversation-2");
    let (end, _) = call(&p, ask_in("gpt-6.1-sol", "hello", &other), |_, _| {}).await;
    assert!(end.ok, "{end:?}");
    let got = recorded(&cfg.config_dir, "resume.json");
    assert_ne!(
        got["params"]["threadId"],
        ids[0].as_str(),
        "another conversation, another id"
    );
    clean(&dirs, &cfg);
}

/// Codex refuses the resume (its `path` is unstable): a fresh, ephemeral thread.
pub async fn resume_refused() {
    let cfg = config("codex-work-no-resume");
    sign_in(&cfg.config_dir, "chatgpt");
    std::fs::write(cfg.config_dir.join("no-resume"), "").expect("its flag");
    let dirs = folders("codex-no-resume");
    let p = CodexCli::new(cfg.clone());
    let tools = Coding::of(&dirs, Mode::Full, "conversation-1");
    let (end, _) = call(&p, ask_in("gpt-6.1-sol", "hello", &tools), |_, _| {}).await;
    assert!(end.ok, "{end:?}");
    assert_eq!(end.text, "codex reply");
    let thread = recorded(&cfg.config_dir, "thread.json");
    assert_eq!(thread["params"]["ephemeral"], true);
    clean(&dirs, &cfg);
}

/// Codex's limit of one model's own ("usage limit for gpt-6.1-sol"): the window it lifts by is
/// that model's (`limit:<model>`), not the account's.
pub async fn model_limit() {
    let cfg = config("codex-work-model-limit");
    sign_in(&cfg.config_dir, "chatgpt");
    let dirs = folders("codex-model-limit");
    let p = CodexCli::new(cfg.clone());
    let tools = Coding::new(&dirs, Mode::Full, None);
    let ask = ask_in("gpt-6.1-sol", "model limit, unread", &tools);
    let (end, events) = call(&p, ask, |_, _| {}).await;
    assert_eq!(end.stop, Some(Stop::Limit), "{end:?}");
    let named: Vec<&str> = events
        .iter()
        .filter_map(|e| match e {
            Event::Window { name, used, .. } if *used == 1.0 => Some(name.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(named, ["limit:gpt-6.1-sol"], "{events:?}");
    clean(&dirs, &cfg);
}

/// A thread Codex resumes with turns of its own would carry them into the call: a fresh thread
/// instead, the view the only thing carried.
pub async fn resume_with_turns() {
    let cfg = config("codex-work-resume-turns");
    sign_in(&cfg.config_dir, "chatgpt");
    std::fs::write(cfg.config_dir.join("resume-turns"), "").expect("its flag");
    let dirs = folders("codex-resume-turns");
    let p = CodexCli::new(cfg.clone());
    let tools = Coding::of(&dirs, Mode::Full, "conversation-1");
    let (end, _) = call(&p, ask_in("gpt-6.1-sol", "hello", &tools), |_, _| {}).await;
    assert!(end.ok, "{end:?}");
    let thread = recorded(&cfg.config_dir, "thread.json");
    assert_eq!(thread["params"]["ephemeral"], true);
    clean(&dirs, &cfg);
}

/// A missing folder is created automatically so Codex runs in it; a path that cannot be created
/// (a regular file in the way) falls back without blocking the call.
pub async fn gone() {
    let cfg = config("codex-work-gone");
    sign_in(&cfg.config_dir, "chatgpt");
    let dirs = folders("codex-gone");
    if let Some(root) = dirs[0].parent() {
        let _ = std::fs::remove_dir_all(root);
    }
    let p = CodexCli::new(cfg.clone());
    let tools = Coding::new(&dirs, Mode::Full, None);
    let (end, _) = call(&p, ask_in("gpt-6.1-sol", "hello", &tools), |_, _| {}).await;
    assert!(end.ok, "{end:?}");
    assert!(dirs[0].is_dir(), "first missing folder created");
    assert!(dirs[1].is_dir(), "extra missing folder created");
    assert!(cfg.config_dir.join("thread.json").exists(), "ran");
    // Uncreatable folder (regular file in the way): still runs in fallback folder.
    let blocked = dirs[0].parent().unwrap().join("not-a-dir");
    std::fs::write(&blocked, b"file").expect("blocking file");
    let only_blocked = vec![blocked.clone()];
    let tools = Coding::new(&only_blocked, Mode::Full, None);
    let (end, _) = call(&p, ask_in("gpt-6.1-sol", "hello", &tools), |_, _| {}).await;
    assert!(end.ok, "{end:?}");
    assert!(blocked.is_file(), "existing file untouched");
    clean(&dirs, &cfg);
}

/// Codex's own question goes to the user, and its answer back by the question's id, a choice by
/// its label as Codex gave it.
pub async fn question() {
    let cfg = config("codex-work-question");
    sign_in(&cfg.config_dir, "chatgpt");
    let dirs = folders("codex-question");
    let p = CodexCli::new(cfg.clone());
    let tools = Coding::new(&dirs, Mode::Full, None);
    let (end, _) = call(&p, ask_in("gpt-6.1-sol", "question", &tools), |_, _| {}).await;
    assert!(end.ok, "{end:?}");
    assert_eq!(
        end.text,
        r#"codex reply {"db":{"answers":["SQLite (Recommended)"]}}"#
    );
    let asked = tools.questioned();
    assert_eq!(asked[0].questions[0].head, "Database");
    assert!(asked[0].questions[0].choices[1].recommended);
    clean(&dirs, &cfg);
}

/// Codex's own sub-agents of a coding turn leave nothing in its lists: once the call is over, its
/// app server archives then deletes each one's thread, the call's answer not waiting for it.
pub async fn sub_agents_tidied() {
    let cfg = config("codex-work-tidy");
    sign_in(&cfg.config_dir, "chatgpt");
    let dirs = folders("codex-tidy");
    let p = CodexCli::new(cfg.clone());
    let tools = Coding::new(&dirs, Mode::Full, None);
    let (end, _) = call(&p, ask_in("gpt-6.1-sol", "sub-agent", &tools), |_, _| {}).await;
    assert!(end.ok, "{end:?}");
    let want = "thread/archive th-sub\nthread/delete th-sub\n";
    let tidied = cfg.config_dir.join("tidied.txt");
    let until = std::time::Instant::now() + Duration::from_secs(20);
    while std::fs::read_to_string(&tidied).unwrap_or_default() != want
        && std::time::Instant::now() < until
    {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(std::fs::read_to_string(&tidied).unwrap_or_default(), want);
    clean(&dirs, &cfg);
}
