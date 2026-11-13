//! The goal's reviewer: when a turn ends with the goal on, a fresh call with no tool reads the
//! chat (the view up to the latest messages, then those whole) and answers one line of JSON. It
//! runs on the compactions' path: an outage only delays it, a reply it can't read is asked again
//! with a note, and when no reviewer gives a verdict, the agent's own word stands for it.

use std::sync::Arc;
use std::time::Duration;

use alpaa_core::{Ask, Block, Kind, Pick};
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use super::{GoalState, edit, forget_met, log, pause, prompt, relaunch};
use crate::Inner;
use crate::chat::Chat;
use crate::commit_msg::{Failure, ask_once};
use crate::compactor::Tier;
use crate::context::{Call, Part, Spread, Weighed};
use crate::conversations::now_ms;

/// Replies a reviewer may give before the next one is asked (docs/MEMORY.md §1, `TRIES`).
const TRIES: usize = 5;
/// The wait before asking again when no reviewer answers; doubled while they don't, up to
/// `RETRY_MAX`.
const RETRY: Duration = Duration::from_secs(20);
const RETRY_MAX: Duration = Duration::from_secs(300);

/// What the agent said of its goal in the turn, through the tool: the reviewer's fallback.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Said {
    Complete,
    Blocked(String),
}

/// A reviewer's verdict.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Verdict {
    Done(String),
    Continue(String, String),
    Blocked(String),
    Paused,
}

/// Reads a reply: its JSON from the first `{` to the last `}` (models sometimes wrap it in a
/// sentence or a fence). None: not a verdict.
pub(crate) fn verdict(reply: &str) -> Option<Verdict> {
    let (a, b) = (reply.find('{')?, reply.rfind('}')?);
    let v: Value = serde_json::from_str(reply.get(a..=b)?).ok()?;
    let text = |k: &str| {
        v.get(k)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
    };
    // Owned: the verdict outlives the reply.
    let reason = text("reason").map(str::to_string);
    Some(match text("verdict")? {
        "done" => Verdict::Done(reason.unwrap_or_default()),
        "continue" => Verdict::Continue(
            reason.unwrap_or_else(|| prompt::CONTINUE.to_string()),
            text("next_step").unwrap_or(prompt::NEXT).to_string(),
        ),
        "blocked" => Verdict::Blocked(reason.unwrap_or_default()),
        "paused" => Verdict::Paused,
        _ => return None,
    })
}

/// Stops the reviewer reading conversation `chat`, if one does; its end changes nothing.
pub(crate) fn cancel(chat: &Chat) {
    if let Some((_, token)) = chat.st.lock().judge.take() {
        token.cancel();
    }
}

/// A turn ended (or the conversation opened) with the goal on and nothing waiting: the reviewer
/// reads it. Not in Plan mode (it resumes on leaving it, `Engine::set_mode`).
pub(crate) fn review_after(inner: &Arc<Inner>, chat: &Arc<Chat>) {
    let id = &chat.id;
    let Some(goal) = inner.goal_of(id) else {
        return;
    };
    if goal.state != GoalState::On || inner.leaving() {
        return;
    }
    if inner
        .work_of(id)
        .is_some_and(|w| w.mode == alpaa_core::Mode::Plan)
    {
        edit(inner, id, |g| g.checking = false);
        return;
    }
    // Messages being logged start a turn, whose end reviews; so do the reports of the
    // conversations it started, still at work (`subchats`): it never waits nor polls for them.
    if inner.at_work(id) || inner.awaits_reports(id) {
        return;
    }
    let token = CancellationToken::new();
    let n = {
        let mut st = chat.st.lock();
        if st.busy || !st.wait.is_empty() || st.judge.is_some() || st.asking.is_some() {
            return;
        }
        st.judges += 1;
        // Cloned: the state keeps the token that stops the reviewer, the task the one it waits.
        st.judge = Some((st.judges, token.clone()));
        st.judges
    };
    edit(inner, id, |g| g.checking = true);
    // Shared with the reviewer's task, which outlives this call.
    let (shared, chat) = (Arc::clone(inner), Arc::clone(chat));
    inner.rt.spawn(async move {
        let inner = shared;
        let verdict = tokio::select! {
            v = review(&inner, &chat, goal.id) => v,
            _ = token.cancelled() => return,
        };
        // Its own reviewer still: a turn, a stop or a new goal did not take its place.
        let ours = {
            let mut st = chat.st.lock();
            let ours = st.judge.as_ref().is_some_and(|(k, _)| *k == n);
            if ours {
                st.judge = None;
                // What the verdict leads to (a report, a reviewer) counted in the same hold.
                st.following += 1;
            }
            ours
        };
        if ours {
            let _following = crate::chat::Following(Arc::clone(&chat));
            apply(&inner, &chat, goal.id, verdict);
        }
    });
}

/// What the reviewer decided changes the goal: met (said, then gone), not yet (a report starts
/// the next turn), blocked (until the user's next message), paused. None: no reviewer could
/// tell, and none is asked now (no connector): the goal stays on, unchecked.
fn apply(inner: &Arc<Inner>, chat: &Arc<Chat>, goal: i64, verdict: Option<Verdict>) {
    let id = &chat.id;
    // The engine letting the folder go acts on nothing more: the next one reviews again.
    let still = !inner.leaving()
        && inner
            .goal_of(id)
            .is_some_and(|g| g.id == goal && g.state == GoalState::On);
    let Some(verdict) = verdict.filter(|_| still) else {
        edit(inner, id, |g| g.checking = false);
        if !inner.leaving() {
            inner.goal_judged(chat);
        }
        return;
    };
    let now = now_ms();
    match verdict {
        Verdict::Done(reason) => {
            edit(inner, id, |g| {
                g.state = GoalState::Done;
                g.checking = false;
                g.at = now;
                // Cloned: the meta shows the reason, the journal logs it.
                g.why = Some(reason.clone()).filter(|r| !r.is_empty());
                g.next = None;
            });
            log(inner, chat, Kind::Work, prompt::met(&reason));
            forget_met(inner, id, goal);
            inner.goal_judged(chat);
            // Its rounds ran unreviewed: their work is reviewed once, now (`review`). The goal is
            // named by when it was set.
            inner.review_goal(chat, goal);
        }
        Verdict::Continue(reason, next) => {
            // The user's limit: reviewed to its last round, then paused rather than relaunched.
            let limited = inner.goal_of(id).is_some_and(|g| g.limit_reached(now));
            let text = prompt::not_met(&reason, &next);
            edit(inner, id, |g| {
                g.checking = false;
                g.why = Some(reason);
                g.next = Some(next);
                if !limited {
                    g.round += 1;
                }
            });
            if limited {
                pause(inner, id, true);
                inner.goal_judged(chat);
            } else {
                relaunch(inner, chat, text);
            }
        }
        Verdict::Blocked(reason) => {
            edit(inner, id, |g| {
                g.state = GoalState::Blocked;
                g.checking = false;
                g.at = now;
                // Cloned: as for a met goal.
                g.why = Some(reason.clone()).filter(|r| !r.is_empty());
                g.next = None;
            });
            // It waits for the user now: back from its snooze for good, as for an approval. Its
            // turns from now on are reviewed each as they end.
            inner.wake_early(id);
            inner.goal_work.lock().remove(id);
            log(inner, chat, Kind::Work, prompt::blocked(&reason));
            inner.goal_judged(chat);
        }
        Verdict::Paused => {
            pause(inner, id, false);
            inner.goal_judged(chat);
        }
    }
}

/// The review of goal `goal`: a verdict, or the agent's own word when no reviewer gives one;
/// None when no model can be asked at all.
async fn review(inner: &Arc<Inner>, chat: &Arc<Chat>, goal: i64) -> Option<Verdict> {
    let id = &chat.id;
    let objective = inner.goal_of(id)?.text;
    let end = chat.mem.count();
    // The latest messages whole, as the next turn would get them: from where the turn began.
    let (opened, idle) = {
        let st = chat.st.lock();
        (st.turn_from.unwrap_or(end.saturating_sub(1)), st.idle)
    };
    let tooled = (opened..end).any(|i| chat.mem.message(i).is_some_and(|r| r.kind == Kind::Tool));
    let idle = if tooled { 0 } else { idle + 1 };
    chat.st.lock().idle = idle;
    let round = inner.goal_of(id).map_or(0, |g| g.round);
    // The goal's block as the agent read it: the sentence that names the tool only where the
    // agent has it.
    let block = inner
        .goal_block(id, inner.goal_tool_for(id))
        .unwrap_or_default();
    // Where its context goes: the system prompt, the view (or the history), the goal as the
    // agent read it, the latest messages, the task.
    let mut spread = Spread::of(Call::Review, 0);
    spread.add(Part::State, block.len());
    let (system, mut blocks) = if inner.compacts(id) {
        let from = chat.mem.whole(opened.min(end));
        // The summaries before them, as a turn waits for them (seconds).
        if chat.mem.settle(from).await.is_err() {
            return None;
        }
        let mut blocks = chat.mem.view(from);
        spread.add_view(&blocks);
        // The goal as the agent read it, then the latest messages, marked: what the reviewer
        // reads next time starts the same.
        blocks.push(Block::new(block, false));
        let latest = latest(&chat.mem, from, end);
        // Allocated: the block, once per review.
        let latest = format!("{}{latest}", prompt::REVIEW_HEAD);
        spread.add(Part::Messages, latest.len());
        blocks.push(Block::new(latest, true));
        (inner.system(id), blocks)
    } else {
        // Smart-Compact off: the history's budgeted selection, as a side question gets it (it
        // leaves out tool steps), then the turn's messages whole, its evidence included.
        let (system, budget): (Arc<str>, usize) = {
            let config = inner.config.read();
            (config.rules.as_str().into(), config.handoff())
        };
        let start = opened.min(end);
        let text = crate::chat::native::handoff(
            &chat.mem,
            0,
            start,
            budget,
            crate::chat::native::Reader::Aside,
        );
        let latest = latest(&chat.mem, start, end);
        // The call's blocks: the history before the turn, the goal, then the turn whole.
        let mut blocks = Vec::with_capacity(4);
        spread.add(Part::Memory, text.len());
        if !text.is_empty() {
            blocks.push(Block::new(text, true));
        }
        blocks.push(Block::new(block, false));
        // Allocated: the block, once per review.
        let latest = format!("{}{latest}", prompt::REVIEW_HEAD);
        spread.add(Part::Messages, latest.len());
        blocks.push(Block::new(latest, true));
        (system, blocks)
    };
    spread.add(Part::System, system.len());
    let task = prompt::task(&objective, round, idle);
    spread.add(Part::Task, task.len());
    blocks.push(Block::new(task, false));
    let mut wait = RETRY;
    loop {
        let picks = inner.judge_picks(id);
        if picks.is_empty() {
            return None;
        }
        let mut down = false;
        for pick in picks {
            match ask(inner, id, &pick, &system, &blocks, &spread).await {
                Ok(Some(v)) => return Some(v),
                // Unreadable each time, or refused: the next reviewer.
                Ok(None) => {}
                Err(()) => down = true,
            }
        }
        if !down {
            return Some(fallback(chat, goal));
        }
        // Waiting, it checks nothing: the line says the goal on, not a check for hours.
        edit(inner, id, |g| g.checking = false);
        tokio::time::sleep(wait).await;
        edit(inner, id, |g| g.checking = true);
        wait = (wait * 2).min(RETRY_MAX);
    }
}

/// The messages `[from, end)` whole, as the reviewer reads them: each as the view shows a message
/// (`kind: text`), apart by a blank line, the later pages of a message joined to its first. By
/// them it tells a tool's output from the agent's own words, which are no evidence.
fn latest(mem: &alpaa_memory::Memory, from: u64, end: u64) -> String {
    // Allocated: the block's text, once per review.
    let mut out = String::new();
    let mut goes_on = false;
    for i in from..end {
        let Some(page) = mem.message(i) else {
            continue;
        };
        let shown = page.show();
        if goes_on {
            // A later page of the message before: its words go on, without its kind again.
            out.push_str(shown.split_once(": ").map_or(shown.as_str(), |(_, t)| t));
        } else {
            if !out.is_empty() {
                out.push_str("\n\n");
            }
            out.push_str(&shown);
        }
        goes_on = page.more;
    }
    out
}

/// One reviewer, `TRIES` replies at most. Ok(None): it refused, or gave no readable verdict;
/// Err: it did not answer for now (an outage, a limit).
async fn ask(
    inner: &Arc<Inner>,
    id: &str,
    pick: &Pick,
    system: &Arc<str>,
    blocks: &[Block],
    spread: &Spread,
) -> Result<Option<Verdict>, ()> {
    for k in 0..TRIES {
        // Allocated: the call owns its blocks; a retry adds the note alone, the same prefix.
        let mut blocks = blocks.to_vec();
        // Cloned: each try tells its own spread (a few numbers).
        let mut spread = spread.clone();
        if k > 0 {
            blocks.push(Block::new(prompt::AGAIN, false));
            spread.add(Part::Task, prompt::AGAIN.len());
        }
        let ask = Ask {
            // Cloned: the call owns its pick.
            pick: pick.clone(),
            system: Arc::clone(system),
            blocks,
            imgs: Vec::new(),
            tools: None,
            // Nobody watches it: a summary's lane, an outage only delays it.
            foreground: false,
        };
        match ask_once(inner, ask, Some(id), Some(Weighed { id, spread }), &|_| {}).await {
            Ok(reply) => {
                if let Some(v) = verdict(&reply) {
                    return Ok(Some(v));
                }
            }
            Err(Failure::Down | Failure::Limit(_)) => return Err(()),
            Err(_) => return Ok(None),
        }
    }
    Ok(None)
}

/// No reviewer could tell: the agent's own word stands, as it said it through the tool in the
/// turn; else the work goes on.
fn fallback(chat: &Chat, goal: i64) -> Verdict {
    let said = chat.st.lock().declared.take();
    match said {
        Some((g, Said::Complete)) if g == goal => Verdict::Done(String::new()),
        Some((g, Said::Blocked(why))) if g == goal => Verdict::Blocked(why),
        _ => Verdict::Continue(prompt::CONTINUE.to_string(), prompt::NEXT.to_string()),
    }
}

impl Inner {
    /// The reviewers of conversation `id`'s goal, preferred first: the one the settings name,
    /// the middle model of the conversation's connector, the other connectors' middle models,
    /// the conversation's own model last (on a server of this machine, `Inner::on_machine`, only
    /// the reviewer set and its own model); those that can take a call now first. Chosen by the tier each
    /// catalog declares, never by a provider's name.
    pub(crate) fn judge_picks(&self, id: &str) -> Vec<Pick> {
        // At its normal speed: the speed the conversation chose is for its turns.
        let own = self.pick_of(id).map(|p| Pick { speed: None, ..p });
        let middle = |connector: &str| self.tier_pick(connector, Tier::Middle);
        // Owned: the settings' reviewer and the connectors' ids, out of the settings' lock
        // before each connector is asked (which reads the usage book, never under it).
        let (set, ids): (Option<Pick>, Vec<String>) = {
            let cfg = self.config.read();
            let ids = cfg.connectors.iter().map(|c| c.id.clone()).collect();
            (cfg.goal_judge.clone(), ids)
        };
        // Allocated: the reviewers in their order. A conversation on a server of this machine:
        // the reviewer set, then its own model, nothing chosen for it elsewhere.
        let mut picks: Vec<Pick> = Vec::new();
        picks.extend(set);
        if !self.on_machine(id) {
            if let Some(own) = &own {
                picks.extend(middle(&own.connector));
            }
            for c in &ids {
                picks.extend(middle(c));
            }
        }
        picks.extend(own);
        // A model of a connector is asked once, whatever its effort (an outage is not retried on
        // the same model).
        let mut seen: Vec<Pick> = Vec::new();
        for p in picks {
            let met = seen
                .iter()
                .any(|s| s.connector == p.connector && s.model == p.model);
            if !met && self.provider(&p.connector).is_some() {
                seen.push(p);
            }
        }
        let (ready, later): (Vec<Pick>, Vec<Pick>) =
            seen.into_iter().partition(|p| self.usable_for(p));
        ready.into_iter().chain(later).collect()
    }

    /// Whether conversation `id`'s agent has the `goal` tool on its pick: a CLI or an agent by
    /// the local MCP server, an API if the model calls tools.
    pub(crate) fn goal_tool_for(&self, id: &str) -> bool {
        let Some(pick) = self.pick_of(id) else {
            return false;
        };
        let served = self
            .config
            .read()
            .connector(&pick.connector)
            .is_some_and(|c| c.kind.is_account() || c.kind == crate::config::ConnectorKind::Agent);
        served
            || self
                .provider(&pick.connector)
                .is_some_and(|p| p.caps(&pick.model).tools)
    }
}
