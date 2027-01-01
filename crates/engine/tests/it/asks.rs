//! Conversations that write to each other, neither having started the other
//! (`alpaa_engine::subchats`, docs/MEMORY.md §7.2): who is told the end of whose turn.

use crate::common;
use std::sync::Arc;
use std::time::{Duration, Instant};

use alpaa_core::Kind;
use alpaa_engine::config::ConnectorKind;
use alpaa_engine::{Engine, EngineEvent, TurnState};
use common::*;
use futures::FutureExt;
use serde_json::json;
use tokio::sync::Notify;
use tokio::sync::mpsc::UnboundedReceiver;

const WITHIN: Duration = Duration::from_secs(20);

/// A turn's script, by its last line: "Ask <id>: <words>" writes `words` to that conversation
/// ("Ask to the end" with `when_done`) and replies what the tool answered; "Work" goes on until a
/// message reaches it, or `gate`. Whoever reads "Answer me." answers its writer by a message.
fn talking(gate: Arc<Notify>) -> Arc<Fake> {
    Fake::new(move |mut c: Call| {
        let gate = Arc::clone(&gate);
        async move {
            let mut text = turn_text(&c.ask);
            let tools = c.ask.tools.clone().unwrap();
            let last = text.lines().last().unwrap_or("").to_string();
            let asked = last
                .strip_prefix("Ask to the end ")
                .map(|r| (r, true))
                .or_else(|| last.strip_prefix("Ask ").map(|r| (r, false)));
            if let Some((rest, done)) = asked {
                let (id, words) = rest.split_once(": ").expect("an id and words");
                let input = json!({ "id": id, "text": words, "when_done": done });
                let said = tools.call("message_chat".into(), input).await;
                return reply(&c.events, &said.text);
            }
            if last == "Work" {
                text.clear();
                tokio::select! {
                    say = c.inbox.recv() => text = say.unwrap().text.clone(),
                    _ = gate.notified() => {}
                }
            }
            if text.ends_with("Answer me.") {
                let (_, from) = text.rsplit_once("] Chat ").expect("its writer");
                let id = from.split(' ').next().unwrap();
                let input = json!({ "id": id, "text": "Yes." });
                tools.call("message_chat".into(), input).await;
            }
            reply(&c.events, "over")
        }
        .boxed()
    })
}

struct Two {
    engine: Engine,
    rx: UnboundedReceiver<EngineEvent>,
    gate: Arc<Notify>,
    /// The one that asks, the one it writes to.
    from: String,
    to: String,
    _dir: tempfile::TempDir,
}

impl Two {
    fn new() -> Two {
        // It never ends by itself: each test delivers.
        alpaa_engine::subchats::tests_quiet(Duration::from_secs(3_600));
        let dir = tempfile::tempdir().unwrap();
        let gate = Arc::new(Notify::new());
        let fake = talking(Arc::clone(&gate));
        let (engine, rx) = engine(dir.path(), vec![("a", ConnectorKind::AnthropicApi, fake)]);
        let (from, to) = (engine.create().id, engine.create().id);
        Two {
            engine,
            rx,
            gate,
            from,
            to,
            _dir: dir,
        }
    }

    /// `id`'s turn ended, all it told on its way.
    async fn rests(&mut self, id: &str) {
        let idle = |e: &EngineEvent| matches!(e, EngineEvent::Turn { id: at, state: TurnState::Idle, .. } if at == id);
        until(&mut self.rx, WITHIN, idle).await;
    }

    async fn works(&mut self) {
        self.engine.send(&self.to, "Work".into());
        let to = self.to.clone();
        let running = |e: &EngineEvent| matches!(e, EngineEvent::Turn { id, state: TurnState::Running, .. } if *id == to);
        until(&mut self.rx, WITHIN, running).await;
    }

    /// `from` writes `words` to `to`: what the tool answered.
    async fn ask(&mut self, how: &str, words: &str) -> String {
        let (from, to) = (self.from.clone(), self.to.clone());
        self.engine.send(&from, format!("{how} {to}: {words}"));
        let mut answer = String::new();
        let replied = |e: &EngineEvent| match e {
            EngineEvent::Logged { id, roots } if *id == from => roots
                .iter()
                .find(|r| r.kind == Kind::Agent)
                .map(|r| answer = r.text.clone())
                .is_some(),
            _ => false,
        };
        until(&mut self.rx, WITHIN, replied).await;
        self.rests(&from).await;
        answer
    }

    /// What waits in `id`'s mail, once there is as much as `n`.
    async fn mail(&self, id: &str, n: usize) -> Vec<String> {
        let end = Instant::now() + WITHIN;
        loop {
            let metas = self.engine.conversations();
            let m = metas.iter().find(|m| m.id == id).unwrap();
            if m.mail.len() >= n {
                return m.mail.iter().map(|x| x.text.clone()).collect();
            }
            assert!(Instant::now() < end, "{n} mail for {id}: {:?}", m.mail);
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }

    /// `id` reads its mail in a turn, which ends.
    async fn reads(&mut self, id: &str) {
        self.mail(id, 1).await;
        alpaa_engine::subchats::tests_deliver(&self.engine, id);
        self.rests(id).await;
    }

    /// What follows each turn's end is done.
    async fn told(&self) {
        let end = Instant::now() + WITHIN;
        while !self.engine.working().turns.is_empty() {
            assert!(Instant::now() < end, "a turn's end is still being told");
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }

    /// No one waits for anyone, and nothing is on its way: every turn's end was told.
    async fn quiet(&self) {
        self.told().await;
        for m in self.engine.conversations() {
            assert_eq!(m.answer_to, [""; 0], "{}", m.id);
            // Logged already, on its way out of the meta.
            let waits: Vec<_> = m.mail.iter().filter(|x| x.at.is_none()).collect();
            assert!(waits.is_empty(), "{waits:?}");
        }
    }
}

/// Written to while it works on something else, a conversation answers by a message if it has
/// to; the end of its turn is told to no one, nor the end of the turn its answer opens.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_question_to_one_at_work_brings_its_answer_never_the_end_of_its_turn() {
    for words in ["For you to know.", "Answer me."] {
        let mut two = Two::new();
        let (from, to) = (two.from.clone(), two.to.clone());
        two.works().await;
        let said = two.ask("Ask", words).await;
        assert!(
            said.contains("You are not told when its turn ends"),
            "{said}"
        );
        let got = two.mail(&to, 1).await;
        let head = format!("Chat {from} writes to you while you work; if there is something");
        assert!(got[0].contains(&head), "{got:?}");
        two.reads(&to).await;
        if words == "Answer me." {
            let got = two.mail(&from, 1).await;
            assert_eq!(got.len(), 1, "{got:?}");
            assert!(got[0].ends_with("answers you:\n\nYes."), "{got:?}");
            two.reads(&from).await;
        }
        two.quiet().await;
        two.engine.shutdown();
    }
}

/// Written to at rest, or at work with a message its turn never read, a conversation answers in
/// the turn that message opens: its end is told, once. An answer sent meanwhile stands for it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_question_that_opens_a_turn_is_told_its_end_once() {
    for (at_work, words) in [
        (false, "Look into it."),
        (true, "Look into it."),
        (false, "Answer me."),
        (true, "Answer me."),
    ] {
        let mut two = Two::new();
        let (from, to) = (two.from.clone(), two.to.clone());
        if at_work {
            two.works().await;
        }
        let said = two.ask("Ask", words).await;
        assert_eq!(
            said.contains("Its next report reaches you"),
            !at_work,
            "{said}"
        );
        if at_work {
            two.gate.notify_one();
            two.rests(&to).await;
        }
        two.reads(&to).await;
        let got = two.mail(&from, 1).await;
        assert_eq!(got.len(), 1, "{got:?}");
        let end = match words {
            "Answer me." => "answers you:\n\nYes.",
            _ => "finished its turn. Its last reply:\n\nover",
        };
        assert!(got[0].ends_with(end), "{got:?}");
        two.reads(&from).await;
        two.quiet().await;
        two.engine.shutdown();
    }
}

/// Whoever wants the end of a turn at work asks for it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_end_of_a_turn_at_work_is_told_to_the_one_that_asks_for_it() {
    let mut two = Two::new();
    let (from, to) = (two.from.clone(), two.to.clone());
    two.works().await;
    let said = two.ask("Ask to the end", "For you to know.").await;
    assert!(said.contains("Its next report reaches you"), "{said}");
    two.reads(&to).await;
    let got = two.mail(&from, 1).await;
    assert!(got[0].contains("finished its turn."), "{got:?}");
    two.reads(&from).await;
    two.quiet().await;
    two.engine.shutdown();
}

/// A turn something else opened while the question was on its way: over before it came, it says
/// nothing of it, and the one the question opens answers; still at work, it takes the question,
/// and its end is told.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_turn_opened_by_something_else_never_answers_for_the_question() {
    for over in [true, false] {
        let mut two = Two::new();
        let (from, to) = (two.from.clone(), two.to.clone());
        // Open already: opening it would hand it its mail at once.
        two.works().await;
        two.gate.notify_one();
        two.rests(&to).await;
        two.told().await;
        let said = two.ask("Ask", "Look into it.").await;
        assert!(said.contains("Its next report reaches you"), "{said}");
        two.works().await;
        if over {
            two.gate.notify_one();
            two.rests(&to).await;
            two.told().await;
            assert_eq!(two.mail(&from, 0).await, [""; 0]);
        }
        two.reads(&to).await;
        let got = two.mail(&from, 1).await;
        assert_eq!(got.len(), 1, "{got:?}");
        assert!(got[0].contains("finished its turn."), "{got:?}");
        two.reads(&from).await;
        two.quiet().await;
        two.engine.shutdown();
    }
}
