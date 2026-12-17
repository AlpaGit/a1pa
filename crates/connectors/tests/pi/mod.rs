//! Pi through its RPC mode, on the fake Pi (`fake_cli::pi`): its models read with their levels,
//! a turn set up (model, level, our system prompt, its session) and answered, the mode applied
//! to what a1pa's extension asks, a failure of the model's classed by its words, a message Pi
//! refuses given back.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use alpaa_connectors::{AcpConfig, PiAgent, ReadFailure, read_pi};
use alpaa_core::{
    Approval, Ask, Block, BoxFuture, Decision, Event, Kind, Mode, Native, Pick, Say, Stop,
    ToolHost, ToolSpec, Work,
};
use serde_json::Value;

use crate::{SYSTEM, Test, call, entries};

pub const TESTS: &[Test] = &[
    ("pi: the models are read with their levels", || {
        Box::pin(models())
    }),
    (
        "pi: a turn sets its model and level and takes our system prompt in place of Pi's",
        || Box::pin(turn()),
    ),
    (
        "pi: outside full access a1pa answers what the extension asks; a chat refuses",
        || Box::pin(asks()),
    ),
    (
        "pi: a turn goes on with the conversation's session file",
        || Box::pin(session()),
    ),
];

fn pi() -> AcpConfig {
    AcpConfig {
        name: "Pi".into(),
        command: std::env::current_exe()
            .expect("the test binary")
            .to_string_lossy()
            .into_owned(),
        args: Vec::new(),
        env: Vec::new(),
        images: true,
        antigravity: None,
    }
}

fn folder(name: &str) -> PathBuf {
    // Named for this process: the bench removes it at its end (`cli.rs`).
    let dir = tempfile::named(&format!("pi-{name}")).expect("the folder's name");
    std::fs::create_dir_all(&dir).expect("the folder");
    dir
}

struct Host {
    work: Option<Work>,
    answer: Decision,
    native: Option<Native>,
    asked: Mutex<Vec<Approval>>,
    told: Mutex<Vec<Option<String>>>,
}

impl Host {
    fn new(work: Option<Work>, answer: Decision, native: Option<Native>) -> Arc<Host> {
        Arc::new(Host {
            work,
            answer,
            native,
            asked: Mutex::new(Vec::new()),
            told: Mutex::new(Vec::new()),
        })
    }
}

impl ToolHost for Host {
    fn specs(&self) -> Arc<[ToolSpec]> {
        Arc::default()
    }

    fn call(&self, _name: String, _input: Value) -> BoxFuture<'static, Say> {
        Box::pin(async { Say::text("unused: Pi calls our tools through the extension") })
    }

    fn work(&self) -> Option<Work> {
        self.work.clone()
    }

    fn approve(&self, approval: Approval) -> BoxFuture<'static, Decision> {
        self.asked.lock().expect("asked").push(approval);
        let answer = self.answer;
        Box::pin(async move { answer })
    }

    fn native(&self) -> Option<Native> {
        self.native.clone()
    }

    fn session(&self, id: Option<String>) {
        self.told.lock().expect("told").push(id);
    }
}

fn ask(model: &str, effort: Option<&str>, text: &str, host: &Arc<Host>) -> Ask {
    Ask {
        pick: Pick {
            connector: "pi".into(),
            model: model.into(),
            effort: effort.map(str::to_string),
            speed: None,
        },
        system: SYSTEM.into(),
        blocks: vec![Block::new("view ", true), Block::new(text, true)],
        imgs: Vec::new(),
        tools: Some(Arc::clone(host) as Arc<dyn ToolHost>),
        foreground: true,
    }
}

async fn models() {
    let facts = read_pi(&pi()).await.expect("the models");
    let ids: Vec<&str> = facts.models.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, ["anthropic/sonnet", "openrouter/qwen/qwen3"]);
    assert_eq!(facts.models[0].efforts.len(), 5, "a model that reasons");
    assert!(facts.models[1].efforts.is_empty());
    assert_eq!(facts.current.as_deref(), Some("anthropic/sonnet"));
    assert!(facts.images && facts.sessions);
    let none = AcpConfig {
        env: vec![("FAKE_PI_NO_MODELS".into(), "1".into())],
        ..pi()
    };
    assert!(matches!(read_pi(&none).await, Err(ReadFailure::SignIn(_))));
}

async fn turn() {
    let host = Host::new(None, Decision::Allow, None);
    let p = PiAgent::new(pi());
    let (end, events) = call(
        &p,
        ask("openrouter/qwen/qwen3", Some("high"), "hi", &host),
        |_, _| {},
    )
    .await;
    assert!(end.ok, "{}", end.text);
    assert_eq!(end.text, "openrouter/qwen/qwen3 high replace no-session");
    assert!(
        events
            .iter()
            .any(|e| matches!(e, Event::Usage(u) if u.input == 10 && u.cache_read == 2))
    );
    let (end, _) = call(&p, ask("default", None, "fail", &host), |_, _| {}).await;
    assert_eq!(end.stop, Some(Stop::Auth), "{}", end.text);
    // A message handed that Pi refuses: the turn still answers, the message comes back.
    let (end, _) = call(&p, ask("default", None, "hi", &host), |inbox, _| {
        inbox
            .send(Say::text("refuse me").into())
            .expect("the inbox is open");
    })
    .await;
    assert!(end.ok, "{}", end.text);
    let left: Vec<&str> = end.left.iter().map(|s| s.text.as_str()).collect();
    assert_eq!(left, ["refuse me"]);
}

async fn asks() {
    let work = Work::new(vec![folder("asks")], Mode::Supervised);
    let host = Host::new(work, Decision::Allow, None);
    let p = PiAgent::new(pi());
    let (end, events) = call(&p, ask("default", None, "run bash", &host), |_, _| {}).await;
    assert!(end.ok, "{}", end.text);
    assert_eq!(
        host.asked.lock().expect("asked").len(),
        1,
        "the user is asked"
    );
    let logged = entries(&events);
    assert_eq!(logged[0].0, Kind::Tool);
    assert!(logged[0].1.starts_with("execute "), "{}", logged[0].1);
    assert_eq!(logged[1], (Kind::Echo, "a.rs".to_string()));
    // A chat: refused without asking.
    let host = Host::new(None, Decision::Allow, None);
    let (_, events) = call(&p, ask("default", None, "run bash", &host), |_, _| {}).await;
    assert!(host.asked.lock().expect("asked").is_empty());
    assert!(
        entries(&events)
            .iter()
            .any(|(k, t)| *k == Kind::Echo && t == "error: declined")
    );
}

async fn session() {
    let dir = folder("session");
    let kept = dir.join("kept.jsonl").to_string_lossy().into_owned();
    std::fs::write(&kept, "").expect("the session file");
    let native = Native {
        resume: Some(kept.clone()),
        fork: false,
        command: false,
    };
    let host = Host::new(None, Decision::Allow, Some(native));
    let p = PiAgent::new(pi());
    let (end, _) = call(&p, ask("default", None, "go on", &host), |_, _| {}).await;
    assert_eq!(end.text, format!("anthropic/sonnet medium append {kept}"));
    assert_eq!(*host.told.lock().expect("told"), [Some(kept)]);
    // A file Pi never wrote, or that went: a new session next time, Pi not even started.
    let gone = Native {
        resume: Some(dir.join("gone.jsonl").to_string_lossy().into_owned()),
        fork: false,
        command: false,
    };
    let host = Host::new(None, Decision::Allow, Some(gone));
    let (end, _) = call(&p, ask("default", None, "go on", &host), |_, _| {}).await;
    assert!(!end.ok);
    assert_eq!(
        *host.told.lock().expect("told"),
        [None],
        "a new session next time"
    );
    let _ = std::fs::remove_dir_all(dir);
}
