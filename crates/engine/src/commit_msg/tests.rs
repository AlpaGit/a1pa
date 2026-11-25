use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use alpaa_core::Pick;
use tokio::sync::mpsc::UnboundedReceiver;

use super::*;
use crate::config::{ConnectorConfig, ConnectorKind, Paths};
use crate::demo::DemoProvider;
use crate::{Options, demo};

/// How long a test waits on the state it checks before it calls it a hang: never reached
/// otherwise, however busy the machine (a commit message runs git, which a loaded machine slows
/// down to seconds).
const BOUND: Duration = Duration::from_secs(60);

fn rt() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap()
}

/// An engine whose every connector answers as the demo does, a word every 8 ms.
fn engine(rt: &tokio::runtime::Runtime, dir: &Path) -> (Engine, UnboundedReceiver<EngineEvent>) {
    paced(rt, dir, Duration::from_millis(1))
}

/// The same, a word every eight `pace`.
fn paced(
    rt: &tokio::runtime::Runtime,
    dir: &Path,
    pace: Duration,
) -> (Engine, UnboundedReceiver<EngineEvent>) {
    with(rt, dir, Arc::new(DemoProvider { pace }))
}

/// An engine whose every connector is `provider`.
fn with(
    rt: &tokio::runtime::Runtime,
    dir: &Path,
    provider: Arc<dyn alpaa_core::Provider>,
) -> (Engine, UnboundedReceiver<EngineEvent>) {
    Engine::start_on(
        rt.handle().clone(),
        Options {
            paths: Paths::in_dir(dir),
            // Shared: the same provider for every connector the test adds.
            factory: Arc::new(move |_, _| Some(Arc::clone(&provider))),
            pricer: Arc::new(|_, _| 0),
            features: Default::default(),
        },
    )
}

fn connector(id: &str, kind: ConnectorKind) -> ConnectorConfig {
    ConnectorConfig {
        id: id.into(),
        kind,
        name: id.into(),
        key: Some("k".into()),
        base_url: None,
        config_dir: None,
        server: None,
        agent: None,
        cli: None,
        own_models: None,
    }
}

fn pick(connector: &str, model: &str) -> Pick {
    Pick {
        connector: connector.into(),
        model: model.into(),
        effort: None,
        speed: None,
    }
}

/// A repository with one commit and a change waiting; None without git. Made by git once per
/// test binary, then written as files for each test (`tempfile::Tree`).
fn repo(dir: &Path) -> Option<()> {
    static MADE: std::sync::OnceLock<Option<tempfile::Tree>> = std::sync::OnceLock::new();
    let tree = MADE
        .get_or_init(|| {
            let at = tempfile::tempdir().ok()?;
            make_repo(at.path())?;
            Some(tempfile::Tree::take(at.path(), at.path()))
        })
        .as_ref()?;
    tree.put(dir, dir);
    Some(())
}

/// What `repo` starts from, made by git in `dir`.
fn make_repo(dir: &Path) -> Option<()> {
    let git = |args: &[&str]| {
        alpaa_git::blocking_command()
            .arg("-C")
            .arg(dir)
            .args(args)
            .output()
            .ok()
            .filter(|o| o.status.success())
    };
    git(&["init", "--quiet", "--initial-branch=main"])?;
    // Nothing of the machine's own configuration (a signing key, its hooks) changes what git
    // does here. In one write rather than a git process each (tens of milliseconds apiece on
    // Windows).
    let mut config = std::fs::OpenOptions::new()
        .append(true)
        .open(dir.join(".git").join("config"))
        .ok()?;
    std::io::Write::write_all(
        &mut config,
        b"[user]\n\tname = Test\n\temail = test@example.com\n\
          [core]\n\thooksPath = .git/no-hooks\n[commit]\n\tgpgsign = false\n\
          [maintenance]\n\tauto = false\n",
    )
    .ok()?;
    std::fs::write(dir.join("a.txt"), "base\n").ok()?;
    git(&["add", "--all"])?;
    git(&["commit", "--quiet", "-m", "feat: base"])?;
    std::fs::write(dir.join("a.txt"), "base\nmore\n").ok()?;
    Some(())
}

/// The commit message's updates for `folder`, until one ends it (or `BOUND`, a hang).
fn drafts(
    rt: &tokio::runtime::Runtime,
    rx: &mut UnboundedReceiver<EngineEvent>,
    folder: &Path,
    mut on: impl FnMut(&Draft),
) -> Vec<Draft> {
    rt.block_on(async {
        let mut out = Vec::new();
        let deadline = tokio::time::Instant::now() + BOUND;
        while let Ok(Some(ev)) = tokio::time::timeout_at(deadline, rx.recv()).await {
            if let EngineEvent::Git {
                folder: f,
                update: GitUpdate::Message(_, d),
            } = ev
                && f == folder
            {
                on(&d);
                let end = matches!(d, Draft::Done(_) | Draft::Failed(_) | Draft::Stopped);
                out.push(d);
                if end {
                    break;
                }
            }
        }
        out
    })
}

/// The settings' model first, then the middle model of the conversation's connector, the
/// others' (the light one of a connector with no middle one), and the conversation's own model
/// last; never by a provider's name.
#[test]
fn the_middle_model_of_the_conversations_connector_comes_first() {
    let rt = rt();
    let dir = tempfile::tempdir().unwrap();
    let (e, _rx) = engine(&rt, dir.path());
    e.add_connector(connector("api", ConnectorKind::OpenaiApi));
    e.add_connector(connector("claude", ConnectorKind::AnthropicAccount));
    let id = e.create().id;
    e.set_pick(&id, pick("claude", "opus"));
    assert_eq!(
        e.inner.commit_picks(Some(&id)),
        [
            pick("claude", "sonnet"),
            pick("api", "gpt-6-luna"),
            pick("claude", "opus"),
        ]
    );
    e.set_config(|c| c.commit_model = Some(pick("api", "gpt-6.1-sol")));
    assert_eq!(
        e.inner.commit_picks(Some(&id))[0],
        pick("api", "gpt-6.1-sol")
    );
    assert!(e.can_write_commit_message(None));
}

/// The message streams, then comes whole; nothing of it goes in any conversation.
#[test]
fn a_commit_message_streams_and_touches_no_conversation() {
    let _heavy = tempfile::heavy();
    let rt = rt();
    let dir = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    if repo(work.path()).is_none() {
        return;
    }
    let (e, mut rx) = engine(&rt, dir.path());
    e.add_connector(demo::connector());
    let before = e.conversations().len();
    e.write_commit_message(work.path().to_path_buf(), None);
    let mut logged = false;
    let got = rt.block_on(async {
        let mut out = Vec::new();
        let deadline = tokio::time::Instant::now() + BOUND;
        while let Ok(Some(ev)) = tokio::time::timeout_at(deadline, rx.recv()).await {
            match ev {
                EngineEvent::Logged { .. } => logged = true,
                EngineEvent::Git {
                    update: GitUpdate::Message(_, d),
                    ..
                } => {
                    let end = matches!(d, Draft::Done(_) | Draft::Failed(_));
                    out.push(d);
                    if end {
                        break;
                    }
                }
                _ => {}
            }
        }
        out
    });
    assert!(matches!(got.first(), Some(Draft::Asked { .. })), "{got:?}");
    assert!(got.iter().any(|d| matches!(d, Draft::Text(_))), "{got:?}");
    let Some(Draft::Done(message)) = got.last() else {
        panic!("{got:?}")
    };
    assert!(message.starts_with("Update a.txt\n\n"), "{message}");
    assert!(!logged, "nothing logged");
    assert_eq!(e.conversations().len(), before);
}

/// A model that writes the start of a message, then nothing more until it is stopped: what
/// streams after a stop never depends on how fast the machine is.
struct Gated;

impl alpaa_core::Provider for Gated {
    fn caps(&self, model: &str) -> alpaa_core::Caps {
        demo_provider().caps(model)
    }

    fn call(
        &self,
        _ask: alpaa_core::Ask,
        events: tokio::sync::mpsc::UnboundedSender<alpaa_core::Event>,
        _inbox: UnboundedReceiver<alpaa_core::Input>,
        stop: tokio_util::sync::CancellationToken,
    ) -> alpaa_core::BoxFuture<'static, alpaa_core::End> {
        Box::pin(async move {
            let _ = events.send(alpaa_core::Event::Text("<message>\nUpdate a.txt".into()));
            stop.cancelled().await;
            alpaa_core::End::failed(alpaa_core::Stop::Lost, "Stopped.")
        })
    }
}

/// Stopped (the user typed, or asked), it ends at once and nothing streams after.
#[test]
fn a_commit_message_stops_when_asked() {
    let _heavy = tempfile::heavy();
    let rt = rt();
    let dir = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    if repo(work.path()).is_none() {
        return;
    }
    let (e, mut rx) = with(&rt, dir.path(), Arc::new(Gated));
    e.add_connector(demo::connector());
    e.write_commit_message(work.path().to_path_buf(), None);
    let got = drafts(&rt, &mut rx, work.path(), |d| {
        if matches!(d, Draft::Text(_)) {
            e.stop_commit_message(work.path());
        }
    });
    assert_eq!(got.last(), Some(&Draft::Stopped), "{got:?}");
    let texts = got.iter().filter(|d| matches!(d, Draft::Text(_))).count();
    assert_eq!(texts, 1, "only what came before the stop: {got:?}");
}

/// Nothing to commit, or no connector: said at once, nothing asked of a model.
#[test]
fn nothing_to_write_from_is_said_at_once() {
    let _heavy = tempfile::heavy();
    let rt = rt();
    let dir = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    if repo(work.path()).is_none() {
        return;
    }
    let (e, mut rx) = engine(&rt, dir.path());
    e.write_commit_message(work.path().to_path_buf(), None);
    let got = drafts(&rt, &mut rx, work.path(), |_| {});
    assert_eq!(got.last(), Some(&Draft::Failed(Failure::NoConnector)));
    assert!(!e.can_write_commit_message(None));

    e.add_connector(demo::connector());
    std::fs::write(work.path().join("a.txt"), "base\n").unwrap();
    e.write_commit_message(work.path().to_path_buf(), None);
    let got = drafts(&rt, &mut rx, work.path(), |_| {});
    assert_eq!(got.last(), Some(&Draft::Failed(Failure::Nothing)));
}

/// A refusal is said in the model's words when no other model answers; another model that
/// answers takes over.
#[test]
fn a_refusal_lets_the_next_model_write_it() {
    let _heavy = tempfile::heavy();
    let rt = rt();
    let dir = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    if repo(work.path()).is_none() {
        return;
    }
    let (e, mut rx) = engine(&rt, dir.path());
    e.add_connector(demo::connector());
    e.set_config(|c| c.commit_model = Some(pick("demo", demo::REFUSING)));
    e.write_commit_message(work.path().to_path_buf(), None);
    let got = drafts(&rt, &mut rx, work.path(), |_| {});
    assert!(matches!(got.last(), Some(Draft::Done(_))), "{got:?}");
}

/// The message alone, as tagged, also while it streams; a preamble before it is left out
/// (what a light model answered in the live check, before the tags were asked).
#[test]
fn only_what_is_between_the_tags_is_the_message() {
    let live = "Subject: the repo's recent subject is \"docs: start the notes\", so follow that conventional style.\n\nChanges: README gets a description and a todo item.\n\n";
    assert_eq!(
        clean(&format!(
            "{live}<message>\ndocs: add a todo list\n</message>\nDone."
        )),
        "docs: add a todo list"
    );
    assert_eq!(clean("<message>\nfix: a"), "fix: a");
    // Before the tag, the field shows nothing of what the model writes.
    assert_eq!(shown_so_far(live), "");
    assert_eq!(shown_so_far(&format!("{live}<message>\nfix")), "fix");
    assert_eq!(clean("<message>\nfix: a\n</mess"), "fix: a");
    assert_eq!(clean("Thinking <mess"), "Thinking");
}

#[test]
fn a_message_comes_without_its_wrapping() {
    assert_eq!(clean("```\nfix: a\n\nbody\n```"), "fix: a\n\nbody");
    assert_eq!(clean("```text\nfix: a\n```\n"), "fix: a");
    assert_eq!(clean("\"fix: a\""), "fix: a");
    assert_eq!(clean("  fix: say \"hi\"\n"), "fix: say \"hi\"");
}

/// Asked again while it writes: the first one's last word (its stop) carries its own number,
/// lower than the new one's, so the panel can drop it instead of stopping the new message.
#[test]
fn a_message_asked_again_is_told_apart_from_the_one_it_replaces() {
    let _heavy = tempfile::heavy();
    let rt = rt();
    let dir = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    if repo(work.path()).is_none() {
        return;
    }
    let (e, mut rx) = engine(&rt, dir.path());
    e.add_connector(demo::connector());
    let first = e.write_commit_message(work.path().to_path_buf(), None);
    let second = e.write_commit_message(work.path().to_path_buf(), None);
    assert!(second > first);
    let got = rt.block_on(async {
        let mut out = Vec::new();
        let deadline = tokio::time::Instant::now() + BOUND;
        while let Ok(Some(ev)) = tokio::time::timeout_at(deadline, rx.recv()).await {
            if let EngineEvent::Git {
                update: GitUpdate::Message(at, d),
                ..
            } = ev
            {
                let end = at == second && matches!(d, Draft::Done(_) | Draft::Failed(_));
                out.push((at, d));
                if end {
                    break;
                }
            }
        }
        out
    });
    assert!(
        got.iter()
            .filter(|(_, d)| *d == Draft::Stopped)
            .all(|(at, _)| *at == first),
        "only the first one stopped: {got:?}"
    );
    assert!(
        matches!(got.last(), Some((at, Draft::Done(_))) if *at == second),
        "{got:?}"
    );
}

/// The demo, hearing the instructions of each call.
struct Heard {
    systems: Arc<parking_lot::Mutex<Vec<String>>>,
}

impl alpaa_core::Provider for Heard {
    fn caps(&self, model: &str) -> alpaa_core::Caps {
        demo_provider().caps(model)
    }

    fn call(
        &self,
        ask: alpaa_core::Ask,
        events: tokio::sync::mpsc::UnboundedSender<alpaa_core::Event>,
        inbox: UnboundedReceiver<alpaa_core::Input>,
        stop: tokio_util::sync::CancellationToken,
    ) -> alpaa_core::BoxFuture<'static, alpaa_core::End> {
        self.systems.lock().push(ask.system.to_string());
        demo_provider().call(ask, events, inbox, stop)
    }
}

fn demo_provider() -> DemoProvider {
    DemoProvider {
        pace: Duration::from_millis(1),
    }
}

/// A model whose words are shown as written is told to write without the characters the
/// interface bans (AGENTS.md §4): seen on a title, whose call needs no repository (the commit
/// message's instructions take the same rule, `words::plain_writing!`; a repository to write
/// one from costs seconds of git).
#[test]
fn a_model_whose_words_show_as_written_is_told_to_write_plainly() {
    let rt = rt();
    let dir = tempfile::tempdir().unwrap();
    let heard = Arc::new(parking_lot::Mutex::new(Vec::new()));
    let systems = Arc::clone(&heard);
    let (e, _rx) = Engine::start_on(
        rt.handle().clone(),
        Options {
            paths: Paths::in_dir(dir.path()),
            factory: Arc::new(move |_, _| {
                Some(Arc::new(Heard {
                    systems: Arc::clone(&systems),
                }) as Arc<dyn alpaa_core::Provider>)
            }),
            pricer: Arc::new(|_, _| 0),
            features: Default::default(),
        },
    );
    e.add_connector(demo::connector());
    let id = e.create().id;
    e.seed(
        &id,
        vec![
            alpaa_memory::NewMsg::new(alpaa_core::Kind::User, "How do I keep a window fluid?"),
            alpaa_memory::NewMsg::new(alpaa_core::Kind::Agent, "Run the heavy work elsewhere."),
        ],
    );
    // Seeded on the engine's runtime: there in milliseconds (the bound is for a machine under
    // load).
    let seeded = (0..2000).any(|_| {
        let there = e.snapshot(&id).is_some_and(|s| s.count == 2);
        if !there {
            std::thread::sleep(Duration::from_millis(10));
        }
        there
    });
    assert!(seeded, "the exchange never came");
    rt.block_on(e.regenerate_title(&id));
    let rule = crate::words::plain_writing!();
    let heard = heard.lock();
    let told = |start: &str| {
        heard
            .iter()
            .any(|s| s.starts_with(start) && s.contains(rule))
    };
    assert!(told("You name a conversation"), "{heard:?}");
}
