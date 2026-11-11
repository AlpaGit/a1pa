//! What the engine tells the terminal (AGENTS.md §6: events back from the engine), where the
//! link to it stands, and the timers: a conversation another process holds tried again, a
//! search asked once the user paused, drafts saved, drafts from another front end taken in.

use std::time::{Duration, Instant};

use alpaa_core::Kind;
use alpaa_engine::host::LinkState;
use alpaa_engine::search::Found;
use alpaa_engine::{EngineEvent, TurnState};

use super::{App, FRAME, Overlay, PAGE, RETRY, TYPING};
use crate::port::{Msg, Port};
use crate::texts;

impl<P: Port> App<P> {
    pub fn handle(&mut self, msg: Msg) {
        match msg {
            Msg::Term(ev) => self.input(ev),
            Msg::Engine(ev) => self.apply(*ev),
            Msg::Link(state) => self.linked(state),
            Msg::Found { query, found } => self.found(&query, found),
            Msg::InputGone => self.quit = true,
            Msg::Colors(colors) => self.setup.colors = Some(colors),
            Msg::SystemDark(dark) => self.setup.system_dark = dark,
            // A connector set up meanwhile: nothing to offer any more.
            Msg::Clis(found) if self.wants_clis() => self.found = Some(found),
            Msg::Clis(_) => {}
            Msg::Worked(folders) => self.worked_in = folders,
            Msg::Skills(n, skills) if n == self.skills_asked => self.skills = skills,
            Msg::Skills(..) => {}
            Msg::Joined { id, files, failed } => self.joined(&id, files, failed),
            Msg::Clipboard { id, pasted } => self.clipboard_read(id, pasted),
            Msg::Editor { id, picked } => self.editor_read(id, picked),
            Msg::Context { id, taken } => self.context_read(id, taken),
            Msg::ForgeItem { id, read } => self.forge_item_read(id, read),
            Msg::Seen { id, seen } => {
                self.programs.insert(id, seen);
            }
            Msg::Tidied { parent, ids } => self.tidied(parent, ids),
            Msg::JobOutput { id, job, out } => self.job_output_came(id, job, out),
            Msg::Used { id, used } => {
                if let Some(used) = used {
                    self.used = Some((id, used));
                }
            }
            Msg::Templates(list) => self.slash.templates = list,
            Msg::Analytics(a) => self.analytics_came(*a),
            Msg::Instructions { id, found } => self.instructions_came(id, found),
            Msg::Optimized { id, started } => self.optimized(id, started),
            Msg::OptimizeUndone { id, done } => self.optimize_undone(id, done),
            Msg::Always(written) => self.always_written(written),
            Msg::RoomOpened(room) => self.room_opened(room),
            Msg::Registry(read) => self.registry_came(read),
            Msg::Listing(l) => self.listing_came(*l),
            Msg::Heard(h) => self.heard(h),
        }
        // Whatever closed the phone's dialog, or linked to another engine, the pairing follows.
        self.follow_pairing();
    }

    pub fn apply(&mut self, ev: EngineEvent) {
        self.take(ev);
        // An approval that came up, or went: its keys wait from now on.
        self.note_card(Instant::now());
    }

    fn take(&mut self, ev: EngineEvent) {
        match ev {
            EngineEvent::Conversations(list) => {
                // The row the keys move stays on its conversation when the list moves.
                let held = self.listed_family().map(|f| f.root);
                self.list = list;
                let rows = self.listed();
                self.list_sel = held
                    .and_then(|r| {
                        rows.iter()
                            .position(|row| row.family().is_some_and(|f| f.root == r))
                    })
                    .unwrap_or(self.list_sel)
                    .min(rows.len().saturating_sub(1));
                self.goal_dialog_follows();
                self.decisions_follow();
            }
            EngineEvent::Projects(projects) => self.projects = projects,
            EngineEvent::Schedules(list) => self.schedules = list,
            EngineEvent::Worklists(lists) => self.worklists = lists,
            // Said in the status line, calmly.
            EngineEvent::WorklistDone { text, .. } => self.worklist_line = Some((text, self.now)),
            EngineEvent::Opened { id, count } => self.opened(&id, count),
            EngineEvent::Messages { id, from, roots } => {
                let t = self.threads.entry(id.clone()).or_default();
                t.loading_older = false;
                for r in roots {
                    t.roots.insert(r.i, r);
                }
                t.loaded_from = t.loaded_from.min(from);
                t.rebuild();
            }
            EngineEvent::Logged { id, roots } => {
                let t = self.threads.entry(id).or_default();
                let replies = roots.iter().any(|r| r.kind != Kind::User);
                for r in roots {
                    t.count = Some(t.count.unwrap_or(0).max(r.i + 1));
                    t.roots.insert(r.i, r);
                }
                if replies {
                    t.clear_stream();
                }
                t.rebuild();
            }
            EngineEvent::Delta { id, thought, text } => {
                let t = self.threads.entry(id).or_default();
                if thought {
                    t.thinking.push_str(&text);
                } else {
                    t.streaming.push_str(&text);
                }
            }
            EngineEvent::Restream { id } => self.threads.entry(id).or_default().clear_stream(),
            EngineEvent::Turn { id, state, began } => {
                let idle = state == TurnState::Idle;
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
                if idle {
                    t.clear_stream();
                }
                if state == TurnState::Running {
                    t.failure = None;
                }
                // A turn at work that ends in a conversation not shown: marked in the list.
                let ended = t.running() && idle;
                let failed = t.failure.is_some();
                t.turn = Some(state);
                t.mark_live();
                if ended {
                    // The conversation shown, unless a dialog covers it.
                    let looking = match &self.overlay {
                        None => self.current.as_deref(),
                        Some(_) => None,
                    };
                    self.seen.ended(&id, failed, looking);
                }
            }
            EngineEvent::Failure { id, failure } => {
                let t = self.threads.entry(id.clone()).or_default();
                if failure.elsewhere() {
                    t.elsewhere = true;
                    t.failure = None;
                } else {
                    // Opening it failed for another reason than the lock: said as it is.
                    t.failure = Some(failure);
                    // Said after its turn ended unseen: the mark becomes a failure's.
                    self.seen.failed(&id);
                }
            }
            EngineEvent::Draft { id, text } => {
                // A conversation not shown here yet: the engine put the text in its draft, which
                // showing it reads; a composer made now would save it alone over the draft.
                let Some(c) = self.drafts.get_mut(&id) else {
                    return;
                };
                c.put_back(&text);
                self.sync_draft(&id);
            }
            EngineEvent::Drafted { id, text } => {
                // Saved by a front end (the window, on the same conversation): the list's copy
                // follows, and the composer takes it in if it holds nothing more.
                if let Some(m) = self.list.iter_mut().find(|m| m.id == id) {
                    m.draft = text.clone();
                }
                self.drafted.insert(id, text);
                self.take_drafts(Instant::now());
            }
            EngineEvent::Switched { id, from, to, why } => {
                let name = |c: &str| {
                    self.connectors
                        .iter()
                        .find(|v| v.config.id == c)
                        .map_or(c.to_string(), |v| v.config.name.clone())
                };
                let line = texts::switched()
                    .replace("{to}", &name(&to))
                    .replace("{from}", &name(&from))
                    .replace("{why}", &texts::switch_why(&why));
                let t = self.threads.entry(id).or_default();
                let at = t.count.unwrap_or(0);
                t.switched = Some((at, line));
            }
            EngineEvent::Connectors(list) => {
                self.connectors = list;
                self.default_pick = self.port.default_pick();
                self.look_for_clis(Instant::now());
            }
            // It could not open (its failure says why): no page asked of it is coming.
            EngineEvent::Unopened { id } => {
                if let Some(t) = self.threads.get_mut(&id) {
                    t.loading_older = false;
                }
            }
            EngineEvent::Side { id, update } => self.side_update(&id, update),
            // TEMP: a fresh start's brief, shown in its preview (item 56 of the list of reprises;
            // waits for: the approved questions the coordinator queued before it).
            EngineEvent::Brief { .. } => {}
            EngineEvent::GitBash(state) => self.git_bash = state,
            // This terminal hosts the engine: its own view of the phones; else the host's word,
            // to this front end alone while it holds the pairing.
            EngineEvent::Phones(v) => {
                self.see_pairing(alpaa_engine::phone::PairingView::of(&v));
            }
            EngineEvent::Pairing(v) => self.see_pairing(v),
            EngineEvent::ResetSpent { connector, said } => self.reset_said(&connector, said),
            EngineEvent::Memory { .. } | EngineEvent::Git { .. } => {}
            EngineEvent::Context { id, spread } => {
                // A call ended: what the conversation used is read again while its dialog shows.
                let shown = matches!(self.overlay, Some(super::overlay::Overlay::Spread(..)))
                    && self.current.as_deref() == Some(id.as_str());
                if shown {
                    self.port.used(&id);
                }
                self.threads.entry(id).or_default().spreads.keep(spread);
            }
            EngineEvent::Approval { id, approval } => {
                let list = self.approvals.entry(id.clone()).or_default();
                if !list.iter().any(|a| a.id == approval.id) {
                    list.push(approval);
                }
                if self.current.as_deref() == Some(id.as_str()) && list.len() == 1 {
                    self.choice = 0;
                }
            }
            EngineEvent::Approved { id, approval, .. } => self.resolved(&id, &approval),
            EngineEvent::Jobs { id, jobs } => {
                self.threads.entry(id).or_default().jobs = jobs;
            }
            EngineEvent::RanIn { id, mode } => {
                let t = self.threads.entry(id).or_default();
                let at = t.count.unwrap_or(0);
                t.ran_in = Some((at, mode));
            }
            // Slower than asked: said on the status line; as asked, that line goes.
            EngineEvent::SpeedRan {
                id,
                asked,
                ran,
                why,
            } => {
                let t = self.threads.entry(id).or_default();
                t.slower = match (asked, ran) {
                    (Some(asked), ran) if ran.as_ref() != Some(&asked) => Some((asked, why)),
                    _ => None,
                };
            }
        }
    }

    /// The link to the engine changed: a new one (this process runs the engine now, or is the
    /// client of the one that does) voids what streamed, its events follow, and the conversation
    /// shown opens there; another build is said in one line; the catch-up of a client's link
    /// marks what ended while it was down.
    pub fn linked(&mut self, state: LinkState) {
        match state {
            LinkState::OtherBuild { theirs } => self.other_build = Some(theirs),
            // What streamed at the welcome has come: what worked before the link and does not
            // now ended while it was down.
            LinkState::CaughtUp { same_run: true } => {
                let threads = &self.threads;
                let now = |id: &str| {
                    let t = threads.get(id)?;
                    (!t.running()).then_some(t.failure.is_some())
                };
                // The conversation shown, unless a dialog covers it.
                let looking = match &self.overlay {
                    None => self.current.as_deref(),
                    Some(_) => None,
                };
                self.seen.caught_up(now, looking);
            }
            // Another run of the host: it cut what worked, and resumes it or says so.
            LinkState::CaughtUp { same_run: false } => self.seen.forget_away(),
            LinkState::Hosting | LinkState::Connected => {
                match state {
                    // Owned: the ids wait for the catch-up, past this borrow (a few at most).
                    LinkState::Connected => self.seen.relinked(
                        self.threads
                            .iter()
                            .filter(|(_, t)| t.running())
                            .map(|(id, _)| id.clone()),
                    ),
                    _ => self.seen.forget_away(),
                }
                self.other_build = None;
                // The engine linked to tells Git Bash as it stands (a host's own start, or the
                // welcome of a client): the former one's word is void.
                self.git_bash = Default::default();
                // What the former engine asked is void there: its calls stopped. The pairing
                // held there too: asked again of this one (`follow_pairing`).
                self.approvals.clear();
                self.pairing_held = false;
                if let Some(super::overlay::Overlay::Phone(d)) = &mut self.overlay {
                    *d = super::PhoneDialog::default();
                }
                if self.focus == super::Focus::Approval {
                    self.focus = super::Focus::Composer;
                }
                self.default_mode = self.port.default_mode();
                for t in self.threads.values_mut() {
                    t.clear_stream();
                    t.turn = None;
                    t.failure = None;
                    t.elsewhere = false;
                    // The former engine's held processes went with it; the catch-up tells what runs.
                    t.jobs.clear();
                }
                if let Some(id) = self.current.clone() {
                    self.port.open(&id);
                }
                self.default_pick = self.port.default_pick();
                self.note_card(Instant::now());
            }
        }
    }

    /// A conversation opened (by this terminal, or by another front end): what is shown loads.
    fn opened(&mut self, id: &str, count: u64) {
        let shown = self.current.as_deref() == Some(id);
        let t = self.threads.entry(id.to_string()).or_default();
        t.elsewhere = false;
        let known = t
            .count
            .unwrap_or(0)
            .max(t.roots.keys().next_back().map_or(0, |k| k + 1));
        t.count = Some(count.max(t.count.unwrap_or(0)));
        if !shown {
            return;
        }
        if !t.history {
            t.history = true;
            let mut from = count.saturating_sub(PAGE);
            if let Some(r) = t.reveal {
                from = from.min(r.saturating_sub(PAGE / 4));
            }
            t.loaded_from = from;
            if count > 0 {
                self.port.load(id, from, count);
            }
        } else if count > known {
            self.port.load(id, known, count);
        }
    }

    fn found(&mut self, query: &str, found: Found) {
        let actions = self.actions();
        let models = self.model_entries();
        if let Some(Overlay::Palette(s)) = &mut self.overlay
            && s.sent == query
        {
            s.found = Some(found);
            let n = s.entries(&self.list, &actions, &models).len();
            s.sel = s.sel.min(n.saturating_sub(1));
        }
    }

    /// Timers: a conversation another process holds tried again, drafts saved, drafts from
    /// another front end taken in once the user paused, a search asked once they paused.
    pub fn tick(&mut self, now: Instant) {
        self.now = now;
        // A dialog closed over a conversation whose turn ended under it: seen now.
        if self.overlay.is_none()
            && let Some(id) = self.current.as_deref()
        {
            self.seen.looked(id);
        }
        self.now_ms = chrono::Utc::now().timestamp_millis();
        self.today = chrono::Local::now().date_naive();
        self.follow_look(now);
        if now >= self.next_retry {
            self.next_retry = now + RETRY;
            // The one shown, while another process holds it (the engine tries the others that
            // have messages waiting, at each refresh).
            if let Some(id) = self.current.clone()
                && self.threads.get(&id).is_some_and(|t| t.elsewhere)
            {
                self.port.open(&id);
            }
        }
        if self.next_save.is_some_and(|at| now >= at) {
            self.save_drafts();
        }
        self.reset_when_due(now);
        self.take_drafts(now);
        self.read_level(now);
        self.tick_jobs(now);
        if let Some(Overlay::Palette(s)) = &mut self.overlay
            && let Some(query) = s.due(now)
        {
            self.port.search(&query);
        }
    }

    /// When `tick` has something to do next.
    pub fn next_tick(&self, now: Instant) -> Duration {
        let mut at = self.next_retry;
        if let Some(save) = self.next_save {
            at = at.min(save);
        }
        if !self.drafted.is_empty()
            && let Some(typed) = self.typed_at
        {
            at = at.min(typed + TYPING);
        }
        if let Some(Overlay::Palette(s)) = &self.overlay
            && let Some(due) = s.due_at()
        {
            at = at.min(due);
        }
        // An approval's keys about to answer it: the card says so then. So does the card of a
        // phone waiting.
        if let Some(ready) = self.card_ready_at().filter(|&r| r > now) {
            at = at.min(ready);
        }
        if let Some(ready) = self.phone_ready_at().filter(|&r| r > now) {
            at = at.min(ready);
        }
        // A reset's countdown running out, the line of one spent going, the word of a copy going.
        let copied_ends = self.copied_at.map(|at| at + super::select::COPIED_FOR);
        for end in [
            self.reset_due_at(),
            self.reset_line_ends(),
            copied_ends,
            self.worklist_note_ends(),
        ]
        .into_iter()
        .flatten()
        {
            if end > now {
                at = at.min(end);
            }
        }
        // An undo offered: its line goes when its moment ends.
        if let Some(end) = self.undo.as_ref().map(|(_, done)| *done + super::UNDO)
            && end > now
        {
            at = at.min(end);
        }
        // The microphone's meter, at its own pace.
        if let Some(read) = self.next_level_read() {
            at = at.min(read.max(now));
        }
        // A turn at work: its mark moves one step at a time.
        if self.animating() {
            let since = now.saturating_duration_since(self.started).as_millis() % FRAME.as_millis();
            at = at.min(now + FRAME - Duration::from_millis(since as u64));
        }
        at.saturating_duration_since(now)
            .min(Duration::from_secs(1))
    }
}
