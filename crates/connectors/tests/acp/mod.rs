//! Agents through the Agent Client Protocol, against the fake agent of `fake_cli::acp` (this
//! binary, run as `<exe> acp`): a turn with a tool call and its permission in each kind of
//! conversation, the model and the system prompt, a sign-in asked, a stop, a message handed
//! during a prompt, the conversation's own session loaded, and the models
//! read without a prompt.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use alpaa_connectors::{AcpAgent, AcpConfig, ReadFailure, read_agent};
use alpaa_core::{
    Approval, Ask, Block, BoxFuture, Decision, End, Event, Kind, Mode, Native, Pick, Provider, Say,
    Stop, ToolHost, ToolSpec, Usage, Work,
};
use serde_json::Value;

use crate::{SYSTEM, Test, call, entries};

mod agy;
mod lifecycle;
pub mod logged;

pub const TESTS: &[Test] = &[
    (
        "agy: a Google account's turn runs a1pa's agent, counts its usage, forgets its session",
        || Box::pin(agy::turn()),
    ),
    (
        "agy: a turn reaches the user's MCP servers, one added since too",
        || Box::pin(agy::shared()),
    ),
    (
        "agy: successive turns resume the native conversation",
        || Box::pin(agy::kept()),
    ),
    ("agy: a title runs a1pa's agent without tools", || {
        Box::pin(agy::background_call())
    }),
    (
        "agy: its quota, said in its reply, is a plan's limit, never shown as a reply",
        || Box::pin(agy::quota()),
    ),
    (
        "agy: the preset's limit reply is a plan's limit with its reset, never a reply",
        || Box::pin(agy::limit()),
    ),
    (
        "agy: a message sent now goes into the turn between two steps, its reply kept",
        || Box::pin(agy::sent_now()),
    ),
    (
        "agy: its /usage tells each group's five hours and week",
        || Box::pin(agy::usage()),
    ),
    ("agy: a read tells the plan and the models' efforts", || {
        Box::pin(agy::read())
    }),
    (
        "acp: reads and turns close a negotiated active session",
        || Box::pin(lifecycle::closed()),
    ),
    (
        "acp: stopping a closing call returns messages it never prompted",
        || Box::pin(lifecycle::stopped_while_closing()),
    ),
    (
        "acp: a supervised turn asks the user, logs each step in its order",
        || Box::pin(supervised()),
    ),
    (
        "acp: a message answers a request, the prompt cancelled and the message going on",
        || Box::pin(answered_by_message()),
    ),
    (
        "acp: full access answers by itself; a chat refuses without asking",
        || Box::pin(unasked()),
    ),
    (
        "acp: the pick's model is set and our system prompt opens the prompt",
        || Box::pin(model_and_system()),
    ),
    ("acp: a sign-in the agent asks for is Auth", || {
        Box::pin(sign_in())
    }),
    ("acp: a stop cancels and ends the agent at once", || {
        Box::pin(stopped())
    }),
    (
        "acp: a message handed during a prompt goes on in the next one",
        || Box::pin(handed()),
    ),
    (
        "acp: a turn loads the conversation's session, its history not logged again",
        || Box::pin(loaded()),
    ),
    ("acp: the models are read without a prompt", || {
        Box::pin(models())
    }),
    (
        "acp: a current agent takes our system prompt in its place, its model as an option",
        || Box::pin(modern()),
    ),
    (
        "acp: what an agent writes beside the protocol never goes above trace",
        || Box::pin(beside_the_protocol()),
    ),
    (
        "acp: the profiles are read, and the one chosen is set before the model",
        || Box::pin(profiles()),
    ),
    (
        "acp: a sign-in by the protocol takes the first way offered and opens its address",
        || Box::pin(signs_in()),
    ),
];

async fn signs_in() {
    let opened = Mutex::new(Vec::new());
    // The page open: the fake agent's user signs in there, and only then is it answered.
    let page = folder("signs-in").join("opened");
    let open = |url: &str| {
        opened.lock().expect("opened").push(url.to_string());
        std::fs::write(&page, url).expect("the page open");
    };
    let with = AcpConfig {
        env: vec![("FAKE_ACP_AUTH".into(), page.display().to_string())],
        ..agent()
    };
    let stop = tokio_util::sync::CancellationToken::new();
    assert_eq!(
        alpaa_connectors::sign_in_agent(&with, open, stop).await,
        Ok(())
    );
    assert_eq!(
        *opened.lock().expect("opened"),
        ["https://sign.in/oauth-personal"]
    );
}

fn agent() -> AcpConfig {
    AcpConfig {
        name: "Fake agent".into(),
        command: std::env::current_exe()
            .expect("the test binary")
            .to_string_lossy()
            .into_owned(),
        args: vec!["acp".into()],
        env: Vec::new(),
        images: true,
        antigravity: None,
    }
}

/// A folder of its own for a test (the agent works in it).
fn folder(name: &str) -> PathBuf {
    // Named for this process: the bench removes it at its end (`cli.rs`).
    let dir = tempfile::named(&format!("acp-{name}")).expect("the folder's name");
    std::fs::create_dir_all(&dir).expect("the folder");
    dir
}

struct Host {
    work: Option<Work>,
    answer: Decision,
    native: Option<Native>,
    profile: Option<String>,
    asked: Mutex<Vec<Approval>>,
    told: Mutex<Vec<Option<String>>>,
}

impl Host {
    fn new(work: Option<Work>, answer: Decision, native: Option<Native>) -> Arc<Host> {
        Arc::new(Host {
            work,
            answer,
            native,
            profile: None,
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
        Box::pin(async { Say::text("unused: the agent calls our tools through MCP") })
    }

    fn mcp_url(&self) -> Option<String> {
        Some("http://127.0.0.1:1/mcp".into())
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

    fn profile(&self) -> Option<String> {
        self.profile.clone()
    }
}

fn ask(model: &str, text: &str, host: &Arc<Host>) -> Ask {
    Ask {
        pick: Pick {
            connector: "agent".into(),
            model: model.into(),
            effort: None,
            speed: None,
        },
        system: SYSTEM.into(),
        blocks: vec![Block::new("view", true), Block::new(text, true)],
        imgs: Vec::new(),
        tools: Some(Arc::clone(host) as Arc<dyn ToolHost>),
        foreground: true,
    }
}

async fn run(host: &Arc<Host>, model: &str, text: &str) -> (End, Vec<Event>) {
    let p = AcpAgent::new(agent());
    call(&p, ask(model, text, host), |_, _| {}).await
}

async fn supervised() {
    let work = Work::new(vec![folder("supervised")], Mode::Supervised);
    let host = Host::new(work, Decision::Allow, None);
    let (end, events) = run(&host, "default", "run tools").await;
    assert!(end.ok, "{}", end.text);
    assert_eq!(end.text, "Done.");
    assert_eq!(
        entries(&events),
        [
            (Kind::Agent, "Let me look.".to_string()),
            (
                Kind::Tool,
                r#"execute {"title":"List files","command":"ls"}"#.to_string()
            ),
            (Kind::Echo, "a.rs".to_string()),
            (Kind::Agent, "Done.".to_string()),
        ]
    );
    let asked = host.asked.lock().expect("asked").clone();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].what, "ls", "the kind came from the call's update");
    assert!(events.contains(&Event::Usage(Usage {
        input: 10,
        cache_read: 40,
        cache_write: 0,
        output: 3,
        web_searches: 0,
        cache_write_long: 0,
    })));
    // Denied: the journal says the user declined it.
    let host = Host::new(
        Work::new(vec![folder("denied")], Mode::Supervised),
        Decision::Deny,
        None,
    );
    let (_, events) = run(&host, "default", "run tools").await;
    assert!(entries(&events).contains(&(
        Kind::Echo,
        "error: User declined tool execution.".to_string()
    )));
}

/// A message sent while a request waits answers it: declined, the prompt cancelled at once, and
/// the message goes on in the same session, in the same call.
async fn answered_by_message() {
    let host = Host::new(
        Work::new(vec![folder("answered")], Mode::Supervised),
        Decision::Answered,
        None,
    );
    let p = AcpAgent::new(agent());
    let (end, events) = call(
        &p,
        ask("default", "run tools by message", &host),
        |inbox, _| {
            inbox
                .send(alpaa_core::Say::text("keep the logs").into())
                .expect("the inbox is open");
        },
    )
    .await;
    assert!(end.ok, "{}", end.text);
    assert!(end.text.ends_with("keep the logs"), "{}", end.text);
    assert!(end.left.is_empty(), "the call took it");
    assert!(entries(&events).contains(&(Kind::Echo, format!("error: {}", alpaa_core::ANSWERED))));
}

async fn unasked() {
    let host = Host::new(
        Work::new(vec![folder("full")], Mode::Full),
        Decision::Deny,
        None,
    );
    let (end, events) = run(&host, "default", "run tools").await;
    assert!(end.ok);
    assert!(host.asked.lock().expect("asked").is_empty());
    assert!(entries(&events).contains(&(Kind::Echo, "a.rs".to_string())));
    let chat = Host::new(None, Decision::Allow, None);
    let (end, events) = run(&chat, "default", "run tools").await;
    assert!(end.ok);
    assert!(chat.asked.lock().expect("asked").is_empty());
    assert!(
        entries(&events).contains(&(Kind::Echo, "error: declined".to_string())),
        "a chat's refusal is never put on the user"
    );
}

async fn model_and_system() {
    let host = Host::new(None, Decision::Allow, None);
    let (end, _) = run(&host, "m2", "hello").await;
    assert_eq!(end.text, "prompt 1, m2, system first: hello");
    let (end, _) = run(&host, "default", "/goal ship").await;
    assert!(
        end.text.starts_with("prompt 1, m1, system first: ") && end.text.ends_with("/goal ship"),
        "{}",
        end.text
    );
    assert!(
        !end.text.contains(": /goal"),
        "a leading slash never reaches the agent"
    );
}

/// What an agent writes beside the protocol (its own logs, its error output) may quote the
/// conversation: none of it goes above `trace`, so the diagnostic, which copies what is logged
/// from `debug` up, never carries it (failed on the code the review found).
async fn beside_the_protocol() {
    let host = Host::new(None, Decision::Allow, None);
    let (end, _) = run(&host, "default", "a private plan, chatty").await;
    assert!(!end.ok);
    let kept = logged::at_least(tracing::Level::DEBUG);
    assert!(
        !kept.iter().any(|l| l.contains("private plan")),
        "{kept:#?}"
    );
    // Said, at `trace`: what the test looks for did come.
    let said = logged::at_least(tracing::Level::TRACE);
    assert!(said.iter().any(|l| l.contains("note: the user wrote")));
    assert!(said.iter().any(|l| l.contains("trace: the user wrote")));
}

async fn sign_in() {
    let host = Host::new(
        Work::new(vec![folder("needs-login")], Mode::Full),
        Decision::Allow,
        None,
    );
    let (end, _) = run(&host, "default", "hello").await;
    assert_eq!(end.stop, Some(Stop::Auth), "{}", end.text);
    assert_eq!(end.text, "Authentication required");
}

async fn stopped() {
    let host = Host::new(None, Decision::Allow, None);
    let p = AcpAgent::new(agent());
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let (_inbox, in_rx) = tokio::sync::mpsc::unbounded_channel();
    let stop = tokio_util::sync::CancellationToken::new();
    // Stopped once the reply has begun to show, however long the agent took to start.
    let stopping = stop.clone();
    let stopped = crate::Stopped::default();
    let marking = stopped.clone();
    let watched = tokio::spawn(async move {
        let mut seen = Vec::new();
        while let Some(e) = rx.recv().await {
            if matches!(e, Event::Text(_)) {
                marking.now(&stopping);
            }
            seen.push(e);
        }
        seen
    });
    let end = tokio::time::timeout(
        std::time::Duration::from_secs(30),
        p.call(ask("default", "be slow", &host), tx, in_rx, stop),
    )
    .await
    .expect("the call ends");
    let events = watched.await.expect("the events");
    assert_eq!(end.stop, Some(Stop::Lost));
    assert_eq!(stopped.at_once(), Ok(()));
    assert_eq!(
        entries(&events),
        [(
            Kind::Agent,
            "Thinking it over\n[cut off: stopped]".to_string()
        )],
        "what was shown is kept, marked"
    );
}

async fn handed() {
    let host = Host::new(None, Decision::Allow, None);
    let p = AcpAgent::new(agent());
    // Handed as the call starts, while its first prompt has not ended (the agent holds it a
    // moment): never a race with how fast the machine runs the agent.
    let (end, events) = call(&p, ask("default", "say twice", &host), |inbox, _| {
        let _ = inbox.send(Say::text("and this").into());
    })
    .await;
    assert!(end.ok, "{}", end.text);
    assert!(end.left.is_empty());
    assert_eq!(end.text, "prompt 2, m1, no system: and this");
    assert_eq!(entries(&events).len(), 2, "each prompt's reply logged");
}

async fn loaded() {
    let native = Native {
        resume: Some("s9".into()),
        fork: false,
        command: false,
    };
    let host = Host::new(None, Decision::Allow, Some(native));
    let (end, events) = run(&host, "default", "go on").await;
    assert!(end.ok, "{}", end.text);
    assert_eq!(end.text, "prompt 1, m1, no system: go on");
    assert_eq!(*host.told.lock().expect("told"), [Some("s9".to_string())]);
    assert!(
        !entries(&events)
            .iter()
            .any(|(_, t)| t.contains("old reply")),
        "the history it replays is in the journal already"
    );
    let fresh = Host::new(
        None,
        Decision::Allow,
        Some(Native {
            resume: None,
            fork: false,
            command: false,
        }),
    );
    let (end, _) = run(&fresh, "default", "start").await;
    assert_eq!(end.text, "prompt 1, m1, system first: start");
    assert_eq!(*fresh.told.lock().expect("told"), [Some("s1".to_string())]);
    // An agent that forks no session tells the fork's as gone: the engine starts a new one.
    let fork = Host::new(
        None,
        Decision::Allow,
        Some(Native {
            resume: Some("s9".into()),
            fork: true,
            command: false,
        }),
    );
    let (end, _) = run(&fork, "default", "elsewhere").await;
    assert!(!end.ok);
    assert_eq!(*fork.told.lock().expect("told"), [None]);
}

fn modern_agent() -> AcpConfig {
    AcpConfig {
        args: vec!["acp".into(), "modern".into()],
        ..agent()
    }
}

async fn modern() {
    let host = Host::new(None, Decision::Allow, None);
    let p = AcpAgent::new(modern_agent());
    let (end, _) = call(&p, ask("m2", "hello", &host), |_, _| {}).await;
    assert_eq!(end.text, "prompt 1, m2, system replaced: hello");
    // The session goes on, its history not replayed.
    let native = Native {
        resume: Some("s9".into()),
        fork: false,
        command: false,
    };
    let host = Host::new(None, Decision::Allow, Some(native));
    let (end, _) = call(&p, ask("default", "go on", &host), |_, _| {}).await;
    assert_eq!(end.text, "prompt 1, m1, no system: go on");
    assert_eq!(*host.told.lock().expect("told"), [Some("s9".to_string())]);
    // A fork goes on in a new session from its history, the session it copies left as it is.
    let native = Native {
        resume: Some("s9".into()),
        fork: true,
        command: false,
    };
    let host = Host::new(None, Decision::Allow, Some(native));
    let (end, _) = call(&p, ask("default", "elsewhere", &host), |_, _| {}).await;
    assert_eq!(end.text, "prompt 1, m1, no system: elsewhere");
    assert_eq!(
        *host.told.lock().expect("told"),
        [Some("s9-fork".to_string())]
    );
    let facts = read_agent(&modern_agent()).await.expect("the models");
    let ids: Vec<&str> = facts.models.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, ["m1", "m2"], "grouped options read flat");
    // The efforts come with the model that takes them, and a call sets the one picked.
    assert!(facts.models[0].efforts.is_empty());
    assert_eq!(facts.models[1].efforts, ["low", "medium", "high"]);
    let host = Host::new(None, Decision::Allow, None);
    let mut asked = ask("m2", "think", &host);
    asked.pick.effort = Some("high".into());
    let (end, _) = call(&p, asked, |_, _| {}).await;
    assert_eq!(end.text, "prompt 1, m2 high, system replaced: think");
}

async fn models() {
    let facts = read_agent(&agent()).await.expect("the models");
    let ids: Vec<&str> = facts.models.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, ["m1", "m2"]);
    assert_eq!(facts.models[1].name, "Model Two");
    assert_eq!(facts.current.as_deref(), Some("m1"));
    assert!(facts.images && facts.sessions);
    let missing = AcpConfig {
        command: "a1pa-no-such-agent".into(),
        ..agent()
    };
    assert_eq!(read_agent(&missing).await, Err(ReadFailure::Missing));
    // A turn on it ends on the program missing, named for the front ends to say.
    let host = Host::new(None, Decision::Allow, None);
    let (end, _) = call(
        &AcpAgent::new(missing.clone()),
        ask("default", "hi", &host),
        |_, _| {},
    )
    .await;
    assert_eq!(
        (end.stop, end.text.as_str()),
        (Some(Stop::Missing), "a1pa-no-such-agent")
    );
    // Signed out: its words, told apart so the card offers to sign in.
    let out = AcpConfig {
        env: vec![("FAKE_ACP_LOGIN".into(), "1".into())],
        ..agent()
    };
    assert_eq!(
        read_agent(&out).await,
        Err(ReadFailure::SignIn("Authentication required".into()))
    );
    // Another version of the protocol: said, and no session asked for.
    let other = AcpConfig {
        env: vec![("FAKE_ACP_VERSION".into(), "2".into())],
        ..agent()
    };
    assert_eq!(read_agent(&other).await, Err(ReadFailure::Version(2)));
}

/// The profiles come with their names and what the agent says of them; a call sets the one the
/// conversation chose before the model (it may bring its own), then the pick's model; one the
/// session does not list is never asked for; the older `modes` take `session/set_mode`.
async fn profiles() {
    let facts = read_agent(&modern_agent()).await.expect("the profiles");
    let ids: Vec<&str> = facts.profiles.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, ["default", "spec", "broken"]);
    assert_eq!(
        facts.profiles[1].about.as_deref(),
        Some("Plans before it builds.")
    );
    assert_eq!(facts.profile.as_deref(), Some("default"));
    let p = AcpAgent::new(modern_agent());
    let with = |profile: &str| {
        let mut host = Host::new(None, Decision::Allow, None);
        Arc::get_mut(&mut host).expect("one handle").profile = Some(profile.into());
        host
    };
    // Spec brings m2; the agent's own model then stays.
    let host = with("spec");
    let (end, _) = call(&p, ask("default", "hello", &host), |_, _| {}).await;
    assert_eq!(end.text, "prompt 1, m2 as spec, system replaced: hello");
    // The pick's model is set after it.
    let (end, _) = call(&p, ask("m1", "hello", &host), |_, _| {}).await;
    assert_eq!(end.text, "prompt 1, m1 as spec, system replaced: hello");
    let host = with("gone");
    let (end, _) = call(&p, ask("default", "hello", &host), |_, _| {}).await;
    assert_eq!(end.text, "prompt 1, m1, system replaced: hello");
    // One the agent refuses: the session's own goes on, the turn runs.
    let host = with("broken");
    let (end, _) = call(&p, ask("m2", "hello", &host), |_, _| {}).await;
    assert_eq!(end.text, "prompt 1, m2, system replaced: hello");
    // The older modes.
    let legacy = read_agent(&agent()).await.expect("the modes");
    assert_eq!(legacy.profiles[1].name, "YOLO");
    // The older way switches to a model of its own and says nothing of it: the pick's model is
    // set after it all the same.
    let host = with("yolo");
    let (end, _) = run(&host, "m1", "hello").await;
    assert_eq!(end.text, "prompt 1, m1 as yolo, system first: hello");
}
