//! What the engine tells, applied to the model, and what changed said to the views.

use alpaa_engine::goal::GoalState;
use alpaa_engine::{EngineEvent, TurnState};
use gpui::Context;

use super::{Change, Model};

impl Model {
    /// Emits edge-triggered notifications (`CallBack`, `GoalGone`) for conversations in `metas`
    /// compared against their previous state in `self.list`.
    fn emit_conversation_edges(
        &self,
        metas: &[alpaa_engine::conversations::Meta],
        cx: &mut Context<Model>,
    ) {
        // A question waiting for the user's answer, new (its agent waits on it or went on): it
        // may call the user back, as an approval.
        for m in metas
            .iter()
            .filter(|m| alpaa_engine::questions::asks_user(m))
        {
            let had = self
                .meta(&m.id)
                .is_some_and(alpaa_engine::questions::asks_user);
            if !had {
                cx.emit(Change::CallBack {
                    // Owned: the event outlives the list's borrow.
                    id: m.id.clone(),
                    moment: alpaa_engine::notify::Moment::Asks,
                });
            }
        }
        // A goal of the user the agent replaced (through its tool): offered back. A goal that
        // comes to met or blocked may call the user back.
        for m in metas.iter().filter(|m| m.goal.is_some()) {
            let before = self.meta(&m.id).and_then(|o| o.goal.as_ref());
            if let Some(new) = m.goal.as_ref()
                && matches!(new.state, GoalState::Done | GoalState::Blocked)
                && before.is_none_or(|old| old.id != new.id || old.state != new.state)
            {
                cx.emit(Change::CallBack {
                    // Owned: the event outlives the list's borrow.
                    id: m.id.clone(),
                    moment: alpaa_engine::notify::Moment::Goal {
                        met: new.state == GoalState::Done,
                    },
                });
            }
            if let (Some(old), Some(new)) = (before, m.goal.as_ref())
                && alpaa_engine::goal::replaced_by_agent(old, new)
            {
                cx.emit(Change::GoalGone {
                    // Owned: the event outlives the list's borrow.
                    id: m.id.clone(),
                    // Cloned: the notice keeps the goal for its Undo.
                    goal: Box::new(old.clone()),
                    replaced: true,
                });
            }
        }
    }

    pub(super) fn apply(&mut self, ev: EngineEvent, cx: &mut Context<Model>) {
        match ev {
            EngineEvent::Conversations(list) => {
                self.emit_conversation_edges(&list, cx);
                self.replace_list(list);
                // A branch opened before its snapshot is chosen now; a pane still open is not
                // chosen again, which would undo a later choice in its family.
                self.place_choices();
                cx.emit(Change::List);
            }
            EngineEvent::Metas { set, gone } => {
                if set.is_empty() && gone.is_empty() {
                    // Config-only flush (for example default effort or speed changed on the empty
                    // screen): notify config-dependent views without relisting 5,000+ rows.
                    cx.emit(Change::Config);
                } else {
                    self.emit_conversation_edges(&set, cx);
                    self.apply_delta(set, gone);
                    self.place_choices();
                    cx.emit(Change::List);
                }
            }
            EngineEvent::Schedules(list) => {
                self.schedules = list;
                cx.emit(Change::Schedules);
            }
            EngineEvent::Worklists(lists) => {
                self.worklists = lists;
                cx.emit(Change::Worklists);
            }
            EngineEvent::WorklistDone { text, .. } => cx.emit(Change::WorklistDone(text)),
            EngineEvent::Projects(projects) => {
                self.projects = projects;
                self.list_rev += 1;
                cx.emit(Change::List);
            }
            EngineEvent::Worked(found) => self.worked(found, cx),
            EngineEvent::RulesJudged => self.look_instructions(cx),
            EngineEvent::Opened { id, count } => {
                let t = self.threads.entry(id.clone()).or_default();
                // Open again once another process let it go: what it wrote meanwhile is at the
                // end, loaded again from there.
                if t.elsewhere && t.opened {
                    t.unload_all();
                }
                t.elsewhere = false;
                if let Some((from, to)) = t.opened(count) {
                    self.engine.load(&id, from, to);
                }
                self.read_cli_agents(&id, cx);
                cx.emit(Change::Thread(id));
            }
            EngineEvent::Unopened { id } => {
                // It could not open (its failure says why, in place): no page asked of it is
                // coming, and a message to bring into view there waits no more. Shown again,
                // it is opened again.
                let t = self.threads.entry(id.clone()).or_default();
                t.loading_older = None;
                t.loading_newer = None;
                if self.reveal.as_ref().is_some_and(|(r, _)| *r == id) {
                    self.reveal = None;
                }
                cx.emit(Change::Thread(id));
            }
            EngineEvent::Messages { id, from, roots } => {
                let t = self.threads.entry(id.clone()).or_default();
                match t.page(from, roots) {
                    Some(true) => cx.emit(Change::Older(id)),
                    Some(false) => cx.emit(Change::Thread(id)),
                    None => {}
                }
            }
            EngineEvent::Logged { id, roots } => {
                // Shown in a pane, the active one or not.
                let shown_now = self.panes.holds(&id);
                let sent = self.just_sent(&id);
                let t = self.threads.entry(id.clone()).or_default();
                // An approval that came before its tool call settles after it.
                for r in &roots {
                    t.asks.logged(r.i, r.kind);
                }
                if t.logged(roots, shown_now, sent) && sent {
                    self.sent.remove(&id);
                }
                // Not shown, it keeps its end only: what is read there comes back as it is read.
                if !shown_now {
                    t.unload(u64::MAX);
                }
                cx.emit(Change::Thread(id));
            }
            EngineEvent::Delta { id, thought, text } => {
                let shown = self.panes.holds(&id);
                let t = self.threads.entry(id.clone()).or_default();
                if thought {
                    t.thinking.push_str(&text);
                } else {
                    t.streaming.push_str(&text);
                }
                if shown {
                    cx.emit(Change::Stream(id));
                }
                // No `Model` observer reads streaming buffers; `ThreadView` subscribes to
                // `Change::Stream`, so skip `cx.notify()` on every background token.
                return;
            }
            EngineEvent::Restream { id } => {
                let shown = self.panes.holds(&id);
                let t = self.threads.entry(id.clone()).or_default();
                t.streaming.clear();
                t.thinking.clear();
                t.stream_gen += 1;
                if shown {
                    cx.emit(Change::Stream(id));
                }
                return;
            }
            EngineEvent::Turn { id, state, began } => {
                let t = self.threads.entry(id.clone()).or_default();
                // An idle turn that says none ended keeps the last one's.
                if let Some(b) = began {
                    t.began = Some(b);
                    // Each turn seen at work, once: its duration stays exact when the next one
                    // begins (`waiting::kept`).
                    if t.begans.last() != Some(&b) {
                        t.begans.push(b);
                    }
                }
                if state == TurnState::Idle {
                    t.streaming.clear();
                    t.thinking.clear();
                    t.stream_gen += 1;
                    // The agent's list is the turn's.
                    t.todos.clear();
                    // Still named by its first line: a quick model gives it a short title.
                    self.engine.title_after_turn(&id);
                }
                if state == TurnState::Running {
                    t.failure = None;
                }
                // A turn at work that ends: marked in the list if the user looked elsewhere.
                let ended = t.running() && state == TurnState::Idle;
                let failed = t.failure.is_some();
                // A turn that begins to wait for a usage limit's reset: the conversation can no
                // longer work, which calls the user back as a decision does.
                let out_of_usage =
                    state.out_of_usage() && !t.turn.as_ref().is_some_and(TurnState::out_of_usage);
                t.turn = Some(state);
                if out_of_usage {
                    // Copied: the event names it, the thread's change too.
                    cx.emit(Change::CallBack {
                        id: id.clone(),
                        moment: alpaa_engine::notify::Moment::OutOfUsage,
                    });
                }
                if ended {
                    self.ended_unseen(&id, failed);
                    // Copied: the event names it, the thread's change too.
                    cx.emit(Change::CallBack {
                        id: id.clone(),
                        moment: alpaa_engine::notify::Moment::Ended,
                    });
                }
                cx.emit(Change::Thread(id));
            }
            EngineEvent::Draft { id, text } => {
                // Back before what the field holds: nothing typed since is lost.
                let held = self
                    .drafts
                    .get(&id)
                    .cloned()
                    .or_else(|| self.meta(&id).map(|m| m.draft.clone()))
                    .unwrap_or_default();
                let draft = if held.trim().is_empty() {
                    text
                } else {
                    format!("{text}\n\n{held}")
                };
                self.drafts.insert(id.clone(), draft);
                cx.emit(Change::Draft(id));
            }
            EngineEvent::Drafted { id, text } => {
                // Saved by a front end (a terminal on the same conversation): the list's copy
                // follows, and the field takes it in if it holds nothing more.
                if let Some(m) = self.meta_mut(&id) {
                    // Cloned: the list snapshot and composer each keep their own copy of the draft.
                    m.draft = text.clone();
                }
                crate::composer::drafted(self, id, text, cx);
            }
            EngineEvent::Failure { id, failure } => {
                let t = self.threads.entry(id.clone()).or_default();
                // Held by another a1pa process: not a failure, it opens here once free.
                if failure.elsewhere() {
                    t.elsewhere = true;
                    t.failure = None;
                } else {
                    t.failure = Some(failure);
                    // Said after its turn ended unseen: the mark becomes a failure's.
                    self.seen.failed(&id);
                }
                cx.emit(Change::Thread(id));
            }
            // Kept with the conversation (`Meta::marks`), which the list brings: its line shows
            // where it happened, before the reply about to be written.
            EngineEvent::Switched { id, .. } => cx.emit(Change::Thread(id)),
            EngineEvent::Connectors(list) => {
                let emptied = !self.connectors.is_empty() && list.is_empty();
                let first = self.connectors.is_empty() && !list.is_empty();
                self.connectors = list;
                self.found.follow(&self.connectors);
                // The last connector gone: the CLIs on the machine are offered again; the
                // first one set up: nothing is offered any more.
                if emptied || first {
                    self.look_for_clis(cx);
                }
                cx.emit(Change::Connectors);
            }
            EngineEvent::Context { id, spread } => {
                // The model button only uses the last turn. Other calls belong to the detailed
                // context breakdown in the terminal and on the phone.
                if spread.call == alpaa_engine::context::Call::Turn {
                    self.threads.entry(id).or_default().spreads.keep(spread);
                }
            }
            // The coding agent's approvals: a card where it is asked, after the last message
            // logged (its tool call), its quiet record there once answered (here or elsewhere),
            // gone when taken back (`asks`).
            EngineEvent::Approval { id, approval } => {
                let typing = self.typing();
                let t = self.threads.entry(id.clone()).or_default();
                let last = t
                    .count
                    .and_then(|n| n.checked_sub(1))
                    .map(|i| (i, t.roots.get(&i).map(|r| r.kind)));
                let waited = t.asks.waits();
                t.asks.asked(approval, typing, last);
                // Once it showed long enough without a keystroke, a message the user sends
                // answers it: the composer's main button says so then, without a key typed to
                // redraw it.
                // Copied: the timer names the conversation it redraws.
                redraw_when_cards_take(id.clone(), super::asks::MESSAGE_GUARD, cx);
                // Copied: the event names it, the thread's change too.
                cx.emit(Change::CallBack {
                    id: id.clone(),
                    moment: alpaa_engine::notify::Moment::Asks,
                });
                cx.emit(Change::Thread(id));
                // Waiting on the user now: the list's sections and counts say it at once.
                if !waited {
                    cx.emit(Change::List);
                }
            }
            EngineEvent::Approved {
                id,
                approval,
                decision,
            } => {
                let t = self.threads.entry(id.clone()).or_default();
                let waited = t.asks.waits();
                t.asks.resolved(&approval, decision);
                let waits = t.asks.waits();
                cx.emit(Change::Thread(id));
                // Nothing waits on the user any more: the list's counts say it at once.
                if waited != waits {
                    cx.emit(Change::List);
                }
            }
            // Slower than asked: said under the composer; as asked, that line goes.
            EngineEvent::SpeedRan {
                id,
                asked,
                ran,
                why,
            } => {
                let t = self.threads.entry(id.clone()).or_default();
                t.slower = match (asked, ran) {
                    (Some(asked), ran) if ran.as_ref() != Some(&asked) => Some((asked, why)),
                    _ => None,
                };
                cx.emit(Change::Thread(id));
            }
            // The conversation's mode changed with it (the list brings it): one calm line.
            EngineEvent::Jobs { id, jobs } => {
                self.threads.entry(id.clone()).or_default().jobs = jobs;
                cx.emit(Change::Thread(id));
            }
            EngineEvent::CliAgent { id, agent } => self.cli_agent_row(id, agent, cx),
            EngineEvent::CliAgentEntry { id, call, n, entry } => {
                self.cli_agent_entry(id, call, n, entry, cx)
            }
            EngineEvent::Todos { id, todos } => {
                let shown = self.panes.holds(&id);
                self.threads.entry(id.clone()).or_default().todos = todos;
                // Drawn in the live row: no row to make again, and skip notifying when off-screen.
                if shown {
                    cx.emit(Change::Stream(id));
                }
                return;
            }
            EngineEvent::RanIn { id, mode } => {
                let t = self.threads.entry(id.clone()).or_default();
                let after = t.count.and_then(|n| n.checked_sub(1));
                t.asks.ran_in = Some((mode, after));
                cx.emit(Change::Thread(id));
            }
            EngineEvent::Git { folder, update } => {
                let change = self.git_update(folder, update);
                cx.emit(change);
            }
            EngineEvent::Scripts(runs) => self.scripts_ran(runs, cx),
            EngineEvent::Unfinished(marks) => self.unfinished_found(marks, cx),
            EngineEvent::CopyAside { ids, aside } => {
                // A copy's work nobody asked for (Undo, the start): said under each composer of
                // the copy, as a setup asked here says its failures.
                let line = alpaa_engine::copies::said::aside_line(&aside);
                for id in ids {
                    // Copied: each conversation's line (a short one, a few conversations).
                    self.copy_said.insert(id, line.clone());
                }
                cx.notify();
            }
            EngineEvent::Synced { ids, said } => {
                // A sync nobody asked for: said under each composer of the repository, as a
                // copy's work is; a plain push says nothing, and takes the line before away.
                if said.worth_a_line() {
                    let line = alpaa_engine::git_sync::said::line(&said);
                    for id in ids {
                        // Copied: each conversation's line (a short one, a few conversations),
                        // and whether it asks something of the user (a click opens the panel).
                        self.sync_said.insert(id, (line.clone(), said.asks()));
                    }
                } else {
                    for id in &ids {
                        self.sync_said.remove(id);
                    }
                }
                cx.notify();
            }
            EngineEvent::Brief { id, update } => {
                // A brief this window never asked for (another front end's) is kept too: its
                // dialog opened here shows it as it comes. The map keeps its key; the change
                // names the conversation.
                self.briefs
                    .entry(id.clone())
                    .or_insert_with(|| alpaa_engine::fresh::Brief::asked(None))
                    .apply(update);
                cx.emit(Change::Brief(id));
            }
            EngineEvent::Side { id, update } => {
                // The map keeps its key; the change names the conversation.
                self.sides.entry(id.clone()).or_default().apply(update);
                cx.emit(Change::Side(id));
            }
            EngineEvent::Phones(view) => {
                self.phones = view;
                cx.emit(Change::Phones);
            }
            // The settings read it from the engine as they draw.
            EngineEvent::GitBash(_) => cx.emit(Change::GitBash),
            // Another app has the work: it said whether to wait, nothing is asked here.
            EngineEvent::MovedOut => crate::background::quit(cx),
            EngineEvent::Update(_) => cx.emit(Change::Update),
            // The window hosts: its own view says the same (`Phones`).
            EngineEvent::Pairing(_) => {}
            // A banked reset spent, or not: the window says it in a line.
            EngineEvent::ResetSpent { connector, said } => {
                cx.emit(Change::ResetSpent { connector, said })
            }
            EngineEvent::Requests(boards) => {
                self.requests.clear();
                for board in boards {
                    // Owned: map key keeps the project root.
                    self.requests.insert(board.project.clone(), board);
                }
                cx.emit(Change::Requests);
            }
            EngineEvent::RequestsArrived(notice) => {
                cx.emit(Change::RequestsArrived(notice));
            }
            EngineEvent::RequestRephrase {
                project,
                seq,
                update,
            } => {
                cx.emit(Change::RequestRephrase {
                    project,
                    seq,
                    update,
                });
            }
        }
        cx.notify();
    }
}

/// Conversation `id` redrawn once one of its cards takes the user's message (`Asks::takes_in`),
/// `after` from now and again while they type: the composer's main button then says it answers.
fn redraw_when_cards_take(id: String, after: std::time::Duration, cx: &mut Context<Model>) {
    cx.spawn(async move |this, cx| {
        cx.background_executor().timer(after).await;
        let _ = this.update(cx, |m, cx| {
            let typed_at = m.typed_at;
            match m.threads.get(&id).and_then(|t| t.asks.takes_in(typed_at)) {
                // Still typed in the last 1.5 s: looked at again once that is over.
                Some(left) => redraw_when_cards_take(id, left, cx),
                None => cx.emit(Change::Thread(id)),
            }
        });
    })
    .detach();
}
