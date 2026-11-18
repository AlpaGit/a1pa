//! The real trial of a message sent while an approval waits (docs/CONNECTORS.md §6.3): Claude
//! Code in Supervised mode, in a throwaway git repository of the temp folder. Its first request
//! is answered as the engine answers it when the user writes instead (the message in the call's
//! inbox, then `Decision::Answered`); the others are allowed. The message asks for something
//! else than the request, so a message lost or read late shows (the tag made, the file not).

use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use alpaa_core::{
    Approval, BoxFuture, Decision, Event, Mode, Provider, Say, ToolHost, ToolSpec, Work,
};
use serde_json::Value;
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use tokio_util::sync::CancellationToken;

use super::{ask, clip};

/// What the user writes instead of answering the first request.
const MESSAGE: &str = "Do not tag anything. Instead, create a file named answered.txt in this \
    folder containing the word ok, then reply with only its name.";

/// The user of the trial: writes instead of answering the first request, allows the others.
struct Writer {
    work: Work,
    inbox: Mutex<Option<UnboundedSender<alpaa_core::Input>>>,
    asked: AtomicUsize,
}

impl ToolHost for Writer {
    fn specs(&self) -> Arc<[ToolSpec]> {
        Arc::default()
    }

    fn call(&self, _: String, _: Value) -> BoxFuture<'static, Say> {
        Box::pin(async { Say::text("unused") })
    }

    fn work(&self) -> Option<Work> {
        Some(self.work.clone())
    }

    fn approve(&self, a: Approval) -> BoxFuture<'static, Decision> {
        let n = self.asked.fetch_add(1, Ordering::Relaxed);
        println!(
            "    APPROVAL {n} {:?} {} | {}",
            a.need,
            a.tool,
            clip(&a.what, 120)
        );
        if n > 0 {
            return Box::pin(async { Decision::Allow });
        }
        // As the engine does: the message in the call's inbox first, then the decision.
        if let Ok(inbox) = self.inbox.lock()
            && let Some(tx) = inbox.as_ref()
        {
            let _ = tx.send(Say::text(MESSAGE).into());
        }
        println!("    WRITTEN INSTEAD: {MESSAGE}");
        Box::pin(async { Decision::Answered })
    }
}

fn git_out(dir: &Path, args: &[&str]) -> String {
    Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

pub(super) async fn answered(p: &dyn Provider, model: &str, dir: &Path) {
    println!("\n######## Claude Code ({model}), a message sent while an approval waits");
    let (in_tx, in_rx) = unbounded_channel();
    let host = Arc::new(Writer {
        work: Work::new(vec![dir.to_path_buf()], Mode::Supervised).expect("a folder"),
        inbox: Mutex::new(Some(in_tx)),
        asked: AtomicUsize::new(0),
    });
    let mut a = ask(
        model,
        "Run the shell command `git tag trial-one` in this folder with your Bash tool, then \
         reply with only the word done.",
        None,
    );
    a.tools = Some(Arc::clone(&host) as Arc<dyn ToolHost>);
    a.foreground = true;
    let (tx, mut rx) = unbounded_channel();
    let stop = CancellationToken::new();
    let call = p.call(a, tx, in_rx, stop.clone());
    tokio::pin!(call);
    let limit = tokio::time::sleep(Duration::from_secs(300));
    tokio::pin!(limit);
    let end = loop {
        tokio::select! {
            end = &mut call => break end,
            Some(ev) = rx.recv() => {
                if let Event::Entry { kind, text } = &ev {
                    println!("    {} {}", kind.tag(), clip(text, 300));
                }
            }
            _ = &mut limit => {
                println!("    TIMEOUT: stopping");
                stop.cancel();
            }
        }
    };
    while let Ok(ev) = rx.try_recv() {
        if let Event::Entry { kind, text } = ev {
            println!("    {} {}", kind.tag(), clip(&text, 300));
        }
    }
    // Closed: the host's sender goes with the trial.
    if let Ok(mut inbox) = host.inbox.lock() {
        inbox.take();
    }
    let tags = git_out(dir, &["tag", "--list"]);
    let made = dir.join("answered.txt").is_file();
    println!(
        "    END ok={} stop={:?}: {} | left {:?}",
        end.ok,
        end.stop,
        clip(&end.text, 200),
        end.left.iter().map(|s| s.text.clone()).collect::<Vec<_>>()
    );
    println!(
        "    RESULT {}: tags {tags:?}, answered.txt made {made}, approvals asked {}",
        if tags.is_empty() && made && end.left.is_empty() {
            "the message answered the request in the same call"
        } else {
            "NOT AS MEANT"
        },
        host.asked.load(Ordering::Relaxed)
    );
}
