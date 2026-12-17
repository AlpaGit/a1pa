//! Native sessions and bounded API message replay.

use crate::common;
use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use alpaa_core::{
    Ask, BoxFuture, CacheCaps, Caps, End, Event, Kind, Past, Provider, Stop, ToolSpec,
};
use alpaa_engine::config::{ConnectorKind, Paths};
use alpaa_engine::{Engine, EngineEvent, Options};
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
    /// Its text is a command of the agent's own the user sent, to go as typed.
    command: bool,
    /// It went on from a copy of the session it was to resume (a fork's first call).
    fork: bool,
}

/// A scripted agent: a CLI's, with sessions of its own (it knows the ones it started, unless
/// told to forget them), or an API's, without. It answers "ok n".
struct Agent {
    sessions: bool,
    context: u64,
    known: Mutex<HashSet<String>>,
    forget: AtomicBool,
    /// It can copy one of its sessions (`Provider::forks`).
    forks: AtomicBool,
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
            forks: AtomicBool::new(true),
            calls: AtomicUsize::new(0),
            seen: Mutex::new(Vec::new()),
        })
    }

    fn seen(&self) -> Vec<Seen> {
        self.seen.lock().clone()
    }

    fn turns(&self) -> Vec<Seen> {
        self.seen()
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
            images: alpaa_core::ImageCaps::ANY,
            pdf_bytes: 0,
        }
    }

    fn sessions(&self) -> bool {
        self.sessions
    }

    fn forks(&self) -> bool {
        self.sessions && self.forks.load(Ordering::SeqCst)
    }

    fn call(
        &self,
        ask: Ask,
        events: UnboundedSender<Event>,
        _inbox: UnboundedReceiver<alpaa_core::Input>,
        _stop: CancellationToken,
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
            command: native.as_ref().is_some_and(|n| n.command),
            fork: native.as_ref().is_some_and(|n| n.fork),
        };
        self.seen.lock().push(seen);
        if let (Some(native), Some(tools)) = (&native, &ask.tools) {
            if self.forget.swap(false, Ordering::SeqCst) {
                self.known.lock().clear();
            }
            let id = match &native.resume {
                Some(id) if !self.known.lock().contains(id) => {
                    tools.session(None);
                    return async { End::failed(Stop::Down, "No conversation found") }.boxed();
                }
                // A copy of a session goes on under an id of its own.
                Some(_) if native.fork => format!("session-{n}"),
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
        },
    );
    for (id, kind, _) in agents {
        engine.add_connector(conn(id, *kind));
    }
    engine.set_config(|c| {
        c.default_pick = Some(pick(agents[0].0, "m"));
    });
    (engine, rx)
}

async fn say(engine: &Engine, rx: &mut UnboundedReceiver<EngineEvent>, id: &str, text: &str) {
    engine.send(id, text.to_string());
    until(rx, GUARD, idle).await;
}

fn sessions(engine: &Engine, id: &str) -> alpaa_engine::conversations::Sessions {
    engine
        .conversations()
        .into_iter()
        .find(|m| m.id == id)
        .map(|m| m.sessions)
        .expect("the conversation")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_session_is_resumed_with_only_the_new_message() {
    let dir = tempfile::tempdir().unwrap();
    let cli = Agent::new(true, 200_000);
    let (engine, mut rx) = start(
        dir.path(),
        &[("cli", ConnectorKind::AnthropicAccount, cli.clone())],
    );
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
    let s = sessions(&engine, &id);
    let session = s.session.expect("the session kept");
    assert_eq!((session.id.as_str(), session.upto), ("session-1", 4));
}

/// A command of the CLI's own the user sent (`command_next`) goes to the agent's session as
/// typed when the turn sends it alone; the same words without it, or `//` turned into them, are
/// the user's words.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_command_of_the_cli_goes_as_typed() {
    let dir = tempfile::tempdir().unwrap();
    let cli = Agent::new(true, 200_000);
    let (engine, mut rx) = start(
        dir.path(),
        &[("cli", ConnectorKind::AnthropicAccount, cli.clone())],
    );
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

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_clis_commands_of_its_folders_are_read_when_it_opens() {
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
    let off = engine.create_in(vec![project.clone()]).id;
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
    let session = sessions(&engine, &id).session.expect("kept");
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
        sessions(&engine, &id).session.map(|s| s.id),
        Some("session-3".into())
    );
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

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_api_chat_near_its_window_keeps_the_latest_whole_messages() {
    let dir = tempfile::tempdir().unwrap();
    let api = Agent::new(false, 14_000);
    let (engine, mut rx) = start(
        dir.path(),
        &[("api", ConnectorKind::AnthropicApi, api.clone())],
    );
    let id = engine.create().id;
    let long = |k: usize| format!("message {k} {}", "word ".repeat(1_600));
    for k in 0..3 {
        say(&engine, &mut rx, &id, &long(k)).await;
    }
    say(&engine, &mut rx, &id, "continue").await;
    let turns = api.turns();
    let users: Vec<_> = turns[3]
        .past
        .iter()
        .filter(|p| p.user)
        .map(|p| &p.text)
        .collect();
    assert_eq!(users, [&long(1), &long(2)]);
}

/// A fork goes on from a copy of its original's session, which the original keeps going on
/// with; a provider that copies none starts the fork a session of its own, handed the chat.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_fork_goes_on_from_a_copy_of_the_session() {
    let dir = tempfile::tempdir().unwrap();
    let cli = Agent::new(true, 200_000);
    let (engine, mut rx) = start(
        dir.path(),
        &[("cli", ConnectorKind::AnthropicAccount, cli.clone())],
    );
    let id = engine.create().id;
    say(&engine, &mut rx, &id, "one").await;
    let fork = engine.fork(&id, None).await.expect("forked");
    say(&engine, &mut rx, &fork.id, "two").await;
    say(&engine, &mut rx, &id, "three").await;
    let turns = cli.turns();
    assert_eq!(turns[1].resume, Some(Some("session-1".into())));
    assert!(turns[1].fork, "a copy of the original's session");
    assert_eq!(turns[1].text, "two", "it holds all that came before");
    let own = sessions(&engine, &fork.id);
    assert_eq!(own.session.map(|s| s.id), Some("session-2".into()));
    assert!(!own.fork, "its copy is its own from now on");
    assert_eq!(turns[2].resume, Some(Some("session-1".into())));
    assert!(!turns[2].fork, "the original goes on with its own");
    cli.forks.store(false, Ordering::SeqCst);
    let other = engine.fork(&id, None).await.expect("forked");
    say(&engine, &mut rx, &other.id, "four").await;
    let turn = cli.turns().pop().unwrap();
    assert_eq!(turn.resume, Some(None));
    assert!(
        turn.text
            .starts_with("This chat began before this session: messages 0 to 3"),
        "{}",
        turn.text
    );
    // Forked, then the original goes on first: its session took part past the cut, so the
    // fork starts its own, handed the chat up to its cut, never the original's later words.
    cli.forks.store(true, Ordering::SeqCst);
    let late = engine.fork(&id, None).await.expect("forked");
    say(&engine, &mut rx, &id, "after the fork").await;
    say(&engine, &mut rx, &late.id, "elsewhere").await;
    let turn = cli.turns().pop().unwrap();
    assert_eq!(
        turn.resume,
        Some(None),
        "no copy of a session grown past the cut"
    );
    assert!(!turn.text.contains("after the fork"), "{}", turn.text);
}
