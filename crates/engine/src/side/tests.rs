use std::sync::Arc;
use std::time::Duration;

use alpaa_core::{Ask, Kind, Provider};
use alpaa_memory::NewMsg;
use parking_lot::Mutex;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio_util::sync::CancellationToken;

use super::*;
use crate::config::Paths;
use crate::demo::{self, DemoProvider};
use crate::{EngineEvent, Options};

/// A model hearing each call it is asked (and whether it had tools), answering at once: a
/// compaction with a short line, anything else with a short reply in two pieces; a turn whose
/// messages end with `HOLD` never answers (until the call is dropped).
struct Heard {
    asks: Arc<Mutex<Vec<(Ask, bool)>>>,
}

const HOLD: &str = "[hold]";

impl Provider for Heard {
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
        _inbox: UnboundedReceiver<alpaa_core::Input>,
        _stop: CancellationToken,
    ) -> alpaa_core::BoxFuture<'static, alpaa_core::End> {
        let turn = ask
            .blocks
            .last()
            .is_some_and(|b| b.text.starts_with(crate::chat::HEAD));
        let tools = ask.tools.is_some();
        let held = turn && ask.blocks.last().is_some_and(|b| b.text.ends_with(HOLD));
        self.asks.lock().push((
            Ask {
                pick: ask.pick.clone(),
                system: Arc::clone(&ask.system),
                blocks: ask.blocks.clone(),
                imgs: Vec::new(),
                tools: None,
                foreground: ask.foreground,
            },
            tools,
        ));
        Box::pin(async move {
            if held {
                futures::future::pending::<()>().await;
            }
            if !turn {
                return alpaa_core::End::ok("A line.");
            }
            for piece in ["On ", "Thursday."] {
                let _ = events.send(alpaa_core::Event::Text(piece.into()));
            }
            let _ = events.send(alpaa_core::Event::Entry {
                kind: Kind::Agent,
                text: "On Thursday.".into(),
            });
            alpaa_core::End::ok("On Thursday.")
        })
    }
}

fn start(
    dir: &std::path::Path,
    asks: &Arc<Mutex<Vec<(Ask, bool)>>>,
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
    let asks = Arc::clone(asks);
    let (e, rx) = Engine::start_on(
        rt.handle().clone(),
        Options {
            paths: Paths::in_dir(dir),
            factory: Arc::new(move |_, _| {
                Some(Arc::new(Heard {
                    asks: Arc::clone(&asks),
                }) as Arc<dyn Provider>)
            }),
            pricer: Arc::new(|_, _| 0),
            features: Default::default(),
        },
    );
    // A side question reads the view a1pa's summaries make, off by default
    // (docs/MEMORY.md §9 bis).
    e.set_smart_compact(true);
    (rt, e, rx)
}

/// The side chat's updates for `id` until `done` says so (or 10 s).
fn until(
    rt: &tokio::runtime::Runtime,
    rx: &mut UnboundedReceiver<EngineEvent>,
    id: &str,
    done: impl Fn(&SideUpdate) -> bool,
) -> Vec<SideUpdate> {
    rt.block_on(async {
        let mut out = Vec::new();
        let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
        while let Ok(Some(ev)) = tokio::time::timeout_at(deadline, rx.recv()).await {
            if let EngineEvent::Side { id: of, update } = ev
                && of == id
            {
                let end = done(&update);
                out.push(update);
                if end {
                    break;
                }
            }
        }
        out
    })
}

/// The text of the first message of the user's logged in `id` from now (or empty after 10 s).
fn logged(
    rt: &tokio::runtime::Runtime,
    rx: &mut UnboundedReceiver<EngineEvent>,
    id: &str,
) -> String {
    rt.block_on(async {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
        while let Ok(Some(ev)) = tokio::time::timeout_at(deadline, rx.recv()).await {
            if let EngineEvent::Logged { id: of, roots } = ev
                && of == id
                && let Some(r) = roots.into_iter().find(|r| r.kind == Kind::User)
            {
                return r.text;
            }
        }
        String::new()
    })
}

/// Whether a call heard is a side question (or a turn): its messages after `HEAD`, no tool.
fn side(a: &Ask) -> bool {
    a.blocks
        .last()
        .is_some_and(|b| b.text.starts_with(crate::chat::HEAD))
}

fn answered(u: &SideUpdate) -> bool {
    matches!(u, SideUpdate::Kept(k) if k.last().is_some_and(|a| !a.a.is_empty()))
}

/// A side question is a turn of a hidden branch at the conversation's end: the turn's system
/// prompt, the view with what the conversation said, the question last, no tool; its answer
/// streams and is kept beside the conversation, which logs nothing. A second question carries
/// the first exchange. Brought back, the last exchange is a message of the user's and leaves
/// the side chat; a new engine on the same folder finds what was kept.
#[test]
fn a_side_question_reads_the_conversation_and_changes_nothing_until_brought_back() {
    let dir = tempfile::tempdir().unwrap();
    let asks = Arc::new(Mutex::new(Vec::new()));
    let (rt, e, mut rx) = start(dir.path(), &asks);
    e.add_connector(demo::connector());
    let id = e.create().id;
    e.seed(
        &id,
        vec![
            NewMsg::new(Kind::User, "Our release ships on a Thursday."),
            NewMsg::new(Kind::Agent, "Noted: Thursdays."),
        ],
    );
    e.side_ask(&id, "  Which day again?  ".into());
    let got = until(&rt, &mut rx, &id, answered);
    assert!(
        matches!(&got[0], SideUpdate::Kept(k) if k.len() == 1 && k[0].q == "Which day again?" && k[0].a.is_empty()),
        "{got:?}"
    );
    assert!(
        got.iter().any(|u| matches!(u, SideUpdate::Text { .. })),
        "{got:?}"
    );
    {
        let asks = asks.lock();
        let (ask, tools) = asks.iter().rev().find(|(a, _)| side(a)).expect("one call");
        assert!(!tools, "a side question has no tool");
        // No tool, yet no compaction: the user waits on it, so it takes a turn's lane and a
        // refusal is told, never waited out as an outage.
        assert!(ask.foreground, "a side question is in the foreground");
        assert!(
            asks.iter().all(|(a, t)| side(a) || *t || !a.foreground),
            "compactions stay in the background"
        );
        assert_eq!(*ask.system, *e.inner.system(&id));
        let texts: Vec<&str> = ask.blocks.iter().map(|b| b.text.as_str()).collect();
        assert!(
            texts.iter().any(|t| t.contains("ships on a Thursday")),
            "{texts:?}"
        );
        let last = texts.last().copied().unwrap_or_default();
        assert!(last.starts_with(crate::chat::HEAD) && last.ends_with("Which day again?"));
        // Its state, after the view, says it is a turn, as a turn's does.
        let state = texts[texts.len() - 2];
        assert!(
            state.ends_with("This is a turn, not a compaction.\n\n"),
            "{state:?}"
        );
    }
    assert_eq!(e.snapshot(&id).map(|s| s.count), Some(2), "nothing logged");

    e.side_ask(&id, "And the hour?".into());
    until(
        &rt,
        &mut rx,
        &id,
        |u| matches!(u, SideUpdate::Kept(k) if k.len() == 2 && !k[1].a.is_empty()),
    );
    let last = asks
        .lock()
        .iter()
        .rev()
        .find(|(a, _)| side(a))
        .and_then(|(a, _)| a.blocks.last().map(|b| b.text.clone()));
    let last = last.unwrap_or_default();
    assert!(
        last.contains("Which day again?") && last.ends_with("And the hour?"),
        "{last}"
    );

    e.side_bring(&id);
    let got = until(
        &rt,
        &mut rx,
        &id,
        |u| matches!(u, SideUpdate::Kept(k) if k.len() == 1),
    );
    assert!(!got.is_empty());
    let brought = logged(&rt, &mut rx, &id);
    assert!(brought.starts_with("And the hour?\n\n> "), "{brought}");

    // Kept on disk, beside the conversation, until cleared.
    let file = Paths::in_dir(dir.path())
        .conversations()
        .join(&id)
        .join("side.json");
    e.inner.saver.flush();
    let on_disk: Vec<Aside> = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(on_disk.len(), 1);
    assert_eq!(on_disk[0].q, "Which day again?");
    e.side_clear(&id);
    let got = until(
        &rt,
        &mut rx,
        &id,
        |u| matches!(u, SideUpdate::Kept(k) if k.is_empty()),
    );
    assert!(!got.is_empty());
    e.inner.saver.flush();
    assert!(!file.exists(), "an empty side chat has no file");

    // Smart-Compact off, no prompt tells turns from compactions: the state says nothing of them.
    e.set_compact(&id, Some(false));
    e.side_ask(&id, "Which day, off?".into());
    until(&rt, &mut rx, &id, answered);
    // That question's own call: the turn the brought message started reads as one too, and may
    // be asked after it (it waits for its summaries first).
    let state = asks
        .lock()
        .iter()
        .rev()
        .find(|(a, _)| {
            side(a)
                && a.blocks
                    .last()
                    .is_some_and(|b| b.text.ends_with("Which day, off?"))
        })
        .map(|(a, _)| a.blocks[a.blocks.len() - 2].text.clone())
        .unwrap_or_default();
    assert!(
        state.starts_with("Now: ") && !state.contains("compaction"),
        "{state:?}"
    );
}

/// A fresh start's brief, with Smart-Compact off, reads as much history as half the model's
/// window holds, up to the handoff's largest, never less than the settings say.
#[test]
fn a_brief_reads_the_widest_history_the_window_holds() {
    assert_eq!(ask::widest(16_000, 200_000), 64_000);
    assert_eq!(
        ask::widest(16_000, 0),
        49_152,
        "a window not told is a small one"
    );
    assert_eq!(ask::widest(16_000, 8_192), 16_000, "the settings' at least");
}

/// An exchange brought back reads as the user's question, then the answer quoted.
#[test]
fn an_exchange_brought_back_quotes_its_answer() {
    let a = Aside {
        q: " Why? ".into(),
        a: "Because.\n\nThat is all.".into(),
        at: 1,
    };
    assert_eq!(a.message(), "Why?\n\n> Because.\n>\n> That is all.");
}

/// A conversation to ask beside, two messages in.
fn seeded(e: &Engine) -> String {
    e.add_connector(demo::connector());
    let id = e.create().id;
    e.seed(
        &id,
        vec![
            NewMsg::new(Kind::User, "Our release ships on a Thursday."),
            NewMsg::new(Kind::Agent, "Noted: Thursdays."),
        ],
    );
    id
}

/// Stopped before a word came, a question leaves the side chat and comes back to its field,
/// with no failure to tell; asked again while another is answered, the first one vanishes
/// without coming back (the user replaced it), and the second is answered. Cleared while it is
/// answered, a question does not come back either, and the undo brings back what was answered.
#[test]
fn a_side_question_stopped_comes_back_and_one_replaced_vanishes() {
    let dir = tempfile::tempdir().unwrap();
    let asks = Arc::new(Mutex::new(Vec::new()));
    let (rt, e, mut rx) = start(dir.path(), &asks);
    let id = seeded(&e);

    e.side_ask(&id, format!("Which day? {HOLD}"));
    until(
        &rt,
        &mut rx,
        &id,
        |u| matches!(u, SideUpdate::Kept(k) if k.len() == 1),
    );
    e.side_stop(&id);
    let got = until(&rt, &mut rx, &id, |u| matches!(u, SideUpdate::Back { .. }));
    assert!(
        got.iter()
            .any(|u| matches!(u, SideUpdate::Kept(k) if k.is_empty())),
        "{got:?}"
    );
    assert_eq!(
        got.last(),
        Some(&SideUpdate::Back {
            question: format!("Which day? {HOLD}"),
            why: None
        })
    );

    e.side_ask(&id, format!("First? {HOLD}"));
    until(
        &rt,
        &mut rx,
        &id,
        |u| matches!(u, SideUpdate::Kept(k) if k.len() == 1),
    );
    e.side_ask(&id, "Second?".into());
    let got = until(
        &rt,
        &mut rx,
        &id,
        |u| matches!(u, SideUpdate::Kept(k) if k.len() == 1 && !k[0].a.is_empty()),
    );
    assert!(
        !got.iter().any(|u| matches!(u, SideUpdate::Back { .. })),
        "a question replaced does not come back: {got:?}"
    );
    let Some(SideUpdate::Kept(kept)) = got.last() else {
        panic!("{got:?}");
    };
    assert_eq!(kept.len(), 1, "{kept:?}");
    assert_eq!(kept[0].q, "Second?");
    assert_eq!(kept[0].a, "On Thursday.");

    e.side_ask(&id, format!("Third? {HOLD}"));
    until(
        &rt,
        &mut rx,
        &id,
        |u| matches!(u, SideUpdate::Kept(k) if k.len() == 2),
    );
    e.side_clear(&id);
    e.side_restore(&id);
    let got = until(
        &rt,
        &mut rx,
        &id,
        |u| matches!(u, SideUpdate::Kept(k) if k.len() == 1),
    );
    assert!(
        !got.iter().any(|u| matches!(u, SideUpdate::Back { .. })),
        "a question cleared does not come back: {got:?}"
    );
    let Some(SideUpdate::Kept(kept)) = got.last() else {
        panic!("{got:?}");
    };
    assert_eq!(kept[0].q, "Second?");
}

/// An exchange left without an answer by an earlier run (a1pa closed while it was written) is
/// left out when the side chat is read again: no call answers it any more.
#[test]
fn an_exchange_cut_by_an_earlier_run_is_left_out() {
    let dir = tempfile::tempdir().unwrap();
    let asks = Arc::new(Mutex::new(Vec::new()));
    let (rt, e, mut rx) = start(dir.path(), &asks);
    let id = seeded(&e);
    let file = Paths::in_dir(dir.path())
        .conversations()
        .join(&id)
        .join("side.json");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let before = vec![
        Aside {
            q: "Which day?".into(),
            a: "Thursday.".into(),
            at: 1,
        },
        Aside {
            q: "And the hour?".into(),
            a: String::new(),
            at: 2,
        },
    ];
    std::fs::write(&file, serde_json::to_vec(&before).unwrap()).unwrap();
    e.side_chat(&id);
    let got = until(&rt, &mut rx, &id, |u| matches!(u, SideUpdate::Kept(_)));
    assert_eq!(got, vec![SideUpdate::Kept(before[..1].to_vec())]);
}

/// Cleared, then cleared again after a new exchange: undone twice, the latest first, both come
/// back in the order they were asked.
#[test]
fn clearings_undone_come_back_in_their_order() {
    let dir = tempfile::tempdir().unwrap();
    let asks = Arc::new(Mutex::new(Vec::new()));
    let (rt, e, mut rx) = start(dir.path(), &asks);
    let id = seeded(&e);
    for q in ["One?", "Two?"] {
        e.side_ask(&id, q.into());
        until(&rt, &mut rx, &id, answered);
        e.side_clear(&id);
        until(
            &rt,
            &mut rx,
            &id,
            |u| matches!(u, SideUpdate::Kept(k) if k.is_empty()),
        );
    }
    e.side_restore(&id);
    e.side_restore(&id);
    let got = until(
        &rt,
        &mut rx,
        &id,
        |u| matches!(u, SideUpdate::Kept(k) if k.len() == 2),
    );
    let Some(SideUpdate::Kept(kept)) = got.last() else {
        panic!("{got:?}");
    };
    let asked: Vec<&str> = kept.iter().map(|a| a.q.as_str()).collect();
    assert_eq!(asked, ["One?", "Two?"]);
}
