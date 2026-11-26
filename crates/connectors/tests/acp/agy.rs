//! A Google account, through the fake of agy 1.5.13 (`fake_cli::agy`): a turn runs a1pa's agent
//! in a1pa's Gemini folder with our system prompt and our MCP server, counts agy's usage, and
//! forgets its session; a compaction runs the agent without tools; agy's quota, said in its
//! reply, is a plan's limit; a read tells the plan and the models.

use alpaa_connectors::{AcpAgent, AcpConfig, antigravity, read_agent};
use alpaa_core::Provider;
use alpaa_core::{
    Ask, Block, BoxFuture, Decision, Event, Kind, Pick, Say, Stop, Thread, ToolHost, ToolSpec,
    Usage,
};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::{Host, ask, folder};
use crate::{call, entries};

/// A Google account on the fake agy, its Gemini folder `dir`.
fn google(dir: &Path, env: Vec<(String, String)>) -> AcpConfig {
    sharing(dir, None, env)
}

/// The same, sharing the setup of the user's Gemini folder `user`.
fn sharing(dir: &Path, user: Option<&Path>, env: Vec<(String, String)>) -> AcpConfig {
    AcpConfig {
        name: "Google".into(),
        command: std::env::current_exe()
            .expect("the test binary")
            .to_string_lossy()
            .into_owned(),
        args: Vec::new(),
        env,
        images: true,
        antigravity: Some(antigravity::Antigravity {
            dir: dir.to_path_buf(),
            user: user.map(Path::to_path_buf),
        }),
    }
}

fn started_with(dir: &Path) -> String {
    std::fs::read_to_string(dir.join("started-with")).expect("agy started")
}

fn token_storage(dir: &Path, file: &str) -> String {
    std::fs::read_to_string(dir.join(file)).expect("token storage env recorded")
}

fn session_kept(dir: &Path) -> bool {
    let id = "d05d5b63-4b50-4ac3-811b-4b027b8af0c0";
    let app = dir.join("antigravity-cli");
    app.join("conversations").join(format!("{id}.db")).exists()
        || app.join("brain").join(id).exists()
}

fn gemini_dir(name: &str) -> PathBuf {
    let dir = folder(name).join("gemini");
    std::fs::create_dir_all(&dir).expect("the folder");
    dir
}

pub async fn turn() {
    let dir = gemini_dir("agy-turn");
    let host = Host::new(None, Decision::Allow, None);
    let p = AcpAgent::new(google(&dir, Vec::new()));
    let (end, events) = call(&p, ask("gemini-3.8-flash", "hello", &host), |_, _| {}).await;
    assert!(end.ok, "{}", end.text);
    assert_eq!(end.text, "OK");
    assert!(
        started_with(&dir).ends_with("--agent a1pa"),
        "a1pa's agent: {}",
        started_with(&dir)
    );
    assert!(dir.join("config").join("agents").join("a1pa.md").is_file());
    // agy's split: what it read from the cache apart from the rest.
    assert!(events.contains(&Event::Usage(Usage {
        input: 3218,
        cache_read: 4440,
        cache_write: 0,
        output: 6,
        web_searches: 0,
        cache_write_long: 0,
    })));
    assert_eq!(
        token_storage(&dir, "token-storage"),
        "1",
        "file-based token storage enabled by default"
    );
    assert!(
        !session_kept(&dir),
        "the session is a1pa's journal's, never agy's"
    );
    // An explicit user env override wins over a1pa's default.
    let overridden = vec![(
        antigravity::FILE_TOKEN_STORAGE_ENV.to_string(),
        "0".to_string(),
    )];
    let p_over = AcpAgent::new(google(&dir, overridden));
    let (end, _) = call(&p_over, ask("gemini-3.8-flash", "hello", &host), |_, _| {}).await;
    assert!(end.ok, "{}", end.text);
    assert_eq!(token_storage(&dir, "token-storage"), "0");
}

pub async fn shared() {
    let dir = gemini_dir("agy-shared");
    let user = folder("agy-shared").join("user");
    std::fs::create_dir_all(user.join("config")).expect("the user's folder");
    let servers = |names: &[&str]| {
        let all: serde_json::Map<String, serde_json::Value> = names
            .iter()
            .map(|n| (n.to_string(), serde_json::json!({"command": "docs"})))
            .collect();
        let config = serde_json::json!({ "mcpServers": all }).to_string();
        std::fs::write(user.join("config").join("mcp_config.json"), config).expect("written");
    };
    // A name no frontmatter could hold as it is stays out.
    servers(&["docs", "two words"]);
    let host = Host::new(None, Decision::Allow, None);
    let p = AcpAgent::new(sharing(&dir, Some(&user), Vec::new()));
    let (end, _) = call(&p, ask("gemini-3.8-flash", "hello", &host), |_, _| {}).await;
    assert_eq!(
        end.text, "OK, with docs",
        "the user's MCP server reaches a turn"
    );
    // One the user adds is there at the next call.
    servers(&["docs", "search"]);
    let (end, _) = call(&p, ask("gemini-3.8-flash", "hello", &host), |_, _| {}).await;
    assert_eq!(end.text, "OK, with docs, search");
}

/// A conversation's turn host: its thread, as the engine tells it.
struct Turn(Thread);

impl ToolHost for Turn {
    fn specs(&self) -> Arc<[ToolSpec]> {
        Arc::default()
    }

    fn call(&self, _name: String, _input: serde_json::Value) -> BoxFuture<'static, Say> {
        Box::pin(async { Say::text("unused: the agent calls our tools through MCP") })
    }

    fn mcp_url(&self) -> Option<String> {
        Some("http://127.0.0.1:1/mcp".into())
    }

    fn approve(&self, _approval: alpaa_core::Approval) -> BoxFuture<'static, Decision> {
        Box::pin(async { Decision::Allow })
    }

    fn thread(&self) -> Option<Thread> {
        Some(self.0.clone())
    }
}

/// A turn of conversation `c` on `model`: the view's lines, the turn's state, its message.
fn asked(c: &str, model: &str, lines: &[&str], message: &str, room: u64) -> Ask {
    let view: String = lines.iter().map(|l| format!("{l}\n")).collect();
    Ask {
        pick: Pick {
            connector: "google".into(),
            model: model.into(),
            effort: Some("low".into()),
            speed: None,
        },
        system: crate::SYSTEM.into(),
        blocks: vec![
            Block::new("<chat>\n", false),
            Block::new(format!("{view}</chat>\n"), true),
            Block::new("state", false),
            Block::new(message, true),
        ],
        imgs: Vec::new(),
        tools: Some(Arc::new(Turn(Thread {
            id: c.into(),
            continues: true,
            room,
        }))),
        foreground: true,
    }
}

fn last_prompt(dir: &Path) -> String {
    std::fs::read_to_string(dir.join("last-prompt")).expect("a prompt")
}

pub async fn kept() {
    let dir = gemini_dir("agy-kept");
    let count = vec![("FAKE_AGY_COUNT".to_string(), "1".to_string())];
    let p = AcpAgent::new(google(&dir, count));
    let say = |ask: Ask| {
        let p = &p;
        async move { call(p, ask, |_, _| {}).await.0.text }
    };
    let room = 128_000;
    assert_eq!(
        say(asked("c", "flash", &["0+1|a"], "one", room)).await,
        "OK 1"
    );
    assert!(
        last_prompt(&dir).contains("0+1|a"),
        "a new session gets the view"
    );
    // The view grew at its end: the session goes on with only what the model has not seen.
    let grown = ["0+1|a", "1+1|b"];
    assert_eq!(say(asked("c", "flash", &grown, "two", room)).await, "OK 2");
    assert_eq!(last_prompt(&dir), "state\ntwo");
    // Another conversation has its own.
    assert_eq!(
        say(asked("d", "flash", &["0+1|x"], "one", room)).await,
        "OK 1"
    );
    // A batch merged the view: a new session, the old one forgotten.
    assert_eq!(
        say(asked("c", "flash", &["0+2|ab"], "three", room)).await,
        "OK 1"
    );
    assert!(
        !session_kept(&dir),
        "the folder's first session, no longer going on, is forgotten"
    );
    // Another model: a new session too.
    let merged = ["0+2|ab", "2+1|c"];
    assert_eq!(say(asked("c", "pro", &merged, "four", room)).await, "OK 1");
    assert_eq!(say(asked("c", "pro", &merged, "five", room)).await, "OK 2");
    // A turn on another pick came between: the session no longer holds the view's new lines.
    let mut between = asked("c", "pro", &merged, "six", room);
    between.tools = Some(Arc::new(Turn(Thread {
        id: "c".into(),
        continues: false,
        room,
    })));
    assert_eq!(say(between).await, "OK 1");
}

pub async fn stopped_before_its_prompt() {
    let dir = gemini_dir("agy-stopped-early");
    let hold = vec![("FAKE_AGY_HOLD".to_string(), "1".to_string())];
    let p = AcpAgent::new(google(&dir, hold));
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    let (_inbox, in_rx) = tokio::sync::mpsc::unbounded_channel();
    let stop = tokio_util::sync::CancellationToken::new();
    let stopping = stop.clone();
    let holding = dir.join("holding");
    // Stopped while the new session's model is being set: no prompt went.
    tokio::spawn(async move {
        while !holding.exists() {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        stopping.cancel();
    });
    let end = p
        .call(
            asked("c", "flash", &["0+1|a"], "one", 128_000),
            tx,
            in_rx,
            stop,
        )
        .await;
    assert_eq!(end.stop, Some(Stop::Lost));
    // The next turn gets the whole view, in a new session.
    let p = AcpAgent::new(google(&dir, Vec::new()));
    let grown = ["0+1|a", "1+1|b"];
    let (end, _) = call(&p, asked("c", "flash", &grown, "two", 128_000), |_, _| {}).await;
    assert!(end.ok, "{}", end.text);
    assert!(last_prompt(&dir).contains("0+1|a"), "{}", last_prompt(&dir));
}

pub async fn bounded() {
    let dir = gemini_dir("agy-bounded");
    let count = vec![("FAKE_AGY_COUNT".to_string(), "1".to_string())];
    let p = AcpAgent::new(google(&dir, count));
    let say = |ask: Ask| {
        let p = &p;
        async move { call(p, ask, |_, _| {}).await.0.text }
    };
    // Less room than the first turn's view, state, message and reply hold (33 bytes).
    let room = 30;
    assert_eq!(
        say(asked("c", "flash", &["0+1|a"], "one", room)).await,
        "OK 1"
    );
    assert_eq!(
        say(asked("c", "flash", &["0+1|a", "1+1|b"], "two", room)).await,
        "OK 1",
        "past the view's ceiling, a new session"
    );
}

pub async fn compaction() {
    let dir = gemini_dir("agy-compaction");
    let host = Host::new(None, Decision::Allow, None);
    let mut asked: Ask = ask("gemini-3.8-flash", "Compaction: one line.", &host);
    asked.tools = None;
    asked.foreground = false;
    let p = AcpAgent::new(google(&dir, Vec::new()));
    let (end, _) = call(&p, asked, |_, _| {}).await;
    assert!(end.ok, "{}", end.text);
    assert!(
        started_with(&dir).ends_with("--agent a1pa-bare"),
        "no tools at all: {}",
        started_with(&dir)
    );
}

/// Whether the call showed or logged words of `said` as the model's.
fn shown_as_reply(events: &[Event], said: &str) -> bool {
    events.iter().any(|e| match e {
        Event::Text(t) => !t.trim().is_empty(),
        Event::Entry { text, .. } => text.contains(said),
        _ => false,
    })
}

pub async fn quota() {
    let dir = gemini_dir("agy-quota");
    let host = Host::new(None, Decision::Allow, None);
    let env = vec![("FAKE_AGY_QUOTA".to_string(), "1".to_string())];
    let p = AcpAgent::new(google(&dir, env));
    let (end, events) = call(&p, ask("gemini-4-neon", "hello", &host), |_, _| {}).await;
    assert!(!end.ok);
    assert_eq!(end.stop, Some(Stop::Limit), "{}", end.text);
    assert_eq!(end.text, "You have exhausted your quota on this model.");
    assert!(!shown_as_reply(&events, "exhausted"), "{events:?}");
}

/// The agent preset's ACP server (an agent that announces Antigravity's extension, not a Google
/// account) says its plan's limit as the whole reply of a turn it ends well: a plan's limit,
/// with when it lifts, never the model's reply.
pub async fn limit() {
    let dir = gemini_dir("agy-limit");
    let host = Host::new(None, Decision::Allow, None);
    let mut preset = google(&dir, vec![("FAKE_AGY_LIMIT".to_string(), "1".to_string())]);
    preset.antigravity = None;
    preset.args = vec![
        "acp".into(),
        "--gemini-dir".into(),
        dir.to_string_lossy().into_owned(),
    ];
    let p = AcpAgent::new(preset);
    let (end, events) = call(&p, ask("gemini-4-neon", "hello", &host), |_, _| {}).await;
    assert_eq!(end.stop, Some(Stop::Limit), "{}", end.text);
    assert!(
        end.text
            .ends_with("Your limit will reset in 5 days, 6 hours.")
    );
    assert!(
        events.contains(&Event::Window {
            name: "limit".into(),
            used: 1.0,
            resets_in: Some(5 * 86_400 + 6 * 3_600),
        }),
        "{events:?}"
    );
    assert!(!shown_as_reply(&events, "Usage Limit"), "{events:?}");
}

/// A message sent now while agy's turn runs a tool: the prompt cancelled once the tool ended
/// (`call::tests` checks never before), and the message goes on in the same call; what agy wrote
/// before it stays.
pub async fn sent_now() {
    let dir = gemini_dir("agy-now");
    let host = Host::new(None, Decision::Allow, None);
    let steer = vec![("FAKE_AGY_STEER".to_string(), "1".to_string())];
    let p = AcpAgent::new(google(&dir, steer));
    let (prompting, sent) = (dir.join("prompting"), dir.join("sent"));
    let (end, events) = call(&p, ask("gemini-4-neon", "hello", &host), move |inbox, _| {
        tokio::spawn(async move {
            while !prompting.exists() {
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
            let _ = inbox.send(Say::text("publish it").into());
            let _ = std::fs::write(sent, "");
        });
    })
    .await;
    assert!(end.ok, "{}", end.text);
    assert!(end.left.is_empty(), "the message went in the turn");
    assert!(
        last_prompt(&dir).contains("publish it"),
        "{}",
        last_prompt(&dir)
    );
    let replies: Vec<String> = entries(&events)
        .into_iter()
        .filter(|(k, _)| *k == Kind::Agent)
        .map(|(_, t)| t)
        .collect();
    assert_eq!(replies, ["Looking.", "Found it.", "OK"]);
}

/// agy's own `/usage`, in print mode in the account's Gemini folder (`--gemini_dir`): each
/// group's five hours and week, file token storage (and user override), and fast failure when
/// unsigned in.
pub async fn usage() {
    let dir = gemini_dir("agy-usage");
    let read = antigravity::read_quota(&google(&dir, Vec::new()), std::time::Duration::ZERO)
        .await
        .expect("a Google account")
        .expect("its windows");
    assert_eq!(token_storage(&dir, "usage-storage"), "1");
    assert_eq!(token_storage(&dir, "usage-headless"), "1");
    // A second Google account folder reads independently with its own `--gemini_dir` and gate.
    let second_dir = gemini_dir("agy-usage-second");
    let second_read = antigravity::read_quota(
        &google(&second_dir, Vec::new()),
        std::time::Duration::from_secs(60),
    )
    .await
    .expect("a second Google account")
    .expect("its windows");
    assert_eq!(second_read.windows.len(), 4);
    assert_eq!(token_storage(&second_dir, "usage-storage"), "1");
    assert_eq!(token_storage(&second_dir, "usage-headless"), "1");
    let told: Vec<(String, u32, bool)> = read
        .windows
        .into_iter()
        .map(|w| match w {
            Event::Window {
                name,
                used,
                resets_in,
            } => (name, (used * 100.0).round() as u32, resets_in.is_some()),
            other => panic!("{other:?}"),
        })
        .collect();
    let names: Vec<&str> = told.iter().map(|(n, _, _)| n.as_str()).collect();
    assert_eq!(
        names,
        [
            "seven_day_gemini",
            "five_hour_gemini",
            "seven_day_3p",
            "five_hour_3p"
        ]
    );
    assert_eq!((told[0].1, told[1].1), (1, 3));
    // Not begun (agy says 1970): no reset known.
    assert!(!told[2].2 && !told[3].2);
    // An explicit user override wins over a1pa's default.
    let over_dir = gemini_dir("agy-usage-override");
    let overridden = vec![(
        antigravity::FILE_TOKEN_STORAGE_ENV.to_string(),
        "0".to_string(),
    )];
    let _ = antigravity::read_quota(&google(&over_dir, overridden), std::time::Duration::ZERO)
        .await
        .expect("a Google account")
        .expect("its windows");
    assert_eq!(token_storage(&over_dir, "usage-storage"), "0");
    // Signed in with a Gemini API key: no quota to show, and no failed read.
    let key = vec![("FAKE_AGY_KEY".to_string(), "1".to_string())];
    let read = antigravity::read_quota(
        &google(&gemini_dir("agy-usage-key"), key),
        std::time::Duration::ZERO,
    )
    .await
    .expect("a Google account");
    assert_eq!(read.map(|r| r.windows.len()), Ok(0));
    // Unsigned-in account: agy prints `Authentication required` to stderr and would wait 60 s on
    // stdin; `read_quota` fails fast without leaking the OAuth URL.
    let auth_dir = gemini_dir("agy-usage-auth");
    let auth_env = vec![("FAKE_AGY_AUTH_REQUIRED".to_string(), "1".to_string())];
    let started = std::time::Instant::now();
    let err = antigravity::read_quota(&google(&auth_dir, auth_env), std::time::Duration::ZERO)
        .await
        .expect("a Google account")
        .expect_err("unsigned in must fail");
    assert!(
        started.elapsed() < std::time::Duration::from_secs(5),
        "failed in {:?}, not waiting 30 s",
        started.elapsed()
    );
    assert_eq!(err, "Authentication required");
    // Fast-exiting unsigned-in `/usage`: even if stdout closes before stderr is read, stderr is
    // drained and `Authentication required` is reported without leaking the OAuth URL.
    let fast_dir = gemini_dir("agy-usage-auth-fast");
    let fast_env = vec![("FAKE_AGY_AUTH_FAST".to_string(), "1".to_string())];
    let fast_err = antigravity::read_quota(&google(&fast_dir, fast_env), std::time::Duration::ZERO)
        .await
        .expect("a Google account")
        .expect_err("fast-exiting unsigned in must fail");
    assert_eq!(fast_err, "Authentication required");
}

pub async fn read() {
    let dir = gemini_dir("agy-read");
    let facts = read_agent(&google(&dir, Vec::new()))
        .await
        .expect("the account read");
    assert_eq!(facts.plan.as_deref(), Some("Google AI Pro"));
    assert_eq!(facts.current.as_deref(), Some("gemini-4-neon"));
    let flash = facts
        .models
        .iter()
        .find(|m| m.id == "gemini-3.8-flash")
        .expect("3.8 Flash listed");
    assert_eq!(flash.efforts, ["low", "medium", "high", "xhigh"]);
    assert!(!started_with(&dir).contains("--agent"), "agy's own agent");
    assert_eq!(token_storage(&dir, "token-storage"), "1");
    assert!(!session_kept(&dir));
    // User env override wins on reads too.
    let overridden = vec![(
        antigravity::FILE_TOKEN_STORAGE_ENV.to_string(),
        "0".to_string(),
    )];
    let _ = read_agent(&google(&dir, overridden))
        .await
        .expect("the account read");
    assert_eq!(token_storage(&dir, "token-storage"), "0");
}
