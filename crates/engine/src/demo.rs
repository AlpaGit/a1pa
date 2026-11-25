//! A local fake connector and reproducible scenarios: for demos, screenshots and tests. It is
//! only ever used when the user (or `A1PA_SCENARIO`) asks for it.

use std::sync::Arc;
use std::time::Duration;

use alpaa_core::{
    Approval, Ask, BoxFuture, CacheCaps, Caps, Decision, End, Event, Kind, Mode, Need, Provider,
    ToolHost, Usage,
};
use alpaa_memory::NewMsg;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio_util::sync::CancellationToken;

use crate::config::{ConnectorConfig, ConnectorKind};
use crate::{Engine, Factory};

mod bench;
mod bubbles;
mod commands;
mod cut;
mod cutover;
mod forge;
mod formulas;
mod found;
mod heavy;
mod images;
mod jobs;
mod keys;
mod long_turn;
pub mod machine;
mod procs;
mod profiles;
mod providers;
mod questions;
mod reviewed;
mod rooms;
mod rules;
mod shell;
mod shown;
mod sidebar;
mod signed;
mod speeds;
mod steps;
mod subagents;
mod subchats;
mod tables;
mod todos;
mod usage;
mod web;
mod worked;
mod worklists;

pub const MODEL: &str = "demo";

/// The demo's own model as it is named, in the interface's language (`Offering::label`).
pub fn word() -> &'static str {
    match crate::lang::current() {
        crate::lang::Lang::Fr => "Démo",
        crate::lang::Lang::En => "Demo",
    }
}
/// When the demo's plan window resets after its limit, in seconds.
const LIMIT_RESET: u64 = 47 * 60;
/// Between two conversations a scenario makes.
const STEP: Duration = Duration::from_millis(3);
/// Demo models whose turns end in a refusal, or at a usage limit: their states can be seen
/// without a real provider.
pub const REFUSING: &str = "demo-refuse";
pub const LIMITED: &str = "demo-limit";
/// How long the demo's coding agent works before it asks.
const ASK_AFTER: Duration = Duration::from_millis(1800);

/// Streams a canned reply, a few words at a time.
pub struct DemoProvider {
    /// Delay between pieces.
    pub pace: Duration,
}

const REPLY: &str = "Voici une piste simple et robuste.\n\n## L'idée\n\nOn garde **un seul flux** d'événements, et chaque vue s'y abonne. Rien ne bloque le fil de l'interface : le travail lourd part sur un exécuteur dédié.\n\n```rust\nfn spawn_worker(rx: Receiver<Job>) {\n    std::thread::spawn(move || {\n        for job in rx {\n            job.run();\n        }\n    });\n}\n```\n\n- Le fil UI ne fait que **dessiner**.\n- Les entrées utilisateur partent tout de suite en file.\n- En cas d'erreur, on réessaie *sans* bloquer.\n\n> Le plus important : l'utilisateur n'attend jamais.\n\nTu veux que je l'applique au module de synchronisation ?";

/// What the demo's coding agent asks before its reply, in a conversation linked to folders: a
/// command, and in the most supervised mode a file change too, both waiting at once. In Auto
/// and full access, nothing is asked.
fn demo_asks(mode: Mode) -> Vec<(Approval, &'static str)> {
    let command = Approval {
        id: "demo-command".into(),
        need: Need::Command,
        tool: "Bash".into(),
        what: "cargo test --workspace".into(),
        why: Some("Runs the test suite to check the fix.".into()),
        input: serde_json::json!({ "command": "cargo test --workspace" }),
        // What Claude Code suggests for a command: its own pattern, as the card says it.
        covers: alpaa_core::Covers::Patterns(vec!["cargo test:*".into()]),
    };
    let edit = Approval {
        id: "demo-edit".into(),
        need: Need::Edit,
        tool: "Edit".into(),
        what: "crates/sync/src/worker.rs
@@ -12,7 +12,9 @@
-    let job = rx.recv().unwrap();
+    let Some(job) = rx.recv() else {
+        return;
+    };
     job.run();"
            .into(),
        why: None,
        input: serde_json::json!({ "file_path": "crates/sync/src/worker.rs" }),
        covers: alpaa_core::Covers::Need,
    };
    match mode {
        Mode::Supervised => vec![
            (command, "Bash {\"command\":\"cargo test --workspace\"}"),
            (edit, "Edit {\"file_path\":\"crates/sync/src/worker.rs\"}"),
        ],
        Mode::Edits => vec![(command, "Bash {\"command\":\"cargo test --workspace\"}")],
        // Plan only reads: nothing to approve.
        Mode::Plan | Mode::Auto | Mode::Full => Vec::new(),
    }
}

/// Asks the demo's approvals and logs each call and its result. False: stopped meanwhile.
async fn ask_all(
    tools: &dyn ToolHost,
    events: &UnboundedSender<Event>,
    stop: &CancellationToken,
) -> bool {
    let Some(work) = tools.work() else {
        return true;
    };
    let asks = demo_asks(work.mode);
    if asks.is_empty() {
        return true;
    }
    // It works a moment before it asks, as an agent does: past the focus guard's 1.5 s, its
    // first card takes Enter.
    tokio::select! {
        _ = tokio::time::sleep(ASK_AFTER) => {}
        _ = stop.cancelled() => return false,
    }
    for (_, call) in &asks {
        let _ = events.send(Event::Entry {
            kind: Kind::Tool,
            text: call.to_string(),
        });
    }
    let waits = asks.into_iter().map(|(a, _)| tools.approve(a));
    let answers = tokio::select! {
        answers = futures::future::join_all(waits) => answers,
        _ = stop.cancelled() => return false,
    };
    for decision in answers {
        let text = match decision {
            Decision::Deny => "error: User declined tool execution.".to_string(),
            // Allocated: the fixed words, after the head every result of a refusal has.
            Decision::Answered => format!("error: {}", alpaa_core::ANSWERED),
            Decision::Allow | Decision::AllowTurn => "ok".to_string(),
        };
        let _ = events.send(Event::Entry {
            kind: Kind::Echo,
            text,
        });
    }
    true
}

impl Provider for DemoProvider {
    fn modes(&self, _model: &str) -> &'static [Mode] {
        &Mode::ALL
    }

    fn caps(&self, _model: &str) -> Caps {
        Caps {
            vision: true,
            tools: true,
            reasoning: false,
            context: 200_000,
            cache: CacheCaps {
                explicit: false,
                marks: 0,
                lookback: 0,
                ttl_ms: 300_000,
            },
            concurrency: 8,
            images: alpaa_core::ImageCaps::ANY,
            pdf_bytes: 0,
        }
    }

    fn call(
        &self,
        ask: Ask,
        events: UnboundedSender<Event>,
        inbox: UnboundedReceiver<alpaa_core::Input>,
        stop: CancellationToken,
    ) -> BoxFuture<'static, End> {
        let pace = self.pace;
        Box::pin(async move {
            // Held for the whole call, as a connector does: a message the user sends meanwhile
            // reaches this call (and answers its cards, docs/CONNECTORS.md §6.3).
            let mut inbox = inbox;
            // All the request holds, as a provider counts it (four bytes a token below): its
            // system prompt, its blocks and its tools' definitions.
            let tools = ask
                .tools
                .as_ref()
                .map_or(0, |t| crate::context::tool_bytes(&t.specs()));
            let input: usize =
                ask.system.len() + ask.blocks.iter().map(|b| b.text.len()).sum::<usize>() + tools;
            if *ask.system == *crate::commit_msg::SYSTEM {
                return demo_commit(&ask, &events, pace, &stop).await;
            }
            if *ask.system == *crate::forge::write::SYSTEM {
                return forge::demo_pr(&ask, &events, pace, &stop).await;
            }
            if *ask.system == *crate::titles::SYSTEM {
                return demo_title(&ask);
            }
            // Conflicts: each kept with both sides, after a moment (the panel says the file).
            if *ask.system == *crate::resolve::SYSTEM {
                let request = ask.blocks.last().map_or("", |b| b.text.as_str());
                let answer = crate::resolve::both_sides(request);
                tokio::select! {
                    _ = pause(pace * 40) => {}
                    _ = stop.cancelled() => return End::ok(String::new()),
                }
                return End::ok(answer);
            }
            // A goal's review: one round asked for, then met, after a moment (the line says it
            // checks meanwhile).
            if ask
                .blocks
                .last()
                .is_some_and(|b| b.text.starts_with("Goal review: this call"))
            {
                tokio::select! {
                    _ = pause(pace * 60) => {}
                    _ = stop.cancelled() => return End::ok(String::new()),
                }
                let again = ask
                    .blocks
                    .iter()
                    .any(|b| b.text.contains("[Goal] Not met yet"));
                return End::ok(if again {
                    r#"{"verdict":"done","reason":"The function and its test are there, and the test passes."}"#
                } else {
                    r#"{"verdict":"continue","reason":"No test covers the function yet.","next_step":"Add a test and run it."}"#
                });
            }
            // A side question has no tool either, but the user waits on it: answered as a turn.
            if !ask.foreground {
                // A compaction: a short, honest line about its input.
                let task = ask
                    .blocks
                    .last()
                    .map(|b| b.text.clone())
                    .unwrap_or_default();
                let src = task
                    .split("<input>\n")
                    .nth(1)
                    .unwrap_or("")
                    .split("\n</input>")
                    .next()
                    .unwrap_or("");
                let head: String = alpaa_memory::text::flat(src).chars().take(200).collect();
                let _ = events.send(Event::Usage(Usage {
                    input: input as u64 / 4,
                    output: 60,
                    ..Default::default()
                }));
                return End::ok(head);
            }
            // As a coding agent's connector does before it starts anything: a folder of its work
            // that cannot be opened stops it, named, and the turn waits for the folder. For the
            // captures of that wait only (`A1PA_DEMO_FOLDERS`): the scenarios' sample folders
            // are on no machine, and their turns answer.
            if std::env::var_os("A1PA_DEMO_FOLDERS").is_some()
                && let Some(work) = ask.tools.as_ref().and_then(|t| t.work())
                && let Some(gone) = work.folders().iter().find(|f| !f.is_dir())
            {
                // Allocated: the end carries the folder as it is shown.
                return End::failed(alpaa_core::Stop::Folder, gone.display().to_string());
            }
            match ask.pick.model.as_str() {
                REFUSING => {
                    // A refusal that takes its time, for the captures of a turn that fails while
                    // the user looks elsewhere (`A1PA_DEMO_FIRST_WORD_MS`).
                    let wait = std::env::var("A1PA_DEMO_FIRST_WORD_MS")
                        .ok()
                        .and_then(|ms| ms.parse().ok())
                        .map(Duration::from_millis);
                    if let Some(wait) = wait {
                        tokio::select! {
                            _ = tokio::time::sleep(wait) => {}
                            _ = stop.cancelled() => {}
                        }
                    }
                    return End::failed(alpaa_core::Stop::Fail, "I can't help with that request.");
                }
                LIMITED => {
                    // A limit of this model alone, in Codex's words, its reset read from them
                    // (as a connector tells it): the account's window still has room, so the
                    // gauge shows the account and the wait shows the model's own reset.
                    let _ = events.send(Event::Window {
                        name: "five_hour".into(),
                        used: 0.42,
                        resets_in: Some(2 * 3600 + 600),
                    });
                    let _ = events.send(Event::Window {
                        name: crate::usage::LIMIT.into(),
                        used: 1.0,
                        resets_in: Some(LIMIT_RESET),
                    });
                    return End::failed(
                        alpaa_core::Stop::Limit,
                        format!(
                            "You've hit your usage limit for {LIMITED}. Switch to another model now, or try again in 47 minutes."
                        ),
                    );
                }
                _ => {}
            }
            // A plan's window, partly used: the gauge has something to show.
            let _ = events.send(Event::Window {
                name: "five_hour".into(),
                used: 0.42,
                resets_in: Some(2 * 3600 + 600),
            });
            if let Some(tools) = &ask.tools
                && !ask_all(tools.as_ref(), &events, &stop).await
            {
                return End::failed(alpaa_core::Stop::Lost, "Stopped.");
            }
            // What the user sent while its cards waited: taken, as a connector takes it between
            // two tool calls (the demo's reply is the same).
            while inbox.try_recv().is_ok() {}
            // A first word that takes its time, for the captures of the waiting line only
            // (`A1PA_DEMO_FIRST_WORD_MS`): a scenario answers at once otherwise.
            let first_word = std::env::var("A1PA_DEMO_FIRST_WORD_MS")
                .ok()
                .and_then(|ms| ms.parse().ok())
                .map(Duration::from_millis);
            if let Some(wait) = first_word {
                // A step first, for the capture of the line between two steps
                // (`A1PA_DEMO_STEP`).
                if std::env::var_os("A1PA_DEMO_STEP").is_some() {
                    for (kind, text) in [
                        (Kind::Tool, r#"Read {"file_path":"src/sync.rs"}"#),
                        (Kind::Echo, "pub fn sync() {}"),
                    ] {
                        // Owned by the event: the engine logs it.
                        let text = text.to_string();
                        let _ = events.send(Event::Entry { kind, text });
                    }
                }
                tokio::select! {
                    _ = tokio::time::sleep(wait) => {}
                    _ = stop.cancelled() => return End::failed(alpaa_core::Stop::Lost, "Stopped."),
                }
            }
            // A conversation mentioned (its key points joined): the reply starts from what its
            // memory keeps, so a capture shows the model read it.
            let turn = ask.blocks.last().map_or("", |b| b.text.as_str());
            let reply = match mentioned(turn) {
                // Allocated: the reply, once a turn.
                Some((title, first)) => {
                    format!("Dans « {title} », la mémoire retient d'abord : {first}\n\n{REPLY}")
                }
                None => REPLY.to_string(),
            };
            let mut written = String::new();
            // Words in bursts, a dozen in one piece every so many ms, for the captures of a reply
            // shown at its pace only (`A1PA_DEMO_BURSTS_MS`): word by word otherwise.
            let bursts: Option<Duration> = std::env::var("A1PA_DEMO_BURSTS_MS")
                .ok()
                .and_then(|ms| ms.parse().ok())
                .map(Duration::from_millis);
            let (wait, words) = match bursts {
                Some(gap) => (gap, 12),
                None => (pace, 1),
            };
            let mut pieces = reply.split_inclusive(' ').peekable();
            while pieces.peek().is_some() {
                tokio::select! {
                    _ = pause(wait) => {}
                    _ = stop.cancelled() => {
                        if !written.is_empty() {
                            let _ = events.send(Event::Entry { kind: Kind::Agent, text: written.clone() });
                        }
                        return End::failed(alpaa_core::Stop::Lost, "Stopped.");
                    }
                }
                let from = written.len();
                for piece in pieces.by_ref().take(words) {
                    written.push_str(piece);
                }
                // Owned by the event: what was just written, one piece (or burst) at a time.
                let _ = events.send(Event::Text(written[from..].to_string()));
            }
            let _ = events.send(Event::Entry {
                kind: Kind::Agent,
                text: written.clone(),
            });
            let _ = events.send(Event::Usage(Usage {
                input: input as u64 / 4,
                output: written.len() as u64 / 4,
                ..Default::default()
            }));
            // What came while the reply was written was not read: given back for the next call,
            // as a connector gives back what it could not take.
            let mut end = End::ok(written);
            end.left.extend(
                std::iter::from_fn(|| inbox.try_recv().ok())
                    .filter_map(alpaa_core::Input::returned),
            );
            end
        })
    }
}

/// The conversation whose key points a turn's message holds (`plus::context`): its title, and the
/// first line its memory keeps, as the file the user joined says them.
fn mentioned(turn: &str) -> Option<(&str, &str)> {
    let rest = turn.split_once("Key points of the conversation \"")?.1;
    let (title, rest) = rest.split_once("\", from its memory, oldest first:\n\n")?;
    let first = rest.lines().next().filter(|l| !l.trim().is_empty())?.trim();
    // A one-message line names its kind first (`user: ...`): the reply quotes its words.
    let first = first.split_once(": ").map_or(first, |(_, words)| words);
    Some((title, first))
}

/// A commit message from the files the request names, streamed a word at a time, slowly enough
/// to be seen; the refusing model declines, as for a turn, and so does every model for changes
/// that say `demo-refuse` (so the failure can be seen).
async fn demo_commit(
    ask: &Ask,
    events: &UnboundedSender<Event>,
    pace: Duration,
    stop: &CancellationToken,
) -> End {
    let request = ask.blocks.last().map(|b| b.text.as_str()).unwrap_or("");
    if ask.pick.model == REFUSING || request.contains("demo-refuse") {
        return End::failed(alpaa_core::Stop::Fail, "I can't help with that request.");
    }
    let files: Vec<&str> = request
        .split("Files changed:\n")
        .nth(1)
        .unwrap_or("")
        .lines()
        .map_while(|l| l.strip_prefix("- "))
        .collect();
    let subject = match files.as_slice() {
        [] => "Update the project".to_string(),
        [one] => format!("Update {one}"),
        [one, rest @ ..] => format!("Update {one} and {} more files", rest.len()),
    };
    let message = format!(
        "<message>\n{subject}\n\nKeep the change small: each file says what it does, and the tests cover it.\n</message>"
    );
    let mut written = String::new();
    for piece in message.split_inclusive(' ') {
        tokio::select! {
            _ = pause(pace * 8) => {}
            _ = stop.cancelled() => return End::failed(alpaa_core::Stop::Lost, "Stopped."),
        }
        written.push_str(piece);
        let _ = events.send(Event::Text(piece.to_string()));
    }
    let _ = events.send(Event::Usage(Usage {
        input: request.len() as u64 / 4,
        output: written.len() as u64 / 4,
        ..Default::default()
    }));
    End::ok(written)
}

/// A short title from the first words of the user's first message, as a light model would.
fn demo_title(ask: &Ask) -> End {
    if ask.pick.model == REFUSING {
        return End::failed(alpaa_core::Stop::Fail, "I can't help with that request.");
    }
    let request = ask.blocks.last().map(|b| b.text.as_str()).unwrap_or("");
    let user = request
        .split("<user>\n")
        .nth(1)
        .and_then(|r| r.split("\n</user>").next())
        .unwrap_or("");
    let words: Vec<&str> = user
        .split_whitespace()
        .filter(|w| w.chars().count() > 3)
        .take(3)
        .collect();
    End::ok(format!("<title>Sujet : {}</title>", words.join(" ")))
}

/// The wait between two pieces of a demo answer. A pace of zero (the tests') only lets the other
/// tasks run: a timer, however short, lasts a tick of the system's clock (about 16 ms under
/// Windows), and a reply of a hundred pieces then took more than a second and a half.
async fn pause(pace: Duration) {
    if pace.is_zero() {
        tokio::task::yield_now().await;
    } else {
        tokio::time::sleep(pace).await;
    }
}

/// Builds demo connectors; others are left to `next`.
pub fn factory(pace: Duration, next: Option<Factory>) -> Factory {
    Arc::new(move |c: &ConnectorConfig, paths: &crate::Build| {
        if c.kind == ConnectorKind::Demo {
            return Some(Arc::new(DemoProvider { pace }) as Arc<dyn Provider>);
        }
        next.as_ref().and_then(|f| f(c, paths))
    })
}

/// A scenario's project's scripts, whatever its folder holds: tests, a lint and a dev server, for
/// the captures (`scripts`).
pub(crate) fn scripts() -> Vec<crate::scripts::Script> {
    let script = |name: &str, run: &str, service: bool| crate::scripts::Script {
        // Owned: each script keeps its words.
        name: name.into(),
        run: run.into(),
        service,
        health: None,
    };
    // Allocated: three scripts, once per look.
    vec![
        script("lint", "cargo clippy --workspace", false),
        script("test", "cargo test --workspace", false),
        script("web", "npm run dev -- --port $A1PA_PORT", true),
    ]
}

/// The demo connector's config.
pub fn connector() -> ConnectorConfig {
    ConnectorConfig {
        id: "demo".into(),
        kind: ConnectorKind::Demo,
        name: "Démo".into(),
        key: None,
        base_url: None,
        config_dir: None,
        server: None,
        agent: None,
        cli: None,
        own_models: None,
    }
}

/// Calls of conversation `id` in the tally, as an API key's turns and summaries report them.
fn used(engine: &Engine, id: &str) {
    for (purpose, input, read, write, output, micros) in [
        (
            crate::tally::Purpose::Turn,
            42_000,
            1_180_000,
            61_000,
            38_000,
            1_870_000,
        ),
        (
            crate::tally::Purpose::Summary,
            9_000,
            140_000,
            12_000,
            7_000,
            160_000,
        ),
    ] {
        engine.inner.tally.add(&crate::tally::Spent {
            conversation: Some(id),
            connector: "demo",
            model: MODEL,
            speed: None,
            purpose,
            usage: Usage {
                input,
                cache_read: read,
                cache_write: write,
                output,
                web_searches: 0,
                cache_write_long: 0,
            },
            micros,
        });
    }
}

/// The MCP servers of `A1PA_DEMO_MCP`, as a1pa's settings write them.
const DEMO_MCP: &str = r#"
[docs]
command = "npx"
args = ["-y", "@acme/docs-mcp"]

[github]
url = "https://api.githubcopilot.com/mcp/"

[sentry]
command = "sentry-mcp"
off = true
"#;

/// Claude Code's settings of `A1PA_DEMO_MCP`, in the pretended home.
const DEMO_MCP_CLAUDE: &str =
    r#"{"mcpServers": {"linear": {"type": "http", "url": "https://mcp.linear.app/mcp"}}}"#;

/// Codex's settings of `A1PA_DEMO_MCP`, in the pretended home: a server it has off.
const DEMO_MCP_CODEX: &str = r#"
[mcp_servers.figma]
command = "figma-mcp"
enabled = false
"#;

/// Fills an empty data folder with a scenario: `first-launch` (nothing, no connector), `empty`,
/// `accounts` (two accounts beside the demo connector), `providers` (a provider set up in
/// each state its row shows), `steps` (a coding turn's tool calls),
/// `chat` (a few conversations), `long` (a conversation of many messages), `found` (long
/// messages with a word deep inside), `refused`
/// and `limit` (`chat`, on a model whose turns end that way), `inactive` (`chat`, and
/// conversations left for days, put away in the list), `ellipsis` (labels too long, cut), `used`
/// (`chat`, and what the conversation shown used in the tally).
pub fn seed(engine: &Engine, scenario: &str) {
    // Whatever the scenario, the machine is the one it pretends: no CLI of the user's starts.
    engine.pretend(machine::Machine::from_env());
    // Nor are the user's own sessions read for the folders worked in: a capture shows these.
    // Allocated: two paths, once per scenario.
    let worked: Vec<std::path::PathBuf> = if cfg!(windows) {
        vec![r"D:\work\shop".into(), r"D:\work\scraper".into()]
    } else {
        vec![
            "/home/demo/work/shop".into(),
            "/home/demo/work/scraper".into(),
        ]
    };
    engine.inner.worked.lock().fix(worked);
    engine.inner.emit_worked();
    // A phone waiting for the user's answer, for the captures of its card only
    // (`A1PA_DEMO_PHONE_ASKING`: the name it gives).
    if let Ok(name) = std::env::var("A1PA_DEMO_PHONE_ASKING") {
        crate::phone::pretend_asking(&engine.inner, name);
    }
    // Phones paired already, for the captures of the foot's phone icon only
    // (`A1PA_DEMO_PHONES`: how many).
    if let Some(n) = std::env::var("A1PA_DEMO_PHONES")
        .ok()
        .and_then(|n| n.parse::<u8>().ok())
    {
        crate::phone::pretend_paired(&engine.inner, n);
    }
    // The user's MCP servers, for the captures of their list only (`A1PA_DEMO_MCP`): one of
    // a1pa's own that starts a program, one reached at an address, one turned off.
    if std::env::var_os("A1PA_DEMO_MCP").is_some() {
        engine.set_config(|c| {
            c.mcp = DEMO_MCP.parse().unwrap_or_default();
        });
        // And one of Claude Code's and one Codex has off, in the pretended home's settings.
        let home = engine.inner.mcp_places();
        let wrote = home.home.zip(home.codex).map(|(home, codex)| {
            std::fs::create_dir_all(&codex)?;
            std::fs::write(home.join(".claude.json"), DEMO_MCP_CLAUDE)?;
            std::fs::write(codex.join("config.toml"), DEMO_MCP_CODEX)
        });
        if let Some(Err(e)) = wrote {
            tracing::warn!("the demo's MCP settings: {e}");
        }
    }
    // A first launch: no connector at all, as the app opens on a new machine.
    if !engine.conversations().is_empty() || scenario == "first-launch" {
        return;
    }
    engine.add_connector(connector());
    engine.set_config(|c| {
        c.default_pick = Some(alpaa_core::Pick {
            connector: "demo".into(),
            model: match scenario {
                "refused" => REFUSING,
                "limit" => LIMITED,
                _ => MODEL,
            }
            .into(),
            effort: None,
            speed: None,
        })
    });
    // Dictation with a model already here (`dictation-here`), or none yet (`dictation`).
    if scenario == "dictation-here" {
        crate::dictation::pretend_here(engine);
    }
    match scenario {
        "chat" | "review" | "streaming" | "long" | "refused" | "limit" | "inactive" | "smart"
        | "smart-gpt" | "panes2" | "panes3" | "panes3top" | "panes4" | "dictation"
        | "dictation-here" | "decisions" | "decisions-auto" | "decisions-writing" | "used"
        | "processes" => {
            if scenario == "inactive" {
                let day = 86_400_000;
                for (title, days) in [
                    ("Recette du pain au levain", 40),
                    ("Comparatif de claviers mécaniques", 21),
                    ("Notes de lecture : Dune", 12),
                ] {
                    std::thread::sleep(STEP);
                    let meta = engine.create();
                    engine.rename(&meta.id, title.into());
                    engine.seed(&meta.id, vec![NewMsg::new(Kind::User, title)]);
                    let at = crate::conversations::now_ms() - days * day;
                    engine.inner.convs.lock().update(&meta.id, |m| {
                        m.created = at;
                        m.updated = at;
                    });
                }
            }
            const BEGIN: &str = "Bonne question. Commençons par cartographier l'existant.";
            for (title, first, reply) in [
                (
                    "Plan de migration vers Postgres",
                    "On migre la base SQLite vers Postgres sans coupure : par où commencer ?",
                    // A link: what its context menu offers is seen on it.
                    "Bonne question. Commençons par cartographier l'existant, avec le [guide de migration](https://www.postgresql.org/docs/current/migration.html).",
                ),
                (
                    "Idées pour le week-end à Lyon",
                    "Trois idées de balades à Lyon pour samedi ?",
                    BEGIN,
                ),
                (
                    "Refactor du module de paiement",
                    "Le module de paiement mélange la logique et l'IO : comment le découper ?",
                    BEGIN,
                ),
            ] {
                // A moment apart: the list's order (by time) is the same on every run.
                std::thread::sleep(STEP);
                let meta = engine.create();
                engine.rename(&meta.id, title.into());
                engine.seed(
                    &meta.id,
                    vec![
                        NewMsg::new(Kind::User, first),
                        NewMsg::new(Kind::Agent, reply),
                    ],
                );
            }
            std::thread::sleep(STEP);
            let meta = engine.create();
            engine.rename(&meta.id, "Architecture du flux d'événements".into());
            let mut msgs = vec![
                NewMsg::new(
                    Kind::User,
                    "Comment éviter que l'interface se fige quand un calcul lourd tourne ?",
                ),
                NewMsg::new(Kind::Agent, REPLY),
                NewMsg::new(Kind::User, "Oui, et garde la même API publique."),
            ];
            if scenario == "long" {
                for k in 0..400 {
                    msgs.push(NewMsg::new(
                        Kind::User,
                        format!("Question {k} : on continue ?"),
                    ));
                    msgs.push(NewMsg::new(Kind::Agent, format!("Réponse {k}. {REPLY}")));
                }
            }
            msgs.push(NewMsg::new(
                Kind::Agent,
                "Entendu : l'API publique ne change pas. Je déplace seulement l'exécution dans un worker, et j'ajoute un test qui vérifie que `render` ne bloque jamais plus de 2 ms.",
            ));
            engine.seed(&meta.id, msgs);
            // What the conversation took since it began, for the inspector's head (`used`): an
            // API key's turns, mostly read from the cache, and its summaries.
            // The agents' processes, pretended (`processes`).
            if scenario == "processes" {
                procs::seed(engine);
            }
            if scenario == "used" {
                used(engine, &meta.id);
            }
            // Conversations side by side, the newest first (`panes`): two, three (the one alone
            // on its row at the bottom, or at the top) or four.
            if let Some(n) = scenario
                .strip_prefix("panes")
                .and_then(|n| n.chars().next())
                .and_then(|n| n.to_digit(10))
            {
                let ids = engine
                    .conversations()
                    .iter()
                    .filter(|m| m.trashed.is_none())
                    .take(n as usize)
                    .map(|m| m.id.clone())
                    .collect();
                let even = crate::panes::EVEN;
                let top = scenario.ends_with("top");
                engine.keep_panes(Some(crate::panes::Layout(ids, 0, even, even, top)));
            }
            // The conversation on a Claude account (its coding agent takes a1pa's skills, and its
            // mode menu has the adversarial review).
            // The agent's questions waiting in it (`questions`).
            if scenario.starts_with("decisions") {
                questions::seed(engine, &meta.id, scenario);
            }
            if scenario == "review" {
                accounts(engine);
                engine.set_pick(
                    &meta.id,
                    alpaa_core::Pick {
                        connector: "claude-perso".into(),
                        model: "claude-sonnet-5-5".into(),
                        effort: None,
                        speed: None,
                    },
                );
                // Two lines of the switch in its thread: a window over its line, then the
                // project tied to the account it went back to.
                let (claude, chatgpt) = (
                    ("claude-perso", "claude-sonnet-5-5"),
                    ("chatgpt-travail", "gpt-6.1-sol"),
                );
                let mark =
                    |at, from: (&str, &str), to: (&str, &str), why: &str| crate::marks::Mark {
                        at,
                        from: (from.0.into(), from.1.into()),
                        to: (to.0.into(), to.1.into()),
                        why: why.into(),
                    };
                engine.inner.convs.lock().update(&meta.id, |m| {
                    m.marks = vec![
                        mark(1, claude, chatgpt, "over:short:92:90"),
                        mark(3, chatgpt, claude, crate::chat::switch::TIED),
                    ];
                });
                engine.inner.emit_conversations();
            }
            // Smart-Compact turned off before its second question: the thread's quiet line.
            if scenario == "smart" {
                engine.inner.convs.lock().update(&meta.id, |m| {
                    m.smart.on = Some(false);
                    m.smart.turned = vec![crate::smart::Turned { at: 2, on: false }];
                });
                engine.inner.emit_conversations();
            }
            // On a GPT model, which manages its own context even with the settings' switch on:
            // the composer's menu says Smart-Compact is off for this model.
            if scenario == "smart-gpt" {
                engine.set_smart_compact(true);
                accounts(engine);
                engine.set_pick(
                    &meta.id,
                    alpaa_core::Pick {
                        connector: "chatgpt-travail".into(),
                        model: "gpt-6.1-sol".into(),
                        effort: None,
                        speed: None,
                    },
                );
            }
        }
        // The shared browser as the user's own serves it, asks them first, or is set aside for
        // a1pa's: what the panel is told only, no browser joined (a capture never reaches the
        // user's).
        "browser-user" | "browser-asking" | "browser-own" => {
            use crate::browser::{Installed::Brave, Serving};
            engine.inner.browser.pretend(match scenario {
                "browser-user" => Serving::User(Brave),
                "browser-asking" => Serving::Asking(Brave),
                _ => Serving::Own(Some(Brave)),
            });
        }
        "accounts" => accounts(engine),
        "providers" => providers::providers(engine),
        "same-account" => signed::signed_in(engine),
        "usage" => usage::usage(engine),
        "switch" => usage::switch(engine),
        "speeds" => speeds::speeds(engine),
        "key-models" => keys::key_models(engine),
        "profiles" => profiles::profiles(engine),
        "steps" => steps::steps(engine),
        "web-search" => web::web_search(engine),
        "image-made" => images::image_made(engine),
        "image-makers" => images::image_makers(engine),
        "image-shown" => shown::image_shown(engine),
        "heavy" => heavy::heavy(engine),
        "long-turn" => long_turn::seed(engine),
        "tables" => tables::seed(engine),
        "bench" => bench::bench(engine),
        "tool-rules" => rules::tool_rules(engine),
        "shell-kept" => shell::shell_kept(engine),
        "jobs" => jobs::jobs(engine),
        "todos" => todos::todos(engine, false),
        "cutover" => cutover::cutover(engine, false),
        "cutover-feature" => cutover::cutover(engine, true),
        "todos-writing" => todos::todos(engine, true),
        "reviewed" => reviewed::reviewed(engine, false),
        "reviewing" => reviewed::reviewed(engine, true),
        "subchats" => subchats::subchats(engine, false, false),
        "subchat" => subchats::subchats(engine, true, false),
        "track" => subchats::subchats(engine, false, true),
        "tree-layout" => subchats::tree_layout(engine),
        "subagents" => subagents::subagents(engine, "Claude Code"),
        "subagents-codex" => subagents::subagents(engine, "Codex"),
        "worklists" => worklists::worklists(engine),
        "rooms" => rooms::rooms(engine, false),
        "room-member" => rooms::rooms(engine, true),
        "found" => found::found(engine),
        "commands" => commands::commands(engine),
        "formulas" => formulas::formulas(engine),
        "code" => formulas::code(engine),
        "bubbles" => bubbles::bubbles(engine),
        "ellipsis" => ellipsis(engine),
        "resumed" => resumed(engine),
        "cut" => cut::cut(engine),
        "asked-again" => cut::asked_again(engine),
        "cli-failed" => {
            accounts(engine);
            cut::cli_failed(engine);
        }
        "failed-auth" | "failed-cut" | "failed-unknown" => {
            accounts(engine);
            let kind = match scenario {
                "failed-auth" => crate::FailureKind::Auth,
                "failed-cut" => crate::FailureKind::Cut,
                _ => crate::FailureKind::Unknown,
            };
            cut::failed(engine, kind);
        }
        // One conversation with nothing said yet: the folder a capture gives it can be worked
        // in through a copy (`copies`).
        "copy" => {
            engine.create();
        }
        // The list with some twenty conversations in their states (`sidebar`).
        "sidebar" => sidebar::sidebar(engine),
        // The same, with a long project ("Show more"), two conversations in one working copy and
        // a pull request (`sidebar::long`).
        "sidebar-long" => sidebar::long(engine),
        // A conversation in the copy of a pull request from a fork, its setup held for the
        // user's word: the line over the composer with Prepare.
        "copy-held" => {
            let meta = engine.create();
            engine.rename(&meta.id, "Revue de la PR 7".into());
            let root = std::path::PathBuf::from(if cfg!(windows) {
                r"C:\a1pa-demo"
            } else {
                "/a1pa-demo"
            });
            let path = root
                .join("copies")
                .join("boutique-1a2b3c4d")
                .join("calm-heron");
            engine.inner.convs.lock().update(&meta.id, |m| {
                // Owned: the meta keeps them.
                m.folders = vec![path.clone()];
                m.copy = Some(crate::copies::WorkCopy {
                    repo: root.join("boutique"),
                    path: path.clone(),
                    branch: "pr-7".into(),
                    base: "pr-7".into(),
                    named: true,
                    given: true,
                    pr: Some(7),
                    held: true,
                    ..Default::default()
                });
            });
            engine.inner.emit_conversations();
        }
        _ => {}
    }
}

/// A turn cut when the app closed in the middle of its call, resumed at the next start after
/// its note (`resume`): the thread shows the note as one quiet line.
fn resumed(engine: &Engine) {
    let meta = engine.create();
    engine.rename(&meta.id, "Lancer les tests".into());
    engine.seed(
        &meta.id,
        vec![
            NewMsg::new(Kind::User, "Lance les tests et corrige ce qui casse."),
            NewMsg::new(Kind::Tool, r#"Bash {"command":"cargo test"}"#),
            NewMsg::new(Kind::Note, crate::resume::NOTE),
            NewMsg::new(Kind::Tool, r#"Bash {"command":"cargo test"}"#),
            NewMsg::new(Kind::Echo, "test result: ok. 42 passed"),
            NewMsg::new(
                Kind::Agent,
                "Le premier lancement n'avait pas fini : je l'ai relancé, les 42 tests passent.",
            ),
        ],
    );
}

/// Labels too long for their place, accented and ending in "…" where they are cut: the list,
/// the title bar, the palette and the trash cut them, never anything else.
fn ellipsis(engine: &Engine) {
    let titles = [
        "Réglages élémentaires de l'éditeur, préférences avancées et thèmes générés…",
        "Connexion… à l'hôte réseau éloigné, déléguée à l'équipe sécurité dès vendredi",
        "Écrire à Hélène à propos du déménagement prévu à Besançon après l'été",
    ];
    for (k, title) in titles.into_iter().enumerate() {
        // A moment apart: the list's order (by time) is the same on every run.
        std::thread::sleep(STEP);
        let meta = engine.create();
        engine.rename(&meta.id, title.into());
        // The last one says more: a word found near its end is cut close to its mark.
        let said = if k == 2 {
            format!(
                "{title} : réserver le camion, prévenir la banque, trouver une école avant la rentrée"
            )
        } else {
            title.to_string()
        };
        engine.seed(&meta.id, vec![NewMsg::new(Kind::User, said)]);
        if k == 0 {
            engine.trash(&meta.id);
        }
    }
}

/// Two accounts, as their CLIs told them at rest (who they are, their plan, a window): the
/// settings show them apart. Their CLIs find no login in the throwaway data, so they read as
/// signed out.
fn accounts(engine: &Engine) {
    for (id, kind, name, who, plan, used) in [
        (
            "claude-perso",
            ConnectorKind::AnthropicAccount,
            "Claude perso",
            "moi@exemple.fr",
            "max",
            0.42,
        ),
        (
            "chatgpt-travail",
            ConnectorKind::ChatgptAccount,
            "ChatGPT travail",
            "travail@exemple.fr",
            "plus",
            0.12,
        ),
    ] {
        // Owned strings: the config and the usage book keep them (a demo, once at start).
        engine.add_connector(ConnectorConfig {
            id: id.into(),
            kind,
            name: name.into(),
            key: None,
            base_url: None,
            config_dir: None,
            server: None,
            agent: None,
            cli: None,
            own_models: None,
        });
        let mut usage = engine.inner.usage.lock();
        usage.offer(
            id,
            alpaa_connectors::Offer {
                identity: Some(who.into()),
                ..Default::default()
            },
        );
        usage.window_read(id, "five_hour", used, Some(7_200));
        usage.plan(id, plan.into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The demo's coding agent asks as its mode says: a command and a change when supervised,
    /// the command alone when edits are accepted, nothing in Auto or with full access.
    #[test]
    fn the_demo_asks_as_its_mode_says() {
        let needs = |mode| -> Vec<Need> { demo_asks(mode).iter().map(|(a, _)| a.need).collect() };
        assert_eq!(needs(Mode::Supervised), [Need::Command, Need::Edit]);
        assert_eq!(needs(Mode::Edits), [Need::Command]);
        assert!(needs(Mode::Auto).is_empty());
        assert!(needs(Mode::Full).is_empty());
        assert_eq!(DemoProvider { pace: STEP }.modes(MODEL), Mode::ALL);
    }
}
