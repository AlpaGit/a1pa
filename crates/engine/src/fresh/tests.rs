use std::sync::Arc;
use std::time::Duration;

use alpaa_core::{Ask, Kind, Mode, Provider};
use alpaa_memory::NewMsg;
use parking_lot::Mutex;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio_util::sync::CancellationToken;

use super::*;
use crate::config::Paths;
use crate::demo::{self, DemoProvider};
use crate::{EngineEvent, Options};

/// A brief that never comes (until the call is dropped).
pub(crate) const HOLD: &str = "[hold]";

/// A model hearing each call, answering a turn of a hidden branch with `reply` in two pieces (or
/// never, for `HOLD`), anything else (a compaction) with a short line.
pub(crate) struct Briefer {
    asks: Arc<Mutex<Vec<(Ask, bool)>>>,
    reply: Arc<Mutex<String>>,
}

impl Provider for Briefer {
    fn caps(&self, model: &str) -> alpaa_core::Caps {
        DemoProvider {
            pace: Duration::from_millis(1),
        }
        .caps(model)
    }

    fn call(
        &self,
        ask: Ask,
        events: tokio::sync::mpsc::UnboundedSender<alpaa_core::Event>,
        _inbox: UnboundedReceiver<alpaa_core::Say>,
        _stop: CancellationToken,
    ) -> alpaa_core::BoxFuture<'static, alpaa_core::End> {
        let aside = ask.blocks.last().is_some_and(|b| b.text.starts_with(HEAD));
        let reply = self.reply.lock().clone();
        self.asks.lock().push((
            Ask {
                pick: ask.pick.clone(),
                system: Arc::clone(&ask.system),
                blocks: ask.blocks.clone(),
                imgs: Vec::new(),
                tools: None,
                foreground: ask.foreground,
            },
            ask.tools.is_some(),
        ));
        Box::pin(async move {
            if !aside {
                return alpaa_core::End::ok("A line.");
            }
            if reply == HOLD {
                futures::future::pending::<()>().await;
            }
            // A turn's reply is logged as the agent's; a brief's is only read.
            let _ = events.send(alpaa_core::Event::Entry {
                kind: Kind::Agent,
                text: reply.clone(),
            });
            let half = reply.len() / 2;
            let half = (0..=half)
                .rev()
                .find(|&i| reply.is_char_boundary(i))
                .unwrap_or(0);
            for piece in [&reply[..half], &reply[half..]] {
                let _ = events.send(alpaa_core::Event::Text(piece.into()));
            }
            alpaa_core::End::ok(&reply)
        })
    }
}

pub(crate) fn start(
    dir: &std::path::Path,
    asks: &Arc<Mutex<Vec<(Ask, bool)>>>,
    reply: &Arc<Mutex<String>>,
) -> (
    tokio::runtime::Runtime,
    Engine,
    UnboundedReceiver<EngineEvent>,
) {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let (asks, reply) = (Arc::clone(asks), Arc::clone(reply));
    let (e, rx) = Engine::start_on(
        rt.handle().clone(),
        Options {
            paths: Paths::in_dir(dir),
            factory: Arc::new(move |_, _| {
                Some(Arc::new(Briefer {
                    asks: Arc::clone(&asks),
                    reply: Arc::clone(&reply),
                }) as Arc<dyn Provider>)
            }),
            pricer: Arc::new(|_, _| 0),
            features: Default::default(),
        },
    );
    (rt, e, rx)
}

/// The brief's updates for `id` until it is whole or fails (or 10 s).
fn briefed(
    rt: &tokio::runtime::Runtime,
    rx: &mut UnboundedReceiver<EngineEvent>,
    id: &str,
) -> Vec<BriefUpdate> {
    rt.block_on(async {
        let mut out = Vec::new();
        let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
        while let Ok(Some(ev)) = tokio::time::timeout_at(deadline, rx.recv()).await {
            if let EngineEvent::Brief { id: of, update } = ev
                && of == id
            {
                let end = !matches!(update, BriefUpdate::Text(_));
                out.push(update);
                if end {
                    break;
                }
            }
        }
        out
    })
}

/// The first message logged in `id` from now (or None after 10 s).
fn first_logged(
    rt: &tokio::runtime::Runtime,
    rx: &mut UnboundedReceiver<EngineEvent>,
    id: &str,
) -> Option<(Kind, String)> {
    rt.block_on(async {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
        while let Ok(Some(ev)) = tokio::time::timeout_at(deadline, rx.recv()).await {
            if let EngineEvent::Logged { id: of, roots } = ev
                && of == id
                && let Some(r) = roots.into_iter().next()
            {
                return Some((r.kind, r.text));
            }
        }
        None
    })
}

#[test]
fn every_word_has_the_same_holes_in_both_languages() {
    let holes = |s: &'static str| -> Vec<&'static str> {
        s.split('{')
            .skip(1)
            .filter_map(|r| r.split('}').next())
            .collect()
    };
    for (name, fr, en) in said::ALL {
        assert_eq!(holes(fr), holes(en), "{name}");
    }
}

/// The brief is a turn of a hidden branch at the conversation's end (its view, the instruction
/// last, no tool, in the foreground), told as it comes, cut at a line within `MAX` when the
/// model writes more; nothing is logged. A brief stopped says so, with no reason.
#[test]
fn a_brief_reads_the_conversation_is_bounded_and_logs_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let asks = Arc::new(Mutex::new(Vec::new()));
    // Far more than asked: some 40 KB of lines.
    let long: String = (0..2000)
        .map(|i| format!("Line {i} of the brief.\n"))
        .collect();
    let reply = Arc::new(Mutex::new(long));
    let (rt, e, mut rx) = start(dir.path(), &asks, &reply);
    e.add_connector(demo::connector());
    let id = e.create().id;
    e.seed(
        &id,
        vec![
            NewMsg::new(Kind::User, "We keep the public API as it is."),
            NewMsg::new(Kind::Agent, "Noted: the API stays."),
        ],
    );
    e.fresh_brief(&id);
    let got = briefed(&rt, &mut rx, &id);
    let Some(BriefUpdate::Done(brief)) = got.last() else {
        panic!("{got:?}");
    };
    assert!(brief.len() <= MAX, "{}", brief.len());
    assert!(brief.starts_with("Line 0 ") && brief.ends_with("of the brief."));
    {
        let asks = asks.lock();
        let (ask, tools) = asks
            .iter()
            .rev()
            .find(|(a, _)| a.blocks.last().is_some_and(|b| b.text.starts_with(HEAD)))
            .expect("the brief's call");
        assert!(!tools && ask.foreground);
        assert_eq!(*ask.system, *e.inner.system(&id));
        let texts: Vec<&str> = ask.blocks.iter().map(|b| b.text.as_str()).collect();
        assert!(texts.iter().any(|t| t.contains("public API as it is")));
        assert_eq!(
            texts.last().copied(),
            Some(format!("{HEAD}{BRIEF}").as_str())
        );
    }
    assert_eq!(e.snapshot(&id).map(|s| s.count), Some(2), "nothing logged");

    *reply.lock() = HOLD.into();
    e.fresh_brief(&id);
    // Asked, then stopped before it came.
    rt.block_on(async { tokio::time::sleep(Duration::from_millis(50)).await });
    e.fresh_stop(&id);
    let got = briefed(&rt, &mut rx, &id);
    assert_eq!(got.last(), Some(&BriefUpdate::Failed(None)), "{got:?}");
}

/// A fresh start makes a conversation with the old one's folders, model and account, mode and
/// Smart-Compact, opened by a note that names the old one and holds the brief; the old one is
/// left as it is and names the new one back from the list. An empty brief makes nothing.
#[test]
fn a_fresh_start_carries_the_settings_and_links_both_ways() {
    let dir = tempfile::tempdir().unwrap();
    let asks = Arc::new(Mutex::new(Vec::new()));
    let reply = Arc::new(Mutex::new(String::new()));
    let (rt, e, mut rx) = start(dir.path(), &asks, &reply);
    e.add_connector(demo::connector());
    let folder = dir.path().join("work");
    std::fs::create_dir_all(&folder).unwrap();
    let old = e.create_in(vec![folder.clone()]).id;
    e.rename(&old, "Worker plan".into());
    e.set_mode(&old, Some(Mode::Edits));
    e.set_compact(&old, Some(false));
    e.seed(
        &old,
        vec![
            NewMsg::new(Kind::User, "Move the jobs to a worker."),
            NewMsg::new(Kind::Agent, "Done in src/worker.rs."),
        ],
    );
    let list = e.conversations();
    let before = list.iter().find(|m| m.id == old).cloned().unwrap();

    assert!(
        e.fresh_start(&old, "  \n ".into()).is_none(),
        "an empty brief"
    );
    let brief = "Decisions\n\nThe jobs run on a worker, so the interface never waits.";
    let new = e.fresh_start(&old, format!("  {brief}\n")).expect("made");
    assert_eq!(new.carries_on.as_deref(), Some(old.as_str()));
    assert_eq!(new.folders, before.folders);
    assert_eq!(new.pick, before.pick);
    assert_eq!(new.mode, Some(Mode::Edits));
    assert_eq!(new.smart.on, Some(false));
    assert!(new.title.is_empty(), "named by its first message, as any");
    assert_eq!(
        first_logged(&rt, &mut rx, &new.id),
        Some((Kind::Note, note("Worker plan", brief)))
    );
    assert!(note("Worker plan", brief).contains("\"Worker plan\""));

    let list = e.conversations();
    assert_eq!(
        next_of(&list, &old).map(|m| m.id.as_str()),
        Some(new.id.as_str())
    );
    // As it was (where its Smart-Compact went off is noted as its memory opens, on its own).
    let mut after = list.iter().find(|m| m.id == old).cloned().unwrap();
    let mut before = before;
    (after.smart.turned, before.smart.turned) = (Vec::new(), Vec::new());
    assert_eq!(after, before, "the old one as it was");
    assert_eq!(e.snapshot(&old).map(|s| s.count), Some(2));
    // Its link goes with it to the trash.
    e.trash(&new.id);
    assert!(next_of(&e.conversations(), &old).is_none());
}
