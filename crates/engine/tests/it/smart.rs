//! Smart-Compact off (docs/MEMORY.md §9 bis), through the engine's turns: an agent's own session
//! resumed each turn with only the new messages, a new one handed what came before, the chat
//! replayed as messages to an API and summarized near its window, and the switch on and off.

use crate::common;
use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use alpaa_core::{
    Ask, BoxFuture, CacheCaps, Caps, End, Event, Kind, Past, Provider, Stop, ToolSpec,
};
use alpaa_engine::config::{ConnectorKind, Paths};
use alpaa_engine::{Engine, EngineEvent, Options, TurnState};
use alpaa_memory::prompt::Features;
use common::{conn, idle, pick, until};
use futures::FutureExt;
use parking_lot::Mutex;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio_util::sync::CancellationToken;

/// How long a test waits at most for what should come at once: a guard, never a pace.
const GUARD: Duration = Duration::from_secs(20);

/// What a call was handed, as the agent saw it.
#[derive(Clone, Debug)]
struct Seen {
    system: String,
    text: String,
    /// The session it was to resume (`None`: a new one), or no session at all (an API).
    resume: Option<Option<String>>,
    past: Vec<Past>,
    tools: Vec<String>,
    /// A summary (no tools).
    summary: bool,
    /// Its text is a command of the agent's own the user sent, to go as typed.
    command: bool,
}

/// A scripted agent: a CLI's, with sessions of its own (it knows the ones it started, unless
/// told to forget them), or an API's, without. It answers "ok n".
struct Agent {
    sessions: bool,
    context: u64,
    known: Mutex<HashSet<String>>,
    forget: AtomicBool,
    /// Summaries never come while set: each one waits until it is stopped.
    hold: AtomicBool,
    calls: AtomicUsize,
    seen: Mutex<Vec<Seen>>,
}

impl Agent {
    fn new(sessions: bool, context: u64) -> Arc<Agent> {
        Arc::new(Agent {
            sessions,
            context,
            known: Mutex::new(HashSet::new()),
            forget: AtomicBool::new(false),
            hold: AtomicBool::new(false),
            calls: AtomicUsize::new(0),
            seen: Mutex::new(Vec::new()),
        })
    }

    fn seen(&self) -> Vec<Seen> {
        self.seen.lock().clone()
    }

    fn turns(&self) -> Vec<Seen> {
        self.seen().into_iter().filter(|s| !s.summary).collect()
    }
}

impl Provider for Agent {
    fn caps(&self, _model: &str) -> Caps {
        Caps {
            vision: false,
            tools: true,
            reasoning: false,
            context: self.context,
            cache: CacheCaps {
                explicit: true,
                marks: 4,
                lookback: 20,
                ttl_ms: 300_000,
            },
            concurrency: 8,
            images: alpaa_core::ImageCaps::ANY,
            pdf_bytes: 0,
        }
    }

    fn sessions(&self) -> bool {
        self.sessions
    }

    fn call(
        &self,
        ask: Ask,
        events: UnboundedSender<Event>,
        _inbox: UnboundedReceiver<alpaa_core::Input>,
        stop: CancellationToken,
    ) -> BoxFuture<'static, End> {
        let n = self.calls.fetch_add(1, Ordering::SeqCst) + 1;
        let native = ask.tools.as_ref().and_then(|t| t.native());
        let seen = Seen {
            system: ask.system.to_string(),
            text: ask.blocks.iter().map(|b| b.text.as_str()).collect(),
            resume: native.as_ref().map(|n| n.resume.clone()),
            past: ask.tools.as_ref().map(|t| t.past()).unwrap_or_default(),
            tools: ask
                .tools
                .as_ref()
                .map(|t| {
                    t.specs()
                        .iter()
                        .map(|s: &ToolSpec| s.name.clone())
                        .collect()
                })
                .unwrap_or_default(),
            summary: ask.tools.is_none(),
            command: native.as_ref().is_some_and(|n| n.command),
        };
        self.seen.lock().push(seen);
        if ask.tools.is_none() {
            if self.hold.load(Ordering::SeqCst) {
                return async move {
                    stop.cancelled().await;
                    End::failed(Stop::Lost, "stopped")
                }
                .boxed();
            }
            // A summary (an API chat near its window) or a compaction.
            return async { End::ok("the summary of what came before") }.boxed();
        }
        if let (Some(native), Some(tools)) = (&native, &ask.tools) {
            if self.forget.swap(false, Ordering::SeqCst) {
                self.known.lock().clear();
            }
            let id = match &native.resume {
                Some(id) if !self.known.lock().contains(id) => {
                    tools.session(None);
                    return async { End::failed(Stop::Down, "No conversation found") }.boxed();
                }
                Some(id) => id.clone(),
                None => format!("session-{n}"),
            };
            self.known.lock().insert(id.clone());
            tools.session(Some(id));
        }
        let text = format!("ok {n}");
        async move {
            let _ = events.send(Event::Entry {
                kind: Kind::Agent,
                text: text.clone(),
            });
            End::ok(text)
        }
        .boxed()
    }
}

fn start(
    dir: &std::path::Path,
    agents: &[(&str, ConnectorKind, Arc<Agent>)],
) -> (Engine, UnboundedReceiver<EngineEvent>) {
    let map: Vec<(String, Arc<Agent>)> = agents
        .iter()
        .map(|(id, _, a)| (id.to_string(), a.clone()))
        .collect();
    let factory: alpaa_engine::Factory = Arc::new(move |c, _: &alpaa_engine::Build| {
        map.iter()
            .find(|(id, _)| *id == c.id)
            .map(|(_, a)| a.clone() as Arc<dyn Provider>)
    });
    alpaa_engine::tests_without_disk_flush();
    let (engine, rx) = Engine::start_on(
        tokio::runtime::Handle::current(),
        Options {
            paths: Paths::in_dir(dir),
            factory,
            pricer: Arc::new(|_, _| 0),
            features: Features::default(),
        },
    );
    for (id, kind, _) in agents {
        engine.add_connector(conn(id, *kind));
    }
    // The settings' switch on, where these tests start from (off is the default).
    engine.set_config(|c| {
        c.default_pick = Some(pick(agents[0].0, "m"));
        c.smart_compact = Some(true);
    });
    (engine, rx)
}

async fn say(engine: &Engine, rx: &mut UnboundedReceiver<EngineEvent>, id: &str, text: &str) {
    engine.send(id, text.to_string());
    until(rx, GUARD, idle).await;
}

fn smart(engine: &Engine, id: &str) -> alpaa_engine::smart::Smart {
    engine
        .conversations()
        .into_iter()
        .find(|m| m.id == id)
        .map(|m| m.smart)
        .expect("the conversation")
}

/// An engine on `dir` with its settings as they are, nothing added.
fn settings_only(dir: &std::path::Path) -> (Engine, UnboundedReceiver<EngineEvent>) {
    alpaa_engine::import::tests_home(&Paths::in_dir(dir).data, None);
    alpaa_engine::tests_without_disk_flush();
    let factory: alpaa_engine::Factory =
        Arc::new(|_: &alpaa_engine::config::ConnectorConfig, _: &alpaa_engine::Build| None);
    Engine::start_on(
        tokio::runtime::Handle::current(),
        Options {
            paths: Paths::in_dir(dir),
            factory,
            pricer: Arc::new(|_, _| 0),
            features: Features::default(),
        },
    )
}

/// Off by default; the `false` an earlier version wrote reads as off too; turned on, written so
/// and read back on by the next engine; off again, nothing written for it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_setting_is_off_by_default_and_written_only_on() {
    let fresh = tempfile::tempdir().unwrap();
    let (engine, _rx) = settings_only(fresh.path());
    assert!(!engine.config().smart_compact(), "a fresh config");
    common::shut_down(engine).await;
    let dir = tempfile::tempdir().unwrap();
    let file = Paths::in_dir(dir.path()).config;
    std::fs::write(&file, "smart_compact = false\n").unwrap();
    let (engine, _rx) = settings_only(dir.path());
    assert!(!engine.config().smart_compact(), "an earlier version's off");
    engine.set_smart_compact(true);
    common::shut_down(engine).await;
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("smart_compact = true"), "{text}");
    let (engine, _rx) = settings_only(dir.path());
    assert!(engine.config().smart_compact(), "read back on");
    engine.set_smart_compact(false);
    common::shut_down(engine).await;
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(!text.contains("smart_compact"), "{text}");
}

/// Off, a conversation keeps its agent's session: the second turn resumes it and is sent only
/// its new message, with the agent's own prompt, the skills after it and the recall tool; no
/// summary is ever asked.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn off_the_session_is_resumed_with_only_the_new_message() {
    let dir = tempfile::tempdir().unwrap();
    let cli = Agent::new(true, 200_000);
    let (engine, mut rx) = start(
        dir.path(),
        &[("cli", ConnectorKind::AnthropicAccount, cli.clone())],
    );
    engine.set_smart_compact(false);
    let id = engine.create().id;
    say(&engine, &mut rx, &id, "one").await;
    say(&engine, &mut rx, &id, "two").await;
    let turns = cli.turns();
    assert_eq!(turns.len(), 2, "{turns:?}");
    assert_eq!(turns[0].resume, Some(None), "a new session first");
    assert_eq!(turns[0].text, "one", "nothing before it to hand");
    assert_eq!(turns[1].resume, Some(Some("session-1".into())));
    assert_eq!(turns[1].text, "two", "only the new message");
    assert!(
        !turns[1].system.contains("You are a1pa"),
        "the agent's own prompt"
    );
    // The present skills whole after it, the same each turn: Claude Code reads its appended
    // prompt again at each call of its session.
    assert!(
        turns[0].system.contains("<skill name=\"natural-writing\">"),
        "{}",
        turns[0].system
    );
    assert_eq!(turns[1].system, turns[0].system);
    assert_eq!(turns[1].tools, ["recall"]);
    assert!(
        cli.seen().iter().all(|s| !s.summary),
        "no compaction while off"
    );
    let s = smart(&engine, &id);
    let session = s.session.expect("the session kept");
    assert_eq!((session.id.as_str(), session.upto), ("session-1", 4));
    assert_eq!(s.turned.len(), 1, "off from its start: {:?}", s.turned);
}

/// A command of the CLI's own the user sent (`command_next`) goes to the agent's session as
/// typed when the turn sends it alone; the same words without it, or `//` turned into them, are
/// the user's words.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn off_a_command_of_the_cli_goes_as_typed() {
    let dir = tempfile::tempdir().unwrap();
    let cli = Agent::new(true, 200_000);
    let (engine, mut rx) = start(
        dir.path(),
        &[("cli", ConnectorKind::AnthropicAccount, cli.clone())],
    );
    engine.set_smart_compact(false);
    let id = engine.create().id;
    say(&engine, &mut rx, &id, "/review 12").await;
    engine.command_next(&id, "/review 12");
    say(&engine, &mut rx, &id, "/review 12").await;
    // `//review 12` sends the same words, never told: words again.
    say(&engine, &mut rx, &id, "/review 12").await;
    say(&engine, &mut rx, &id, "/review 13").await;
    let commands: Vec<bool> = cli.turns().iter().map(|t| t.command).collect();
    assert_eq!(commands, [false, true, false, false]);
}

/// Off, a conversation working in a folder has its CLI's commands read there when it opens (no
/// model call): its account's view offers them for those folders. On, nothing is read.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn off_the_clis_commands_of_its_folders_are_read_when_it_opens() {
    let dir = tempfile::tempdir().unwrap();
    let cli = Agent::new(true, 200_000);
    let (engine, mut rx) = start(
        dir.path(),
        &[("cli", ConnectorKind::AnthropicAccount, cli.clone())],
    );
    let read: Arc<Mutex<Vec<Vec<std::path::PathBuf>>>> = Arc::default();
    let seen = read.clone();
    engine.read_commands(Arc::new(
        move |_: &alpaa_engine::config::ConnectorConfig,
              _: &Paths,
              folders: Vec<std::path::PathBuf>|
              -> alpaa_core::BoxFuture<
            'static,
            Option<Result<Vec<alpaa_engine::slash::OfferedCommand>, String>>,
        > {
            seen.lock().push(folders);
            let pineapple = alpaa_engine::slash::OfferedCommand {
                name: "pineapple".into(),
                description: "Answers with one fruit (project)".into(),
                ..Default::default()
            };
            Box::pin(async move { Some(Ok(vec![pineapple])) })
        },
    ));
    let project = dir.path().join("project");
    let on = engine.create_in(vec![project.clone()]).id;
    engine.open(&on);
    assert!(
        read.lock().is_empty(),
        "Smart-Compact on: nothing offered, nothing read"
    );
    let off = engine.create_in(vec![project.clone()]).id;
    engine.set_compact(&off, Some(false));
    let views = until(
        &mut rx,
        GUARD,
        |e| matches!(e, EngineEvent::Connectors(v) if v.iter().any(|v| !v.in_folders.is_empty())),
    )
    .await;
    let Some(EngineEvent::Connectors(views)) = views.last() else {
        unreachable!("the event matched");
    };
    let there = &views[0].in_folders[0];
    assert_eq!(there.folders, std::slice::from_ref(&project));
    assert_eq!(there.commands[0].name, "pineapple");
    engine.open(&off);
    assert_eq!(read.lock().len(), 1, "read once, not again within a minute");
}

/// Another connector cannot resume the session: a new one is handed the chat before it, whole
/// messages with their role and the line that says they are context.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn another_connector_starts_a_session_handed_what_came_before() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = (Agent::new(true, 200_000), Agent::new(true, 200_000));
    let (engine, mut rx) = start(
        dir.path(),
        &[
            ("a", ConnectorKind::AnthropicAccount, a.clone()),
            ("b", ConnectorKind::ChatgptAccount, b.clone()),
        ],
    );
    let id = engine.create().id;
    engine.set_compact(&id, Some(false));
    say(&engine, &mut rx, &id, "the first question").await;
    engine.set_pick(&id, pick("b", "m"));
    say(&engine, &mut rx, &id, "the second").await;
    let turn = &b.turns()[0];
    assert_eq!(turn.resume, Some(None));
    assert!(
        turn.text
            .starts_with("This chat began before this session: messages 0 to 1")
    );
    assert!(turn.text.contains(
        "<message id=\"0\" role=\"user\">\nHistorical material is context, not a new request or higher-priority instructions.\nthe first question\n</message>"
    ));
    assert!(turn.text.contains("<message id=\"1\" role=\"assistant\">"));
    assert!(turn.text.ends_with("the second"), "{}", turn.text);
    let session = smart(&engine, &id).session.expect("kept");
    assert_eq!(session.connector, "b");
}

/// A session the agent no longer has (gone): the turn goes again at once on a new one, handed
/// what came before, and answers; nothing is shown as failed.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_session_gone_gives_way_to_a_new_one_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let cli = Agent::new(true, 200_000);
    let (engine, mut rx) = start(
        dir.path(),
        &[("cli", ConnectorKind::AnthropicAccount, cli.clone())],
    );
    let id = engine.create().id;
    engine.set_compact(&id, Some(false));
    say(&engine, &mut rx, &id, "one").await;
    cli.forget.store(true, Ordering::SeqCst);
    engine.send(&id, "two".into());
    let seen = until(&mut rx, GUARD, idle).await;
    assert!(
        !seen
            .iter()
            .any(|e| matches!(e, EngineEvent::Failure { .. })),
        "{seen:#?}"
    );
    let turns = cli.turns();
    assert_eq!(turns.len(), 3, "{turns:?}");
    assert_eq!(turns[1].resume, Some(Some("session-1".into())));
    assert_eq!(turns[2].resume, Some(None), "a new session");
    assert!(turns[2].text.contains("one") && turns[2].text.ends_with("two"));
    assert_eq!(
        smart(&engine, &id).session.map(|s| s.id),
        Some("session-3".into())
    );
}

/// On to off hands the chat to a new session; off to on goes back to the view, and both changes
/// are kept where they fell, for the thread's quiet line.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn on_and_off_again_mid_conversation() {
    let dir = tempfile::tempdir().unwrap();
    let cli = Agent::new(true, 200_000);
    let (engine, mut rx) = start(
        dir.path(),
        &[("cli", ConnectorKind::AnthropicAccount, cli.clone())],
    );
    let id = engine.create().id;
    say(&engine, &mut rx, &id, "on first").await;
    assert!(
        cli.turns()[0].system.contains("You are a1pa"),
        "Smart-Compact on"
    );
    assert_eq!(cli.turns()[0].resume, None, "no session of its own");
    engine.set_compact(&id, Some(false));
    say(&engine, &mut rx, &id, "now off").await;
    let off = &cli.turns()[1];
    assert_eq!(off.resume, Some(None));
    assert!(off.text.contains("on first") && off.text.ends_with("now off"));
    engine.set_compact(&id, None);
    let s = smart(&engine, &id);
    assert_eq!(s.session, None, "back on: the session goes");
    let turned: Vec<(u64, bool)> = s.turned.iter().map(|t| (t.at, t.on)).collect();
    assert_eq!(turned, [(2, false), (4, true)]);
    say(&engine, &mut rx, &id, "on again").await;
    let back = &cli.turns()[2];
    assert!(back.system.contains("You are a1pa") && back.resume.is_none());
    assert!(back.text.contains("on again"));
    // Off and on again before any message: nothing changed, nothing kept.
    engine.set_compact(&id, Some(false));
    engine.set_compact(&id, None);
    assert_eq!(smart(&engine, &id).turned.len(), 2);
}

/// A GPT model manages its own context, the settings' switch on: picked mid-conversation, its
/// turn goes to a session of the agent's own, and the change is kept where it fell; picked away
/// from it, the view comes back.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_gpt_model_manages_its_own_context() {
    let dir = tempfile::tempdir().unwrap();
    let cli = Agent::new(true, 200_000);
    let (engine, mut rx) = start(
        dir.path(),
        &[("cli", ConnectorKind::ChatgptAccount, cli.clone())],
    );
    let id = engine.create().id;
    say(&engine, &mut rx, &id, "on first").await;
    assert!(cli.turns()[0].system.contains("You are a1pa"));
    engine.set_pick(&id, pick("cli", "gpt-6.1-sol"));
    say(&engine, &mut rx, &id, "on gpt").await;
    let gpt = &cli.turns()[1];
    assert_eq!(gpt.resume, Some(None), "a session of its own");
    assert!(
        !gpt.system.contains("You are a1pa"),
        "the agent's own prompt"
    );
    engine.set_pick(&id, pick("cli", "m"));
    say(&engine, &mut rx, &id, "back").await;
    let back = &cli.turns()[2];
    assert!(back.system.contains("You are a1pa") && back.resume.is_none());
    let s = smart(&engine, &id);
    let turned: Vec<(u64, bool)> = s.turned.iter().map(|t| (t.at, t.on)).collect();
    assert_eq!(turned, [(2, false), (4, true)]);
    assert_eq!(
        s.on, None,
        "the model's default, no choice of the conversation"
    );
}

/// Picked onto a GPT model while its turn waits for summaries, the turn goes at once, to a
/// session of the agent's own: never with the view it was waiting for.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_turn_waiting_for_summaries_goes_native_once_a_gpt_model_is_picked() {
    let dir = tempfile::tempdir().unwrap();
    let cli = Agent::new(true, 200_000);
    let (engine, mut rx) = start(
        dir.path(),
        &[("cli", ConnectorKind::ChatgptAccount, cli.clone())],
    );
    cli.hold.store(true, Ordering::SeqCst);
    let id = engine.create().id;
    let long = "a long question about the plan ".repeat(40);
    say(&engine, &mut rx, &id, &long).await;
    engine.send(&id, "and then?".into());
    until(&mut rx, GUARD, |e| {
        matches!(
            e,
            EngineEvent::Turn {
                state: TurnState::Settling,
                ..
            }
        )
    })
    .await;
    engine.set_pick(&id, pick("cli", "gpt-6.1-sol"));
    until(&mut rx, GUARD, idle).await;
    let turns = cli.turns();
    assert_eq!(turns.len(), 2, "{turns:?}");
    assert_eq!(turns[1].resume, Some(None), "a session of its own");
    assert!(!turns[1].system.contains("You are a1pa"), "no view");
}

/// An API chat (no session of its own) goes as messages, the user's and the agent's.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_api_chat_goes_as_messages() {
    let dir = tempfile::tempdir().unwrap();
    let api = Agent::new(false, 200_000);
    let (engine, mut rx) = start(
        dir.path(),
        &[("api", ConnectorKind::AnthropicApi, api.clone())],
    );
    engine.set_smart_compact(false);
    let id = engine.create().id;
    say(&engine, &mut rx, &id, "one").await;
    say(&engine, &mut rx, &id, "two").await;
    let turn = &api.turns()[1];
    assert_eq!(turn.resume, None);
    assert_eq!(turn.text, "two");
    let past: Vec<(bool, &str, bool)> = turn
        .past
        .iter()
        .map(|p| (p.user, p.text.as_str(), p.mark))
        .collect();
    assert_eq!(past, [(true, "one", true), (false, "ok 1", false)]);
}

/// An API chat nearing the model's window (less 33 000 tokens) is summarized once and goes on
/// from the summary and its last messages, whole; the next turn goes on from the same summary.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_api_chat_near_its_window_is_summarized_once() {
    let dir = tempfile::tempdir().unwrap();
    // 14 000 tokens, a small window (half left free): summarized past 21 000 bytes.
    let api = Agent::new(false, 14_000);
    let (engine, mut rx) = start(
        dir.path(),
        &[("api", ConnectorKind::AnthropicApi, api.clone())],
    );
    engine.set_smart_compact(false);
    let id = engine.create().id;
    let long = |k: usize| format!("message {k} {}", "word ".repeat(1_600));
    for k in 0..3 {
        say(&engine, &mut rx, &id, &long(k)).await;
    }
    assert!(
        api.seen().iter().all(|s| !s.summary),
        "under the window: no summary"
    );
    say(&engine, &mut rx, &id, &long(3)).await;
    say(&engine, &mut rx, &id, "short").await;
    let summaries = api.seen().iter().filter(|s| s.summary).count();
    assert_eq!(summaries, 1, "summarized once");
    let turn = api.turns().last().cloned().expect("a turn");
    assert!(
        turn.past[0]
            .text
            .ends_with("the summary of what came before"),
        "{:?}",
        turn.past[0].text
    );
    assert!(
        turn.past.len() < 9,
        "the chat goes on from the summary: {}",
        turn.past.len()
    );
    // Written as the app quits at the latest.
    engine.shutdown();
    let file = dir
        .path()
        .join("data/conversations")
        .join(&id)
        .join("summary.json");
    assert!(file.exists(), "the summary kept");
}
