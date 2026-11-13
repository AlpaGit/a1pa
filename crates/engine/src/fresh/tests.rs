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
    /// A coding agent's, working in every mode in a conversation's folders; else a chat's.
    coding: bool,
}

impl Provider for Briefer {
    fn modes(&self, _model: &str) -> &'static [Mode] {
        match self.coding {
            true => &Mode::ALL,
            false => &[],
        }
    }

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
    start_with(dir, asks, reply, false)
}

/// `start`, its model a coding agent's (`coding`) or a chat's.
pub(crate) fn start_with(
    dir: &std::path::Path,
    asks: &Arc<Mutex<Vec<(Ask, bool)>>>,
    reply: &Arc<Mutex<String>>,
    coding: bool,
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
                    coding,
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
        let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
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
        let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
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
    for (name, fr, en) in said::WORDS {
        assert_eq!(holes(fr), holes(en), "{name}");
    }
}

/// The brief is a turn of a hidden branch at the conversation's end (its view, the instruction,
/// then the latest messages whole; no tool, in the foreground), told as it comes, cut at a line
/// within `MAX` when the model writes more; nothing is logged. A brief stopped says so, with no
/// reason.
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
    assert!(first_logged(&rt, &mut rx, &id).is_some(), "seeded");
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
        let last = texts.last().copied().unwrap_or_default();
        assert!(
            last.starts_with(&format!("{HEAD}{BRIEF}{LATEST}")),
            "{last}"
        );
        assert!(
            last.ends_with("user: We keep the public API as it is.\n\na1pa: Noted: the API stays."),
            "{last}"
        );
    }
    assert_eq!(e.snapshot(&id).map(|s| s.count), Some(2), "nothing logged");

    *reply.lock() = HOLD.into();
    e.fresh_brief(&id);
    // Asked, then stopped before it came.
    e.fresh_stop(&id);
    let got = briefed(&rt, &mut rx, &id);
    assert_eq!(got.last(), Some(&BriefUpdate::Failed(None)), "{got:?}");
}

/// A fresh start makes a conversation with the old one's folders, model and account, mode and
/// Smart-Compact, titled from the old one's title, opened by a note that names the old one and
/// holds the brief; the old one is left as it is and names the new one back from the list. An
/// empty brief makes nothing.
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
    e.set_mode(&old, Some(Mode::Plan));
    e.set_compact(&old, Some(false));
    e.set_review(&old, Some(false));
    e.set_auto_answers(&old, Some(true));
    e.seed(
        &old,
        vec![
            NewMsg::new(Kind::User, "Move the jobs to a worker."),
            NewMsg::new(Kind::Agent, "Done in src/worker.rs."),
        ],
    );
    assert!(first_logged(&rt, &mut rx, &old).is_some(), "seeded");
    let list = e.conversations();
    let before = list.iter().find(|m| m.id == old).cloned().unwrap();

    assert!(
        e.fresh_start(&old, "  \n ".into()).is_none(),
        "an empty brief"
    );
    let brief = "Decisions\n\nThe jobs run on a worker, so the interface never waits.";
    // As a message is sent: its blank lines first and its trailing blanks go.
    let new = e
        .fresh_start(&old, format!("\n\n{brief}\n  \n"))
        .expect("made");
    assert_eq!(new.carries_on.as_deref(), Some(old.as_str()));
    assert_eq!(new.folders, before.folders);
    assert_eq!(new.pick, before.pick);
    // Plan goes on, back to Edits; its plan stays with the old one.
    assert_eq!(new.mode, Some(Mode::Plan));
    assert_eq!(
        new.plan,
        Some(crate::plus::plan::PlanWait {
            back: Some(Mode::Edits),
            ready: None,
        })
    );
    assert_eq!(new.smart.on, Some(false));
    assert_eq!((new.review, new.auto_answers), (Some(false), Some(true)));
    // Titled at once from the old one, no model asked; a continuation of a continuation keeps one
    // head, and an untitled one is titled as any.
    let named = said::named("Worker plan");
    assert!(named.ends_with("Worker plan") && named.len() > "Worker plan".len());
    assert_eq!(new.title, named);
    assert_eq!(said::named(&named), named);
    assert_eq!(said::named("  "), "");
    assert_eq!(
        first_logged(&rt, &mut rx, &new.id),
        Some((Kind::Note, note("Worker plan", brief)))
    );
    // The interfaces read the note back, to show its head in their language.
    assert_eq!(
        read_note(&note("Worker plan", brief)),
        Some((Some("Worker plan"), brief))
    );
    assert_eq!(read_note(&note("", brief)), Some((None, brief)));
    assert_eq!(read_note("Key points: x"), None);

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

/// What a preview does with a brief: shown again only while it is written or written for the
/// conversation as it is now, written again never over words the user typed; cut to its bound
/// at a line, a code fence it opened closed.
#[test]
fn a_brief_shows_again_as_it_was_asked_and_is_bounded() {
    let mut b = Brief::asked(Some(4));
    assert!(b.shows(Some(9)) && !b.again(false), "being written");
    b.apply(BriefUpdate::Done("Decisions.".into()));
    assert!(
        b.shows(Some(4)) && !b.shows(Some(6)),
        "written for 4 messages"
    );
    assert!(b.again(false) && !b.again(true), "never over typed words");
    b.apply(BriefUpdate::Failed(None));
    assert!(
        b.shows(Some(4)) && !b.shows(Some(6)) && b.said().is_none(),
        "stopped, its words kept for 4 messages"
    );
    b.text.clear();
    assert!(!b.shows(Some(4)), "stopped before its first word");
    let fenced = format!("Files:\n```\n{}", "src/main.rs\n".repeat(MAX / 8));
    let cut = bounded(&fenced);
    assert!(
        cut.len() <= MAX && cut.ends_with("main.rs\n```"),
        "{}",
        &cut[cut.len() - 20..]
    );
}
