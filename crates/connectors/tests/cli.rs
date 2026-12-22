//! The CLI connectors driving a fake CLI: this very test binary, run again as `claude` or
//! `codex` (no subscription is used, `fake_cli`). Its own `main` (no test harness) tells the
//! roles apart. A coding conversation's calls: `work`.

mod acp;
mod codex_chat;
mod fake_cli;
mod native;
mod pi;
mod work;

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use alpaa_connectors::{AccountStatus, ClaudeCodeCli, CliConfig};
use alpaa_core::{
    Ask, Block, BoxFuture, End, Event, Kind, Pick, Provider, Say, Stop, Subagent, ToolHost,
    ToolSpec,
};
use fake_cli::{LOGIN_WORDS, ROLE, SYSTEM};
use serde_json::Value;
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use tokio_util::sync::CancellationToken;

/// A named test.
type Test = (&'static str, fn() -> BoxFuture<'static, ()>);

fn main() {
    if std::env::var_os(ROLE).is_some() {
        let args: Vec<String> = std::env::args().skip(1).collect();
        std::process::exit(fake_cli::run(&args));
    }
    // SAFETY: no other thread exists yet (the runtime starts below); the fake reads the role,
    // and the keys must be stripped before they reach it.
    unsafe {
        std::env::set_var(ROLE, "1");
        std::env::set_var("ANTHROPIC_API_KEY", "must-not-be-inherited");
        std::env::set_var("CLAUDE_CODE_OAUTH_TOKEN", "must-not-be-inherited");
        std::env::set_var("OPENAI_API_KEY", "must-not-be-inherited");
        std::env::set_var("CODEX_API_KEY", "must-not-be-inherited");
    }
    // What every test logs, to tell what the app would keep (`acp::logged`).
    acp::logged::capture();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("a runtime");
    let chat: [Test; 24] = [
        ("claude: a turn with a tool call", || {
            Box::pin(claude_tools())
        }),
        (
            "claude: a message handed mid-call goes on in the same session",
            || Box::pin(claude_queued()),
        ),
        (
            "claude: a turn it takes on its own first never ends the call",
            || Box::pin(claude_replayed()),
        ),
        (
            "claude: a usage limit is Limit",
            || Box::pin(claude_limit()),
        ),
        ("claude: a broken stream is unknown, asked again", || {
            Box::pin(claude_malformed())
        }),
        ("claude: a stop kills the CLI at once", || {
            Box::pin(claude_stop())
        }),
        (
            "claude: an account on an API key never runs, until signed in again",
            || Box::pin(claude_api_key()),
        ),
        (
            "claude: the model's words about logging in are no sign-out",
            || Box::pin(claude_login_words()),
        ),
        (
            "claude: a child left holding stderr never holds the call",
            || Box::pin(claude_grandchild()),
        ),
        (
            "claude: a CLI that does not read its input never holds a stop",
            || Box::pin(claude_deaf()),
        ),
        ("codex: a turn with a tool call", || {
            Box::pin(codex_chat::codex_tools())
        }),
        (
            "codex: a chat never asks and runs nothing of the account's own",
            || Box::pin(codex_chat::codex_chat_setup()),
        ),
        (
            "codex: a usage limit is Limit, lifting when its words say",
            || Box::pin(codex_chat::codex_limit()),
        ),
        (
            "codex: a model at capacity is asked again, whatever its status",
            || Box::pin(codex_chat::codex_capacity()),
        ),
        ("codex: a stop kills the CLI at once", || {
            Box::pin(codex_chat::codex_stop())
        }),
        ("codex: an account on an API key never runs", || {
            Box::pin(codex_chat::codex_api_key())
        }),
        (
            "codex: the model's words about logging in are no sign-out",
            || Box::pin(codex_chat::codex_login_words()),
        ),
        (
            "codex: a rejected request fails a turn and delays a background call",
            || Box::pin(codex_chat::codex_rejected()),
        ),
        ("codex: the plan windows are told after a call", || {
            Box::pin(codex_chat::codex_windows())
        }),
        (
            "codex: banked resets are counted, and one is spent on demand",
            || Box::pin(codex_chat::codex_resets()),
        ),
        (
            "codex: what it writes beside the protocol never goes above trace",
            || Box::pin(codex_chat::codex_beside_the_protocol()),
        ),
        (
            "codex: an image made by its own tool, Codex's copy removed",
            || Box::pin(codex_chat::codex_image()),
        ),
        (
            "claude: the plan windows are read at rest, with nothing of the user's",
            || Box::pin(claude_windows()),
        ),
        (
            "claude: the commands of a conversation's folders, its own files among them",
            || Box::pin(claude_commands_in()),
        ),
    ];
    let started = std::time::Instant::now();
    // The tests that look for leftover scratch folders run alone first: another call's folder
    // would be one. Each one spawns a CLI, so the others run at once.
    let alone = [
        "claude: a turn with a tool call",
        "codex: a turn with a tool call",
    ];
    let tests: Vec<Test> = chat
        .iter()
        .chain(work::TESTS)
        .chain(native::TESTS)
        .chain(acp::TESTS)
        .chain(pi::TESTS)
        .copied()
        .collect();
    // Filters and flags, as libtest takes them: a flag's value is no filter (`-Z
    // unstable-options`, `--test-threads 1`), `--skip` leaves tests out, `--exact` matches whole
    // names, `--list` lists them.
    let mut args = std::env::args().skip(1);
    let (mut filter, mut skip): (Vec<String>, Vec<String>) = (Vec::new(), Vec::new());
    let (mut exact, mut list) = (false, false);
    while let Some(a) = args.next() {
        match a.as_str() {
            "-Z" | "--test-threads" | "--color" | "--format" | "--logfile" => {
                args.next();
            }
            "--skip" => skip.extend(args.next()),
            "--exact" => exact = true,
            "--list" => list = true,
            _ if a.starts_with('-') => {}
            _ => filter.push(a),
        }
    }
    let matches = |name: &str, f: &str| if exact { name == f } else { name.contains(f) };
    let tests: Vec<Test> = tests
        .into_iter()
        .filter(|(name, _)| filter.is_empty() || filter.iter().any(|f| matches(name, f)))
        .filter(|(name, _)| !skip.iter().any(|f| matches(name, f)))
        .collect();
    if list {
        for (name, _) in &tests {
            println!("{name}: test");
        }
        return;
    }
    let (first, rest): (Vec<Test>, Vec<Test>) =
        tests.iter().partition(|(name, _)| alone.contains(name));
    let mut failed = Vec::new();
    for (name, test) in first {
        let outcome = rt.block_on(rt.spawn(timed(test())));
        report(name, outcome.ok(), &mut failed);
    }
    // A few scenarios at a time (`HEAVY`): each starts fake CLIs, and on Windows a binary's
    // process creations wait for one another, so ninety at once made each wait for all the
    // others (13 s each under load, those that time a wait failing). Each is timed from its
    // place.
    let places = Arc::new(tokio::sync::Semaphore::new(HEAVY));
    let running: Vec<_> = rest
        .iter()
        .map(|(name, test)| {
            let places = Arc::clone(&places);
            let test = *test;
            let task = rt.spawn(async move {
                let _place = places.acquire_owned().await;
                timed(test()).await
            });
            (*name, task)
        })
        .collect();
    for (name, task) in running {
        let outcome = rt.block_on(task);
        report(name, outcome.ok(), &mut failed);
    }
    let secs = started.elapsed().as_secs_f64();
    // This run's folders, once: named for its process (`tempfile::named`).
    tempfile::leave();
    if failed.is_empty() {
        println!(
            "\ntest result: ok. {} passed; 0 failed; finished in {secs:.2}s",
            tests.len()
        );
    } else {
        println!(
            "\ntest result: FAILED. {} passed; {} failed; finished in {secs:.2}s\nfailures: {failed:?}",
            tests.len() - failed.len(),
            failed.len()
        );
        std::process::exit(101);
    }
}

/// The scenarios run at once. Measured on 2026-11-21: all at once, 4.4 s alone, 4 failures in 3
/// runs beside the engine's tests; 16, 4.7 to 5.5 s alone, none in 3; 4 and 8, 5 to 8 s alone.
const HEAVY: usize = 16;

/// How long a test took, from its start to its end (the others run at the same time).
async fn timed(test: BoxFuture<'static, ()>) -> Duration {
    let started = std::time::Instant::now();
    test.await;
    started.elapsed()
}

/// One test's line, as libtest's `--report-time` writes it.
fn report(name: &'static str, took: Option<Duration>, failed: &mut Vec<&'static str>) {
    if let Some(took) = took {
        println!("test {name} ... ok <{:.3}s>", took.as_secs_f64());
    } else {
        println!("test {name} ... FAILED");
        failed.push(name);
    }
}

/// When a test stopped its call, and whether its CLI ran by then: the call's end is timed from
/// there, the time its CLI took to start (long on a machine under load) no part of it. Cloned:
/// shared with the task that stops.
#[derive(Clone, Default)]
pub struct Stopped(Arc<OnceLock<(Instant, bool)>>);

impl Stopped {
    /// Stops the call now, its CLI running, the moment kept.
    pub fn now(&self, stop: &CancellationToken) {
        self.at(stop, true);
    }

    fn at(&self, stop: &CancellationToken, ran: bool) {
        let _ = self.0.set((Instant::now(), ran));
        stop.cancel();
    }

    /// Stops the call once `running` exists, the file the fake CLI writes once it runs (20 s at
    /// most: a machine under load): a stop before it would test no stop of a running CLI.
    pub fn once_running(&self, stop: CancellationToken, running: PathBuf) {
        // Cloned: the task outlives this borrow.
        let stopped = self.clone();
        tokio::spawn(async move {
            let start = Instant::now();
            while !running.exists() && start.elapsed() < Duration::from_secs(20) {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            stopped.at(&stop, running.exists());
        });
    }

    /// How long the call took to end once stopped (10 s at most: a machine under load); what
    /// went wrong, else.
    pub fn at_once(&self) -> Result<(), String> {
        match self.0.get() {
            None => Err("never stopped".into()),
            Some((_, false)) => Err("stopped before its CLI ran".into()),
            Some((at, _)) if at.elapsed() >= Duration::from_secs(10) => {
                Err(format!("ended {:?} after its stop", at.elapsed()))
            }
            Some(_) => Ok(()),
        }
    }
}

/// Waits until the scratch folders of `kind` are gone: one a CLI's process still holds a moment
/// after it ends is removed in the background, tried again for 5 s (waited for 20 s at most: a
/// machine under load).
async fn scratch_gone(kind: &str) -> bool {
    let start = Instant::now();
    while !scratch_dirs(kind).is_empty() {
        if start.elapsed() > Duration::from_secs(20) {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    true
}

// The tests
// ---------

struct Tools;

impl ToolHost for Tools {
    fn specs(&self) -> Arc<[ToolSpec]> {
        Arc::default()
    }

    fn call(&self, _name: String, _input: Value) -> BoxFuture<'static, Say> {
        Box::pin(async { Say::text("unused: the CLI runs the tools") })
    }

    fn mcp_url(&self) -> Option<String> {
        Some("http://127.0.0.1:1/mcp".into())
    }
}

/// A tool host that keeps the subagents a call tells (`ToolHost::subagent`).
#[derive(Default)]
struct Told(std::sync::Mutex<Vec<Subagent>>);

impl ToolHost for Told {
    fn specs(&self) -> Arc<[ToolSpec]> {
        Arc::default()
    }

    fn call(&self, _name: String, _input: Value) -> BoxFuture<'static, Say> {
        Box::pin(async { Say::text("unused: the CLI runs the tools") })
    }

    fn mcp_url(&self) -> Option<String> {
        Some("http://127.0.0.1:1/mcp".into())
    }

    fn subagent(&self, told: Subagent) {
        self.0.lock().expect("the subagents told").push(told);
    }
}

/// An account of its own for each call of this (the tests run at once).
fn config(kind: &str) -> CliConfig {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = tempfile::named(&format!("{kind}-{n}")).expect("an account's name");
    CliConfig {
        bin: Some(std::env::current_exe().expect("the test binary")),
        args: Vec::new(),
        env: Vec::new(),
        config_dir: dir,
        shared: None,
        shell: Default::default(),
    }
}

/// An account signed in as `auth` says (`claude.ai`, `chatgpt`, or an API key's method).
fn sign_in(dir: &Path, auth: &str) {
    std::fs::create_dir_all(dir).expect("the account's dir");
    std::fs::write(dir.join("auth"), auth).expect("its auth file");
}

fn ask(model: &str, text: &str, tools: bool) -> Ask {
    Ask {
        pick: Pick {
            connector: "test".into(),
            model: model.into(),
            effort: Some("low".into()),
            speed: None,
        },
        system: SYSTEM.into(),
        blocks: vec![Block::new(text, true)],
        imgs: Vec::new(),
        foreground: tools,
        tools: tools.then(|| Arc::new(Tools) as Arc<dyn ToolHost>),
    }
}

async fn call(
    p: &dyn Provider,
    ask: Ask,
    then: impl FnOnce(UnboundedSender<alpaa_core::Input>, CancellationToken) + Send + 'static,
) -> (End, Vec<Event>) {
    let (tx, mut rx) = unbounded_channel();
    let (in_tx, in_rx) = unbounded_channel();
    let stop = CancellationToken::new();
    then(in_tx.clone(), stop.clone());
    let end = tokio::time::timeout(Duration::from_secs(30), p.call(ask, tx, in_rx, stop))
        .await
        .expect("the call ends");
    (end, std::iter::from_fn(|| rx.try_recv().ok()).collect())
}

fn entries(events: &[Event]) -> Vec<(Kind, String)> {
    events
        .iter()
        .filter_map(|e| {
            if let Event::Entry { kind, text } = e {
                Some((*kind, text.clone()))
            } else {
                None
            }
        })
        .collect()
}

fn scratch_dirs(kind: &str) -> Vec<PathBuf> {
    let prefix = format!("a1pa-{kind}-{}-", std::process::id());
    std::fs::read_dir(std::env::temp_dir())
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with(&prefix))
        .map(|e| e.path())
        .collect()
}

async fn claude_tools() {
    let p = ClaudeCodeCli::new(config("claude"));
    let (end, events) = call(&p, ask("haiku", "tools", true), |_, _| {}).await;
    assert!(end.ok, "{end:?}");
    assert_eq!(end.text, "reply 1");
    assert_eq!(
        entries(&events),
        vec![
            (Kind::Tool, r#"lookup {"id":0,"n":2}"#.to_string()),
            (Kind::Echo, "0+1|hello".to_string()),
            (Kind::Agent, "reply 1".to_string()),
        ]
    );
    assert!(events.contains(&Event::Text("reply 1".into())));
    assert!(
        events
            .iter()
            .any(|e| matches!(e, Event::Usage(u) if u.cache_read == 100 && u.output == 3))
    );
    assert!(scratch_gone("claude").await, "the scratch dir is removed");
}

async fn claude_queued() {
    let p = ClaudeCodeCli::new(config("claude"));
    let (end, events) = call(&p, ask("haiku", "queued", false), |inbox, _| {
        inbox
            .send(Say::text("next").into())
            .expect("the inbox is open");
    })
    .await;
    assert!(end.ok, "{end:?}");
    assert_eq!(end.text, "reply 2");
    assert!(end.left.is_empty());
    assert_eq!(entries(&events).len(), 2);
}

/// A turn Claude Code takes on its own first, asking nothing (the notification of work that ended,
/// delivered again at a resume): its empty result never ends the call, which answers its input.
async fn claude_replayed() {
    let p = ClaudeCodeCli::new(config("claude"));
    let (end, events) = call(&p, ask("haiku", "replayed", false), |_, _| {}).await;
    assert!(end.ok, "{end:?}");
    assert_eq!(end.text, "reply 1");
    assert_eq!(
        entries(&events),
        vec![(Kind::Agent, "reply 1".to_string())],
        "{events:?}"
    );
}

async fn claude_limit() {
    let p = ClaudeCodeCli::new(config("claude"));
    let told = Arc::new(Told::default());
    let mut asked = ask("haiku", "limit", true);
    asked.tools = Some(Arc::clone(&told) as Arc<dyn ToolHost>);
    let (end, events) = call(&p, asked, |_, _| {}).await;
    assert_eq!(end.stop, Some(Stop::Limit), "{end:?}");
    assert!(
        events
            .iter()
            .any(|e| matches!(e, Event::Window { name, .. } if name == "five_hour"))
    );
    // The subagent the limit cut ends unfinished: the turn after it names it.
    let told = told.0.lock().expect("the subagents told");
    assert!(
        matches!(told.first(), Some(Subagent::Started { call, what, .. }) if call == "toolu_cut" && what == "Rewrite the parser"),
        "{told:?}"
    );
    assert_eq!(
        told.last(),
        Some(&Subagent::Ended {
            call: "toolu_cut".into(),
            ok: false
        })
    );
}

async fn claude_malformed() {
    let p = ClaudeCodeCli::new(config("claude"));
    let (end, _) = call(&p, ask("haiku", "malformed", false), |_, _| {}).await;
    assert_eq!(end.stop, Some(Stop::Unknown), "{end:?}");
    assert!(end.text.contains("not JSON"), "{}", end.text);
}

async fn claude_stop() {
    let cfg = config("claude-stop");
    sign_in(&cfg.config_dir, "claude.ai");
    let p = ClaudeCodeCli::new(cfg.clone());
    let stopped = Stopped::default();
    let stopping = stopped.clone();
    let running = cfg.config_dir.join("running");
    let (end, _) = call(&p, ask("haiku", "hang", false), move |_, stop| {
        stopping.once_running(stop, running)
    })
    .await;
    assert_eq!(end.stop, Some(Stop::Lost));
    assert_eq!(stopped.at_once(), Ok(()));
    // Its scratch folder goes even while the killed CLI holds it: the crate's own test.
}

async fn claude_api_key() {
    let cfg = config("claude-api-key");
    sign_in(&cfg.config_dir, "console");
    let p = ClaudeCodeCli::new(cfg.clone());
    let (end, events) = call(&p, ask("haiku", "hello", true), |_, _| {}).await;
    assert_eq!(end.stop, Some(Stop::Auth), "{end:?}");
    assert!(end.text.contains("API key"), "{}", end.text);
    assert!(events.is_empty());
    assert!(
        !cfg.config_dir.join("launched").exists(),
        "the CLI never ran a call"
    );
    // Signed in again with the subscription: the app reads the status after the login, and
    // calls run at once.
    sign_in(&cfg.config_dir, "claude.ai");
    assert!(matches!(p.status().await, AccountStatus::SignedIn { .. }));
    let (end, _) = call(&p, ask("haiku", "hello", true), |_, _| {}).await;
    assert!(end.ok, "{end:?}");
    let _ = std::fs::remove_dir_all(&cfg.config_dir);
}

async fn claude_login_words() {
    let p = ClaudeCodeCli::new(config("claude"));
    let (end, _) = call(&p, ask("haiku", "login-words", false), |_, _| {}).await;
    assert!(
        end.ok,
        "an answered turn stands, however the CLI exits: {end:?}"
    );
    assert_eq!(end.text, LOGIN_WORDS);
    let (end, _) = call(&p, ask("haiku", "login-words, then fail", false), |_, _| {}).await;
    assert_eq!(end.stop, Some(Stop::Down), "{end:?}");
    assert!(!end.text.contains("/login"), "{}", end.text);
}

/// The child holds the error output until it is released here, after the call: a call that
/// waited on it would never end (`call` bounds it), whatever the machine's load. That the wait is
/// short is not timed: a bound counting the CLI's start failed on a machine under load.
async fn claude_grandchild() {
    let cfg = config("claude-grandchild");
    sign_in(&cfg.config_dir, "claude.ai");
    let p = ClaudeCodeCli::new(cfg.clone());
    let (end, _) = call(&p, ask("haiku", "grandchild", false), |_, _| {}).await;
    assert!(end.ok, "{end:?}");
    // The child really held on: it said so in its folder (20 s at most: a machine under load).
    let start = Instant::now();
    while !cfg.config_dir.join("holding").exists() {
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "the child never held on"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    std::fs::write(cfg.config_dir.join("release"), "").expect("the child released");
}

async fn claude_deaf() {
    let cfg = config("claude-deaf");
    sign_in(&cfg.config_dir, "claude.ai");
    std::fs::write(cfg.config_dir.join("deaf"), "").expect("its flag");
    let p = ClaudeCodeCli::new(cfg.clone());
    // Far more than a pipe holds: writing it all would wait on the CLI forever.
    let view = "a view line\n".repeat(200_000);
    let stopped = Stopped::default();
    let stopping = stopped.clone();
    let running = cfg.config_dir.join("running");
    let (end, _) = call(&p, ask("haiku", &view, false), move |_, stop| {
        stopping.once_running(stop, running)
    })
    .await;
    assert_eq!(end.stop, Some(Stop::Lost), "{end:?}");
    assert_eq!(stopped.at_once(), Ok(()));
    let _ = std::fs::remove_dir_all(&cfg.config_dir);
}

/// The commands Claude Code announces in a conversation's folders: started in the first, the
/// others added, every source of settings loaded (the user's, the folder's), still nothing
/// else; the folder's own command file among them, a built-in one with its other name.
async fn claude_commands_in() {
    let cfg = config("claude-commands");
    sign_in(&cfg.config_dir, "claude.ai");
    let folder = cfg.config_dir.join("project");
    let other = cfg.config_dir.join("other");
    let commands = folder.join(".claude").join("commands");
    std::fs::create_dir_all(&commands).unwrap();
    std::fs::create_dir_all(&other).unwrap();
    std::fs::write(
        commands.join("pineapple.md"),
        "---\ndescription: Answers with one fruit\n---\nReply with exactly the word: pineapple\n",
    )
    .unwrap();
    let p = ClaudeCodeCli::new(cfg.clone());
    let got = p
        .commands_in(&[folder.clone(), other.clone()])
        .await
        .expect("the folder's commands");
    let named: Vec<(&str, &str, Vec<&str>)> = got
        .iter()
        .map(|c| {
            let aliases = c.aliases.iter().map(String::as_str).collect();
            (c.name.as_str(), c.description.as_str(), aliases)
        })
        .collect();
    assert_eq!(named[0].2, ["review"], "a command's other name: {named:?}");
    assert!(
        named.contains(&("pineapple", "Answers with one fruit (project)", vec![])),
        "{named:?}"
    );
    let args: Vec<String> = serde_json::from_str(
        &std::fs::read_to_string(cfg.config_dir.join("commands-args.json")).unwrap(),
    )
    .unwrap();
    let added = args
        .iter()
        .position(|a| a == "--add-dir")
        .map(|k| &args[k + 1]);
    assert_eq!(added, Some(&other.display().to_string()), "{args:?}");
    assert!(
        !cfg.config_dir.join("model-called").exists(),
        "no model is called to read them"
    );
    let _ = std::fs::remove_dir_all(&cfg.config_dir);
}

async fn claude_windows() {
    let cfg = config("claude-windows");
    let p = ClaudeCodeCli::new(cfg.clone());
    let limits = p
        .limits(Duration::ZERO)
        .await
        .expect("read now")
        .expect("the windows at rest");
    assert_eq!(limits.plan.as_deref(), Some("max"));
    let windows: Vec<(String, f32)> = limits
        .windows
        .iter()
        .filter_map(|e| match e {
            Event::Window {
                name,
                used,
                resets_in: Some(_),
            } => Some((name.clone(), *used)),
            _ => None,
        })
        .collect();
    assert_eq!(
        windows,
        vec![
            ("five_hour".to_string(), 0.94),
            ("seven_day".to_string(), 0.71)
        ]
    );
    assert!(
        p.limits(Duration::from_secs(300)).await.is_none(),
        "at rest, not again so soon"
    );
    assert!(
        !cfg.config_dir.join("model-called").exists(),
        "no model is called to read them"
    );
    let _ = std::fs::remove_dir_all(&cfg.config_dir);
}
