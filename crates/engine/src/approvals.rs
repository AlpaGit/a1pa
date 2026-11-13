//! The approvals a conversation's coding agent waits on (docs/CONNECTORS.md §6.3): asked by a
//! CLI's own tools, shown by every front end (the window, a terminal: `EngineEvent::Approval`),
//! answered by the first of them to answer (`Engine::answer`); the others see it resolved
//! (`EngineEvent::Approved`). A request the CLI takes back, or a call that ends or is stopped,
//! resolves it with no answer: its card goes away.
//!
//! A message the user sends while a card waits answers it (`Decision::Answered`): the request is
//! declined, the message goes to the same call. Only the cards the sending interface saw take a
//! message (it names them: shown 1.5 s and 1.5 s without a keystroke there), only the running
//! call's, and only those shown for `GUARD` at least here too: a card that appears as the user
//! types never takes their Enter (AGENTS.md §3, "Focus"), and a message that names none (a
//! queued one, one sent again or from an outbox, one a1pa sends for a gesture) answers none.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use alpaa_core::{Approval, BoxFuture, Decision};
use parking_lot::Mutex;
use tokio::sync::oneshot;

use crate::events::EngineEvent;

/// How long a card shows before a message the user sends answers it: one that came while they
/// typed is not what their Enter meant.
const GUARD: Duration = Duration::from_millis(1500);

/// Set by tests: a card takes a message as soon as it shows (no test waits for real).
static NO_GUARD: AtomicBool = AtomicBool::new(false);

/// Tests only: a card waiting takes the user's message at once, without `GUARD`.
#[doc(hidden)]
pub fn tests_without_card_guard() {
    NO_GUARD.store(true, Ordering::Relaxed);
}

/// What waits, by conversation and the CLI's id for the request.
#[derive(Default)]
pub(crate) struct Approvals {
    pending: Mutex<HashMap<Key, Pending>>,
    next: AtomicU64,
    /// The call each conversation runs now, by its number (`asker`): the requests a message
    /// answers. A process kept for its work after its call (an earlier number) is not.
    running: Mutex<HashMap<String, u64>>,
    /// Answers given before their request, by conversation: the user answered the approvals a
    /// turn cut by a restart waited on (`resume::ask_again`), and the turn that goes on asks
    /// them again. Each one answers the first request of the same tool and action, once, and
    /// they go when that turn ends (`forget`).
    given: Mutex<HashMap<String, Vec<Given>>>,
    /// The cards the next message a conversation's call takes answers, by conversation: named
    /// by the interface that sent it (`mark`), declined when the call takes it
    /// (`answer_by_message`), forgotten when the turn ends.
    marked: Mutex<HashMap<String, Vec<String>>>,
}

/// A request waiting: the ask's own number (a request asked again under the same id replaces
/// the first, whose withdrawal leaves the new one be), where the answer goes, the call that
/// asked it (None: a turn cut by a restart, asked again), and when it was asked.
struct Pending {
    nonce: u64,
    tx: oneshot::Sender<Decision>,
    asker: Option<u64>,
    at: Instant,
}

/// An answer given before its request: the tool, the action, the decision.
pub(crate) type Given = (String, String, Decision);

/// A request: its conversation, and the CLI's id for it.
type Key = (String, String);

/// Where a resolution is told: the engine's events.
pub(crate) type Tell = Arc<dyn Fn(EngineEvent) + Send + Sync>;

impl Approvals {
    /// A new call of conversation `chat`, by its number: the one running now, whose requests a
    /// message of the user's answers.
    pub(crate) fn asker(&self, chat: &str) -> u64 {
        let n = self.next.fetch_add(1, Ordering::Relaxed);
        // Owned: the map outlives the call.
        self.running.lock().insert(chat.to_string(), n);
        n
    }

    /// Conversation `chat`'s call ended (its calls run one at a time): no call runs there now,
    /// so a message sent before the next one answers no card, not even those of a process kept
    /// after the call for its background work.
    pub(crate) fn ended(&self, chat: &str) {
        self.running.lock().remove(chat);
    }

    /// Asks the user about `approval` in conversation `chat`, for call `asker` (None: a turn cut
    /// by a restart): resolves with their answer, however long they take. Dropped first, the
    /// request is withdrawn and the front ends told so. A request replaced by another under the
    /// same id never resolves (its asker took it back already): it is never taken for the user's
    /// refusal.
    pub(crate) fn ask(
        self: &Arc<Self>,
        chat: &str,
        asker: Option<u64>,
        approval: Approval,
        tell: Tell,
    ) -> BoxFuture<'static, Decision> {
        // Owned: the request's key outlives the call that asked it (its withdrawal keeps it too).
        let key = (chat.to_string(), approval.id.clone());
        let nonce = self.next.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        let pending = Pending {
            nonce,
            tx,
            asker,
            at: Instant::now(),
        };
        // Cloned: the map and the withdrawal each keep the key (a few bytes, once per request).
        self.pending.lock().insert(key.clone(), pending);
        tell(EngineEvent::Approval {
            // Owned: the event crosses to the interfaces.
            id: chat.to_string(),
            approval,
        });
        let withdraw = Withdraw {
            approvals: Arc::downgrade(self),
            key,
            nonce,
            tell,
            answered: false,
        };
        Box::pin(async move {
            // The whole guard lives in the wait, not just the field set below.
            let mut withdraw = withdraw;
            match rx.await {
                Ok(decision) => {
                    withdraw.answered = true;
                    decision
                }
                // Replaced, or the engine closing: no answer will come, and none is made up.
                Err(_) => std::future::pending().await,
            }
        })
    }

    /// The user's answer to request `approval` of conversation `chat`: Some(the decision) if it
    /// reached the request, Some(None) if the request was going at that very moment (its call
    /// stopped, the CLI took it back), None if it no longer waited (answered elsewhere first,
    /// gone). Whoever took it out of the pending ones tells its resolution.
    pub(crate) fn answer(
        &self,
        chat: &str,
        approval: &str,
        decision: Decision,
    ) -> Option<Option<Decision>> {
        // Allocated: the key looked up, once per answer the user gives (a click).
        let key = (chat.to_string(), approval.to_string());
        let p = self.pending.lock().remove(&key)?;
        Some(p.tx.send(decision).ok().map(|()| decision))
    }

    /// Whether conversation `chat`'s agent waits on the user's answer now.
    pub(crate) fn waits(&self, chat: &str) -> bool {
        self.pending.lock().keys().any(|(c, _)| c == chat)
    }

    /// Whether a message the user sends to `chat` now answers one of `cards` (those the sending
    /// interface saw take a message): one of its running call, or of a turn cut by a restart,
    /// shown for `GUARD` at least.
    pub(crate) fn take_message(&self, chat: &str, cards: &[String]) -> bool {
        let running = self.running.lock().get(chat).copied();
        let guard = guard();
        self.pending
            .lock()
            .iter()
            .any(|((c, id), p)| c == chat && cards.contains(id) && answers(p, running, guard))
    }

    /// `cards` of `chat` are the ones the next message its call takes answers.
    pub(crate) fn mark(&self, chat: &str, cards: Vec<String>) {
        // Owned: kept until the call takes the message.
        self.marked.lock().insert(chat.to_string(), cards);
    }

    /// A message of the user's went to `chat`'s running call (`cut`: a turn cut by a restart,
    /// whose requests were asked again, goes no further): the requests it answers are declined
    /// for it (`Decision::Answered`). Each one's id and resolution, for the front ends.
    pub(crate) fn answer_by_message(
        &self,
        chat: &str,
        cut: bool,
    ) -> Vec<(String, Option<Decision>)> {
        // The asker answered for: the running call's, or none for a cut turn's.
        let asker = if cut {
            None
        } else {
            match self.running.lock().get(chat) {
                Some(&n) => Some(n),
                None => return Vec::new(),
            }
        };
        let Some(cards) = self.marked.lock().remove(chat) else {
            return Vec::new();
        };
        let guard = guard();
        let mut pending = self.pending.lock();
        // Allocated: the few keys answered, taken out of the map below.
        let keys: Vec<Key> = pending
            .iter()
            .filter(|((c, id), p)| {
                c == chat && cards.contains(id) && p.asker == asker && p.at.elapsed() >= guard
            })
            .map(|(k, _)| k.clone())
            .collect();
        keys.into_iter()
            .filter_map(|k| {
                let p = pending.remove(&k)?;
                let told =
                    p.tx.send(Decision::Answered)
                        .ok()
                        .map(|()| Decision::Answered);
                Some((k.1, told))
            })
            .collect()
    }

    /// Answers the user gave in conversation `chat` before their requests come.
    pub(crate) fn give(&self, chat: &str, given: Vec<Given>) {
        // Owned: kept until the turn they are for ends.
        self.given.lock().insert(chat.to_string(), given);
    }

    /// The answer given before `approval` was asked in `chat`, taken: it is not asked again.
    pub(crate) fn given(&self, chat: &str, approval: &Approval) -> Option<Decision> {
        let mut given = self.given.lock();
        let list = given.get_mut(chat)?;
        let k = list
            .iter()
            .position(|(tool, what, _)| *tool == approval.tool && *what == approval.what)?;
        Some(list.remove(k).2)
    }

    /// The answers given before their requests in `chat` go: its turn ended.
    pub(crate) fn forget(&self, chat: &str) {
        self.given.lock().remove(chat);
        self.marked.lock().remove(chat);
    }
}

/// How long a card shows before a message answers it.
fn guard() -> Duration {
    if NO_GUARD.load(Ordering::Relaxed) {
        Duration::ZERO
    } else {
        GUARD
    }
}

/// Whether request `p` takes a message: the running call's (`running`) or a cut turn's, shown
/// for `guard` at least.
fn answers(p: &Pending, running: Option<u64>, guard: Duration) -> bool {
    (p.asker.is_none() || p.asker == running) && p.at.elapsed() >= guard
}

/// Withdraws a request whose wait was dropped before any answer.
struct Withdraw {
    approvals: Weak<Approvals>,
    key: Key,
    nonce: u64,
    tell: Tell,
    /// The user answered: nothing to withdraw.
    answered: bool,
}

impl Drop for Withdraw {
    fn drop(&mut self) {
        if self.answered {
            return;
        }
        let Some(approvals) = self.approvals.upgrade() else {
            return;
        };
        let mut pending = approvals.pending.lock();
        // Only its own request: one asked again under the same id stays.
        if pending
            .get(&self.key)
            .is_some_and(|p| p.nonce == self.nonce)
        {
            pending.remove(&self.key);
            drop(pending);
            (self.tell)(EngineEvent::Approved {
                // Copied into the event, which crosses to the interfaces; the guard is going.
                id: self.key.0.clone(),
                approval: self.key.1.clone(),
                decision: None,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alpaa_core::Need;

    fn approval(id: &str) -> Approval {
        Approval {
            id: id.into(),
            need: Need::Command,
            tool: "Bash".into(),
            what: "echo hi".into(),
            why: None,
            input: serde_json::Value::Null,
            covers: Default::default(),
        }
    }

    fn recorder() -> (Tell, Arc<Mutex<Vec<EngineEvent>>>) {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let into = seen.clone();
        (Arc::new(move |ev| into.lock().push(ev)), seen)
    }

    /// The decision of a wait answered already: one left waiting fails here, never hangs.
    async fn decided(wait: impl std::future::Future<Output = Decision>) -> Decision {
        tokio::time::timeout(Duration::from_secs(20), wait)
            .await
            .expect("the wait decided by the answer given before it")
    }

    #[tokio::test]
    async fn the_first_answer_wins() {
        let approvals = Arc::new(Approvals::default());
        let (tell, seen) = recorder();
        let wait = approvals.ask("c1", None, approval("p1"), tell);
        assert!(matches!(
            &seen.lock()[..],
            [EngineEvent::Approval { id, approval }] if id == "c1" && approval.id == "p1"
        ));
        assert_eq!(
            approvals.answer("c1", "p1", Decision::AllowTurn),
            Some(Some(Decision::AllowTurn))
        );
        assert_eq!(
            approvals.answer("c1", "p1", Decision::Deny),
            None,
            "answered already"
        );
        assert_eq!(decided(wait).await, Decision::AllowTurn);
        assert_eq!(seen.lock().len(), 1, "an answer is told by whoever answers");
    }

    #[tokio::test]
    async fn a_wait_dropped_withdraws_its_request() {
        let approvals = Arc::new(Approvals::default());
        let (tell, seen) = recorder();
        let wait = approvals.ask("c1", None, approval("p2"), tell);
        drop(wait);
        assert!(matches!(
            &seen.lock()[1],
            EngineEvent::Approved { id, approval, decision: None } if id == "c1" && approval == "p2"
        ));
        assert_eq!(
            approvals.answer("c1", "p2", Decision::Allow),
            None,
            "nothing waits"
        );
    }

    #[tokio::test]
    async fn a_request_asked_again_replaces_the_first_without_refusing_it() {
        let approvals = Arc::new(Approvals::default());
        let (tell, seen) = recorder();
        let first = approvals.ask("c1", None, approval("p3"), tell.clone());
        let second = approvals.ask("c1", None, approval("p3"), tell);
        drop(first);
        assert_eq!(
            seen.lock().len(),
            2,
            "the first's withdrawal leaves the second be"
        );
        assert_eq!(
            approvals.answer("c1", "p3", Decision::Allow),
            Some(Some(Decision::Allow))
        );
        assert_eq!(decided(second).await, Decision::Allow);
    }

    #[tokio::test]
    async fn an_answer_that_meets_a_withdrawal_still_resolves_the_card() {
        let approvals = Arc::new(Approvals::default());
        let (tell, _) = recorder();
        let wait = approvals.ask("c1", None, approval("p4"), tell);
        // The call stops: its wait is going, the request still listed for an instant.
        {
            let mut pending = approvals.pending.lock();
            let key = ("c1".to_string(), "p4".to_string());
            let p = pending.remove(&key).unwrap();
            let (tx, _) = oneshot::channel();
            pending.insert(key, Pending { tx, ..p });
        }
        assert_eq!(
            approvals.answer("c1", "p4", Decision::Allow),
            Some(None),
            "told as gone, not left showing"
        );
        drop(wait);
    }

    /// Shows request `id` of `c1` as asked `ago`.
    fn aged(approvals: &Approvals, id: &str, ago: Duration) {
        let mut pending = approvals.pending.lock();
        let p = pending
            .get_mut(&("c1".to_string(), id.to_string()))
            .unwrap();
        p.at = Instant::now().checked_sub(ago).unwrap();
    }

    /// The cards a message names.
    fn cards(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|s| s.to_string()).collect()
    }

    /// A message answers the cards its interface names, of the running call, shown for 1.5 s;
    /// a card it does not name, one that just came, one of a process kept for its work after
    /// its call, or of another conversation, waits on.
    #[tokio::test]
    async fn a_message_answers_the_running_calls_cards_it_names_once_they_show() {
        let approvals = Arc::new(Approvals::default());
        let (tell, _) = recorder();
        let kept = approvals.asker("c1");
        let running = approvals.asker("c1");
        let old = approvals.ask("c1", Some(kept), approval("held"), tell.clone());
        let shown = approvals.ask("c1", Some(running), approval("p1"), tell.clone());
        let fresh = approvals.ask("c1", Some(running), approval("p2"), tell.clone());
        let unnamed = approvals.ask("c1", Some(running), approval("p3"), tell.clone());
        let other = approvals.ask("c2", Some(approvals.asker("c2")), approval("p1"), tell);
        let named = cards(&["held", "p1", "p2"]);
        assert!(
            !approvals.take_message("c1", &named),
            "nothing shown long enough"
        );
        for id in ["held", "p1", "p3"] {
            aged(&approvals, id, GUARD);
        }
        assert!(approvals.take_message("c1", &named));
        assert!(
            !approvals.take_message("c1", &cards(&["held"])),
            "the kept process's"
        );
        // A message that names no card answers none.
        assert!(approvals.answer_by_message("c1", false).is_empty());
        approvals.mark("c1", named);
        assert_eq!(
            approvals.answer_by_message("c1", false),
            [("p1".to_string(), Some(Decision::Answered))]
        );
        assert_eq!(decided(shown).await, Decision::Answered);
        assert!(
            approvals.answer_by_message("c1", false).is_empty(),
            "a name answers one message"
        );
        assert!(approvals.answer_by_message("c2", false).is_empty());
        // Its call ended with no other after it: the process kept for its work asks on, and a
        // message sent at rest answers none of its cards.
        approvals.ended("c1");
        aged(&approvals, "p2", GUARD);
        assert!(!approvals.take_message("c1", &cards(&["p2", "p3"])));
        drop((old, fresh, unnamed, other));
    }

    /// The cards of a turn cut by a restart, asked again, take a message once they show; the
    /// running call's do not answer for them.
    #[tokio::test]
    async fn a_message_answers_a_cut_turns_cards() {
        let approvals = Arc::new(Approvals::default());
        let (tell, _) = recorder();
        let again = approvals.ask("c1", None, approval("p1"), tell);
        aged(&approvals, "p1", GUARD);
        assert!(approvals.take_message("c1", &cards(&["p1"])));
        approvals.mark("c1", cards(&["p1"]));
        assert!(approvals.answer_by_message("c1", false).is_empty());
        assert_eq!(approvals.answer_by_message("c1", true).len(), 1);
        assert_eq!(decided(again).await, Decision::Answered);
    }
}
