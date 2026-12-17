//! A turn on each CLI (docs/CONNECTORS.md §6.9):
//! a new session of the conversation's own, then the same one resumed, handed only the new
//! message, and one the agent no longer has told as gone. Against the fakes of
//! `fake_cli::native`: no real CLI, no subscription.

use std::path::Path;
use std::sync::{Arc, Mutex};

use alpaa_connectors::{ClaudeCodeCli, CliConfig, CodexCli};
use alpaa_core::{Ask, Block, BoxFuture, Native, Pick, Say, Stop, ToolHost, ToolSpec};
use serde_json::Value;

use crate::work::recorded;
use crate::{Test, call, config, sign_in};

pub const TESTS: &[Test] = &[
    (
        "claude: a session of its own, resumed with only the new message, and forked as a copy",
        || Box::pin(claude_resumed()),
    ),
    ("claude: a session gone is told as gone", || {
        Box::pin(claude_gone())
    }),
    (
        "claude: a resume that fails before its session, in other words, is told as gone",
        || Box::pin(claude_gone_in_other_words()),
    ),
    (
        "claude: a session one account opened goes on in another, never moved",
        || Box::pin(claude_moved_account()),
    ),
    (
        "codex: a thread of its own, resumed with only the new message, and forked as a copy",
        || Box::pin(codex_resumed()),
    ),
    ("codex: a thread gone is told as gone", || {
        Box::pin(codex_gone())
    }),
];

/// A conversation's tools: the session to go on with, and what the call
/// told of it.
struct SessionHost {
    resume: Option<String>,
    /// `resume` goes on as a copy (a fork's first call).
    fork: bool,
    command: bool,
    told: Mutex<Option<Option<String>>>,
}

impl SessionHost {
    fn new(resume: Option<&str>) -> Arc<SessionHost> {
        Arc::new(SessionHost {
            resume: resume.map(str::to_string),
            fork: false,
            command: false,
            told: Mutex::new(None),
        })
    }

    /// A copy of the session `resume`, which stays as it is.
    fn forked(resume: &str) -> Arc<SessionHost> {
        Arc::new(SessionHost {
            resume: Some(resume.to_string()),
            fork: true,
            command: false,
            told: Mutex::new(None),
        })
    }

    /// The session `resume`, sent a command of the CLI's own the user typed.
    fn command(resume: &str) -> Arc<SessionHost> {
        Arc::new(SessionHost {
            resume: Some(resume.to_string()),
            fork: false,
            command: true,
            told: Mutex::new(None),
        })
    }

    fn told(&self) -> Option<Option<String>> {
        self.told.lock().expect("unpoisoned").clone()
    }
}

impl ToolHost for SessionHost {
    fn specs(&self) -> Arc<[ToolSpec]> {
        Arc::default()
    }

    fn call(&self, _: String, _: Value) -> BoxFuture<'static, Say> {
        Box::pin(async { Say::default() })
    }

    fn mcp_url(&self) -> Option<String> {
        Some("http://127.0.0.1:1/mcp".into())
    }

    fn native(&self) -> Option<Native> {
        Some(Native {
            resume: self.resume.clone(),
            fork: self.fork,
            command: self.command,
        })
    }

    fn session(&self, id: Option<String>) {
        *self.told.lock().expect("unpoisoned") = Some(id);
    }
}

/// What the session `id` kept in account folder `dir` holds, wherever its project folder is;
/// None: it is not there.
fn held(dir: &Path, id: &str) -> Option<String> {
    std::fs::read_dir(dir.join("projects"))
        .ok()?
        .flatten()
        .find_map(|p| std::fs::read_to_string(p.path().join(format!("{id}.jsonl"))).ok())
}

fn ask(model: &str, system: &str, text: &str, tools: &Arc<SessionHost>) -> Ask {
    Ask {
        pick: Pick {
            connector: "test".into(),
            model: model.into(),
            effort: None,
            speed: None,
        },
        system: system.into(),
        blocks: vec![Block::new(text, true)],
        imgs: Vec::new(),
        tools: Some(tools.clone()),
        foreground: true,
    }
}

async fn claude_resumed() {
    let cfg = config("claude-native");
    sign_in(&cfg.config_dir, "claude.ai");
    let p = ClaudeCodeCli::new(cfg.clone());
    let first = SessionHost::new(None);
    let (end, _) = call(&p, ask("haiku", "Be brief.", "one", &first), |_, _| {}).await;
    assert!(end.ok, "{end:?}");
    let Some(Some(id)) = first.told() else {
        panic!("no session told: {:?}", first.told());
    };
    let got = recorded(&cfg.config_dir, "native.json");
    assert_eq!(
        got["appended"], "Be brief.",
        "the user's instructions after its own"
    );
    let args: Vec<&str> = got["args"]
        .as_array()
        .map(|a| a.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let at = args
        .iter()
        .position(|a| *a == "--session-id")
        .expect("a new session");
    assert_eq!(args[at + 1], id, "under the id it told");
    // The same session, resumed: it is handed the new message only.
    let again = SessionHost::new(Some(&id));
    let (end, _) = call(&p, ask("haiku", "", "two", &again), |_, _| {}).await;
    assert!(end.ok, "{end:?}");
    assert_eq!(end.text, "native reply to two");
    assert_eq!(again.told(), Some(Some(id.clone())));
    assert_eq!(held(&cfg.config_dir, &id).as_deref(), Some("one\ntwo\n"));
    let got = recorded(&cfg.config_dir, "native.json");
    assert!(got["appended"].is_null(), "no instructions: none appended");
    // A command of Claude Code's the user sent goes on the session as typed, for it to run.
    let command = SessionHost::command(&id);
    let (end, _) = call(&p, ask("haiku", "", "/review 12", &command), |_, _| {}).await;
    assert!(end.ok, "{end:?}");
    assert_eq!(
        held(&cfg.config_dir, &id).as_deref(),
        Some("one\ntwo\nas typed: /review 12\n")
    );
    // A fork goes on from a copy, under an id of its own; the session it copies stays as it is.
    let fork = SessionHost::forked(&id);
    let (end, _) = call(&p, ask("haiku", "", "three", &fork), |_, _| {}).await;
    assert!(end.ok, "{end:?}");
    let Some(Some(copy)) = fork.told() else {
        panic!("no session told: {:?}", fork.told());
    };
    assert_ne!(copy, id);
    assert_eq!(
        held(&cfg.config_dir, &copy).as_deref(),
        Some("one\ntwo\nas typed: /review 12\nthree\n")
    );
    assert_eq!(
        held(&cfg.config_dir, &id).as_deref(),
        Some("one\ntwo\nas typed: /review 12\n")
    );
}

async fn claude_gone() {
    let cfg = config("claude-native-gone");
    sign_in(&cfg.config_dir, "claude.ai");
    let p = ClaudeCodeCli::new(cfg);
    let off = SessionHost::new(Some("8b7f0c52-0000-4000-8000-000000000000"));
    let (end, _) = call(&p, ask("haiku", "", "two", &off), |_, _| {}).await;
    assert!(!end.ok);
    assert_eq!(end.stop, Some(Stop::Down), "{end:?}");
    assert_eq!(off.told(), Some(None), "told as gone");
}

/// A session one Claude account opened, resumed on another (a switch of account): both
/// accounts keep their sessions in the user's store, where it stays, and goes on there.
async fn claude_moved_account() {
    let user = config("claude-native-user").config_dir;
    let account = |name: &str| CliConfig {
        shared: Some(user.clone()),
        ..config(name)
    };
    let (first, second) = (
        account("claude-native-first"),
        account("claude-native-second"),
    );
    sign_in(&first.config_dir, "claude.ai");
    sign_in(&second.config_dir, "claude.ai");
    let opened = SessionHost::new(None);
    let p = ClaudeCodeCli::new(first);
    let (end, _) = call(&p, ask("haiku", "", "one", &opened), |_, _| {}).await;
    assert!(end.ok, "{end:?}");
    let Some(Some(id)) = opened.told() else {
        panic!("no session told: {:?}", opened.told());
    };
    assert_eq!(held(&user, &id).as_deref(), Some("one\n"), "in the store");
    let again = SessionHost::new(Some(&id));
    let p = ClaudeCodeCli::new(second.clone());
    let (end, _) = call(&p, ask("haiku", "", "two", &again), |_, _| {}).await;
    assert!(end.ok, "{end:?}");
    assert_eq!(again.told(), Some(Some(id.clone())), "the same session");
    assert_eq!(held(&user, &id).as_deref(), Some("one\ntwo\n"));
    assert_eq!(held(&second.config_dir, &id).as_deref(), Some("one\ntwo\n"));
}

/// Claude Code's words may change: a resume that fails before it says its session, for no
/// reason of the account's, is a session gone all the same.
async fn claude_gone_in_other_words() {
    let cfg = config("claude-native-reworded");
    sign_in(&cfg.config_dir, "claude.ai");
    let p = ClaudeCodeCli::new(cfg);
    let off = SessionHost::new(Some("reworded-8b7f"));
    let (end, _) = call(&p, ask("haiku", "", "two", &off), |_, _| {}).await;
    assert!(!end.ok);
    assert_eq!(end.stop, Some(Stop::Down), "{end:?}");
    assert_eq!(off.told(), Some(None), "told as gone");
}

async fn codex_resumed() {
    let cfg = config("codex-native");
    sign_in(&cfg.config_dir, "chatgpt");
    let p = CodexCli::new(cfg.clone());
    let first = SessionHost::new(None);
    let (end, _) = call(
        &p,
        ask("gpt-6.1-sol", "Be brief.", "one", &first),
        |_, _| {},
    )
    .await;
    assert!(end.ok, "{end:?}");
    assert_eq!(first.told(), Some(Some("th-1".into())));
    let thread = recorded(&cfg.config_dir, "native-thread.json");
    assert_eq!(thread["developerInstructions"], "Be brief.");
    let again = SessionHost::new(Some("th-1"));
    let (end, _) = call(&p, ask("gpt-6.1-sol", "", "two", &again), |_, _| {}).await;
    assert!(end.ok, "{end:?}");
    assert_eq!(again.told(), Some(Some("th-1".into())));
    let resumed = recorded(&cfg.config_dir, "native-resume.json");
    assert_eq!(resumed["threadId"], "th-1");
    let turn = recorded(&cfg.config_dir, "turn.json");
    assert_eq!(turn["input"][0]["text"], "two", "the new message only");
    // A message that starts with `/` is the user's words, never a command of Codex's.
    let third = SessionHost::new(Some("th-1"));
    let (end, _) = call(
        &p,
        ask("gpt-6.1-sol", "", "/goal ship it", &third),
        |_, _| {},
    )
    .await;
    assert!(end.ok, "{end:?}");
    let turn = recorded(&cfg.config_dir, "turn.json");
    let text = turn["input"][0]["text"].as_str().unwrap_or_default();
    assert!(
        !text.trim_start().starts_with('/') && text.ends_with("/goal ship it"),
        "{text:?}"
    );
    // A fork goes on in a copy of the thread, which stays as it is.
    let fork = SessionHost::forked("th-1");
    let (end, _) = call(&p, ask("gpt-6.1-sol", "", "four", &fork), |_, _| {}).await;
    assert!(end.ok, "{end:?}");
    assert_eq!(fork.told(), Some(Some("th-2".into())));
    assert_eq!(
        recorded(&cfg.config_dir, "native-fork.json")["threadId"],
        "th-1"
    );
}

async fn codex_gone() {
    let cfg = config("codex-native-gone");
    sign_in(&cfg.config_dir, "chatgpt");
    let p = CodexCli::new(cfg);
    let off = SessionHost::new(Some("th-lost"));
    let (end, _) = call(&p, ask("gpt-6.1-sol", "", "two", &off), |_, _| {}).await;
    assert!(!end.ok, "{end:?}");
    assert_eq!(off.told(), Some(None), "told as gone");
}
