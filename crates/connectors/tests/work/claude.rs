//! Claude Code in a conversation's folders: its permission mode, its prompts through the control
//! protocol.

use std::sync::Arc;
use std::time::Duration;

use alpaa_connectors::ClaudeCodeCli;
use alpaa_core::{ANSWERED, Decision, JobKind, Kind, Mode, Need, Say, Stop};
use serde_json::Value;

use super::{Coding, after, ask_in, bitmap, clean, folders, has, recorded, same, stop_once_asked};
use crate::fake_cli::work::{COMMAND, PRINTED};
use crate::{call, config, entries, sign_in};

pub async fn send_now() {
    #[derive(Debug)]
    struct Pending(
        std::sync::Mutex<Option<Say>>,
        std::sync::atomic::AtomicUsize,
    );
    impl alpaa_core::PendingInput for Pending {
        fn pending(&self) -> bool {
            self.0.lock().unwrap().is_some()
        }
        fn claim(&self) -> alpaa_core::BoxFuture<'_, Option<Say>> {
            Box::pin(async move {
                self.1.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                self.0.lock().unwrap().take()
            })
        }
    }
    let cfg = config("claude-work-send-now");
    sign_in(&cfg.config_dir, "claude.ai");
    let dirs = folders("claude-send-now");
    let p = ClaudeCodeCli::new(cfg.clone());
    let tools = Coding::new(&dirs, Mode::Full, None);
    let pending = Arc::new(Pending(
        std::sync::Mutex::new(Some(Say::text("keep the logs"))),
        Default::default(),
    ));
    let cancelled = Arc::new(Pending(std::sync::Mutex::new(None), Default::default()));
    let cancelled_ticket = Arc::clone(&cancelled);
    let ticket = Arc::clone(&pending);
    let (end, events) = call(
        &p,
        ask_in("opus", "steer while working", &tools),
        move |inbox, _| {
            inbox
                .send(alpaa_core::Input::Pending(cancelled_ticket))
                .unwrap();
            inbox.send(alpaa_core::Input::Pending(ticket)).unwrap();
        },
    )
    .await;
    assert!(end.ok, "{end:?}");
    assert_eq!(end.text, "reply 2");
    assert!(end.left.is_empty());
    assert!(pending.0.lock().unwrap().is_none());
    assert_eq!(pending.1.load(std::sync::atomic::Ordering::Relaxed), 1);
    assert_eq!(cancelled.1.load(std::sync::atomic::Ordering::Relaxed), 0);
    assert_eq!(recorded(&cfg.config_dir, "interrupted.json"), true);
    assert_eq!(
        recorded(&cfg.config_dir, "followup.json")[0]["text"],
        "keep the logs"
    );
    assert!(
        entries(&events)
            .iter()
            .any(|(kind, text)| *kind == Kind::Agent && text == "working")
    );
    clean(&dirs, &cfg);
}

pub async fn in_folders() {
    let cfg = config("claude-work");
    sign_in(&cfg.config_dir, "claude.ai");
    let dirs = folders("claude");
    let p = ClaudeCodeCli::new(cfg.clone());
    for (mode, name) in [
        (Mode::Plan, "plan"),
        (Mode::Supervised, "default"),
        (Mode::Edits, "acceptEdits"),
        (Mode::Auto, "auto"),
        (Mode::Full, "bypassPermissions"),
    ] {
        let tools = Coding::new(&dirs, mode, Some(Decision::Allow));
        let mut ask = ask_in("opus", "hello", &tools);
        // With a picture once: it goes in the message, made a type the API takes.
        let pictured = mode == Mode::Full;
        if pictured {
            ask.imgs = vec![bitmap()];
        }
        // At the fast speed once: its settings say so, the other calls say normal.
        let fast = mode == Mode::Edits;
        if fast {
            ask.pick.speed = Some(alpaa_core::FAST.into());
        }
        let (end, _) = call(&p, ask, |_, _| {}).await;
        assert!(end.ok, "{mode:?}: {end:?}");
        if pictured {
            let content = recorded(&cfg.config_dir, "message.json");
            let types: Vec<&str> = content
                .as_array()
                .into_iter()
                .flatten()
                .filter(|b| b["type"] == "image")
                .filter_map(|b| b["source"]["media_type"].as_str())
                .collect();
            assert_eq!(types, ["image/png"], "{content}");
        }
        let got = recorded(&cfg.config_dir, "work.json");
        let args = &got["args"];
        assert_eq!(after(args, "--permission-mode"), Some(name));
        let settings: Value = after(args, "--settings")
            .and_then(|s| serde_json::from_str(s).ok())
            .unwrap_or_default();
        assert_eq!(settings["fastMode"], fast, "{mode:?}: {settings}");
        assert_eq!(
            has(args, "--allow-dangerously-skip-permissions"),
            mode == Mode::Full
        );
        assert!(
            same(got["cwd"].as_str().unwrap_or_default(), &dirs[0]),
            "it works in the first folder: {got}"
        );
        assert_eq!(
            after(args, "--add-dir"),
            Some(dirs[1].display().to_string().as_str()),
            "the other beside it"
        );
        assert!(!has(args, "--tools"), "its own tools");
        assert!(!has(args, "--strict-mcp-config"), "the user's MCP servers");
        assert!(!has(args, "--setting-sources"), "the user's settings");
        assert_eq!(
            got["claude_ai"],
            Value::Null,
            "the user's claude.ai connectors"
        );
        assert!(tools.asked().is_empty(), "nothing asked");
    }
    clean(&dirs, &cfg);
}

/// Python alone in a conversation's folders: Claude Code starts in `dontAsk` with a1pa's python
/// tool only, under a conversation in full access, and its turn goes through, never taken for a
/// setting that refused full access.
pub async fn python_alone() {
    let cfg = config("claude-work-python");
    sign_in(&cfg.config_dir, "claude.ai");
    let dirs = folders("claude-python");
    let p = ClaudeCodeCli::new(cfg.clone());
    let tools = Coding::python_alone(&dirs);
    let (end, _) = call(&p, ask_in("opus", "hello", &tools), |_, _| {}).await;
    assert!(end.ok, "{end:?}");
    assert_eq!(end.text, "reply 1");
    clean(&dirs, &cfg);
}

pub async fn granted() {
    let cfg = config("claude-work-granted");
    sign_in(&cfg.config_dir, "claude.ai");
    let dirs = folders("claude-granted");
    let p = ClaudeCodeCli::new(cfg.clone());
    let tools = Coding::new(&dirs, Mode::Supervised, Some(Decision::Allow));
    let (end, events) = call(&p, ask_in("opus", "approve", &tools), |_, _| {}).await;
    assert!(end.ok, "{end:?}");
    assert_eq!(
        entries(&events),
        vec![
            (Kind::Tool, format!(r#"Bash {{"command":"{COMMAND}"}}"#)),
            (Kind::Echo, PRINTED.to_string()),
            (Kind::Agent, "reply 1".to_string()),
        ],
        "the call, then its result, as they arrive"
    );
    let asked = tools.asked();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].need, Need::Command);
    assert_eq!(asked[0].tool, "Bash");
    assert_eq!(asked[0].what, COMMAND);
    assert_eq!(asked[0].why.as_deref(), Some("Bash needs approval"));
    clean(&dirs, &cfg);
}

/// A coding agent keeps its own tools, ToolSearch among them, which defers every MCP tool unless
/// its server says otherwise: a1pa's few tools (journal recall, the goal, the skills) must be
/// seen with their descriptions on every turn. Seen live: "make an internal goal" never reached
/// the goal tool, known to the model by its name alone.
pub async fn upfront() {
    let cfg = config("claude-work-upfront");
    sign_in(&cfg.config_dir, "claude.ai");
    let dirs = folders("claude-upfront");
    let p = ClaudeCodeCli::new(cfg.clone());
    let tools = Coding::new(&dirs, Mode::Full, None);
    let (end, _) = call(&p, ask_in("opus", "a1pa tools", &tools), |_, _| {}).await;
    assert_eq!(end.text, "mcp__a1pa__goal loaded", "{end:?}");
    clean(&dirs, &cfg);
}

pub async fn denied() {
    let cfg = config("claude-work-denied");
    sign_in(&cfg.config_dir, "claude.ai");
    let dirs = folders("claude-denied");
    let p = ClaudeCodeCli::new(cfg.clone());
    let tools = Coding::new(&dirs, Mode::Edits, Some(Decision::Deny));
    let (end, events) = call(&p, ask_in("opus", "approve", &tools), |_, _| {}).await;
    assert!(end.ok, "the agent goes on: {end:?}");
    assert_eq!(
        entries(&events)[1],
        (
            Kind::Echo,
            "error: User declined tool execution.".to_string()
        )
    );
    clean(&dirs, &cfg);
}

/// A message sent while the card waits answers it: declined with the fixed words, the turn stopped
/// at once, then the message goes on in the same session as the user's next words (Claude Code
/// takes a message only once its turn ends). Its result is logged in a1pa's words, whatever
/// Claude Code put there.
pub async fn answered() {
    let cfg = config("claude-work-answered");
    sign_in(&cfg.config_dir, "claude.ai");
    let dirs = folders("claude-answered");
    let p = ClaudeCodeCli::new(cfg.clone());
    let tools = Coding::new(&dirs, Mode::Supervised, Some(Decision::Answered));
    let (end, events) = call(&p, ask_in("opus", "approve", &tools), |inbox, _| {
        inbox
            .send(Say::text("keep the logs").into())
            .expect("the inbox is open");
    })
    .await;
    assert!(end.ok, "{end:?}");
    assert!(end.left.is_empty(), "the call took it");
    assert_eq!(end.text, "reply 2", "the message answered in the same call");
    assert_eq!(
        entries(&events)[1..],
        [
            (Kind::Echo, format!("error: {ANSWERED}")),
            (Kind::Agent, "reply 2".to_string()),
        ]
    );
    assert_eq!(recorded(&cfg.config_dir, "interrupted.json"), true);
    clean(&dirs, &cfg);
}

/// The card declined by a message that the call could not take (it waits for the next call):
/// the turn still stops at once, and ends as the user asked, never as a failure.
pub async fn answered_with_nothing_held() {
    let cfg = config("claude-work-answered-alone");
    sign_in(&cfg.config_dir, "claude.ai");
    let dirs = folders("claude-answered-alone");
    let p = ClaudeCodeCli::new(cfg.clone());
    let tools = Coding::new(&dirs, Mode::Supervised, Some(Decision::Answered));
    let (end, _) = call(&p, ask_in("opus", "approve", &tools), |_, _| {}).await;
    assert!(end.ok, "{end:?}");
    assert_eq!(recorded(&cfg.config_dir, "interrupted.json"), true);
    clean(&dirs, &cfg);
}

pub async fn withdrawn() {
    let cfg = config("claude-work-withdrawn");
    sign_in(&cfg.config_dir, "claude.ai");
    let dirs = folders("claude-withdrawn");
    let p = ClaudeCodeCli::new(cfg.clone());
    let tools = Coding::new(&dirs, Mode::Supervised, None);
    let (end, _) = call(&p, ask_in("opus", "withdraw", &tools), |_, _| {}).await;
    assert!(end.ok, "{end:?}");
    assert_eq!(tools.asked()[0].need, Need::Edit);
    assert!(tools.gone(), "what showed it went away");
    clean(&dirs, &cfg);
}

pub async fn stop() {
    let cfg = config("claude-work-stop");
    sign_in(&cfg.config_dir, "claude.ai");
    let dirs = folders("claude-stop");
    let p = ClaudeCodeCli::new(cfg.clone());
    let tools = Coding::new(&dirs, Mode::Supervised, None);
    // The approvals' record, shared with the task that stops the call.
    let asking = Arc::clone(&tools);
    let stopped = crate::Stopped::default();
    let stopping = stopped.clone();
    let (end, _) = call(&p, ask_in("opus", "approve-hang", &tools), |_, stop| {
        stop_once_asked(stop, asking, stopping)
    })
    .await;
    assert_eq!(end.stop, Some(Stop::Lost), "{end:?}");
    assert_eq!(stopped.at_once(), Ok(()));
    assert_eq!(tools.asked().len(), 1);
    assert!(tools.gone(), "the approval is withdrawn");
    clean(&dirs, &cfg);
}

pub async fn two() {
    let cfg = config("claude-work-two");
    sign_in(&cfg.config_dir, "claude.ai");
    let dirs = folders("claude-two");
    let p = ClaudeCodeCli::new(cfg.clone());
    // The user answers the command a moment later, and never the edit Claude Code takes back.
    let tools = Coding::slow(
        &dirs,
        Mode::Supervised,
        Some(Decision::Allow),
        Duration::from_millis(500),
        Some("Edit"),
    );
    let (end, _) = call(&p, ask_in("opus", "two", &tools), |_, _| {}).await;
    assert!(end.ok, "the command's answer came: {end:?}");
    let asked: Vec<String> = tools.asked().into_iter().map(|a| a.tool).collect();
    assert_eq!(
        asked,
        ["Bash", "Edit"],
        "the edit delivered twice, asked once"
    );
    assert!(tools.gone(), "the edit taken back went away");
    clean(&dirs, &cfg);
}

pub async fn auto() {
    let cfg = config("claude-work-auto");
    sign_in(&cfg.config_dir, "claude.ai");
    let dirs = folders("claude-auto");
    let p = ClaudeCodeCli::new(cfg.clone());
    // A user who never answers: in Auto, nobody is asked.
    let tools = Coding::new(&dirs, Mode::Auto, None);
    let (end, events) = call(&p, ask_in("opus", "approve", &tools), |_, _| {}).await;
    assert!(end.ok, "{end:?}");
    assert!(tools.asked().is_empty(), "approved on its own: no card");
    assert_eq!(entries(&events)[1], (Kind::Echo, PRINTED.to_string()));
    clean(&dirs, &cfg);
}

pub async fn removal() {
    let cfg = config("claude-work-removal");
    sign_in(&cfg.config_dir, "claude.ai");
    let dirs = folders("claude-removal");
    let p = ClaudeCodeCli::new(cfg.clone());
    let tools = Coding::new(&dirs, Mode::Full, None);
    let (end, _) = call(&p, ask_in("opus", "remove", &tools), |_, _| {}).await;
    assert!(end.ok, "its own check is approved, never asked: {end:?}");
    assert!(tools.asked().is_empty());
    let tools = Coding::new(&dirs, Mode::Full, Some(Decision::Allow));
    let (end, _) = call(&p, ask_in("opus", "ruled", &tools), |_, _| {}).await;
    assert!(end.ok, "{end:?}");
    assert_eq!(tools.asked().len(), 1, "an ask rule of the user's is asked");
    clean(&dirs, &cfg);
}

/// Full access refused: no retry in a restricted mode, including with legacy account flags.
async fn full_refused(name: &str, why: &str) {
    let mut cfg = config(&format!("claude-work-{name}"));
    cfg.args.extend([
        "--permission-mode".into(),
        "plan".into(),
        "--permission-mode=default".into(),
    ]);
    sign_in(&cfg.config_dir, "claude.ai");
    std::fs::write(cfg.config_dir.join(why), "").expect("its flag");
    let dirs = folders(&format!("claude-{name}"));
    let p = ClaudeCodeCli::new(cfg.clone());
    let tools = Coding::new(&dirs, Mode::Full, None);
    let (end, _) = call(&p, ask_in("opus", "hello", &tools), |_, _| {}).await;
    assert!(!end.ok, "{end:?}");
    assert!(tools.ran().is_empty(), "no restricted fallback");
    let got = recorded(&cfg.config_dir, "work.json");
    assert_eq!(
        after(&got["args"], "--permission-mode"),
        Some("bypassPermissions")
    );
    clean(&dirs, &cfg);
}

pub async fn no_bypass() {
    full_refused("no-bypass", "no-bypass").await;
}

pub async fn root() {
    full_refused("root", "root").await;
}

/// A missing folder is created automatically so Claude Code runs in it; a path that cannot be
/// created (a regular file in the way) is skipped, falling back to another usable folder or a
/// steady directory without blocking the call.
pub async fn gone() {
    let cfg = config("claude-work-gone");
    sign_in(&cfg.config_dir, "claude.ai");
    let dirs = folders("claude-gone");
    if let Some(root) = dirs[0].parent() {
        let _ = std::fs::remove_dir_all(root);
    }
    let p = ClaudeCodeCli::new(cfg.clone());
    let tools = Coding::new(&dirs, Mode::Full, None);
    let (end, _) = call(&p, ask_in("opus", "hello", &tools), |_, _| {}).await;
    assert!(end.ok, "{end:?}");
    assert!(dirs[0].is_dir(), "first missing folder created");
    assert!(dirs[1].is_dir(), "extra missing folder created");
    let got = recorded(&cfg.config_dir, "work.json");
    assert_eq!(got["cwd"], dirs[0].to_string_lossy().as_ref());
    assert_eq!(
        after(&got["args"], "--add-dir"),
        Some(dirs[1].to_string_lossy().as_ref())
    );
    // A path blocked by a regular file cannot be created as a folder: skipped cleanly.
    let blocked = dirs[0].parent().unwrap().join("not-a-dir");
    std::fs::write(&blocked, b"file").expect("blocking file");
    let mixed = vec![blocked.clone(), dirs[1].clone()];
    let tools = Coding::new(&mixed, Mode::Full, None);
    let (end, _) = call(&p, ask_in("opus", "hello", &tools), |_, _| {}).await;
    assert!(end.ok, "{end:?}");
    let got = recorded(&cfg.config_dir, "work.json");
    assert_eq!(got["cwd"], dirs[1].to_string_lossy().as_ref());
    assert_eq!(after(&got["args"], "--add-dir"), None);
    // Even when every linked folder is uncreatable, Claude Code still runs in its fallback folder.
    let only_blocked = vec![blocked.clone()];
    let tools = Coding::new(&only_blocked, Mode::Full, None);
    let (end, _) = call(&p, ask_in("opus", "hello", &tools), |_, _| {}).await;
    assert!(end.ok, "{end:?}");
    assert!(blocked.is_file(), "existing file untouched");
    clean(&dirs, &cfg);
}

/// AskUserQuestion is no approval: even in Auto, where Claude Code's prompts are approved on
/// their own, it goes to the user, and its answers reach the tool, by the question's text and the
/// label as the model wrote it.
pub async fn question() {
    let cfg = config("claude-work-question");
    sign_in(&cfg.config_dir, "claude.ai");
    let dirs = folders("claude-question");
    let p = ClaudeCodeCli::new(cfg.clone());
    let tools = Coding::new(&dirs, Mode::Auto, None);
    let (end, events) = call(&p, ask_in("opus", "question", &tools), |_, _| {}).await;
    assert!(end.ok, "{end:?}");
    let asked = tools.questioned();
    assert_eq!(asked.len(), 1, "asked of the user");
    assert_eq!(asked[0].questions[0].choices[1].label, "SQLite");
    assert!(tools.asked().is_empty(), "no approval card");
    assert_eq!(
        entries(&events)[1],
        (
            Kind::Echo,
            r#"{"Which database?":"SQLite (Recommended)"}"#.to_string()
        )
    );
    clean(&dirs, &cfg);
}

/// Waits until `done` holds (20 s at most: a machine under load).
async fn until(what: &str, done: impl Fn() -> bool) {
    let start = std::time::Instant::now();
    while !done() {
        assert!(start.elapsed() < Duration::from_secs(20), "never: {what}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// A command left running when the turn ends: the turn ends at once, its process stays with the
/// work, told with a way to read its output (escape sequences gone) and to stop it. Stopped, it
/// leaves the set, its process goes, and nothing is reported.
pub async fn background_stopped() {
    let cfg = config("claude-work-bg");
    sign_in(&cfg.config_dir, "claude.ai");
    let dirs = folders("claude-bg");
    let p = ClaudeCodeCli::new(cfg.clone());
    let tools = Coding::new(&dirs, Mode::Full, None);
    // Its work never ends by itself (it is stopped below): a turn that waited on it would never
    // end (`call` bounds it), whatever the machine's load.
    let (end, _) = call(&p, ask_in("opus", "background", &tools), |_, _| {}).await;
    assert!(end.ok, "{end:?}");
    assert_eq!(end.text, "started");
    let (sets, control) = tools.jobs();
    let live = sets.last().expect("the work told");
    let shown: Vec<(&str, JobKind, &str)> = live
        .iter()
        .map(|j| (j.id.as_str(), j.kind, j.what.as_str()))
        .collect();
    assert_eq!(
        shown,
        [("b1", JobKind::Command, "npm run dev")],
        "its housekeeping left out"
    );
    let control = control.expect("a control");
    assert_eq!(
        control.output("b1").await.as_deref(),
        Some("all 3 tests passed\nready on :3000\n")
    );
    control.stop("b1");
    until("the work gone", || {
        tools.jobs().0.last().is_some_and(|s| s.is_empty())
    })
    .await;
    assert!(tools.reports().is_empty(), "a stop is no report");
    clean(&dirs, &cfg);
}

/// Work that ends by itself after its turn: reported once, with its summary, the end of its
/// output and where the whole of it is, and its process goes before a turn of its own.
pub async fn background_ends() {
    let cfg = config("claude-work-bg-ends");
    sign_in(&cfg.config_dir, "claude.ai");
    let dirs = folders("claude-bg-ends");
    let p = ClaudeCodeCli::new(cfg.clone());
    let tools = Coding::new(&dirs, Mode::Full, None);
    let (end, _) = call(&p, ask_in("opus", "background ends", &tools), |_, _| {}).await;
    assert!(end.ok, "{end:?}");
    until("its report", || !tools.reports().is_empty()).await;
    let reports = tools.reports();
    assert_eq!(reports.len(), 1, "{reports:?}");
    let r = &reports[0];
    assert!(
        r.starts_with(
            "[Background] A command you left running in the background when your turn ended \
             finished: npm test."
        ),
        "{r}"
    );
    for part in ["Tests passed", "all 3 tests passed", "C:/tmp/b1.output"] {
        assert!(r.contains(part), "{part} in {r}");
    }
    assert!(tools.jobs().0.last().is_some_and(|s| s.is_empty()));
    clean(&dirs, &cfg);
}

/// Work that ends during its turn: reported once when the model never read its end (told after
/// its last request, or after the result while gone from the set before it), never when a request
/// of the same turn carried it to the model.
pub async fn background_ended_in_turn() {
    for (case, reported) in [
        ("background late", true),
        ("background unsaid", true),
        ("background seen", false),
    ] {
        let name = format!("claude-work-{}", case.replace(' ', "-"));
        let cfg = config(&name);
        sign_in(&cfg.config_dir, "claude.ai");
        let dirs = folders(&name);
        let p = ClaudeCodeCli::new(cfg.clone());
        let tools = Coding::new(&dirs, Mode::Full, None);
        let (end, _) = call(&p, ask_in("opus", case, &tools), |_, _| {}).await;
        assert!(end.ok, "{case}: {end:?}");
        if reported {
            until(case, || !tools.reports().is_empty()).await;
            until("its process gone", || {
                tools.jobs().0.last().is_some_and(|s| s.is_empty())
            })
            .await;
            let reports = tools.reports();
            assert_eq!(reports.len(), 1, "{case}: {reports:?}");
            let r = &reports[0];
            assert!(
                r.starts_with(
                    "[Background] A command you left running in the background when your turn \
                     ended finished: npm test. Claude Code's summary: Tests passed"
                ) && r.contains("all 3 tests passed"),
                "{case}: {r}"
            );
        } else {
            // No process held: everything it tells is told before the call returns.
            assert!(tools.reports().is_empty(), "{case}: {:?}", tools.reports());
        }
        clean(&dirs, &cfg);
    }
}

/// Two commands left running, the tests ending first: their report comes at once, while the dev
/// server runs on, even though the set that no longer has them came before their notification;
/// a turn Claude Code then begins on its own is interrupted, never its process killed (its work
/// still told and stoppable after it).
pub async fn background_two() {
    let cfg = config("claude-work-bg-two");
    sign_in(&cfg.config_dir, "claude.ai");
    let dirs = folders("claude-bg-two");
    let p = ClaudeCodeCli::new(cfg.clone());
    let tools = Coding::new(&dirs, Mode::Full, None);
    let (end, _) = call(&p, ask_in("opus", "background two", &tools), |_, _| {}).await;
    assert!(end.ok, "{end:?}");
    until("the tests' report", || !tools.reports().is_empty()).await;
    let r = &tools.reports()[0];
    assert!(
        r.contains("finished: cargo test.") && r.contains("test result: ok"),
        "{r}"
    );
    let ids = |s: &[alpaa_core::Job]| s.iter().map(|j| j.id.clone()).collect::<Vec<_>>();
    until("the work told after the interrupt", || {
        tools
            .jobs()
            .0
            .last()
            .is_some_and(|s| ids(s) == ["b1", "b3"])
    })
    .await;
    let control = tools.jobs().1.expect("a control");
    control.stop("b1");
    control.stop("b3");
    until("the work gone", || {
        tools.jobs().0.last().is_some_and(|s| s.is_empty())
    })
    .await;
    assert_eq!(tools.reports().len(), 1, "a stop is no report");
    clean(&dirs, &cfg);
}

/// A subagent left running in the background when the turn ends: the turn ends at once, the held
/// process hands its messages to its thread (never taken for a turn of Claude Code's own, never
/// interrupted), its work is tied to it for the track, and its end is reported once.
pub async fn background_agent() {
    let cfg = config("claude-work-bg-agent");
    sign_in(&cfg.config_dir, "claude.ai");
    let dirs = folders("claude-bg-agent");
    let p = ClaudeCodeCli::new(cfg.clone());
    let tools = Coding::new(&dirs, Mode::Full, None);
    let (end, _) = call(&p, ask_in("opus", "background agent", &tools), |_, _| {}).await;
    assert!(end.ok, "{end:?}");
    assert_eq!(end.text, "started");
    until("its report", || !tools.reports().is_empty()).await;
    let r = &tools.reports()[0];
    assert!(
        r.starts_with(
            "[Background] A subagent you left running in the background when your turn ended \
             finished: Run the tests."
        ),
        "{r}"
    );
    assert_eq!(
        tools.subagents(),
        [
            "start a1 true",
            "entry a1: Running cargo test.",
            "entry a1: Bash {\"command\":\"cargo test\"}",
            "entry a1: test result: ok",
            "entry a1: All tests pass.",
            "ended a1 true",
        ]
    );
    let (sets, _) = tools.jobs();
    assert!(
        sets.iter()
            .flatten()
            .all(|j| j.agent.as_deref() == Some("a1")),
        "{sets:?}"
    );
    until("its process gone", || {
        tools.jobs().0.last().is_some_and(|s| s.is_empty())
    })
    .await;
    assert!(
        !cfg.config_dir.join("interrupted.json").exists(),
        "a subagent's words are no turn of its own"
    );
    clean(&dirs, &cfg);
}
