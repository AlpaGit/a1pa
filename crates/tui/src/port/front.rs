//! The real `Port`: the data folder's one engine, through `alpaa_engine::host::Front`. What is
//! only told to the host goes from here; what waits for an answer is asked off the screen's
//! thread (`reads`).

use std::sync::Arc;
use std::sync::mpsc::Sender;

use alpaa_core::{Decision, Mode, Pick};
use alpaa_engine::clip::Clip;
use alpaa_engine::config::{AgentShell, ConnectorConfig, ConnectorKind, TuiTheme};
use alpaa_engine::conversations::{Attachment, Meta};
use alpaa_engine::host::Front;
use alpaa_engine::palette::Signature;

use super::{Fresh, Msg, Port, Side};

pub struct FrontPort {
    pub front: Arc<Front>,
    pub tx: Sender<Msg>,
    /// The terminal's dictation, made at its first use (None inside: it could not be).
    pub dictation: std::sync::OnceLock<Option<alpaa_engine::dictation::Dictation>>,
    /// The data folder: the dictation keeps its models in this machine's.
    pub data: std::path::PathBuf,
    /// Counts the import lists asked: the thread that asks for one as it is read stops once
    /// another is asked, or the list is closed.
    pub listing: Arc<std::sync::atomic::AtomicU64>,
}

impl Port for FrontPort {
    fn browser_profiles(&self, owner: &str) {
        self.browser_profiles_asked(owner);
    }
    fn browser_import_profile(&self, owner: &str, profile: &str) {
        self.browser_import_asked(owner, profile);
    }
    fn bench(&self, owner: &str, command: alpaa_engine::bench::Command) {
        self.bench_asked(owner, command);
    }
    fn read_browser(&self, owner: &str) {
        self.browser_asked(owner);
    }
    fn read_subagent_limits(&self, n: u64, id: &str) {
        self.subagent_limits_asked(n, id);
    }
    fn continue_with_python(&self, id: &str, python_only: bool) {
        self.python_asked(id, python_only);
    }
    fn fork(&self, id: &str, through: Option<u64>) {
        self.fork_asked(id, through);
    }
    fn set_subagent_limits(
        &self,
        id: &str,
        limits: Option<alpaa_engine::subchats::limits::Limits>,
    ) {
        // Owned: the command keeps its conversation until the host receives it.
        self.front.set_subagents(id.to_string(), limits);
    }
    fn dictation(&self) -> Option<&alpaa_engine::dictation::Dictation> {
        self.made_dictation()
    }
    fn open(&self, id: &str) {
        self.front.open(id.to_string());
    }
    fn load(&self, id: &str, from: u64, to: u64) {
        self.front.load(id.to_string(), from, to);
    }
    fn create_in(&self, folders: Vec<std::path::PathBuf>) -> Option<Meta> {
        self.front.create_in(folders)
    }
    fn send(&self, id: &str, text: String, files: Vec<Attachment>) {
        self.front.send(id.to_string(), text, files);
    }
    fn send_answer(&self, id: &str, text: String, files: Vec<Attachment>, cards: Vec<String>) {
        // Owned: the command travels to the host.
        self.front.send_answer(id.to_string(), text, files, cards);
    }
    fn send_now(&self, id: &str, text: String, files: Vec<Attachment>) {
        self.front.send_now(id.to_string(), text, files);
    }
    fn run_plan(&self, id: &str, words: &str, mode: Option<alpaa_core::Mode>) {
        // Owned: the command travels to the host.
        self.front.run_plan(id.to_string(), words.to_string(), mode);
    }
    fn join(&self, id: &str, clips: Vec<Clip>) {
        self.keep_clips(id, clips);
    }
    fn read_templates(&self, folders: Vec<std::path::PathBuf>) {
        self.templates_in(folders);
    }
    fn context(&self, id: &str, from: &str, shape: alpaa_engine::plus::context::Shape) {
        self.context_of(id, from, shape);
    }
    fn program_seen(&self, id: &str) {
        self.program_seen_of(id);
    }
    fn forge_item(&self, id: &str, folder: std::path::PathBuf, number: u64) {
        self.forge_item_of(id, folder, number);
    }
    fn look_unfinished(&self, id: &str) {
        self.front.look_unfinished(id.to_string());
    }
    fn open_at(&self, target: std::path::PathBuf, line: u32, key: Option<std::path::PathBuf>) {
        self.open_at_of(target, line, key);
    }
    fn add_folder(&self, id: &str, folder: std::path::PathBuf) {
        self.front.add_folder(id.to_string(), folder);
    }
    fn remove_folder(&self, id: &str, folder: std::path::PathBuf) {
        self.front.remove_folder(id.to_string(), folder);
    }
    fn set_folders(&self, id: &str, folders: Vec<std::path::PathBuf>) {
        self.front.set_folders(id.to_string(), folders);
    }
    fn rename(&self, id: &str, title: String) {
        self.front.rename(id.to_string(), title);
    }
    fn command_next(&self, id: &str, text: &str) {
        // Owned: the command travels to the host.
        self.front.command_next(id.to_string(), text.to_string());
    }
    fn read_editor(&self, id: &str, folders: Vec<std::path::PathBuf>) {
        self.editor_for(id, folders);
    }
    fn read_clipboard(&self, id: &str) {
        self.clipboard_for(id);
    }
    fn attach(&self, id: &str, files: Vec<Attachment>) {
        self.front.attach(id.to_string(), files);
    }
    fn add_files(&self, id: &str, files: Vec<Attachment>) {
        self.front.add_files(id.to_string(), files);
    }
    fn remove_file(&self, id: &str, file: &str) {
        self.front.remove_file(id.to_string(), file.to_string());
    }
    fn send_queued(&self, id: &str, q: u64) {
        self.front.send_queued(id.to_string(), q);
    }
    fn unqueue(&self, id: &str, q: u64) -> Option<String> {
        self.take_back(id, q);
        None
    }
    fn stop(&self, id: &str) {
        self.front.stop(id.to_string());
    }
    fn set_draft(&self, id: &str, text: String) {
        self.front.set_draft(id.to_string(), text);
    }
    fn set_pick(&self, id: &str, pick: Pick) {
        self.front.set_pick(id.to_string(), pick);
    }
    fn search(&self, query: &str) {
        self.search_for(query);
    }
    fn login(&self, connector: ConnectorConfig) {
        self.front.login(connector);
    }
    fn add_connector(&self, connector: ConnectorConfig) {
        self.front.add_connector(connector);
    }
    fn default_pick(&self) -> Option<Pick> {
        self.front.settings().default_pick
    }
    fn set_mode(&self, id: &str, mode: Option<Mode>) {
        self.front.set_mode(id.to_string(), mode);
    }
    fn set_profile(&self, id: &str, profile: Option<String>) {
        self.front.set_profile(id.to_string(), profile);
    }
    // Owned: the command carries them to the host.
    fn apply_preset(&self, id: Option<&str>, name: &str) {
        self.front
            .apply_preset(id.map(str::to_string), name.to_string());
    }
    // Owned: the command carries it to the host.
    fn save_preset(&self, id: Option<&str>) {
        self.front.save_preset(id.map(str::to_string));
    }
    fn edit_preset(&self, name: &str, new_name: String, when: String) {
        // Owned: the command carries it to the host.
        self.front.edit_preset(name.to_string(), new_name, when);
    }
    fn remove_preset(&self, name: &str) -> Option<(usize, alpaa_engine::presets::Preset)> {
        // Owned: the command carries it to the host.
        self.front.remove_preset(name.to_string()).flatten()
    }
    fn put_preset(&self, at: usize, preset: alpaa_engine::presets::Preset) {
        self.front.put_preset(at, preset);
    }
    fn set_ready_agent(
        &self,
        changed: alpaa_engine::ready::Changed,
    ) -> Option<alpaa_engine::ready::Changed> {
        self.front.set_ready_agent(changed).flatten()
    }
    fn edit_instance(&self, id: &str, edit: alpaa_engine::instance::InstanceEdit) {
        self.front.edit_instance(id.to_string(), edit);
    }
    fn answer(&self, id: &str, approval: &str, decision: Decision) {
        self.front
            .answer(id.to_string(), approval.to_string(), decision);
    }
    fn answer_question(&self, id: &str, n: u32, k: usize, answer: alpaa_core::Answer) {
        // Owned: the command travels to the host.
        self.front.answer_question(id.to_string(), n, k, answer);
    }
    fn accept_questions(&self, id: &str, sets: &[u32]) {
        // Owned: the command travels to the host.
        self.front.accept_questions(id.to_string(), sets.to_vec());
    }
    fn change_question(&self, id: &str, n: u32, k: usize) {
        self.front.change_question(id.to_string(), n, k);
    }
    fn always(&self, id: &str, n: u32, k: usize) {
        self.always_asked(id, n, k);
    }
    fn always_undo(&self, rule: alpaa_engine::questions::always::Rule) {
        self.always_taken_back(rule);
    }
    fn room_open(&self, id: &str) {
        self.room_asked(id, None);
    }
    fn room_new(&self, name: &str, with: Vec<String>) {
        self.room_asked(name, Some(with));
    }
    fn room_change(&self, room: &str, change: alpaa_engine::rooms::Change) {
        // Owned: the command travels to the host.
        self.front.room_change(room.to_string(), change);
    }
    fn room_merge(&self, from: &str, into: &str) {
        self.room_merging(from, into);
    }
    fn room_put(&self, room: &str, held: alpaa_engine::rooms::Room) {
        // Owned: the command travels to the host.
        self.front.room_put(room.to_string(), held);
    }
    fn restore(&self, id: &str) {
        // Owned: the command travels to the host.
        self.front.restore(id.to_string());
    }
    fn set_auto_answers(&self, id: &str, on: Option<bool>) {
        self.front.set_auto_answers(id.to_string(), on);
    }
    fn auto_answers(&self) -> bool {
        self.front.settings().auto_answers()
    }
    fn tidy_copies(&self) -> bool {
        self.front.settings().tidy_copies()
    }
    fn set_tidy_copies(&self, on: bool) {
        self.front
            .apply_setting(alpaa_engine::setting_list::Change::TidyCopies(on));
    }
    fn data(&self) -> &std::path::Path {
        self.front.data()
    }
    fn long_cache(&self) -> bool {
        self.front.settings().long_cache()
    }
    fn set_long_cache(&self, on: bool) {
        self.front
            .apply_setting(alpaa_engine::setting_list::Change::LongCache(on));
    }
    fn default_mode(&self) -> Mode {
        self.front.settings().default_mode
    }
    fn review(&self) -> bool {
        self.front.settings().review()
    }
    fn set_review_everywhere(&self, on: bool) {
        self.front
            .apply_setting(alpaa_engine::setting_list::Change::Review(on));
    }
    fn set_review(&self, id: &str, on: Option<bool>) {
        // Owned: the command travels to the host.
        self.front.set_review(id.to_string(), on);
    }
    fn set_web(&self, id: &str, on: Option<bool>) {
        // Owned: the command travels to the host.
        self.front.set_web(id.to_string(), on);
    }
    fn set_unreleased(&self, id: &str, on: bool) {
        // Owned: the command travels to the host.
        self.front.set_unreleased(id.to_string(), on);
    }
    fn look(&self) -> crate::look::Look {
        let s = self.front.settings();
        (s.theme, s.tui.theme, s.custom_theme())
    }
    fn set_tui_theme(&self, theme: TuiTheme) {
        self.front.set_tui_theme(theme);
    }
    fn open_link(&self, url: &str) {
        alpaa_engine::agents::open_in_system(url);
    }
    fn copy(&self, text: &str) {
        self.clipboard_write(text);
    }
    fn tui_links(&self) -> Option<bool> {
        self.front.settings().tui.links
    }
    fn tui_inline(&self) -> bool {
        self.front.settings().tui.inline
    }
    fn notifications(&self) -> bool {
        self.front.settings().notifications()
    }
    fn set_tui_inline(&self, on: bool) {
        self.front
            .apply_setting(alpaa_engine::setting_list::Change::TerminalInline(on));
    }
    fn signature(&self) -> Signature {
        self.front.settings().signature()
    }
    fn set_signature(&self, signature: Signature) {
        self.front.set_signature(signature);
    }
    fn set_pinned(&self, id: &str, at: Option<i64>) {
        self.front.set_pinned(id.to_string(), at);
    }
    fn goal(&self, id: &str, words: String) {
        self.front.goal(id.to_string(), words);
    }
    fn set_wake(&self, id: &str, words: &str) {
        // Owned: the command travels to the host.
        self.front.set_wake(id.to_string(), words.to_string());
    }
    fn remove_wake(&self, id: &str, name: &str) {
        self.front.remove_wake(id.to_string(), name.to_string());
    }
    fn pause_wake(&self, id: &str, name: &str, paused: bool) {
        // Owned: the command travels to the host.
        self.front
            .pause_wake(id.to_string(), name.to_string(), paused);
    }
    fn stop_jobs(&self, id: &str, job: Option<&str>) {
        // Owned: the command travels to the host.
        self.front
            .stop_jobs(id.to_string(), job.map(str::to_string));
    }
    fn job_output(&self, id: &str, job: &str) {
        // Shared with the thread that asks, off the screen's, and the sender of its answer.
        // Owned: the command travels to the host, and the ids come back with the answer.
        let (front, tx) = (Arc::clone(&self.front), self.tx.clone());
        let (id, job) = (id.to_string(), job.to_string());
        std::thread::spawn(move || {
            // Copied: the ids go to the host and come back with what it read.
            let out = front.job_output(id.clone(), job.clone()).flatten();
            let _ = tx.send(Msg::JobOutput { id, job, out });
        });
    }
    fn used(&self, id: &str) {
        // Shared with the thread that asks, off the screen's, and the sender of its answer.
        // Owned: the command travels to the host, and the id comes back with the answer.
        let (front, tx, id) = (Arc::clone(&self.front), self.tx.clone(), id.to_string());
        std::thread::spawn(move || {
            // Copied: the id goes to the host and comes back with what it read.
            let used = front.used(id.clone()).flatten();
            let _ = tx.send(Msg::Used { id, used });
        });
    }
    fn cli_agents(&self, id: &str) {
        // Shared with the thread that asks, off the screen's, and the sender of its answer.
        // Owned: the command travels to the host, and the id comes back with the answer.
        let (front, tx, id) = (Arc::clone(&self.front), self.tx.clone(), id.to_string());
        std::thread::spawn(move || {
            // Copied: the id goes to the host and comes back with what it read.
            let rows = front.cli_agents(id.clone());
            let _ = tx.send(Msg::CliAgents { id, rows });
        });
    }
    fn cli_agent(&self, id: &str, call: &str) {
        // Shared and owned: as above, the call with them.
        let (front, tx) = (Arc::clone(&self.front), self.tx.clone());
        let (id, call) = (id.to_string(), call.to_string());
        std::thread::spawn(move || {
            // Copied: the ids go to the host and come back with what it read.
            let thread = front.cli_agent(id.clone(), call.clone()).flatten();
            let _ = tx.send(Msg::CliAgent { id, call, thread });
        });
    }
    fn put_wake(&self, id: &str, at: usize, wake: alpaa_engine::wake::Wake) {
        self.front.put_wake(id.to_string(), at, wake);
    }
    fn schedule_words(&self, from: Option<&str>, words: &str) {
        // Owned: the command travels to the host; its answer is said at once here.
        let _ = self
            .front
            .schedule_words(from.map(str::to_string), words.to_string());
    }
    fn edit_schedule(&self, id: &str, edit: alpaa_engine::schedules::Edit) {
        let _ = self.front.edit_schedule(id.to_string(), edit);
    }
    fn run_schedule(&self, id: &str) {
        let _ = self.front.run_schedule(id.to_string());
    }
    fn remove_schedule(&self, id: &str) {
        let _ = self.front.remove_schedule(id.to_string());
    }
    fn put_schedule(&self, at: usize, schedule: alpaa_engine::schedules::Schedule) {
        self.front.put_schedule(at, schedule);
    }
    fn worklist_new(&self, project: Option<std::path::PathBuf>, title: String) -> Option<String> {
        self.front.worklist_new(project, title)
    }
    fn worklist_add(&self, list: &str, item: alpaa_engine::worklists::NewItem) -> Option<u32> {
        // Owned: the command travels to the host.
        self.front.worklist_add(list.to_string(), item).flatten()
    }
    fn worklist_edit(&self, list: &str, edit: alpaa_engine::worklists::Edit) {
        // Owned: the command travels to the host.
        let _ = self.front.worklist_edit(list.to_string(), edit);
    }
    fn worklist_run(&self, list: &str, on: bool, from: Option<&str>) {
        // Owned: the command travels to the host.
        self.front
            .worklist_run(list.to_string(), on, from.map(str::to_string));
    }
    fn write_export(&self, path: std::path::PathBuf, text: String) {
        self.export_written(path, text, false);
    }
    fn save_conversation(&self, path: std::path::PathBuf, text: String) {
        self.export_written(path, text, true);
    }
    fn goal_restore(&self, id: &str, goal: Option<alpaa_engine::goal::Goal>) {
        self.front.goal_restore(id.to_string(), goal);
    }
    fn goal_limit(&self, id: &str, limit: Option<alpaa_engine::goal::Limit>) {
        self.front.goal_limit(id.to_string(), limit);
    }
    fn set_snoozed(&self, id: &str, until: Option<i64>) {
        self.front.set_snoozed(id.to_string(), until);
    }
    fn set_settled(&self, id: &str, settled: bool) {
        self.front.set_settled(id.to_string(), settled);
    }
    fn set_project(&self, key: &std::path::Path, state: alpaa_engine::projects::ProjectState) {
        // Owned: the command carries it to the host.
        self.front.set_project(key.to_path_buf(), state);
    }
    fn set_project_dev(&self, key: &std::path::Path, dev: bool) {
        // Owned: the command carries it to the host.
        self.front.set_project_dev(key.to_path_buf(), dev);
    }
    fn put_away_days(&self) -> u32 {
        self.front.settings().put_away_days()
    }
    fn trash_settled_days(&self) -> u32 {
        self.front.settings().trash_settled_days()
    }
    fn list_grouping(&self) -> alpaa_engine::sections::Grouping {
        self.front.settings().list_grouping()
    }
    fn thread_view(&self) -> alpaa_engine::fold::ThreadView {
        self.front.settings().thread_view()
    }
    fn set_thread_view(&self, view: alpaa_engine::fold::ThreadView) {
        self.front
            .apply_setting(alpaa_engine::setting_list::Change::ThreadView(view));
    }
    fn model_order(&self) -> alpaa_engine::config::Config {
        let s = self.front.settings();
        // Only what orders the models: the rest of the settings stays out of the copy kept.
        alpaa_engine::config::Config {
            favorite_models: s.favorite_models,
            hidden_models: s.hidden_models,
            // The presets head the picker and the palette.
            presets: s.presets,
            // The palette's "Image model" entries follow it.
            image_order: s.image_order,
            // The settings' line of the commit messages' model, and its palette's entries.
            commit_model: s.commit_model,
            // What the ready-made agents take for a new conversation (`ready::for_new`): what the
            // user changed of them, and what a new conversation starts on.
            agents: s.agents,
            default_pick: s.default_pick,
            connectors: s.connectors,
            ..alpaa_engine::config::Config::default()
        }
    }
    fn open_pairing(&self) {
        self.front.open_pairing();
    }
    fn close_pairing(&self) {
        self.front.close_pairing();
    }
    fn answer_phone(&self, key: &str, accept: bool) {
        // Owned: the command travels to the host.
        self.front.answer_phone(key.to_string(), accept);
    }
    fn agent_shell(&self) -> AgentShell {
        self.front.settings().agent_shell
    }
    fn apps_on_desktop(&self) -> bool {
        self.front.settings().apps_on_desktop()
    }
    fn set_agent_shell(&self, shell: AgentShell) {
        self.front
            .apply_setting(alpaa_engine::setting_list::Change::AgentShell(shell));
    }
    fn found_clis(&self) {
        self.clis_found();
    }
    fn worked_in(&self) {
        self.front.look_for_worked();
    }
    fn add_account(&self, kind: ConnectorKind) {
        // Named in the terminal's language, as the window names it in its own.
        self.front
            .add_account(kind, crate::texts::account_name(kind).to_string());
    }
    fn update_cli(&self, connector: &str) {
        self.front.update_cli(connector.to_string());
    }
    fn sign_in_apart(&self, connector: &str) {
        // Owned: the command carries the id to the host.
        self.front.sign_in_apart(connector.to_string());
    }

    fn install_agent(&self, connector: &str) {
        // Owned: the command carries the id to the host.
        self.front.install_agent(connector.to_string());
    }
    fn read_usage(&self) {
        self.front.read_usage();
    }
    fn models_touched(&self, connector: &str) {
        // Owned: the command carries the id to the host.
        self.front.models_touched(connector.to_string());
    }
    fn switch(&self) -> alpaa_engine::config::SwitchConfig {
        self.front.settings().switch
    }
    fn set_switch(&self, on: bool) {
        self.front
            .apply_setting(alpaa_engine::setting_list::Change::AutoSwitch(on));
    }
    fn set_image_order(&self, order: Vec<String>) {
        self.front.set_image_order(order);
    }
    fn set_commit_model(&self, pick: Option<Pick>) {
        self.front.set_commit_model(pick);
    }
    fn language(&self) -> alpaa_engine::lang::LanguageChoice {
        self.front.settings().language
    }
    fn apply_setting(&self, change: alpaa_engine::setting_list::Change) {
        self.front.apply_setting(change);
    }
    fn switch_change(&self, change: alpaa_engine::setting_list::SwitchChange) {
        self.front.switch_change(change);
    }
    fn redirects(&self) -> Vec<alpaa_engine::redirect::ModelRedirect> {
        self.front.settings().redirects
    }
    fn redirect_change(&self, change: alpaa_engine::redirect::RedirectChange) {
        self.front.redirect_change(change);
    }
    fn read_skills(&self, id: &str, n: u64) {
        self.skills_read(id, n);
    }
    fn open_skills_folder(&self) {
        self.show_skills_folder();
    }
    fn set_skill(&self, name: &str, mode: alpaa_engine::skills::Mode) {
        // Owned: the command travels to the host.
        self.front.set_skill(name.to_string(), mode);
    }
    fn read_mcp(&self, id: Option<&str>, n: u64) {
        self.mcp_read(id, n);
    }
    fn read_scripts(&self, id: &str, n: u64) {
        // Shared with the thread that asks, off the screen's, and the sender of its answer.
        // Owned: the command travels to the host, and the id comes back with the answer.
        let (front, tx, id) = (Arc::clone(&self.front), self.tx.clone(), id.to_string());
        std::thread::spawn(move || {
            // Copied: the id goes to the host and comes back with what it read.
            let listed = front.scripts(id.clone());
            let _ = tx.send(Msg::Scripts { n, id, listed });
        });
    }
    fn start_script(&self, id: &str, name: &str) {
        // Shared with the thread that asks, off the screen's (the host waits for the start),
        // and the sender of why it did not. Owned: the command travels to the host.
        let (front, tx) = (Arc::clone(&self.front), self.tx.clone());
        let (id, name) = (id.to_string(), name.to_string());
        std::thread::spawn(move || {
            if let Some(Err(why)) = front.start_script(id, name) {
                let line = alpaa_engine::scripts::said::unoffered(&why);
                let _ = tx.send(Msg::ScriptRefused(line));
            }
        });
    }
    fn stop_script(&self, id: &str, name: &str) {
        // Owned: the command travels to the host.
        self.front.stop_script(id.to_string(), name.to_string());
    }
    fn script_output(&self, id: &str, name: &str, seen: u64) {
        // Shared with the thread that asks, off the screen's, and the sender of its answer.
        // Owned: the command travels to the host, and the ids come back with the answer.
        let (front, tx) = (Arc::clone(&self.front), self.tx.clone());
        let (id, name) = (id.to_string(), name.to_string());
        std::thread::spawn(move || {
            // Copied: the ids go to the host and come back with what it read.
            let out = front
                .script_output(id.clone(), name.clone(), seen)
                .flatten();
            let _ = tx.send(Msg::ScriptOutput { id, name, out });
        });
    }
    fn recall(&self, query: &str, n: u64) {
        self.recall_for(query, n);
    }
    fn keep_cleared(&self, text: String) {
        self.front.keep_cleared(text);
    }
    fn sent_in(&self, id: &str, query: &str, n: u64) {
        self.sent_in_for(id, query, n);
    }
    fn sent_text(&self, id: &str, first: u64, n: u64) {
        self.sent_text_for(id, first, n);
    }
    fn files_in(&self, id: &str, query: &str) {
        self.files_in_for(id, query);
    }
    fn machine(&self) {
        self.machine_for();
    }
    fn end_processes(&self, id: &str) {
        // Owned: the command travels to the host.
        self.front.end_processes(id.to_string());
    }
    fn read_load(&self) {
        self.read_load_for();
    }
    fn file_picked(&self, id: &str, path: &str, lines: Option<(u32, u32)>, join: bool) {
        self.file_picked_for(id, path, lines, join);
    }
    fn branch(&self, id: &str, at: u64, text: String) {
        self.branch_for(id, at, text);
    }
    fn export(&self, id: &str, format: alpaa_engine::export::Format, steps: bool, save: bool) {
        self.export_for(id, format, steps, save);
    }
    fn set_mcp_off(&self, id: Option<&str>, name: &str, off: bool) {
        // Owned: the command travels to the host.
        self.front
            .set_mcp_off(id.map(str::to_string), name.to_string(), off);
    }
    fn use_reset(&self, connector: &str) {
        // Owned: the command travels to the host.
        self.front.use_reset(connector.to_string());
    }
    fn instructions(&self, id: &str) {
        self.instructions_in(id);
    }
    fn optimize(&self, id: &str, pick: Option<Pick>) {
        self.optimize_on(id, pick);
    }
    fn work_in_copy(&self, id: &str, from: alpaa_engine::copies::CopyFrom) {
        self.copy_of(id, from);
    }
    fn prepare_copy(&self, id: &str) {
        self.copy_prepared(id);
    }
    fn optimize_undo(&self, id: &str) {
        self.optimize_put_back(id);
    }
    fn add_tool_rules(&self, rules: Vec<alpaa_engine::tool_rules::ToolRule>) {
        self.rules_added(rules);
    }
    fn tool_rules_undo(&self, added: Vec<alpaa_engine::tool_rules::add::Added>) {
        self.rules_taken_back(added);
    }
    fn analytics(&self, from: i32, to: i32, rank: alpaa_engine::timing::Rank) {
        self.analytics_of(from, to, rank);
    }
    fn registry(&self) {
        self.registry_asked();
    }
    fn add_from_registry(&self, listed: alpaa_engine::agents::registry::Listed) {
        self.front.add_from_registry(listed);
    }
    fn import_list(&self) {
        self.front.import_list();
        self.follow_listing(None);
    }
    fn import_list_stop(&self) {
        self.listing
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }
    fn import_list_file(&self, path: std::path::PathBuf) {
        self.front.import_list_file(path);
        self.follow_listing(None);
    }
    fn import_chosen(&self, chosen: Vec<alpaa_engine::import::Chosen>, after: u64) {
        self.front.import_chosen(chosen);
        self.follow_listing(Some(after));
    }
    fn trash(&self, id: &str) {
        // Owned: the command travels to the host.
        self.front.trash(id.to_string());
    }

    fn detach(&self, id: &str) {
        // Owned: the command travels to the host.
        self.front.detach(id.to_string());
    }

    fn tidy(&self, id: &str) {
        // Shared with the thread that asks, off the screen's, and the sender of its answer: the
        // host answers with the ids it tidied, offered back. Owned: the command travels to the
        // host, and the id comes back with the answer.
        let (front, tx, id) = (Arc::clone(&self.front), self.tx.clone(), id.to_string());
        std::thread::spawn(move || {
            // Copied: the id goes to the host and comes back with what it tidied.
            if let Some(ids) = front.tidy(id.clone()).filter(|ids| !ids.is_empty()) {
                let _ = tx.send(Msg::Tidied { parent: id, ids });
            }
        });
    }

    fn stop_all(&self, id: &str) {
        // Owned: the command travels to the host.
        self.front.stop_all(id.to_string());
    }

    fn reattach(&self, id: &str, to: &str) {
        // Owned: the command travels to the host.
        self.front.reattach(id.to_string(), to.to_string());
    }

    fn untidy(&self, id: &str, ids: Vec<String>) {
        // Owned: the command travels to the host.
        self.front.untidy(id.to_string(), ids);
    }
    fn fresh(&self, id: &str, act: Fresh) {
        // Owned: the command travels to the host.
        let id = id.to_string();
        match act {
            Fresh::Brief => self.front.fresh_brief(id),
            Fresh::Stop => self.front.fresh_stop(id),
            Fresh::Start(brief) => {
                // Shared with the thread that asks, off the screen's, and the sender of its
                // answer.
                let (front, tx) = (Arc::clone(&self.front), self.tx.clone());
                std::thread::spawn(move || {
                    // Copied: the id goes to the host and comes back with what it made.
                    let made = front.fresh_start(id.clone(), brief).flatten().map(|m| m.id);
                    let _ = tx.send(Msg::Fresh { from: id, made });
                });
            }
        }
    }
    fn side(&self, id: &str, act: Side) {
        // Owned: the command travels to the host.
        let id = id.to_string();
        match act {
            Side::Show => self.front.side_chat(id),
            Side::Ask(question) => self.front.side_ask(id, question),
            Side::Stop => self.front.side_stop(id),
            Side::Bring => self.front.side_bring(id),
            Side::Clear => self.front.side_clear(id),
            Side::Restore => self.front.side_restore(id),
        }
    }
}
