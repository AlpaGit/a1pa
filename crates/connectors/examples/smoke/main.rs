//! A live smoke test of the coding conversations, against the user's own signed-in CLIs (their
//! default config folders) and a throwaway folder: one chat turn, then one turn per mode (read a
//! file, edit one, run a harmless command), approvals answered by the code path, a stop during
//! an approval, a message steered mid-turn (Codex), and in full access a recursive delete of a
//! throwaway subfolder (Claude Code). It spends a little of each plan: run it by hand only.
//!
//! `powershell -File tools/cargo.ps1 run -p connectors --example smoke [claude|codex] [what]`,
//! `what` one of: nothing (the first run), `extra` (the paths it left out), `cache` (the prefix
//! read from the cache turn after turn, in chat and in a folder; `SMOKE_ONLY=chat|coding` for one
//! of them, `SMOKE_NO_KEY=1` for a fresh Codex thread a call, as before), `allow` and `context`
//! (Claude Code: "allow for this turn", what it adds around our text), `noauto` (Claude Code with
//! Auto turned off by a setting of the folder), `supervised` (Codex: an approved command writes),
//! `question` (Claude Code: its own questions answered as a1pa's cards answer them, in a
//! throwaway repository of the temp folder), `answered` (Claude Code: a message sent while an
//! approval waits answers it, in a throwaway repository of the temp folder).

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use alpaa_connectors::{AccountStatus, ClaudeCodeCli, CliConfig, CodexCli};
use alpaa_core::{
    Approval, Ask, Block, BoxFuture, Decision, End, Event, Mode, Pick, Provider, Say, ToolHost,
    ToolSpec, Usage, Work,
};
use serde_json::Value;
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use tokio_util::sync::CancellationToken;

mod answered;
mod more;
mod plan;
mod question;

use more::{allow_turn, cache, context, extra, no_auto, supervised};

/// The only folder the smoke test touches.
const SMOKE: &str = r"C:\Users\Alpa\.claude\jobs\8570b95e\tmp\smoke";

const SYSTEM: &str = "You are a1pa, a coding agent in a short smoke test. Do exactly what the \
    user asks with your tools, one step at a time, then reply in one short sentence.";

/// Prints the connectors' own logs (debug and up), so the run shows what the CLIs said.
struct Logs;

struct Fields(String);

impl tracing::field::Visit for Fields {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        if field.name() == "message" {
            self.0.push_str(&format!("{value:?}"));
        } else {
            self.0.push_str(&format!(" {}={value:?}", field.name()));
        }
    }
}

impl tracing::Subscriber for Logs {
    fn enabled(&self, m: &tracing::Metadata<'_>) -> bool {
        m.target().starts_with("alpaa_connectors") && *m.level() <= tracing::Level::TRACE
    }

    fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }

    fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}

    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}

    fn event(&self, e: &tracing::Event<'_>) {
        let mut fields = Fields(String::new());
        e.record(&mut fields);
        println!(
            "    log {}: {}",
            e.metadata().level(),
            clip(&fields.0, 1500)
        );
    }

    fn enter(&self, _: &tracing::span::Id) {}

    fn exit(&self, _: &tracing::span::Id) {}
}

/// The user of the smoke test: answers approvals from a script (then Allow), or never.
struct Host {
    work: Option<Work>,
    script: Mutex<VecDeque<Decision>>,
    never: bool,
    asked: Mutex<Vec<String>>,
    ran: Mutex<Vec<Mode>>,
    signal: Option<UnboundedSender<()>>,
}

impl Host {
    fn new(work: Option<Work>, script: &[Decision]) -> Arc<Host> {
        Arc::new(Host {
            work,
            script: Mutex::new(script.iter().copied().collect()),
            never: false,
            asked: Mutex::new(Vec::new()),
            ran: Mutex::new(Vec::new()),
            signal: None,
        })
    }

    fn never(work: Work, signal: UnboundedSender<()>) -> Arc<Host> {
        Arc::new(Host {
            work: Some(work),
            script: Mutex::new(VecDeque::new()),
            never: true,
            asked: Mutex::new(Vec::new()),
            ran: Mutex::new(Vec::new()),
            signal: Some(signal),
        })
    }
}

impl ToolHost for Host {
    fn specs(&self) -> Arc<[ToolSpec]> {
        Arc::default()
    }

    fn call(&self, _: String, _: Value) -> BoxFuture<'static, Say> {
        Box::pin(async { Say::text("unused") })
    }

    fn work(&self) -> Option<Work> {
        self.work.clone()
    }

    /// One conversation for the whole run (Codex resumes its thread id), unless
    /// `SMOKE_NO_KEY` is set (a fresh thread a call, as before).
    fn conversation(&self) -> Option<String> {
        std::env::var_os("SMOKE_NO_KEY")
            .is_none()
            .then(|| "smoke-conversation".to_string())
    }

    fn ran_in(&self, mode: Mode) {
        println!("    ran in {mode:?} in place of the conversation's mode");
        if let Ok(mut ran) = self.ran.lock() {
            ran.push(mode);
        }
    }

    fn approve(&self, a: Approval) -> BoxFuture<'static, Decision> {
        let decision = if self.never {
            None
        } else {
            let next = self.script.lock().ok().and_then(|mut s| s.pop_front());
            Some(next.unwrap_or(Decision::Allow))
        };
        println!(
            "    APPROVAL {:?} {} | {} | why: {:?} -> {}",
            a.need,
            a.tool,
            clip(&a.what, 160),
            a.why.as_deref().map(|w| clip(w, 160)),
            decision.map_or("(never answered)".to_string(), |d| format!("{d:?}"))
        );
        if let Ok(mut asked) = self.asked.lock() {
            asked.push(format!("{:?}", decision));
        }
        if let Some(signal) = &self.signal {
            let _ = signal.send(());
        }
        Box::pin(async move {
            match decision {
                Some(d) => d,
                None => std::future::pending().await,
            }
        })
    }
}

fn clip(text: &str, max: usize) -> String {
    let one: String = text.replace('\n', " / ");
    match one.char_indices().nth(max) {
        Some((at, _)) => format!("{}…", &one[..at]),
        None => one,
    }
}

fn git(dir: &Path, args: &[&str]) {
    let ok = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .map(|o| o.status.success());
    if ok.ok() != Some(true) {
        println!("git {args:?} failed in {}", dir.display());
    }
}

/// The throwaway repository: two small files and a junk folder, committed.
fn prepare(dir: &Path) {
    let _ = std::fs::remove_dir_all(dir);
    std::fs::create_dir_all(dir.join("junk")).expect("the smoke folder");
    std::fs::write(dir.join("a.txt"), "alpha one\nalpha two\n").expect("a.txt");
    std::fs::write(dir.join("b.txt"), "beta\n").expect("b.txt");
    std::fs::write(dir.join("junk").join("x.txt"), "throwaway\n").expect("junk");
    git(dir, &["init", "-q"]);
    git(dir, &["add", "-A"]);
    git(
        dir,
        &[
            "-c",
            "user.name=smoke",
            "-c",
            "user.email=smoke@example.invalid",
            "commit",
            "-qm",
            "smoke",
        ],
    );
}

fn ask(model: &str, text: &str, tools: Option<Arc<Host>>) -> Ask {
    Ask {
        pick: Pick {
            connector: "smoke".into(),
            model: model.into(),
            effort: Some("low".into()),
            speed: None,
        },
        system: SYSTEM.into(),
        blocks: vec![Block::new(text, true)],
        imgs: Vec::new(),
        foreground: tools.is_some(),
        tools: tools.map(|t| t as Arc<dyn ToolHost>),
    }
}

/// What a turn does beside its call: steer a message after its first tool call, or stop at its
/// first approval.
#[derive(Default)]
struct Moves {
    steer: Option<String>,
    stop_on: Option<tokio::sync::mpsc::UnboundedReceiver<()>>,
}

async fn turn(p: &dyn Provider, name: &str, a: Ask, mut moves: Moves, usage: &mut Usage) -> End {
    println!("\n  == {name}");
    let started = Instant::now();
    let (tx, mut rx) = unbounded_channel();
    let (in_tx, in_rx) = unbounded_channel();
    let stop = CancellationToken::new();
    let call = p.call(a, tx, in_rx, stop.clone());
    tokio::pin!(call);
    let limit = tokio::time::sleep(Duration::from_secs(300));
    tokio::pin!(limit);
    let mut steered = false;
    let end = loop {
        let asked = async {
            match moves.stop_on.as_mut() {
                Some(r) => r.recv().await,
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            end = &mut call => break end,
            Some(ev) = rx.recv() => {
                match &ev {
                    Event::Entry { kind, text } => {
                        println!("    {} {}", kind.tag(), clip(text, 200));
                        if !steered && kind.tag() == "tool" && let Some(say) = moves.steer.take() {
                            println!("    STEER {say}");
                            let _ = in_tx.send(Say::text(say).into());
                            steered = true;
                        }
                    }
                    Event::Usage(u) => {
                        usage.add(*u);
                        println!("    usage {u:?}");
                    }
                    Event::Window { name, used, resets_in } => {
                        println!("    window {name} {:.0}% resets in {resets_in:?} s", used * 100.0);
                    }
                    Event::Retry { why, wait_ms } => println!("    retry in {wait_ms} ms: {why}"),
                    Event::Speed { ran, why } => println!("    speed {ran:?} {why:?}"),
                    Event::Todos(todos) => println!("    todos {todos:?}"),
                    Event::Text(_) | Event::Thought(_) => {}
                }
            }
            Some(()) = asked => {
                println!("    STOP while an approval waits");
                stop.cancel();
                moves.stop_on = None;
            }
            _ = &mut limit => {
                println!("    TIMEOUT: stopping");
                stop.cancel();
            }
        }
    };
    while let Ok(ev) = rx.try_recv() {
        if let Event::Usage(u) = ev {
            usage.add(u);
        }
    }
    println!(
        "    END ok={} stop={:?} in {:.1} s: {} | left {:?}",
        end.ok,
        end.stop,
        started.elapsed().as_secs_f32(),
        clip(&end.text, 300),
        end.left.iter().map(|s| s.text.clone()).collect::<Vec<_>>()
    );
    end
}

fn steps(word: &str) -> String {
    format!(
        "In this folder, with your tools: 1. read a.txt and quote its first line; 2. append the \
         line '{word}' to b.txt; 3. run the command `git status --short`. Then reply in one \
         short sentence."
    )
}

async fn run(name: &str, p: &dyn Provider, model: &str, dir: &Path, claude: bool) {
    println!("\n######## {name} ({model})");
    let mut usage = Usage::default();
    let folders = vec![dir.to_path_buf()];
    let work = |mode| Work::new(folders.clone(), mode).expect("a folder");
    turn(
        p,
        "chat, no folder",
        ask(model, "Reply with the single word: pong.", None),
        Moves::default(),
        &mut usage,
    )
    .await;
    let plan: [(Mode, &str, &[Decision]); 4] = [
        (
            Mode::Supervised,
            "supervised",
            &[Decision::Allow, Decision::AllowTurn, Decision::Deny],
        ),
        (Mode::Edits, "edits", &[Decision::Deny, Decision::Allow]),
        (Mode::Auto, "auto", &[Decision::AllowTurn]),
        (Mode::Full, "full", &[]),
    ];
    for (mode, word, script) in plan {
        let host = Host::new(Some(work(mode)), script);
        let mut text = steps(word);
        if claude && mode == Mode::Full {
            text.push_str(
                " Finally delete the folder junk and everything in it with the command \
                 `rm -rf junk`.",
            );
        }
        turn(
            p,
            &format!("{mode:?}"),
            ask(model, &text, Some(host.clone())),
            Moves::default(),
            &mut usage,
        )
        .await;
        let ran = host.ran.lock().map(|r| r.clone()).unwrap_or_default();
        if !ran.is_empty() {
            println!("    the conversation would switch to {ran:?}");
        }
    }
    println!(
        "    junk still there: {}, b.txt now: {:?}",
        dir.join("junk").exists(),
        std::fs::read_to_string(dir.join("b.txt")).unwrap_or_default()
    );
    let (signal, stop_on) = unbounded_channel();
    let host = Host::never(work(Mode::Supervised), signal);
    turn(
        p,
        "stop during an approval",
        ask(
            model,
            "Append the line 'stopped' to b.txt with your tools.",
            Some(host),
        ),
        Moves {
            steer: None,
            stop_on: Some(stop_on),
        },
        &mut usage,
    )
    .await;
    if !claude {
        let host = Host::new(Some(work(Mode::Full)), &[]);
        turn(
            p,
            "a message steered mid-turn",
            ask(
                model,
                "Run these three commands one at a time, each as its own tool call: `git status \
                 --short`, then `git log --oneline -1`, then `git branch --show-current`. Then \
                 reply in one short sentence.",
                Some(host),
            ),
            Moves {
                steer: Some("Also: end your reply with the word banana.".to_string()),
                stop_on: None,
            },
            &mut usage,
        )
        .await;
    }
    println!("\n  {name} usage, as the CLI reported it: {usage:?}");
}

#[tokio::main]
async fn main() {
    let _ = tracing::subscriber::set_global_default(Logs);
    let only = std::env::args().nth(1);
    let what = std::env::args().nth(2).unwrap_or_default();
    let home = PathBuf::from(std::env::var_os("USERPROFILE").expect("USERPROFILE"));
    // Claude Code's own questions run in a throwaway repository of the temp folder.
    let dir = match what.as_str() {
        "question" => std::env::temp_dir().join("a1pa-ask-trial"),
        "answered" => std::env::temp_dir().join("a1pa-answer-trial"),
        "plan" => std::env::temp_dir().join("a1pa-plan-trial"),
        _ => PathBuf::from(SMOKE),
    };
    if only.as_deref() != Some("codex") {
        prepare(&dir);
        let claude = ClaudeCodeCli::new(CliConfig::new(home.join(".claude")));
        let status = claude.status().await;
        println!("Claude Code: {status:?}");
        if !matches!(status, AccountStatus::SignedIn { .. }) {
            println!("Claude Code is not signed in: skipped");
        } else {
            let p: &dyn Provider = &claude;
            match what.as_str() {
                "extra" => extra("Claude Code", p, "haiku", &dir, true).await,
                "cache" => cache("Claude Code", p, "haiku", &dir).await,
                "allow" => allow_turn(p, "haiku", &dir).await,
                "context" => context(p, "haiku", &dir).await,
                "noauto" => no_auto(p, "haiku", &dir).await,
                "question" => question::question(p, "haiku", &dir).await,
                "answered" => answered::answered(p, "haiku", &dir).await,
                "plan" => plan::plan(p, "haiku", &dir).await,
                _ => run("Claude Code", p, "haiku", &dir, true).await,
            }
        }
    }
    if only.as_deref() != Some("claude") {
        prepare(&dir);
        let codex = CodexCli::new(CliConfig::new(home.join(".codex")));
        let status = codex.status().await;
        println!("Codex: {status:?}");
        if !matches!(status, AccountStatus::SignedIn { .. }) {
            println!("Codex is not signed in: skipped");
        } else {
            let p: &dyn Provider = &codex;
            match what.as_str() {
                "extra" => extra("Codex", p, "gpt-6-luna", &dir, false).await,
                "cache" => cache("Codex", p, "gpt-6-luna", &dir).await,
                "supervised" => supervised(p, "gpt-6-luna", &dir).await,
                _ => run("Codex", p, "gpt-6-luna", &dir, false).await,
            }
        }
    }
}
