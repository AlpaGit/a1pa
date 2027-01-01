//! What the engine tells the terminal (AGENTS.md §6: events back from the engine), where the
//! link to it stands, and the timers: a conversation another process holds tried again, a
//! search asked once the user paused, drafts saved, drafts from another front end taken in.

use std::time::{Duration, Instant};

use alpaa_core::Kind;
use alpaa_engine::host::LinkState;
use alpaa_engine::notify::Moment;
use alpaa_engine::search::Found;
use alpaa_engine::{EngineEvent, TurnState};

use super::{App, FRAME, Overlay, RETRY, TYPING};
use crate::port::{Msg, Port};
use crate::texts;

impl<P: Port> App<P> {
    pub fn handle(&mut self, msg: Msg) {
        match msg {
            Msg::BrowserProfiles { owner, profiles } => self.browser_profiles_came(owner, profiles),
            Msg::BrowserImported { owner, report } => self.browser_import_came(owner, report),
            Msg::PythonContinued { from, made } => self.python_continued(from, made),
            Msg::Forked { from, made } => self.forked(from, made),
            Msg::BenchState { owner, answer } => self.bench_came(owner, answer),
            Msg::BrowserState {
                owner,
                tabs,
                installing,
                serving,
            } => self.browser_came(owner, tabs, installing, serving),
            Msg::Term(ev) => self.input(ev),
            Msg::Engine(ev) => self.apply(*ev),
            Msg::Link(state) => self.linked(state),
            Msg::Found { query, found } => self.found(&query, found),
            Msg::SubagentLimits { n, id, status } => self.subagent_limits_came(n, id, status),
            Msg::InputGone => self.quit = true,
            Msg::Colors(colors) => self.setup.colors = Some(colors),
            Msg::SystemDark(dark) => self.setup.system_dark = dark,
            // A connector set up meanwhile: nothing to offer any more.
            Msg::Clis(found) if self.wants_clis() => self.found = Some(found),
            Msg::Clis(_) => {}
            Msg::Exported { file, error } => {
                // The work lists' dialog still open: a failed export's path offered again in
                // its field, as it was typed (the list it was for kept), the reason in the line.
                if let Some(super::overlay::Overlay::Worklists(d)) = &mut self.overlay
                    && let Some((list, typed)) = d.exporting.take()
                    && error.is_some()
                    && d.field.is_none()
                {
                    d.field = Some((
                        super::Writes::Export,
                        crate::composer::Composer::with(&typed),
                    ));
                    d.target = Some(list);
                }
                // Allocated: the line said, once per export.
                let line = match error {
                    None => alpaa_engine::worklists::said::exported()
                        .replace("{file}", &file.display().to_string()),
                    Some(why) => {
                        alpaa_engine::worklists::said::export_failed().replace("{why}", &why)
                    }
                };
                self.worklist_line = Some((line, self.now));
            }
            Msg::Skills(n, skills) if n == self.skills_asked => self.skills = skills,
            Msg::Skills(..) => {}
            Msg::Mcp(n, servers) if n == self.mcp_asked => self.mcp = Some(servers),
            Msg::Mcp(..) => {}
            Msg::Recall(n, found) => self.recall_found(n, found),
            Msg::SentIn(n, words, found) => self.goto_found(n, words, found),
            Msg::SentText(n, text) => self.goto_text(n, text),
            Msg::FilesIn { id, query, offered } => self.files_found(id, query, offered),
            Msg::Machine(read) => self.machine_came(read),
            Msg::Load(load) => self.load_came(load),
            Msg::Branched { from, first, made } => self.branched(from, first, made),
            Msg::ConversationExport {
                id,
                format,
                save,
                text,
            } => self.exported_read(&id, format, save, text),
            Msg::ConversationSaved { file, error } => self.conversation_saved(&file, error),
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
            Msg::Scripts { n, id, listed } => self.scripts_came(n, id, listed),
            Msg::ScriptOutput { id, name, out } => self.script_output_came(id, name, out),
            Msg::ScriptRefused(line) => self.said_line = Some(line.into()),
            Msg::Said(line) => self.said_line = Some(line.into()),
            Msg::Fresh { from, made } => self.fresh_started(from, made),
            Msg::Used { id, used } => {
                if let Some(used) = used {
                    self.used = Some((id, used));
                }
            }
            Msg::CliAgents { id, rows } => self.cli_agents_came(id, rows),
            Msg::CliAgent { id, call, thread } => self.cli_agent_came(id, call, thread),
            Msg::Templates(list) => self.slash.templates = list,
            Msg::Analytics(a) => self.analytics_came(*a),
            Msg::Instructions { id, found } => self.instructions_came(id, found),
            Msg::Optimized { id, started } => self.optimized(id, started),
            Msg::CopyMade { id, line } => self.copy_made(id, line),
            Msg::OptimizeUndone { id, done } => self.optimize_undone(id, done),
            Msg::RulesAdded(added) => self.rules_added(added),
            Msg::RulesUndone(undone) => self.rules_undone(undone),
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
                self.default_pick = self.port.default_pick();
                self.subagent_limits = None;
                // A question that waits now, a goal met or blocked: may call the user back.
                self.listed_moments(&list);
                // The row the keys move stays on its conversation when the list moves.
                let held = self.listed_family().map(|f| f.root);
                self.list = list;
                self.after_conversations(held);
            }
            EngineEvent::Metas { set, gone } => {
                self.default_pick = self.port.default_pick();
                if set.is_empty() && gone.is_empty() {
                    return;
                }
                self.subagent_limits = None;
                self.listed_moments(&set);
                let held = self.listed_family().map(|f| f.root);
                let mut reorder = false;
                if !gone.is_empty() {
                    self.list.retain(|m| !gone.contains(&m.id));
                }
                for m in set {
                    match self.list.iter_mut().find(|x| x.id == m.id) {
                        Some(x) => {
                            if x.updated != m.updated {
                                reorder = true;
                            }
                            *x = m;
                        }
                        None => {
                            self.list.push(m);
                            reorder = true;
                        }
                    }
                }
                if reorder {
                    alpaa_engine::conversations::sort_list(&mut self.list);
                }
                self.after_conversations(held);
            }
            EngineEvent::Projects(projects) => self.projects = projects,
            EngineEvent::RulesJudged => self.look_instructions(),
            EngineEvent::Worked(folders) => self.worked_in = folders,
            EngineEvent::Schedules(list) => self.schedules = list,
            EngineEvent::Worklists(lists) => self.worklists = lists,
            // Said in the status line, calmly.
            EngineEvent::WorklistDone { text, .. } => self.worklist_line = Some((text, self.now)),
            EngineEvent::Opened { id, count } => self.opened(&id, count),
            EngineEvent::Messages { id, from, roots } => self.take_page(&id, from, roots),
            EngineEvent::Logged { id, roots } => {
                let t = self.threads.entry(id).or_default();
                let replies = roots.iter().any(|r| r.kind != Kind::User);
                // Under a window, past what is loaded: only the count follows.
                let detached = t.detached();
                for r in roots {
                    t.count = Some(t.count.unwrap_or(0).max(r.i + 1));
                    if !detached {
                        t.roots.insert(r.i, r);
                    }
                }
                if replies {
                    t.clear_stream();
                }
                if !detached {
                    t.rebuild();
                }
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
                    // The agent's list is the turn's.
                    t.todos.clear();
                }
                if state == TurnState::Running {
                    t.failure = None;
                }
                // A turn at work that ends in a conversation not shown: marked in the list.
                let ended = t.running() && idle;
                let failed = t.failure.is_some();
                // A turn that begins to wait for a usage limit's reset: the conversation can no
                // longer work, which calls the user back as a decision does.
                let out_of_usage =
                    state.out_of_usage() && !t.turn.as_ref().is_some_and(TurnState::out_of_usage);
                t.turn = Some(state);
                t.mark_live();
                if out_of_usage {
                    self.call_back(&id, Moment::OutOfUsage, Instant::now());
                }
                if ended {
                    // The conversation shown, unless a dialog covers it.
                    let looking = match &self.overlay {
                        None => self.current.as_deref(),
                        Some(_) => None,
                    };
                    self.seen.ended(&id, failed, looking);
                    self.call_back(&id, Moment::Ended, Instant::now());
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
                let (from_said, to_said) = if why == alpaa_engine::redirect::WHY
                    && let Some(mark) = self.list.iter().find(|m| m.id == id).and_then(|m| {
                        m.marks
                            .iter()
                            .rev()
                            .find(|mk| mk.why == alpaa_engine::redirect::WHY)
                    }) {
                    let model_label = |c: &str, m: &str| match self
                        .connectors
                        .iter()
                        .find(|v| v.config.id == c)
                    {
                        Some(v) => alpaa_engine::connect::Offering::of(v).label(m, texts::demo()),
                        None => alpaa_engine::connect::model_label(m, texts::demo()),
                    };
                    let fm = model_label(&mark.from.0, &mark.from.1);
                    let tm = model_label(&mark.to.0, &mark.to.1);
                    if mark.from.0 == mark.to.0 {
                        (fm, tm)
                    } else {
                        // Allocated: model + account labels for the switch note.
                        (
                            format!("{fm} ({})", name(&mark.from.0)),
                            format!("{tm} ({})", name(&mark.to.0)),
                        )
                    }
                } else {
                    (name(&from), name(&to))
                };
                let line = texts::switched()
                    .replace("{to}", &to_said)
                    .replace("{from}", &from_said)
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
            EngineEvent::Brief { id, update } => self.brief_update(id, update),
            EngineEvent::CopyAside { ids, aside } => self.copy_aside(&ids, &aside),
            EngineEvent::Synced { ids, said } => self.synced(ids, said),
            EngineEvent::Scripts(runs) => self.script_runs = runs,
            // Kept per folder, none for a folder that has none (`unfinished`).
            EngineEvent::Unfinished(marks) => match marks.count() {
                0 => {
                    self.unfinished.remove(&marks.folder);
                }
                // Owned: the map keeps the folder, the list kept with it.
                _ => {
                    self.unfinished.insert(marks.folder.clone(), marks);
                }
            },
            EngineEvent::GitBash(state) => self.git_bash = state,
            EngineEvent::MovedOut => self.quit = true,
            // Only a newer version in place is said here (one line, `view::status`).
            EngineEvent::Update(state) => self.update_ready = state.ready(),
            // This terminal hosts the engine: its own view of the phones; else the host's word,
            // to this front end alone while it holds the pairing.
            EngineEvent::Phones(v) => {
                self.see_pairing(alpaa_engine::phone::PairingView::of(&v));
            }
            EngineEvent::Pairing(v) => self.see_pairing(v),
            EngineEvent::ResetSpent { connector, said } => self.reset_said(&connector, said),
            EngineEvent::Requests(_)
            | EngineEvent::RequestsArrived(_)
            | EngineEvent::RequestRephrase { .. }
            | EngineEvent::Git { .. } => {}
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
                // Copied: the approval goes to the list, its id to what was told.
                let approval_id = approval.id.clone();
                let list = self.approvals.entry(id.clone()).or_default();
                if !list.iter().any(|a| a.id == approval.id) {
                    list.push(approval);
                }
                // Told once, even when a relink tells it again.
                if !self.asked_told.contains(&approval_id) {
                    // Copied: the set keeps the approval's id.
                    self.asked_told.insert(approval_id);
                    self.call_back(&id, Moment::Asks, Instant::now());
                }
                let list = self.approvals.entry(id.clone()).or_default();
                if self.current.as_deref() == Some(id.as_str()) && list.len() == 1 {
                    self.choice = 0;
                }
            }
            EngineEvent::Approved { id, approval, .. } => self.resolved(&id, &approval),
            EngineEvent::Jobs { id, jobs } => {
                self.threads.entry(id).or_default().jobs = jobs;
            }
            EngineEvent::CliAgent { id, agent } => self.cli_agent_row(id, agent),
            EngineEvent::CliAgentEntry { id, call, n, entry } => {
                self.cli_agent_entry(id, call, n, entry)
            }
            EngineEvent::Todos { id, todos } => {
                self.threads.entry(id).or_default().todos = todos;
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
            // Another app has the work: said where the shell takes over (`main`).
            LinkState::Moved => self.quit = true,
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
            LinkState::Hosting | LinkState::Connected if !self.list_told => {
                // The engine's list from now on: where the launch options asked to open is
                // looked for in it (a list told while unlinked held only what waited here).
                self.list_told = true;
                self.try_start();
                self.linked(state);
            }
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
                self.hosting = matches!(state, LinkState::Hosting);
                // And where its update stands (the welcome's, or the host's own).
                self.update_ready = false;
                // The engine linked to tells Git Bash as it stands (a host's own start, or the
                // welcome of a client): the former one's word is void.
                self.git_bash = Default::default();
                // What the former engine asked is void there: its calls stopped. The pairing
                // held there too: asked again of this one (`follow_pairing`).
                self.approvals.clear();
                // A brief the former engine was writing tells no more.
                self.briefs_relinked();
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
                    t.todos.clear();
                    // So did its word on the subagents at work: the catch-up tells those that
                    // still run, the next opening reads those that ended meanwhile.
                    t.agents.retain(|a| a.ended.is_some());
                    t.agents_read = false;
                }
                if let Some(id) = self.current.clone() {
                    self.port.open(&id);
                    // What was asked of the former engine may have been lost with it.
                    self.ask_again(&id);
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
        self.read_cli_agents(id);
        let t = self.threads.entry(id.to_string()).or_default();
        if !t.history {
            t.history = true;
            if count == 0 {
                return;
            }
            // Its last page; to show a message, from a quarter page before it, or a window
            // around it when it is far from the end (in the scrollback, the message alone).
            let inline = self.layout.inline();
            let reveal = t.reveal.filter(|_| !inline);
            let page = super::window::opening(reveal, count);
            t.loaded_from = page.from;
            if page.replaces.is_some() {
                // In place of what was logged while it was not shown (a turn in the background).
                t.asked = Some(page);
                t.scroll = super::Scroll {
                    follow: false,
                    ..super::Scroll::default()
                };
            }
            self.port.load(id, page.from, page.to);
            if inline && let Some(r) = t.reveal {
                self.load_around(id, r);
            }
        } else if count > known && !t.detached() {
            self.port.load(id, known, count);
        }
    }

    fn found(&mut self, query: &str, found: Found) {
        let actions = self.actions();
        let models = self.model_entries();
        let rows = self.family_rows();
        if let Some(Overlay::Palette(s)) = &mut self.overlay
            && s.sent == query
        {
            s.found = Some(found);
            let n = s.entries(&rows, &actions, &models).len();
            s.sel = s.sel.min(n.saturating_sub(1));
        }
    }

    /// Timers: a conversation another process holds tried again, drafts saved, drafts from
    /// another front end taken in once the user paused, a search asked once they paused.
    pub fn tick(&mut self, now: Instant) {
        self.tick_browser(now);
        self.tick_bench(now);
        self.now = now;
        self.follow_subagent_limits();
        // A dialog closed over a conversation whose turn ended under it: seen now.
        if self.overlay.is_none()
            && let Some(id) = self.current.as_deref()
        {
            self.seen.looked(id);
        }
        (self.now_ms, self.today) = self.port.wall_clock();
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
        self.tick_scripts(now);
        self.tick_machine(now);
        if let Some(Overlay::Palette(s)) = &mut self.overlay
            && let Some(query) = s.due(now)
        {
            self.port.search(&query);
        }
        self.recall_tick(now);
        self.goto_tick(now);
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
        if let Some(Overlay::Recall(d)) = &self.overlay
            && let Some(due) = d.due_at()
        {
            at = at.min(due);
        }
        if let Some(Overlay::Goto(d)) = &self.overlay
            && let Some(due) = d.due_at()
        {
            at = at.min(due);
        }
        // An approval's keys about to answer it: the card says so then. So does the card of a
        // phone waiting.
        if let Some(ready) = self.card_ready_at().filter(|&r| r > now) {
            at = at.min(ready);
        }
        // A moment that may call the user back, once it settled.
        if let Some(due) = self.calls_at() {
            at = at.min(due);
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

    fn after_conversations(&mut self, held: Option<String>) {
        // Cloned: short conversation id outlives the immutable borrow across `remember_branch`.
        if let Some(cur) = self.current.clone() {
            self.remember_branch(&cur);
        }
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
        self.try_start();
    }
}
