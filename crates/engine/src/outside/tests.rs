//! An MCP client of the test's own, speaking to the server as a CLI would (a line each way), on
//! a throwaway data folder where a window's engine runs: it lists, reads and writes.

use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use alpaa_core::{Kind, Pick};
use serde_json::{Value, json};

use super::rpc::{LIST, Linked, READ, SEND, serve};
use super::{Cli, command_for};
use crate::config::Paths;
use crate::host::{Front, FrontEvent};
use crate::{EngineEvent, Options, demo};

fn options(dir: &Path) -> impl Fn() -> Options + Send + Sync + 'static {
    let dir = dir.to_path_buf();
    move || Options {
        paths: Paths::in_dir(&dir),
        // At once: a pause between two words lasts a timer's tick on Windows (15 ms).
        factory: demo::factory(Duration::ZERO, None),
        pricer: Arc::new(|_: &Pick, _: &alpaa_core::Usage| 0),
        features: Default::default(),
    }
}

fn front(dir: &Path) -> (Front, Receiver<FrontEvent>) {
    let (tx, rx) = mpsc::channel();
    let front = Front::start(&Paths::in_dir(dir).data, options(dir), move |ev| {
        let _ = tx.send(ev);
    });
    (front, rx)
}

/// The server's own front end, as `outside::main` starts it.
fn outside(dir: &Path) -> (Front, Arc<Linked>) {
    let linked = Arc::new(Linked::default());
    let told = Arc::clone(&linked);
    let front = Front::client(&Paths::in_dir(dir).data, move |ev| {
        if let FrontEvent::Link(state) = ev {
            told.now(state);
        }
    });
    (front, linked)
}

/// Waits for the engine's event `f` finds.
fn until(rx: &Receiver<FrontEvent>, what: &str, mut f: impl FnMut(&EngineEvent) -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        let left = end.saturating_duration_since(Instant::now());
        assert!(!left.is_zero(), "never came: {what}");
        if let Ok(FrontEvent::Engine(ev)) = rx.recv_timeout(left)
            && f(&ev)
        {
            return;
        }
    }
}

fn logged(id: &str, kind: Kind, text: &str) -> impl FnMut(&EngineEvent) -> bool {
    let (id, text) = (id.to_string(), text.to_string());
    move |e| {
        matches!(e, EngineEvent::Logged { id: i, roots } if *i == id
            && roots.iter().any(|r| r.kind == kind && (text.is_empty() || r.text == text)))
    }
}

/// The answers the server gives the requests `asked`, in order.
fn talk(tools: Option<(&Front, &Linked)>, asked: &[Value]) -> Vec<Value> {
    let input: String = asked.iter().map(|v| format!("{v}\n")).collect();
    let mut out = Vec::new();
    serve(input.as_bytes(), &mut out, tools).expect("served");
    String::from_utf8(out)
        .expect("utf-8")
        .lines()
        .map(|l| serde_json::from_str(l).expect("a JSON line"))
        .collect()
}

fn call(n: u64, tool: &str, args: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": n, "method": "tools/call", "params": { "name": tool, "arguments": args } })
}

fn text(answer: &Value) -> &str {
    answer["result"]["content"][0]["text"]
        .as_str()
        .unwrap_or("")
}

/// A client of the window's engine lists the conversations, reads one word for word and sends it
/// a message, logged there as the user's while the draft typed in the window stays; a
/// conversation in the trash is neither listed nor read.
#[test]
fn an_outside_agent_reads_a_conversation_and_adds_a_message() {
    let dir = tempfile::tempdir().unwrap();
    let (window, wev) = front(dir.path());
    assert!(window.hosting());
    // Its conversation as it stands, logged without a turn.
    let engine = window.engine().expect("the window's engine");
    engine.add_connector(demo::connector());
    let id = engine.create().id;
    engine.rename(&id, "Migration".into());
    engine.seed(
        &id,
        vec![
            alpaa_memory::NewMsg::new(Kind::User, "Plan the migration"),
            alpaa_memory::NewMsg::new(Kind::Agent, "Copy first, then switch."),
        ],
    );
    engine.set_draft(&id, "half a thought".into());
    let gone = engine.create().id;
    engine.rename(&gone, "Old notes".into());
    engine.trash(&gone);

    let (client, linked) = outside(dir.path());
    assert!(!client.hosting(), "a client of the window's engine");
    let answers = talk(
        Some((&client, &linked)),
        &[
            json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-06-18" } }),
            json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
            json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }),
            call(3, LIST, json!({})),
            call(4, READ, json!({ "id": id })),
            call(5, READ, json!({ "id": gone })),
            call(
                6,
                SEND,
                json!({ "id": id, "text": "Now write the checklist" }),
            ),
        ],
    );
    assert_eq!(answers.len(), 6, "the notification goes unanswered");
    assert_eq!(answers[0]["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(
        answers[0]["result"]["serverInfo"]["name"],
        "a1pa-conversations"
    );
    let tools: Vec<&str> = answers[1]["result"]["tools"]
        .as_array()
        .expect("tools")
        .iter()
        .filter_map(|t| t["name"].as_str())
        .collect();
    assert_eq!(tools, [LIST, READ, SEND]);
    let list = text(&answers[2]);
    assert!(list.starts_with(&format!("{id} | Migration | ")), "{list}");
    assert!(!list.contains("Old notes"), "{list}");
    let page = text(&answers[3]);
    assert!(page.contains("\n0|user: Plan the migration\n"), "{page}");
    assert!(
        page.contains("\n1|a1pa: Copy first, then switch.\n"),
        "{page}"
    );
    assert!(
        page.ends_with("[messages 0 to 1: the whole conversation]"),
        "{page}"
    );
    assert_eq!(answers[4]["result"]["isError"], true);
    assert!(text(&answers[4]).starts_with("No conversation"));
    assert_eq!(answers[5]["result"]["isError"], false);
    until(
        &wev,
        "the message sent from outside",
        logged(&id, Kind::User, "Now write the checklist"),
    );
    let draft = engine
        .conversations()
        .into_iter()
        .find(|m| m.id == id)
        .map(|m| m.draft);
    assert_eq!(draft.as_deref(), Some("half a thought"));
    client.quit();
    window.quit();
}

/// With no a1pa open, the server never runs the engine itself: its tools say a1pa is not open.
#[test]
fn with_no_a1pa_open_the_server_runs_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (client, linked) = outside(dir.path());
    let answers = talk(Some((&client, &linked)), &[call(1, LIST, json!({}))]);
    assert!(!client.hosting());
    assert_eq!(answers[0]["result"]["isError"], true);
    assert!(
        text(&answers[0]).contains("not open"),
        "{}",
        text(&answers[0])
    );
    client.quit();
}

/// Started by a CLI that a1pa runs for a turn, the server offers no tool, and says a call names
/// none it has.
#[test]
fn a_server_started_inside_a_turn_offers_nothing() {
    let answers = talk(
        None,
        &[
            json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "1999-01-01" } }),
            json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }),
            call(3, SEND, json!({ "text": "hello" })),
            json!(42),
        ],
    );
    assert_eq!(answers[0]["result"]["protocolVersion"], "2025-11-25");
    assert_eq!(answers[1]["result"]["tools"], json!([]));
    assert_eq!(answers[2]["error"]["code"], -32602);
    assert_eq!(answers[3]["error"]["code"], -32600);
}

/// The command a1pa shows ties each CLI to this program and to the data folder of this run,
/// quoted as the user's shell reads a path.
#[test]
fn the_command_ties_each_cli_to_this_program() {
    assert_eq!(
        command_for(
            Cli::ClaudeCode,
            Path::new(r"C:\Program Files\a1pa\a1pa.exe"),
            Path::new(r"C:\Users\Ana\AppData\Roaming\a1pa\data"),
            true
        ),
        r#"claude mcp add --scope user a1pa-conversations "--" "C:\Program Files\a1pa\a1pa.exe" --a1pa-mcp --data "C:\Users\Ana\AppData\Roaming\a1pa\data""#
    );
    assert_eq!(
        command_for(
            Cli::Codex,
            Path::new("/usr/bin/a1pa"),
            Path::new("/home/ana/Ana's data"),
            false
        ),
        r"codex mcp add a1pa-conversations -- /usr/bin/a1pa --a1pa-mcp --data '/home/ana/Ana'\''s data'"
    );
}
