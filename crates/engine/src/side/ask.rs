//! A side question asked: the call of a turn of the hidden branch at the conversation's end, its
//! answer told as it comes (at most every 50 ms, whole words), then kept; and the questions
//! being answered, to stop or replace them.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use alpaa_core::{Ask, Block, Pick};
use parking_lot::Mutex;
use tokio_util::sync::CancellationToken;

use super::store::{self, Aside};
use super::{SideFailure, SideUpdate, tell};
use crate::Inner;
use crate::chat::HEAD;
use crate::commit_msg::ask_once;
use crate::context::{Call, Part, Spread, Weighed};
use crate::conversations::now_ms;

/// How long a side question waits for the conversation's summaries before it goes with the view
/// as it is built: a side question is quick, and never waits on a compactor that is down.
const SETTLE: Duration = Duration::from_secs(20);

/// How often the answer being written is told (AGENTS.md §3, "Streaming").
const PACE: Duration = Duration::from_millis(50);

/// The bytes the earlier exchanges take at most in a question's call, the latest kept: as a
/// turn's messages go whole up to `HIGH`.
const EARLIER: usize = alpaa_memory::HIGH as usize / 2;

/// The side questions being answered, by conversation: each with its number (a question asked
/// again replaces it) and what stops it; the ones stopped by a clearing (they do not come back); the side chats read; what the latest clearings took, the
/// latest last (`undo`, a few at most).
#[derive(Default)]
pub struct Sides {
    running: Mutex<HashMap<String, (u64, CancellationToken)>>,
    quiet: Mutex<HashSet<u64>>,
    next: AtomicU64,
    pub(super) kept: Mutex<HashMap<String, Vec<Aside>>>,
    pub(super) cleared: Mutex<HashMap<String, Vec<Vec<Aside>>>>,
}

impl Sides {
    /// A question starts in `id`: the one before it, if any, stops (replaced).
    pub(super) fn start(&self, id: &str) -> (u64, CancellationToken) {
        let n = self.next.fetch_add(1, Ordering::Relaxed);
        let stop = CancellationToken::new();
        // The token's share is kept to stop it; the id owned by the map.
        if let Some((_, before)) = self
            .running
            .lock()
            .insert(id.to_string(), (n, stop.clone()))
        {
            before.cancel();
        }
        (n, stop)
    }

    /// Question `n` of `id` ended: forgotten, unless another replaced it.
    fn end(&self, id: &str, n: u64) {
        let mut running = self.running.lock();
        if running.get(id).is_some_and(|(m, _)| *m == n) {
            running.remove(id);
        }
    }

    /// Whether question `n` of `id` was replaced by another (rather than stopped).
    fn replaced(&self, id: &str, n: u64) -> bool {
        self.running.lock().get(id).is_some_and(|(m, _)| *m != n)
    }

    /// Stops the question being answered in `id`; `quiet`: it was cleared, and does not come back
    /// to its field.
    pub(super) fn stop(&self, id: &str, quiet: bool) {
        if let Some((n, stop)) = self.running.lock().remove(id) {
            if quiet {
                self.quiet.lock().insert(n);
            }
            stop.cancel();
        }
    }
}

/// Asks `question` (number `n`) in `id` and keeps its answer, telling the front ends as it goes.
pub(super) async fn ask(
    inner: &Arc<Inner>,
    id: &str,
    n: u64,
    question: String,
    stop: &CancellationToken,
) {
    store::load(inner, id).await;
    // The question joins the side chat, named by a moment of its own; the answered exchanges
    // before it go whole after the view, the latest first within `EARLIER` (a copy: the list
    // itself stays in RAM).
    let (at, kept) = store::edit(inner, id, |kept| {
        let at = now_ms().max(kept.last().map_or(0, |a| a.at + 1));
        kept.push(Aside {
            // A copy: the question is also the call's, and may come back to its field.
            q: question.clone(),
            a: String::new(),
            at,
        });
        at
    });
    let before = earlier(&kept);
    // The answer as far as it was told, kept if the question stops.
    let so_far = Mutex::new(String::new());
    let answer = tokio::select! {
        a = answer(inner, id, at, &before, &question, &so_far) => a,
        _ = stop.cancelled() => Err(None),
    };
    let replaced = inner.sides.replaced(id, n);
    let cleared = inner.sides.quiet.lock().remove(&n);
    inner.sides.end(id, n);
    let (text, why) = match answer {
        Ok(text) if !text.trim().is_empty() => (text, None),
        Ok(_) => (String::new(), Some(SideFailure::Down)),
        Err(None) => (std::mem::take(&mut *so_far.lock()), None),
        Err(Some(why)) => (String::new(), Some(why)),
    };
    let ((), kept) = store::edit(inner, id, |kept| {
        // Cleared meanwhile: nothing to keep.
        let Some(k) = kept.iter().position(|a| a.at == at) else {
            return;
        };
        if text.trim().is_empty() {
            kept.remove(k);
        } else {
            kept[k].a = text;
        }
    });
    let gone = !kept.iter().any(|a| a.at == at);
    // No answer: the question comes back to its field, with why when it failed; a question the
    // user replaced with another, or cleared, does not.
    if gone && !replaced && !cleared {
        tell(inner, id, SideUpdate::Back { question, why });
    }
}

/// The answered exchanges of `kept`, the latest within `EARLIER` bytes, in their order.
fn earlier(kept: &[Aside]) -> Vec<Aside> {
    let mut room = EARLIER;
    // Copies of the few exchanges a call carries, in the order they were asked.
    let mut out: Vec<Aside> = kept
        .iter()
        .rev()
        .filter(|a| !a.a.is_empty())
        .take_while(|a| {
            let size = a.q.len() + a.a.len();
            let fits = size <= room;
            room = room.saturating_sub(size);
            fits
        })
        .cloned()
        .collect();
    out.reverse();
    out
}

/// The answer to `question` (asked at `at`), after the exchanges `before`: Err(None) only when
/// stopped. What streams is told at most every `PACE`, whole words, and kept in `so_far`.
async fn answer(
    inner: &Arc<Inner>,
    id: &str,
    at: i64,
    before: &[Aside],
    question: &str,
    so_far: &Mutex<String>,
) -> Result<String, Option<SideFailure>> {
    let turn = turn(before, question);
    let told = Mutex::new(None::<Instant>);
    let settling = |waits: bool| match waits {
        true => tell(inner, id, SideUpdate::Settling { at }),
        // The wait is over: the call goes (nothing written yet).
        false => tell(
            inner,
            id,
            SideUpdate::Text {
                at,
                text: String::new(),
            },
        ),
    };
    aside(inner, id, turn, History::Handoff, &settling, &|said| {
        let Some(text) = said else {
            // A new attempt starts over: what the failed one wrote goes.
            *told.lock() = None;
            so_far.lock().clear();
            tell(
                inner,
                id,
                SideUpdate::Text {
                    at,
                    text: String::new(),
                },
            );
            return;
        };
        let mut last = told.lock();
        if last.is_some_and(|t| t.elapsed() < PACE) {
            return;
        }
        *last = Some(Instant::now());
        let ready = &text[..crate::stream::ready_len(text)];
        // The whole words so far, twenty times a second at most: kept for a stop, and told.
        so_far.lock().replace_range(.., ready);
        tell(
            inner,
            id,
            SideUpdate::Text {
                at,
                text: ready.to_string(),
            },
        );
    })
    .await
    .map_err(Some)
}

/// How much of the history a call aside reads with Smart-Compact off, where no view holds it
/// (a tag: copied freely).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum History {
    /// The handoff's budget of the settings, as a new session gets it: a side question.
    Handoff,
    /// As much as half the model's window holds, up to the handoff's largest and never less
    /// than the settings say: a fresh start's brief, drawn from the whole chat.
    Widest,
}

/// The bytes of history `History::Widest` reads, the settings' `budget` at least, for a model
/// of `context` tokens (0: not told, a small window counted).
pub(super) fn widest(budget: usize, context: u64) -> usize {
    let context = match context {
        0 => alpaa_connectors::UNKNOWN_CONTEXT,
        c => c,
    };
    let half = context.saturating_mul(crate::chat::fit::TOKEN_BYTES) / 2;
    let half = usize::try_from(half).unwrap_or(usize::MAX);
    budget.max(half.min(crate::chat::native::HANDOFF_MAX))
}

/// A call of a turn of the hidden branch at the end of conversation `id` (docs/MEMORY.md §8
/// bis), with `turn` as its messages (after `HEAD`): the conversation's model at its speed, the
/// same system prompt and view, no tool, nothing logged. `settling` hears when it starts
/// waiting for the summaries (true) and stops (false); `send` hears the text as it streams (None:
/// a new attempt starts over). A side question, and the brief of a fresh start (`fresh`), which
/// reads the `history` it asks for when Smart-Compact is off.
pub(crate) async fn aside(
    inner: &Arc<Inner>,
    id: &str,
    turn: String,
    history: History,
    settling: &impl Fn(bool),
    send: &impl Fn(Option<&str>),
) -> Result<String, SideFailure> {
    // At the conversation's speed, as a turn would ask it (one its model lacks left out).
    let Some(pick) = inner.pick_of(id).map(|p| inner.runnable(p)) else {
        return Err(SideFailure::NoConnector);
    };
    let Some(provider) = inner.provider(&pick.connector) else {
        return Err(SideFailure::NoConnector);
    };
    let Some(chat) = inner.chat(id).await else {
        return Err(SideFailure::Down);
    };
    let end = chat.mem.count();
    let smart = inner.compacts(id);
    let (system, context) = if smart {
        // What the conversation holds, summarized as a turn would read it; not waited on long.
        let mut settle = Box::pin(chat.mem.settle(end));
        if futures::FutureExt::now_or_never(&mut settle).is_none() {
            settling(true);
            let _ = tokio::time::timeout(SETTLE, settle).await;
            settling(false);
        }
        let system = inner.system(id);
        // A model whose context cannot hold the view gets a coarser one, as a turn does.
        let room = crate::chat::ask::view_room(
            provider.caps(&pick.model).context,
            system.len() + turn.len(),
        );
        let blocks = match room {
            Some(room) => chat.mem.view_within(end, room),
            None => chat.mem.view(end),
        };
        (system, blocks)
    } else {
        // Smart-Compact off (docs/MEMORY.md §9 bis): no view is built, and the agent keeps its
        // own prompt: the user's instructions alone go, then the conversation as a new session
        // is handed it.
        // The user's instructions, shared with the call (built once per question), and the
        // handoff's budget, read under one look at the config.
        let (system, budget): (Arc<str>, usize) = {
            let config = inner.config.read();
            (config.rules.as_str().into(), config.handoff())
        };
        let budget = match history {
            History::Handoff => budget,
            History::Widest => widest(budget, provider.caps(&pick.model).context),
        };
        let reader = crate::chat::native::Reader::Aside;
        let text = crate::chat::native::handoff(&chat.mem, 0, end, budget, reader);
        // The call's blocks, the handoff the only one (none when the conversation is empty).
        let blocks = if text.is_empty() {
            Vec::new()
        } else {
            vec![Block::new(text, true)]
        };
        (system, blocks)
    };
    // Where its context goes: the system prompt, the view (or the history handed over), the
    // turn's state, the earlier exchanges and the question.
    let mut spread = Spread::of(Call::Side, provider.caps(&pick.model).context);
    spread.add(Part::System, system.len());
    spread.add_view(&context);
    // Allocated: the turn's state, once per question.
    let state = crate::coding::state(None, smart);
    spread.add(Part::State, state.len());
    spread.add(Part::Messages, turn.len());
    let ask = call(pick, system, context, state, turn);
    let weighed = Some(Weighed { id, spread });
    ask_once(inner, ask, Some(id), weighed, send)
        .await
        .map_err(Into::into)
}

/// The messages of the hidden branch's turn: the earlier exchanges, then the question, whole,
/// joined as a turn joins its messages, after `HEAD`.
fn turn(before: &[Aside], question: &str) -> String {
    let size = before
        .iter()
        .map(|a| a.q.len() + a.a.len() + 4)
        .sum::<usize>();
    // Built once per question.
    let mut turn = String::with_capacity(HEAD.len() + size + question.len());
    turn.push_str(HEAD);
    for a in before {
        turn.push_str(&a.q);
        turn.push_str("\n\n");
        turn.push_str(&a.a);
        turn.push_str("\n\n");
    }
    turn.push_str(question);
    turn
}

/// The side call: a turn's, with no tool.
fn call(pick: Pick, system: Arc<str>, mut blocks: Vec<Block>, state: String, turn: String) -> Ask {
    blocks.push(Block::new(state, false));
    blocks.push(Block::new(turn, true));
    Ask {
        pick,
        system,
        blocks,
        imgs: Vec::new(),
        tools: None,
        // The user waits on it: its lane is a turn's, and a refusal is one (docs/MEMORY.md §8
        // bis).
        foreground: true,
    }
}
