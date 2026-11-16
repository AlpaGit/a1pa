//! A conversation's coding agent as the window shows it (docs/CONNECTORS.md §6): the approvals
//! it asks, waiting on the user as cards; the quiet record of those answered, here or in another
//! front end; the line saying it works in another mode than asked. Each stays where it happened:
//! after the last message logged when it came (the tool call it is about), before what came
//! after, so nothing moves when the reply is written below it. Its mode is the conversation's
//! (`Meta::mode`).

use std::time::{Duration, Instant};

use alpaa_core::{Approval, Decision, Kind, Mode};
use gpui::Context;

use super::{Change, Model};

/// Answered approvals kept per conversation, the oldest let go first: their tool calls and
/// results stay in the conversation, which says what was decided.
const KEPT: usize = 200;

/// How long a card shows before a message the user sends answers it, as the engine counts it,
/// and how long without a keystroke it must have shown first: one that came as they typed is
/// not what their Enter meant (AGENTS.md §3, "Focus").
pub const MESSAGE_GUARD: Duration = Duration::from_millis(1500);

/// An approval as the thread shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct Ask {
    pub approval: Approval,
    /// None: it waits. Some: answered (here, or in another front end first): a quiet line now.
    pub answer: Option<Decision>,
    /// Enter in the empty composer allows it: only when the user was not typing as it appeared
    /// (AGENTS.md §3, "Focus": what appears on its own never takes the Enter key from them).
    pub takes_enter: bool,
    /// Its action shown whole (a long diff is shown in part first).
    pub open: bool,
    /// Where it shows: after this message (None: none known, at the end).
    pub after: Option<u64>,
    /// Its place is found: after its tool call. Else it came before its call was logged (they
    /// travel apart): it follows the end until the call is logged, and stays after it then.
    pub placed: bool,
    /// When it came: shown long enough (`MESSAGE_GUARD`), a message the user sends answers it.
    pub came: Instant,
    /// It showed `MESSAGE_GUARD` without a keystroke since it came: a message the user sends
    /// answers it from then on, typed after a pause as their answer.
    pub armed: bool,
}

/// A conversation's approvals, in the order they came.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Asks {
    list: Vec<Ask>,
    /// The mode the agent works in, when the one asked was not permitted (`RanIn`), and where
    /// it was said (after that message).
    pub ran_in: Option<(Mode, Option<u64>)>,
}

impl Asks {
    /// An approval asked, the last message logged then being `last` (its index and kind): a
    /// card after it, for good if it is the request's tool call. Told again while it waits (a
    /// front end that joins is told what waits), it stays one card. An id answered before and
    /// asked again is a new request (a new call numbers its requests from the start): a new
    /// card. `typing`: the user typed in the last 1.5 s.
    pub fn asked(&mut self, approval: Approval, typing: bool, last: Option<(u64, Option<Kind>)>) {
        if let Some(a) = self
            .list
            .iter_mut()
            .find(|a| a.approval.id == approval.id && a.answer.is_none())
        {
            a.approval = approval;
            return;
        }
        self.list.push(Ask {
            approval,
            answer: None,
            takes_enter: !typing,
            open: false,
            after: last.map(|(i, _)| i),
            placed: last.is_some_and(|(_, kind)| kind == Some(Kind::Tool)),
            came: Instant::now(),
            armed: false,
        });
        self.let_go();
    }

    /// Message `i` logged: those not placed yet follow it, and stay after it once it is their
    /// tool call (or its result, should the call itself come first).
    pub fn logged(&mut self, i: u64, kind: Kind) {
        for a in self.list.iter_mut().filter(|a| !a.placed) {
            a.after = Some(i);
            a.placed = matches!(kind, Kind::Tool | Kind::Echo);
        }
    }

    /// An approval resolved: answered, it becomes its quiet line, in the same place; taken back
    /// with no answer (the CLI took it back, its call ended or was stopped), its card goes.
    pub fn resolved(&mut self, id: &str, decision: Option<Decision>) {
        let Some(k) = self
            .list
            .iter()
            .position(|a| a.approval.id == id && a.answer.is_none())
        else {
            return;
        };
        match decision {
            Some(d) => self.list[k].answer = Some(d),
            None => {
                self.list.remove(k);
            }
        }
    }

    /// Past `KEPT` answered ones, the oldest go.
    fn let_go(&mut self) {
        let mut answered = self.list.iter().filter(|a| a.answer.is_some()).count();
        self.list.retain(|a| {
            if a.answer.is_some() && answered > KEPT {
                answered -= 1;
                return false;
            }
            true
        });
    }

    /// Whether a message the user sends now answers a card (the engine declines it for them,
    /// docs/CONNECTORS.md §6.3): one waits that showed `MESSAGE_GUARD` without a keystroke since
    /// it came (the last one at `typed_at`). Enter then sends rather than queue; else the
    /// message waits in the queue and the card stays.
    pub fn take_message(&self, typed_at: Option<Instant>) -> bool {
        let now = Instant::now();
        self.list
            .iter()
            .any(|a| a.answer.is_none() && (a.armed || quiet(a.came, typed_at, now)))
    }

    /// The cards a message the user sends now answers (`take_message`), named to the engine
    /// (`Going::Answer`): a card that came since takes it not.
    pub fn armed_cards(&self, typed_at: Option<Instant>) -> Vec<String> {
        let now = Instant::now();
        self.list
            .iter()
            .filter(|a| a.answer.is_none() && (a.armed || quiet(a.came, typed_at, now)))
            // Copied: the ids travel with the message to the engine (a few short strings).
            .map(|a| a.approval.id.clone())
            .collect()
    }

    /// Whether a card waits that takes no message yet (`take_message`): a message sent now
    /// leaves it waiting, in the queue.
    pub fn waits_beside(&self, typed_at: Option<Instant>) -> bool {
        self.waits() && !self.take_message(typed_at)
    }

    /// The conversation shows now (opened, its pane made the active one, the window back in
    /// front): a card that waits and takes no message yet counts its 1.5 s from here, so that
    /// one the user never saw does not take the first words they type.
    pub fn shown(&mut self) {
        let now = Instant::now();
        for a in self
            .list
            .iter_mut()
            .filter(|a| a.answer.is_none() && !a.armed)
        {
            a.came = now;
        }
    }

    /// The user typed at `at`, the keystroke before at `before`: a card that showed
    /// `MESSAGE_GUARD` without a keystroke up to this one takes their message from then on.
    pub fn typed(&mut self, before: Option<Instant>, at: Instant) {
        for a in self
            .list
            .iter_mut()
            .filter(|a| a.answer.is_none() && !a.armed)
        {
            a.armed = quiet(a.came, before, at);
        }
    }

    /// How long until a waiting card takes a message, the user typing no more (`take_message`);
    /// None when one takes it already, or none waits.
    pub fn takes_in(&self, typed_at: Option<Instant>) -> Option<Duration> {
        if self.take_message(typed_at) {
            return None;
        }
        let now = Instant::now();
        self.list
            .iter()
            .filter(|a| a.answer.is_none())
            .map(|a| {
                let from = typed_at.map_or(a.came, |t| t.max(a.came));
                MESSAGE_GUARD.saturating_sub(now.saturating_duration_since(from))
            })
            .min()
    }

    /// Nothing to show.
    pub fn is_empty(&self) -> bool {
        self.list.is_empty() && self.ran_in.is_none()
    }

    /// An approval waits on the user: what the list, the tabs and the track mark. The quiet
    /// records of those answered are no wait.
    pub fn waits(&self) -> bool {
        self.first_waiting().is_some()
    }

    pub fn all(&self) -> &[Ask] {
        &self.list
    }

    /// Those that show after a message in `from..until` (an item's messages; None: on to the
    /// end), in the order they came.
    pub fn within(&self, from: u64, until: Option<u64>) -> impl Iterator<Item = &Ask> {
        self.list
            .iter()
            .filter(move |a| within(a.after, from, until))
    }

    /// The mode line, if it shows after a message in `from..until`.
    pub fn ran_in_within(&self, from: u64, until: Option<u64>) -> Option<Mode> {
        self.ran_in
            .filter(|(_, after)| within(*after, from, until))
            .map(|(mode, _)| mode)
    }

    /// The first approval still waiting: the one the keys answer.
    pub fn first_waiting(&self) -> Option<&Ask> {
        self.list.iter().find(|a| a.answer.is_none())
    }

    /// How many approvals still wait: all of them a message written now declines.
    pub fn waiting(&self) -> usize {
        self.list.iter().filter(|a| a.answer.is_none()).count()
    }

    /// The approval Enter in the empty composer allows: the first waiting, if it took the Enter
    /// key, and the user is not typing now.
    pub fn on_enter(&self, typing: bool) -> Option<&str> {
        if typing {
            return None;
        }
        self.first_waiting()
            .filter(|a| a.takes_enter)
            .map(|a| a.approval.id.as_str())
    }

    /// Shows the action of the card waiting under `id` whole, or in part again.
    pub fn toggle_open(&mut self, id: &str) {
        if let Some(a) = self
            .list
            .iter_mut()
            .find(|a| a.approval.id == id && a.answer.is_none())
        {
            a.open = !a.open;
        }
    }
}

/// Whether `MESSAGE_GUARD` went by without a keystroke from a card's coming at `came` (or the
/// last keystroke after it, at `typed`) to `now`.
fn quiet(came: Instant, typed: Option<Instant>, now: Instant) -> bool {
    let from = typed.map_or(came, |t| t.max(came));
    now.saturating_duration_since(from) >= MESSAGE_GUARD
}

/// Whether what shows after message `after` (None: at the end) falls in `from..until`.
fn within(after: Option<u64>, from: u64, until: Option<u64>) -> bool {
    let at = after.unwrap_or(u64::MAX);
    at >= from && until.is_none_or(|u| at < u)
}

/// Whether a conversation's mode has an effect: it works in folders, on a connector whose
/// coding agent works there (its `modes`, docs/CONNECTORS.md §6.1).
pub fn modes_apply(has_folders: bool, modes: &[Mode]) -> bool {
    has_folders && !modes.is_empty()
}

impl Model {
    /// Whether conversation `id`'s mode has an effect (the mode picker shows only then).
    pub fn modes_apply(&self, id: &str) -> bool {
        if self.python_only(id) {
            return false;
        }
        let Some(meta) = self.meta(id) else {
            return false;
        };
        let pick = meta
            .pick
            .clone()
            .or_else(|| self.engine.config().default_pick);
        let modes = pick.and_then(|p| {
            self.connectors
                .iter()
                .find(|c| c.config.id == p.connector)
                .map(|c| c.modes.as_slice())
        });
        modes_apply(!meta.folders.is_empty(), modes.unwrap_or_default())
    }

    /// The approvals of the conversation shown.
    pub fn asks(&self) -> Option<&Asks> {
        self.thread().map(|t| &t.asks)
    }

    /// The approvals of conversation `id` (a pane's).
    pub fn asks_of(&self, id: Option<&str>) -> Option<&Asks> {
        self.thread_of(id).map(|t| &t.asks)
    }

    /// An approval of the conversation shown waits on the user: its keys answer it.
    pub fn asking(&self) -> bool {
        self.asks().is_some_and(|a| a.first_waiting().is_some())
    }

    /// The user's answer to approval `approval` of the conversation shown. Its card resolves
    /// when the engine tells it (`Approved`); one answered first in another front end ignores
    /// this one.
    pub fn answer(&mut self, approval: &str, decision: Decision) {
        // Copied: the answer borrows the model mutably.
        let id = self.current.clone();
        self.answer_in(id.as_deref(), approval, decision);
    }

    /// `answer` in conversation `id` (a pane's).
    pub fn answer_in(&mut self, id: Option<&str>, approval: &str, decision: Decision) {
        if let Some(id) = id {
            self.engine.answer(id, approval, decision);
        }
    }

    /// Answers the first approval waiting in the conversation shown (the keys). Whether one did.
    pub fn answer_first(&mut self, decision: Decision) -> bool {
        let Some(approval) = self
            .asks()
            .and_then(Asks::first_waiting)
            .map(|a| a.approval.id.clone())
        else {
            return false;
        };
        self.answer(&approval, decision);
        true
    }

    /// Enter in the empty composer: allows the approval that took the Enter key, if one waits.
    pub fn allow_on_enter(&mut self) -> bool {
        let typing = self.typing();
        let Some(approval) = self
            .asks()
            .and_then(|a| a.on_enter(typing))
            .map(str::to_string)
        else {
            return false;
        };
        self.answer(&approval, Decision::Allow);
        true
    }

    /// Shows the action of approval `approval` of conversation `id` (a pane's) whole, or in
    /// part again.
    pub fn toggle_ask_in(&mut self, id: Option<&str>, approval: &str, cx: &mut Context<Model>) {
        let Some(id) = id else {
            return;
        };
        if let Some(t) = self.threads.get_mut(id) {
            t.asks.toggle_open(approval);
            // Owned: the event names the conversation.
            cx.emit(Change::Thread(id.to_string()));
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alpaa_core::Need;

    fn approval(id: &str, what: &str) -> Approval {
        Approval {
            id: id.into(),
            need: Need::Command,
            tool: "Bash".into(),
            what: what.into(),
            why: None,
            input: Default::default(),
            covers: Default::default(),
        }
    }

    fn waiting(asks: &Asks) -> Vec<&str> {
        asks.all()
            .iter()
            .filter(|a| a.answer.is_none())
            .map(|a| a.approval.id.as_str())
            .collect()
    }

    /// Several approvals wait at once, in the order they came; one told twice stays one card.
    #[test]
    fn cards_appear_in_order_and_once() {
        let mut asks = Asks::default();
        assert!(asks.is_empty());
        asks.asked(
            approval("p1", "cargo test"),
            false,
            Some((3, Some(Kind::Tool))),
        );
        asks.asked(
            approval("p2", "rm -rf target"),
            false,
            Some((4, Some(Kind::Tool))),
        );
        asks.asked(
            approval("p1", "cargo test"),
            false,
            Some((5, Some(Kind::Tool))),
        );
        assert_eq!(waiting(&asks), ["p1", "p2"]);
        assert_eq!(asks.all()[0].after, Some(3), "it stays where it came");
        assert_eq!(
            asks.first_waiting().map(|a| a.approval.id.as_str()),
            Some("p1")
        );
        assert!(!asks.is_empty());
    }

    /// Answered, a card becomes its quiet record (whoever answered); taken back, it goes; a
    /// late answer, or one for a card already answered, changes nothing.
    #[test]
    fn cards_resolve_into_a_record_or_go() {
        let mut asks = Asks::default();
        asks.asked(
            approval("p1", "cargo test"),
            false,
            Some((1, Some(Kind::Tool))),
        );
        asks.asked(
            approval("p2", "git push"),
            false,
            Some((1, Some(Kind::Tool))),
        );
        asks.asked(approval("p3", "ls"), false, Some((1, Some(Kind::Tool))));
        asks.resolved("p2", Some(Decision::Deny));
        asks.resolved("p3", None);
        assert_eq!(waiting(&asks), ["p1"]);
        let answers: Vec<_> = asks.all().iter().map(|a| a.answer).collect();
        assert_eq!(answers, [None, Some(Decision::Deny)]);
        // The terminal answered p2 first; ours came after: still its first answer.
        asks.resolved("p2", Some(Decision::Allow));
        asks.resolved("p2", None);
        asks.resolved("gone", Some(Decision::Allow));
        let answers: Vec<_> = asks.all().iter().map(|a| a.answer).collect();
        assert_eq!(answers, [None, Some(Decision::Deny)]);
        // The keys move on to the next one waiting.
        assert!(asks.waits());
        asks.resolved("p1", Some(Decision::AllowTurn));
        assert!(asks.first_waiting().is_none());
        assert_eq!(asks.all().len(), 2);
        // Records alone: nothing waits on the user any more, though the thread shows them.
        assert!(!asks.waits() && !asks.is_empty());
    }

    /// Each shows after the message it came after, with the item holding it: the reply written
    /// later never takes it along; the records stay where they were, turn after turn, and an id
    /// a new call asks again is a new card where that call is.
    #[test]
    fn each_stays_where_it_happened() {
        let mut asks = Asks::default();
        asks.asked(
            approval("0", "cargo test"),
            false,
            Some((4, Some(Kind::Tool))),
        );
        asks.resolved("0", Some(Decision::Allow));
        asks.ran_in = Some((Mode::Auto, Some(2)));
        asks.asked(
            approval("0", "git diff"),
            false,
            Some((9, Some(Kind::Tool))),
        );
        let whats = |asks: &Asks, from, until| -> Vec<String> {
            asks.within(from, until)
                .map(|a| a.approval.what.clone())
                .collect()
        };
        // Items starting at 0, 3 (the steps 3..=5), 6 (a reply) and 8 (the steps since).
        assert!(whats(&asks, 0, Some(3)).is_empty());
        assert_eq!(whats(&asks, 3, Some(6)), ["cargo test"]);
        assert!(whats(&asks, 6, Some(8)).is_empty());
        assert_eq!(whats(&asks, 8, None), ["git diff"]);
        assert_eq!(asks.ran_in_within(0, Some(3)), Some(Mode::Auto));
        assert_eq!(asks.ran_in_within(3, None), None);
        // Nothing known of the conversation when it came: at the end.
        asks.asked(approval("x", "ls"), false, None);
        assert_eq!(whats(&asks, 8, None), ["git diff", "ls"]);
        assert_eq!(whats(&asks, 3, Some(6)), ["cargo test"]);
    }

    /// A request that comes before its tool call is logged (they travel apart) follows the end,
    /// then stays after its call once it is logged, whatever comes after.
    #[test]
    fn a_request_before_its_call_settles_after_it() {
        let mut asks = Asks::default();
        // The user's message is the last logged: the call is on its way.
        asks.asked(
            approval("p1", "cargo test"),
            false,
            Some((4, Some(Kind::User))),
        );
        assert_eq!(
            (asks.all()[0].after, asks.all()[0].placed),
            (Some(4), false)
        );
        asks.logged(5, Kind::Agent);
        assert_eq!(asks.all()[0].after, Some(5), "the text written before it");
        asks.logged(6, Kind::Tool);
        asks.logged(7, Kind::Echo);
        asks.logged(8, Kind::Agent);
        assert_eq!((asks.all()[0].after, asks.all()[0].placed), (Some(6), true));
        // Its call logged first: placed at once; an unknown last message: it waits for the call.
        asks.asked(approval("p2", "ls"), false, Some((9, Some(Kind::Tool))));
        asks.asked(approval("p3", "ls"), false, Some((9, None)));
        asks.logged(10, Kind::Echo);
        let afters: Vec<_> = asks.all().iter().map(|a| a.after).collect();
        assert_eq!(afters, [Some(6), Some(9), Some(10)]);
    }

    /// Answered ones are let go past a bound, the oldest first; what waits never is.
    #[test]
    fn old_records_are_let_go() {
        let mut asks = Asks::default();
        asks.asked(approval("w", "waits"), false, Some((0, Some(Kind::Tool))));
        for k in 0..KEPT + 5 {
            let id = format!("r{k}");
            asks.asked(
                approval(&id, "ok"),
                false,
                Some((k as u64, Some(Kind::Tool))),
            );
            asks.resolved(&id, Some(Decision::Allow));
        }
        asks.asked(approval("last", "ok"), false, None);
        assert_eq!(
            asks.all().iter().filter(|a| a.answer.is_some()).count(),
            KEPT
        );
        assert_eq!(asks.all()[0].approval.id, "w");
        assert_eq!(asks.all()[1].approval.id, "r5");
    }

    /// The focus guard: a card that appears while the user types never takes the Enter key;
    /// one that appears while they do not takes it, but not while they type again.
    #[test]
    fn enter_allows_only_a_card_that_came_while_the_user_was_not_typing() {
        let mut asks = Asks::default();
        asks.asked(
            approval("p1", "cargo test"),
            true,
            Some((1, Some(Kind::Tool))),
        );
        assert_eq!(asks.on_enter(false), None, "it came while they typed");
        asks.asked(
            approval("p2", "git push"),
            false,
            Some((1, Some(Kind::Tool))),
        );
        assert_eq!(asks.on_enter(false), None, "the keys answer the first one");
        asks.resolved("p1", Some(Decision::Allow));
        assert_eq!(asks.on_enter(false), Some("p2"));
        assert_eq!(asks.on_enter(true), None, "typing again");
        asks.resolved("p2", Some(Decision::Allow));
        assert_eq!(asks.on_enter(false), None, "nothing waits");
    }

    /// A card takes a message once it showed 1.5 s without a keystroke since it came: typing
    /// through its coming keeps it from taking one; a pause arms it, and typing the answer after
    /// the pause leaves it armed.
    #[test]
    fn a_card_takes_a_message_only_after_a_pause_in_typing() {
        let step = Duration::from_millis(500);
        let mut asks = Asks::default();
        asks.asked(approval("p1", "git push"), true, None);
        let came = asks.all()[0].came;
        assert!(!asks.take_message(Some(came)), "it just came");
        // Typed every half second through its coming: no pause, no answer.
        let mut before = Some(came - step);
        for k in 1..=6 {
            let at = came + step * k;
            asks.typed(before, at);
            before = Some(at);
        }
        assert!(!asks.all()[0].armed, "no pause since it came");
        assert!(asks.waits_beside(before.map(|t| t + step)));
        // A pause of 1.5 s, then the answer typed: it takes the message.
        let after_pause = came + step * 6 + MESSAGE_GUARD;
        asks.typed(before, after_pause);
        assert!(asks.all()[0].armed);
        asks.typed(Some(after_pause), after_pause + step);
        assert!(asks.take_message(Some(Instant::now())), "armed stays");
        assert!(!asks.waits_beside(Some(Instant::now())));
        // A second card that came since takes it not: only the armed one is named.
        asks.asked(approval("p2", "git tag"), true, None);
        assert_eq!(asks.armed_cards(Some(Instant::now())), ["p1"]);
        // A card shown again (the conversation opened) counts its 1.5 s from then.
        asks.resolved("p1", None);
        asks.list[0].came = Instant::now() - MESSAGE_GUARD * 2;
        assert!(asks.take_message(None));
        asks.shown();
        assert!(!asks.take_message(None));
    }

    #[test]
    fn a_long_action_opens_and_closes() {
        let mut asks = Asks::default();
        asks.asked(approval("p1", "diff"), false, Some((1, Some(Kind::Tool))));
        asks.toggle_open("p1");
        assert!(asks.all()[0].open);
        asks.toggle_open("p1");
        assert!(!asks.all()[0].open);
    }

    /// The mode picker shows only for a conversation in folders, on a coding agent's connector.
    #[test]
    fn modes_apply_to_a_coding_agent_in_folders() {
        assert!(modes_apply(true, &Mode::ALL));
        assert!(!modes_apply(false, &Mode::ALL), "no folder: a chat");
        assert!(!modes_apply(true, &[]), "a connector that only chats");
    }
}
