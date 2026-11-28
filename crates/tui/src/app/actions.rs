//! What the palette offers and does: the actions (each with its key), the previous and next
//! conversation, signing in again (the colors: `colors`).

use alpaa_core::Pick;
use alpaa_engine::ConnectorView;
use alpaa_engine::config::TuiTheme;

use super::overlay::{Action, Modes, Overlay, Signatures};
use super::{App, Focus};
use crate::port::Port;

impl<P: Port> App<P> {
    /// What the palette (or its key) asks.
    pub fn run(&mut self, action: Action) {
        self.overlay = None;
        // What the palette asks starts afresh: no settings wait aside for its Escape.
        self.settings_back = None;
        match action {
            Action::Browser => self.open_browser(),
            Action::Bench => self.open_bench(),
            Action::New => self.new_conversation(),
            Action::Model => self.open_panel(),
            Action::NextModel => self.cycle_model(false),
            Action::PreviousModel => self.cycle_model(true),
            Action::StepModel => self.step_model(false),
            Action::StepBackModel => self.step_model(true),
            Action::CycleSpeed => self.cycle_speed(),
            Action::Mode => {
                let modes = self.modes();
                if self.current.is_some() && (!modes.is_empty() || self.python_only()) {
                    let picked = !modes.is_empty() && self.mode_picked();
                    let mut menu = Modes::new(self.mode(), modes, picked);
                    menu.python_only = self.python_only();
                    self.overlay = Some(Overlay::Modes(menu));
                }
            }
            Action::AgentOptions => {
                if self
                    .current
                    .as_deref()
                    .and_then(|id| self.meta(id))
                    .is_some_and(|m| m.room.is_none())
                {
                    let mut menu = Modes::new(self.mode(), Vec::new(), false);
                    menu.agent = true;
                    menu.python_only = self.python_only();
                    if !menu.python_only {
                        menu.review = self.review().map(|(on, _)| on);
                        menu.auto = Some(self.auto_answers_shown());
                    }
                    self.overlay = Some(Overlay::Modes(menu));
                }
            }
            Action::SubagentLimits => self.open_subagent_limits(false),
            Action::ContinueWithPython(on) => self.continue_with_python(on),
            Action::GlobalSubagentLimits => self.open_subagent_limits(true),
            Action::List => {
                self.list_shown = !self.list_shown;
                if !self.list_shown && self.focus == Focus::List {
                    self.focus = Focus::Composer;
                }
            }
            Action::Previous => self.step_conversation(-1),
            Action::Next => self.step_conversation(1),
            Action::Bottom => self.scroll_bottom(),
            Action::Reconnect => self.reconnect(),
            Action::Help => self.overlay = Some(Overlay::Help(0)),
            Action::Phone => self.open_phone(),
            Action::Import => self.open_import(),
            Action::NextUnseen => self.next_unseen(),
            Action::OpenParent => self.open_parent(),
            Action::StartFresh => self.open_fresh(),
            Action::OpenFreshFrom => self.open_fresh_link(false),
            Action::OpenFreshNext => self.open_fresh_link(true),
            Action::Detach => self.detach_shown(),
            Action::TidyChildren => self.tidy_children(),
            Action::StopChildren => self.stop_children(),
            Action::Track => self.open_track(),
            Action::Tasks => self.open_tasks(),
            Action::Worklists => self.open_worklists(),
            Action::Presets => self.open_presets(),
            Action::Settings => self.open_settings(),
            Action::ReadyAgents => self.open_ready(None),
            Action::ReadyAgent(agent) => self.open_ready(Some(agent)),
            Action::TerminalColors => self.set_colors(TuiTheme::Terminal),
            Action::OwnColors => self.set_colors(TuiTheme::A1pa),
            Action::Inline => self.set_inline(true),
            Action::RunPlan => self.run_plan(None),
            Action::RunPlanIn(mode) => self.run_plan(Some(mode)),
            Action::FullScreen => self.set_inline(false),
            Action::Signature => {
                self.overlay = Some(Overlay::Signatures(Signatures::new(&self.signature)));
            }
            Action::AddServer => {
                self.overlay = Some(Overlay::Server(super::server::ServerDialog::default()));
            }
            Action::AddAgent(k) => self.add_agent(k),
            Action::SmartOffHere | Action::SmartOnHere => {
                let follows = self
                    .current
                    .as_deref()
                    .and_then(|id| self.meta(id))
                    .is_some_and(|m| self.port.smart_defaults().on_for(m));
                let on = action == Action::SmartOnHere;
                self.set_compact(alpaa_engine::smart::flipped(!on, follows));
            }
            Action::SmartAsSettings => self.set_compact(None),
            Action::SmartOffEverywhere => self.port.set_smart_compact(false),
            Action::ThreadTurns | Action::ThreadFull => {
                let view = if action == Action::ThreadTurns {
                    alpaa_engine::fold::ThreadView::Turns
                } else {
                    alpaa_engine::fold::ThreadView::Full
                };
                self.port.set_thread_view(view);
                // Shown at once, and held until the settings say it too.
                self.thread_view = view;
                self.thread_view_asked = Some((view, std::time::Instant::now()));
            }
            Action::SmartOnEverywhere => self.port.set_smart_compact(true),
            Action::LongCacheOn | Action::LongCacheOff => {
                self.port.set_long_cache(action == Action::LongCacheOn)
            }
            Action::ReviewOffHere | Action::ReviewOnHere => {
                let global = self.port.review();
                let on = action == Action::ReviewOnHere;
                self.set_review(alpaa_engine::smart::flipped(!on, global));
            }
            Action::ReviewAsSettings => self.set_review(None),
            Action::WebOffHere | Action::WebOnHere => self.flip_web(),
            Action::ProjectDev | Action::ProjectProd => {
                self.set_project_dev(action == Action::ProjectDev)
            }
            Action::SyncOn | Action::SyncOff => self.set_sync(action == Action::SyncOn),
            Action::Unreleased | Action::AsProject => {
                self.set_unreleased(action == Action::Unreleased)
            }
            Action::ReviewOffEverywhere => self.port.set_review_everywhere(false),
            Action::ReviewOnEverywhere => self.port.set_review_everywhere(true),
            Action::Pin | Action::Unpin => self.toggle_pin(),
            Action::Snooze(preset) => self.snooze(Some(preset)),
            Action::Wake => self.snooze(None),
            Action::Settle | Action::Unsettle => self.settle(action == Action::Settle),
            Action::MarkUnread => {
                if let Some(id) = self.current.as_deref() {
                    let failed = self.thread().is_some_and(|t| t.failure.is_some());
                    self.seen.mark(id, failed);
                }
            }
            Action::NewInProject => {
                if let Some(key) = self.shown_project() {
                    self.new_in(vec![key]);
                }
            }
            Action::PinProject | Action::UnpinProject => self.toggle_project_pin(),
            Action::UnfoldSteps | Action::FoldSteps => {
                self.steps_open = !self.steps_open;
                // The steps' lines change under a selection made on them.
                self.selection = None;
            }
            Action::CopyReply => self.copy_last_reply(),
            Action::OpenLinks => self.open_links(),
            Action::Unfinished => self.open_unfinished(),
            Action::Machine => self.open_machine(),
            Action::EndProcesses => self.end_processes_shown(),
            Action::SideChat => self.open_side(),
            Action::Optimize => self.optimize(None),
            Action::OptimizeUndo => self.optimize_undo(),
            Action::WorkInCopy => self.work_in_copy(Default::default()),
            Action::PrepareCopy => self.prepare_copy(),
            Action::SetGoal => {
                if let Some(id) = self.current.clone() {
                    let c = self.drafts.entry(id.clone()).or_default();
                    // Allocated: the command, waiting for its objective.
                    c.insert(&format!("/{} ", alpaa_engine::slash::Cmd::Goal.name()));
                    self.typed(&id);
                }
            }
            Action::ShowGoal => self.open_goal(),
            Action::Decisions => self.open_decisions(),
            Action::AcceptDecisions => {
                if let Some(id) = self.current.clone() {
                    self.port.accept_questions(&id, &self.sets_shown());
                }
            }
            Action::TidyCopiesOn | Action::TidyCopiesOff => {
                self.port.set_tidy_copies(action == Action::TidyCopiesOn);
            }
            Action::AutoAnswersOn | Action::AutoAnswersOff => {
                if let Some(id) = self.current.clone() {
                    let on = action == Action::AutoAnswersOn;
                    self.port.set_auto_answers(&id, Some(on));
                }
            }
            Action::PauseGoal => self.goal_command("pause"),
            Action::ResumeGoal => self.goal_command("resume"),
            Action::ClearGoal => self.goal_command("clear"),
            Action::AttachEditor => self.attach_editor(),
            Action::Outside => self.write_outside(),
            Action::Dictate => self.dictate(),
            Action::AttachContext => self.open_context_pick(),
            Action::Folders => self.open_folders(),
            Action::Recall => self.open_recall(),
            Action::Goto => self.open_goto(),
            Action::Export => self.open_export(),
            Action::Plan => self.toggle_plan(),
            Action::UseAccount(kind) | Action::SignIn(kind) => self.port.add_account(kind),
            Action::UpdateCli => {
                if let Some(c) = self.broken_cli() {
                    self.port.update_cli(&c.config.id);
                }
            }
            Action::AgentShell => {
                let shell = self.port.agent_shell();
                self.overlay = Some(Overlay::Shells(super::shells::Shells::new(shell)));
            }
            Action::Registry => self.open_registry(),
            Action::Analytics => self.open_analytics(),
            Action::Usage => self.open_usage(),
            Action::UseReset => {
                // Owned: the countdown keeps the connector it spends a reset of.
                if let Some(id) = self.resettable().map(|v| v.config.id.clone()) {
                    self.ask_reset(id);
                }
            }
            Action::Switch => self.open_switch(),
            Action::Skills => self.open_skills(),
            Action::McpServers => self.open_mcp(),
            Action::Scripts => self.open_scripts(None),
            Action::Spread => {
                self.overlay = Some(Overlay::Spread(0, alpaa_engine::context::Call::Turn));
                // What the conversation took since it began, said at the dialog's head.
                if let Some(id) = self.current.as_deref() {
                    self.port.used(id);
                }
            }
            Action::Providers => {
                self.open_providers();
                // What the machine holds, looked at now for the rows not set up.
                self.found_at = None;
                self.look_for_clis(std::time::Instant::now());
            }
            Action::Quit => self.quit = true,
        }
    }

    /// What the palette offers now: first the accounts found while no connector is set up.
    pub fn actions(&self) -> Vec<Action> {
        use alpaa_engine::detect::Found;
        let mut out: Vec<Action> = self
            .found
            .iter()
            .flatten()
            .filter_map(|c| match c.found {
                Found::SignedIn => Some(Action::UseAccount(c.kind)),
                Found::SignedOut => Some(Action::SignIn(c.kind)),
                Found::Missing => None,
            })
            .collect();
        if self.broken_cli().is_some() {
            out.push(Action::UpdateCli);
        }
        // At a limit a banked reset lifts: spending one is offered first.
        if self.resettable().is_some() {
            out.push(Action::UseReset);
        }
        // A plan answered in Plan mode: carrying it out comes first of all, as the dock's line
        // says ("Ctrl+K", then Enter).
        if self.plan_offered() {
            out.insert(0, Action::RunPlan);
            // Then in the other modes its agent works in.
            for (k, mode) in self.plan_modes().into_iter().enumerate() {
                out.insert(k + 1, Action::RunPlanIn(mode));
            }
        }
        out.extend([Action::New, Action::Model]);
        out.push(Action::SubagentLimits);
        if self.current.is_some() {
            if self
                .current
                .as_deref()
                .and_then(|id| self.meta(id))
                .is_some_and(|m| m.room.is_none())
            {
                out.push(Action::AgentOptions);
                out.push(Action::ContinueWithPython(!self.python_only()));
            }
            out.extend([
                Action::SideChat,
                Action::AttachEditor,
                Action::Outside,
                Action::Dictate,
            ]);
            // A fresh start from a conversation that holds something and is no room (the
            // engine's rule); the two it links.
            let count = self.thread().and_then(|t| t.count);
            let fresh = self
                .current
                .as_deref()
                .and_then(|id| self.meta(id))
                .is_some_and(|m| alpaa_engine::fresh::offered(m, count));
            if fresh {
                out.push(Action::StartFresh);
            }
            let (from, next) = self.fresh_links();
            if from.is_some() {
                out.push(Action::OpenFreshFrom);
            }
            if next.is_some() {
                out.push(Action::OpenFreshNext);
            }
            // The goal's gestures, as the window's line offers them.
            use alpaa_engine::goal::GoalState;
            match self.goal_shown().map(|g| g.state) {
                None | Some(GoalState::Done) => out.push(Action::SetGoal),
                Some(GoalState::On) => {
                    out.extend([Action::ShowGoal, Action::PauseGoal, Action::ClearGoal])
                }
                Some(GoalState::Paused | GoalState::Blocked) => {
                    out.extend([Action::ShowGoal, Action::ResumeGoal, Action::ClearGoal])
                }
            }
            // The agent's questions: their dialog, every recommendation, the Auto mode.
            if !self.questions_shown().is_empty() {
                out.push(Action::Decisions);
            }
            if self
                .decision_rows()
                .contains(&super::DecisionRow::AcceptAll)
            {
                out.push(Action::AcceptDecisions);
            }
            out.push(match self.auto_answers_shown() {
                true => Action::AutoAnswersOff,
                false => Action::AutoAnswersOn,
            });
            out.push(match self.port.tidy_copies() {
                true => Action::TidyCopiesOff,
                false => Action::TidyCopiesOn,
            });
            // The window's "+" menu, here: another conversation's context, the folder, Plan.
            if self.others() {
                out.push(Action::AttachContext);
            }
            out.push(Action::Folders);
            out.push(Action::Recall);
            out.push(Action::Goto);
            out.push(Action::Export);
            if self.plan_here().0 {
                out.push(Action::Plan);
            }
            self.optimize_actions(&mut out);
            if self.copy_offered() {
                out.push(Action::WorkInCopy);
            }
            if self.copy_held() {
                out.push(Action::PrepareCopy);
            }
            self.track_actions(&mut out);
            // The project's scripts, where the conversation works in a folder.
            if self
                .current
                .as_deref()
                .and_then(|id| self.meta(id))
                .is_some_and(|m| !m.folders.is_empty())
            {
                out.push(Action::Scripts);
            }
        }
        match self.shown_pinned() {
            Some(true) => out.push(Action::Unpin),
            Some(false) => out.push(Action::Pin),
            None => {}
        }
        out.extend(self.rest_actions());
        // Marked unread by hand: offered while it is not marked already.
        if self
            .current
            .as_deref()
            .is_some_and(|id| self.seen.of(id).is_none())
        {
            out.push(Action::MarkUnread);
        }
        out.push(Action::Tasks);
        out.push(Action::Worklists);
        out.push(Action::Presets);
        if self
            .current
            .as_deref()
            .is_some_and(|id| self.recent_models(id).len() > 1)
        {
            out.extend([Action::NextModel, Action::PreviousModel]);
        }
        if self.current.is_some() && (!self.modes().is_empty() || self.python_only()) {
            out.push(Action::Mode);
        }
        if self.reconnectable().is_some() {
            out.push(Action::Reconnect);
        }
        // Where the conversation shown has steps to unfold.
        if self.thread().is_some_and(|t| {
            t.items
                .iter()
                .any(|i| matches!(i, crate::items::Item::Steps { .. }))
        }) {
            out.push(if self.steps_open {
                Action::FoldSteps
            } else {
                Action::UnfoldSteps
            });
        }
        // Where the conversation shown has a reply to copy.
        if self.thread().is_some_and(|t| {
            t.items
                .iter()
                .any(|i| matches!(i, crate::items::Item::Agent { .. }))
        }) {
            out.push(Action::CopyReply);
        }
        // Where the thread shows links: opened from the keyboard.
        if !self.areas.thread_links.is_empty() {
            out.push(Action::OpenLinks);
        }
        // What agents left waiting in its folders, while there is (`unfinished`).
        if self.unfinished_count() > 0 {
            out.push(Action::Unfinished);
        }
        out.extend([Action::List, Action::Previous, Action::Next, Action::Bottom]);
        // Offered while a conversation of the list (never one in the trash) is marked.
        if self
            .seen
            .iter()
            .any(|(id, _)| self.meta(id).is_some_and(|m| m.trashed.is_none()))
        {
            out.push(Action::NextUnseen);
        }
        if let Some((on, chosen)) = self.smart().filter(|_| !self.python_only()) {
            out.push(if on {
                Action::SmartOffHere
            } else {
                Action::SmartOnHere
            });
            if chosen {
                out.push(Action::SmartAsSettings);
            }
        }
        if let Some((on, chosen)) = self.review() {
            out.push(if on {
                Action::ReviewOffHere
            } else {
                Action::ReviewOnHere
            });
            if chosen {
                out.push(Action::ReviewAsSettings);
            }
        }
        // The provider's own web search, turned the other way.
        match self.web() {
            Some(true) => out.push(Action::WebOffHere),
            Some(false) => out.push(Action::WebOnHere),
            None => {}
        }
        // What is in production: the first project turned the other way, then the feature,
        // which counts only in a project in production, and is not this conversation's to turn
        // when it comes from the one that launched it. Without folders there is no project, and
        // nothing to say of it (`cutover::of`).
        let p = self.cutover();
        if let Some((_, dev)) = p.projects.first() {
            use alpaa_engine::skills::Cutover;
            out.push(match dev {
                true => Action::ProjectProd,
                false => Action::ProjectDev,
            });
            match p.cut {
                Cutover::Project => {}
                _ if p.inherited => {}
                Cutover::Feature => out.push(Action::AsProject),
                Cutover::None => out.push(Action::Unreleased),
            }
        }
        // The sync after each commit in the project of its first folder, turned the other way.
        if let Some(on) = self.sync_on() {
            out.push(match on {
                true => Action::SyncOff,
                false => Action::SyncOn,
            });
        }
        // The settings, in the settings page's order (`setting_list::SECTIONS`): what was used
        // and what is left, the providers, the appearance, the agents' shell, the memory.
        out.extend([Action::Analytics, Action::Usage, Action::Machine]);
        if self.current.is_some() {
            out.push(Action::Browser);
            out.push(Action::Bench);
        }
        if self.current.is_some() {
            out.push(Action::EndProcesses);
        }
        out.push(Action::Settings);
        out.push(Action::Providers);
        out.push(Action::Switch);
        out.push(Action::Skills);
        out.push(Action::McpServers);
        out.extend(super::ready::actions());
        if self.current.is_some() {
            out.push(Action::Spread);
        }
        out.push(Action::Phone);
        out.push(Action::Import);
        out.push(Action::AddServer);
        out.extend((0..alpaa_engine::agents::PRESETS.len()).map(Action::AddAgent));
        // The colors' other choice, where the terminal shows 24-bit colors (else it is drawn
        // with its own named colors whatever the choice).
        if self.setup.truecolor {
            out.push(match self.look.1 {
                TuiTheme::A1pa => Action::TerminalColors,
                TuiTheme::Terminal => Action::OwnColors,
            });
        }
        out.push(Action::Signature);
        out.push(match self.layout.inline() {
            true => Action::FullScreen,
            false => Action::Inline,
        });
        out.push(match self.thread_view {
            alpaa_engine::fold::ThreadView::Full => Action::ThreadTurns,
            alpaa_engine::fold::ThreadView::Turns => Action::ThreadFull,
        });
        out.push(Action::Registry);
        // Elsewhere, the agents keep their CLI's own shell.
        if cfg!(windows) {
            out.push(Action::AgentShell);
        }
        out.push(if self.port.smart_compact() {
            Action::SmartOffEverywhere
        } else {
            Action::SmartOnEverywhere
        });
        out.push(if self.port.review() {
            Action::ReviewOffEverywhere
        } else {
            Action::ReviewOnEverywhere
        });
        out.push(match self.port.long_cache() {
            true => Action::LongCacheOff,
            false => Action::LongCacheOn,
        });
        out.extend([Action::Help, Action::Quit]);
        out
    }

    /// The connector the conversation shown failed on (else the one it runs on), when its CLI
    /// is at a version a1pa cannot work with and a click can update it (not while an update
    /// runs): the failure card's hint and this action name the same one.
    pub fn broken_cli(&self) -> Option<&ConnectorView> {
        use alpaa_engine::clis::CliState;
        let failed = self
            .thread()
            .and_then(|t| t.failure.as_ref())
            .and_then(|f| f.connector.clone());
        let id = failed.or_else(|| self.pick().map(|p| p.connector))?;
        self.connectors.iter().find(|c| {
            c.config.id == id
                && c.cli
                    .as_ref()
                    .is_some_and(|v| v.update.is_some() && v.state != CliState::Updating)
        })
    }

    /// Conversation `id`'s recent models, from its marks (`alpaa_engine::recent`), keeping those
    /// whose connector is still set up.
    fn recent_models(&self, id: &str) -> Vec<alpaa_engine::recent::ModelKey> {
        let (Some(meta), Some(pick)) = (self.meta(id), self.pick()) else {
            return Vec::new();
        };
        alpaa_engine::recent::recent(&meta.marks, &pick)
            .into_iter()
            .filter(|(c, _)| self.connectors.iter().any(|v| v.config.id == *c))
            .collect()
    }

    /// The next of the conversation's recent models (`back`: the one before), keeping the
    /// effort where the model takes it; nothing when it ran on no other (the palette then
    /// offers neither).
    fn cycle_model(&mut self, back: bool) {
        let (Some(id), Some(pick)) = (self.current.clone(), self.pick()) else {
            return;
        };
        let list = self.recent_models(&id);
        let Some((connector, model)) = self.recent_cycle.step(&id, &pick, || list, back) else {
            return;
        };
        self.choose_keeping(Pick {
            connector,
            model,
            effort: None,
            speed: None,
        });
    }

    /// The account to sign in again: the failing one's, else the conversation's, if it is an
    /// account.
    pub fn reconnectable(&self) -> Option<&ConnectorView> {
        let failing = self
            .thread()
            .and_then(|t| t.failure.as_ref())
            .filter(|f| f.kind == alpaa_engine::FailureKind::Auth)
            .and_then(|f| f.connector.clone())?;
        self.connectors
            .iter()
            .find(|c| c.config.id == failing && c.config.kind.signs_in())
    }

    /// The previous or next conversation of the list, shown.
    pub(super) fn step_conversation(&mut self, by: isize) {
        let mut fams = self.families();
        // A room is no row of the list: previous and next never stop on one.
        fams.retain(|f| f.latest.room.is_none());
        if fams.is_empty() {
            return;
        }
        let at = self
            .current
            .as_ref()
            .and_then(|id| fams.iter().position(|f| f.members.contains(id)));
        let next = match at {
            Some(at) => (at as isize + by).clamp(0, fams.len() as isize - 1) as usize,
            // From a room: the first conversation of the list.
            None => 0,
        };
        let id = self.family_member(&fams[next]).clone();
        self.select(&id);
    }

    /// The failing account's own login (its CLI opens the browser); the queue resumes once
    /// it is signed in.
    pub(super) fn reconnect(&mut self) {
        let failing = self
            .thread()
            .and_then(|t| t.failure.as_ref())
            .and_then(|f| f.connector.clone())
            .or_else(|| self.pick().map(|p| p.connector));
        let account = failing.and_then(|id| {
            self.connectors
                .iter()
                .find(|c| c.config.id == id && c.config.kind.signs_in())
        });
        if let Some(c) = account {
            self.port.login(c.config.clone());
        }
    }

    /// Whether the conversation shown summarizes, and whether that is its own choice; None: no
    /// conversation shown.
    pub fn smart(&self) -> Option<(bool, bool)> {
        let meta = self.current.as_ref().and_then(|id| self.meta(id))?;
        let (on, source) = alpaa_engine::smart::state(meta, self.port.smart_defaults());
        Some((on, source == alpaa_engine::smart::Source::Own))
    }

    /// The adversarial review of the conversation shown, where its agent gets a1pa's skills (an
    /// account's coding agent): whether it is on, and whether that is its own
    /// choice (else the settings').
    pub fn review(&self) -> Option<(bool, bool)> {
        let meta = self
            .current
            .as_ref()
            .and_then(|id| self.meta(id))
            .filter(|m| m.room.is_none())?;
        // Copied: the conversation's pick, else the settings', a few short names, read when the
        // palette lists its entries.
        let pick = meta.pick.clone().or_else(|| self.port.default_pick())?;
        let account = self
            .connectors
            .iter()
            .any(|c| c.config.id == pick.connector && c.config.kind.is_account());
        account.then(|| match meta.review {
            Some(on) => (on, true),
            None => (self.port.review(), false),
        })
    }

    /// What is in production for the conversation shown: its projects, what holds, its marks
    /// (`alpaa_engine::cutover::production`, as the engine's skills go by it).
    pub fn cutover(&self) -> alpaa_engine::cutover::Production {
        let m = self.current.as_deref().and_then(|id| self.meta(id));
        alpaa_engine::cutover::production(&self.projects, |i| self.meta(i), m)
    }

    /// The first project of the conversation shown in development (`dev`), or in production:
    /// the engine keeps the rest of what was said of it.
    pub fn set_project_dev(&mut self, dev: bool) {
        let Some((key, _)) = self.cutover().projects.into_iter().next() else {
            return;
        };
        self.port.set_project_dev(&key, dev);
        // Shown at once, the engine's word on it, the same, follows.
        let mut state = self.projects.state(&key);
        state.dev = dev;
        match state == alpaa_engine::projects::ProjectState::default() {
            true => self.projects.states.remove(&key),
            false => self.projects.states.insert(key, state),
        };
    }

    /// The feature of the conversation shown not yet in production (`on`), or as its project.
    pub fn set_unreleased(&mut self, on: bool) {
        // Cloned: the id outlives the borrow of the list the update below takes.
        let Some(id) = self.current.clone() else {
            return;
        };
        if let Some(m) = self.list.iter_mut().find(|m| m.id == id) {
            m.unreleased = on;
        }
        self.port.set_unreleased(&id, on);
    }

    /// Whether the conversation shown offers its provider's own web search, where its connector
    /// runs one (`alpaa_engine::web_search`). None: none to offer.
    pub fn web(&self) -> Option<bool> {
        let meta = self.current.as_ref().and_then(|id| self.meta(id))?;
        // Copied: the conversation's pick, else the settings', a few short names, read when the
        // palette lists its entries.
        let pick = meta.pick.clone().or_else(|| self.port.default_pick())?;
        let kind = self
            .connectors
            .iter()
            .find(|c| c.config.id == pick.connector)?
            .config
            .kind;
        alpaa_engine::web_search::offered_on(kind).then(|| alpaa_engine::web_search::on(meta))
    }

    /// The provider's own web search flipped for the conversation shown, nothing written when
    /// the other way is its default: its tools change once, from its next call on.
    pub fn flip_web(&mut self) {
        // Cloned: the id outlives the borrow of the list the update below takes.
        let Some(id) = self.current.clone() else {
            return;
        };
        let Some(m) = self.list.iter_mut().find(|m| m.id == id) else {
            return;
        };
        let on = alpaa_engine::web_search::flipped(m);
        // The list's copy at once: the palette reads it before the host tells it.
        m.web = on;
        self.port.set_web(&id, on);
    }

    /// The adversarial review for the conversation shown; None: as the settings say.
    pub fn set_review(&mut self, on: Option<bool>) {
        // Cloned: the id outlives the borrow of the list the update below takes.
        let Some(id) = self.current.clone() else {
            return;
        };
        if let Some(m) = self.list.iter_mut().find(|m| m.id == id) {
            m.review = on;
        }
        self.port.set_review(&id, on);
    }

    /// Smart-Compact for the conversation shown; None: as the settings say.
    pub fn set_compact(&mut self, on: Option<bool>) {
        if self.python_only() {
            return;
        }
        // Cloned: the id outlives the borrow of the list the update below takes.
        let Some(id) = self.current.clone() else {
            return;
        };
        if let Some(m) = self.list.iter_mut().find(|m| m.id == id) {
            m.smart.on = on;
        }
        self.port.set_compact(&id, on);
    }
}
