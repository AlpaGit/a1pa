//! The state driven by keys and engine events, against a fake engine that records what it is
//! asked. Also the fixtures the screen's tests draw.

use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

use alpaa_core::{Kind, Pick};
use alpaa_engine::config::{ConnectorConfig, ConnectorKind};
use alpaa_engine::conversations::{Attachment, Meta};
use alpaa_engine::search::{Found, Hit};
use alpaa_engine::usage::{ConnectorUsage, Window};
use alpaa_engine::{ConnectorView, EngineEvent, Failure, FailureKind, Link, Root, TurnState};
use chrono::TimeZone;
use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};

use super::*;
use crate::port::Msg;
use alpaa_engine::host::LinkState;

/// The engine's words when another process holds the conversation's memory.
pub const LOCKED: &str = "another a1pa process has this conversation open";

#[derive(Default)]
pub struct FakePort {
    pub bench_calls: RefCell<Vec<(String, alpaa_engine::bench::Command)>>,
    pub calls: RefCell<Vec<String>>,
    /// A dictation on recorded sound, for the tests of the terminal's.
    pub dictation: Option<alpaa_engine::dictation::Dictation>,
    next: Cell<u32>,
    pub pick: Option<Pick>,
    /// What the settings say of the colors.
    pub look: Cell<crate::look::Look>,
    /// What the settings say of the signature color.
    pub signature: RefCell<alpaa_engine::palette::Signature>,
    /// What the settings say of the automatic switch.
    pub switch: RefCell<alpaa_engine::config::SwitchConfig>,
    /// Permanent model redirections, as the settings say them.
    pub redirects: RefCell<Vec<alpaa_engine::redirect::ModelRedirect>>,
    /// What the settings say of the terminal's links (`[tui] links`).
    pub links: Cell<Option<bool>>,
    /// The user's presets, as the settings say them.
    pub presets: RefCell<Vec<alpaa_engine::presets::Preset>>,
    /// What the user changed of the ready-made agents, as the settings say it.
    pub agents: RefCell<Vec<alpaa_engine::ready::Changed>>,
    /// What the settings say of the threads' turns.
    pub thread_view: Cell<alpaa_engine::fold::ThreadView>,
    /// What the settings say of the notifications.
    pub notifications: Cell<bool>,
}

impl FakePort {
    pub fn took(&self, call: &str) -> bool {
        self.calls.borrow().iter().any(|c| c == call)
    }

    pub fn count(&self, prefix: &str) -> usize {
        self.calls
            .borrow()
            .iter()
            .filter(|c| c.starts_with(prefix))
            .count()
    }

    fn log(&self, call: String) {
        self.calls.borrow_mut().push(call);
    }
}

impl Port for FakePort {
    fn bench(&self, owner: &str, command: alpaa_engine::bench::Command) {
        self.bench_calls
            .borrow_mut()
            .push((owner.to_owned(), command));
    }
    fn continue_with_python(&self, id: &str, python_only: bool) {
        self.log(format!("python {id} {python_only}"));
    }
    fn fork(&self, id: &str, _through: Option<u64>) {
        self.log(format!("fork {id}"));
    }
    fn notifications(&self) -> bool {
        self.notifications.get()
    }
    fn dictation(&self) -> Option<&alpaa_engine::dictation::Dictation> {
        self.dictation.as_ref()
    }
    fn import_list(&self) {
        self.log("import_list".into());
    }
    fn import_list_stop(&self) {
        self.log("import_list_stop".into());
    }
    fn import_list_file(&self, path: std::path::PathBuf) {
        self.log(format!("import_list_file {}", path.display()));
    }
    fn import_chosen(&self, chosen: Vec<alpaa_engine::import::Chosen>, _after: u64) {
        let keys: Vec<&str> = chosen.iter().map(|c| c.key.as_str()).collect();
        self.log(format!("import_chosen {}", keys.join(",")));
    }
    fn trash(&self, id: &str) {
        self.log(format!("trash {id}"));
    }
    fn detach(&self, id: &str) {
        self.log(format!("detach {id}"));
    }
    fn tidy(&self, id: &str) {
        self.log(format!("tidy {id}"));
    }
    fn stop_all(&self, id: &str) {
        self.log(format!("stop all {id}"));
    }
    fn reattach(&self, id: &str, to: &str) {
        self.log(format!("reattach {id} {to}"));
    }
    fn untidy(&self, id: &str, ids: Vec<String>) {
        self.log(format!("untidy {id} {}", ids.join(",")));
    }
    fn open_pairing(&self) {
        self.log("open_pairing".into());
    }
    fn close_pairing(&self) {
        self.log("close_pairing".into());
    }
    fn answer_phone(&self, key: &str, accept: bool) {
        self.log(format!("answer_phone {key} {accept}"));
    }
    fn open(&self, id: &str) {
        self.log(format!("open {id}"));
    }
    fn load(&self, id: &str, from: u64, to: u64) {
        self.log(format!("load {id} {from}..{to}"));
    }
    fn create_in(&self, folders: Vec<std::path::PathBuf>) -> Option<Meta> {
        let n = self.next.get();
        self.next.set(n + 1);
        match folders.first() {
            None => self.log(format!("create new{n}")),
            Some(f) => self.log(format!("create new{n} in {}", f.display())),
        }
        let mut m = meta(&format!("new{n}"), "", at(10));
        m.title.clear();
        m.folders = folders;
        Some(m)
    }
    fn send(&self, id: &str, text: String, files: Vec<Attachment>) {
        self.log(format!("send {id} {text}{}", names(&files)));
    }
    fn send_answer(&self, id: &str, text: String, files: Vec<Attachment>, cards: Vec<String>) {
        self.log(format!(
            "send_answer {id} {text}{} {}",
            names(&files),
            cards.join(",")
        ));
    }
    fn send_now(&self, id: &str, text: String, files: Vec<Attachment>) {
        self.log(format!("send_now {id} {text}{}", names(&files)));
    }
    fn run_plan(&self, id: &str, words: &str, mode: Option<alpaa_core::Mode>) {
        self.log(match mode {
            None => format!("run_plan {id} {words}"),
            Some(m) => format!("run_plan {id} {words} in {m:?}"),
        });
    }
    fn join(&self, id: &str, clips: Vec<alpaa_engine::clip::Clip>) {
        self.log(format!("join {id} {clips:?}"));
    }
    fn add_files(&self, id: &str, files: Vec<Attachment>) {
        self.log(format!("add_files {id}{}", names(&files)));
    }
    fn remove_file(&self, id: &str, file: &str) {
        self.log(format!("remove_file {id} {file}"));
    }
    fn read_clipboard(&self, id: &str) {
        self.log(format!("clipboard {id}"));
    }
    fn read_templates(&self, folders: Vec<std::path::PathBuf>) {
        self.log(format!("templates {}", folders.len()));
    }
    fn rename(&self, id: &str, title: String) {
        self.log(format!("rename {id} {title}"));
    }
    fn command_next(&self, id: &str, text: &str) {
        self.log(format!("command {id} {text}"));
    }
    fn read_editor(&self, id: &str, folders: Vec<std::path::PathBuf>) {
        self.log(format!("editor {id} {folders:?}"));
    }
    fn context(&self, id: &str, from: &str, shape: alpaa_engine::plus::context::Shape) {
        self.log(format!("context {id} {from} {shape:?}"));
    }
    fn program_seen(&self, id: &str) {
        self.log(format!("program_seen {id}"));
    }
    fn forge_item(&self, id: &str, folder: std::path::PathBuf, number: u64) {
        self.log(format!("forge_item {id} {} {number}", folder.display()));
    }
    fn add_folder(&self, id: &str, folder: std::path::PathBuf) {
        self.log(format!("add_folder {id} {}", folder.display()));
    }
    fn remove_folder(&self, id: &str, folder: std::path::PathBuf) {
        self.log(format!("remove_folder {id} {}", folder.display()));
    }
    fn set_folders(&self, id: &str, folders: Vec<std::path::PathBuf>) {
        self.log(format!("set_folders {id} {folders:?}"));
    }
    fn attach(&self, id: &str, files: Vec<Attachment>) {
        self.log(format!("attach {id}{}", names(&files)));
    }
    fn send_queued(&self, id: &str, q: u64) {
        self.log(format!("send_queued {id} {q}"));
    }
    fn unqueue(&self, id: &str, q: u64) -> Option<String> {
        self.log(format!("unqueue {id} {q}"));
        Some(format!("queued {q}"))
    }
    fn stop(&self, id: &str) {
        self.log(format!("stop {id}"));
    }
    fn set_draft(&self, id: &str, text: String) {
        self.log(format!("draft {id} {text}"));
    }
    fn set_pick(&self, id: &str, pick: Pick) {
        let speed = pick.speed.map(|s| format!(" @{s}")).unwrap_or_default();
        let effort = pick.effort.map(|e| format!(" ~{e}")).unwrap_or_default();
        self.log(format!(
            "pick {id} {}/{}{speed}{effort}",
            pick.connector, pick.model
        ));
    }
    fn search(&self, query: &str) {
        self.log(format!("search {query}"));
    }
    fn login(&self, connector: ConnectorConfig) {
        self.log(format!("login {}", connector.id));
    }
    fn add_connector(&self, connector: ConnectorConfig) {
        let url = connector.base_url.unwrap_or_default();
        let key = connector.key.unwrap_or_default();
        self.log(format!("add {} {url} {key}", connector.id));
        if let Some(s) = &connector.server {
            self.log(format!("protocol {} {:?}", connector.id, s.protocol));
        }
    }
    fn default_pick(&self) -> Option<Pick> {
        self.pick.clone()
    }
    fn set_mode(&self, id: &str, mode: Option<alpaa_core::Mode>) {
        self.log(format!("mode {id} {mode:?}"));
    }
    fn set_profile(&self, id: &str, profile: Option<String>) {
        self.log(format!("profile {id} {profile:?}"));
    }
    fn model_order(&self) -> alpaa_engine::config::Config {
        alpaa_engine::config::Config {
            presets: self.presets.borrow().clone(),
            agents: self.agents.borrow().clone(),
            default_pick: self.pick.clone(),
            ..Default::default()
        }
    }
    fn set_ready_agent(
        &self,
        changed: alpaa_engine::ready::Changed,
    ) -> Option<alpaa_engine::ready::Changed> {
        self.log(format!(
            "ready {} {:?} {:?} {:?} {:?} {:?} {}",
            changed.name,
            changed.connector,
            changed.model,
            changed.effort,
            changed.mode,
            changed.when,
            changed.hidden
        ));
        let mut list = self.agents.borrow_mut();
        let at = list.iter().position(|c| c.name == changed.name);
        let was = at.map(|at| list.remove(at));
        if !changed.is_default() {
            let place = at.unwrap_or(list.len());
            list.insert(place, changed);
        }
        was
    }
    fn apply_preset(&self, id: Option<&str>, name: &str) {
        self.log(format!("preset {id:?} {name}"));
    }
    fn save_preset(&self, id: Option<&str>) {
        self.log(format!("save preset {id:?}"));
    }
    fn edit_preset(&self, name: &str, new_name: String, when: String) {
        self.log(format!("edit preset {name} {new_name} {when}"));
        alpaa_engine::presets::rename(&mut self.presets.borrow_mut(), name, &new_name, &when);
    }
    fn remove_preset(&self, name: &str) -> Option<(usize, alpaa_engine::presets::Preset)> {
        self.log(format!("remove preset {name}"));
        let mut list = self.presets.borrow_mut();
        let at = list.iter().position(|p| p.name == name)?;
        Some((at, list.remove(at)))
    }
    fn put_preset(&self, at: usize, preset: alpaa_engine::presets::Preset) {
        self.log(format!("put preset {at} {}", preset.name));
    }
    fn registry(&self) {
        self.log("registry".into());
    }
    fn add_from_registry(&self, listed: alpaa_engine::agents::registry::Listed) {
        self.log(format!("add registry {}", listed.id));
    }
    fn edit_instance(&self, id: &str, edit: alpaa_engine::instance::InstanceEdit) {
        self.log(format!("instance {id} {edit:?}"));
    }
    fn answer(&self, id: &str, approval: &str, decision: alpaa_core::Decision) {
        self.log(format!("answer {id} {approval} {decision:?}"));
    }
    fn answer_question(&self, id: &str, n: u32, k: usize, answer: alpaa_core::Answer) {
        self.log(format!("answer_question {id} {n} {k} {answer:?}"));
    }
    fn accept_questions(&self, id: &str, sets: &[u32]) {
        self.log(format!("accept_questions {id} {sets:?}"));
    }
    fn change_question(&self, id: &str, n: u32, k: usize) {
        self.log(format!("change_question {id} {n} {k}"));
    }
    fn always(&self, id: &str, n: u32, k: usize) {
        self.log(format!("always {id} {n} {k}"));
    }
    fn always_undo(&self, rule: alpaa_engine::questions::always::Rule) {
        self.log(format!("always undo {}", rule.line));
    }
    fn room_open(&self, id: &str) {
        self.log(format!("room_open {id}"));
    }
    fn room_new(&self, name: &str, with: Vec<String>) {
        self.log(format!("room_new {name} {with:?}"));
    }
    fn room_change(&self, room: &str, change: alpaa_engine::rooms::Change) {
        self.log(format!("room_change {room} {change:?}"));
    }
    fn room_merge(&self, from: &str, into: &str) {
        self.log(format!("room_merge {from} {into}"));
    }
    fn room_put(&self, room: &str, held: alpaa_engine::rooms::Room) {
        self.log(format!("room_put {room} {held:?}"));
    }
    fn restore(&self, id: &str) {
        self.log(format!("restore {id}"));
    }
    fn set_auto_answers(&self, id: &str, on: Option<bool>) {
        self.log(format!("auto_answers {id} {on:?}"));
    }
    fn auto_answers(&self) -> bool {
        false
    }
    fn tidy_copies(&self) -> bool {
        false
    }
    fn set_tidy_copies(&self, on: bool) {
        self.log(format!("tidy_copies {on}"));
    }
    fn data(&self) -> &std::path::Path {
        std::path::Path::new("D:/a1pa")
    }
    fn long_cache(&self) -> bool {
        false
    }
    fn set_long_cache(&self, on: bool) {
        self.log(format!("long_cache {on}"));
    }
    fn default_mode(&self) -> alpaa_core::Mode {
        alpaa_core::Mode::Full
    }
    fn review(&self) -> bool {
        true
    }
    fn set_review_everywhere(&self, on: bool) {
        self.log(format!("review {on}"));
    }
    fn set_unreleased(&self, id: &str, on: bool) {
        self.log(format!("set_unreleased {id} {on}"));
    }
    fn set_review(&self, id: &str, on: Option<bool>) {
        self.log(format!("review {id} {on:?}"));
    }
    fn set_web(&self, id: &str, on: Option<bool>) {
        self.log(format!("web {id} {on:?}"));
    }
    fn look(&self) -> crate::look::Look {
        self.look.get()
    }
    fn set_tui_theme(&self, theme: alpaa_engine::config::TuiTheme) {
        self.log(format!("colors {theme:?}"));
    }
    fn open_link(&self, url: &str) {
        self.log(format!("open link {url}"));
    }
    fn copy(&self, text: &str) {
        self.log(format!("copy {text}"));
    }
    fn tui_links(&self) -> Option<bool> {
        self.links.get()
    }
    fn signature(&self) -> alpaa_engine::palette::Signature {
        self.signature.borrow().clone()
    }
    fn set_signature(&self, signature: alpaa_engine::palette::Signature) {
        self.log(format!("signature {}", signature.key()));
    }
    fn set_pinned(&self, id: &str, at: Option<i64>) {
        self.log(format!("pinned {id} {}", at.is_some()));
    }
    fn goal(&self, id: &str, words: String) {
        self.log(format!("goal {id} {words}"));
    }
    fn set_wake(&self, id: &str, words: &str) {
        self.log(format!("wake {id} {words}"));
    }
    fn remove_wake(&self, id: &str, name: &str) {
        self.log(format!("unwake {id} {name}"));
    }
    fn pause_wake(&self, id: &str, name: &str, paused: bool) {
        self.log(format!("pause wake {id} {name} {paused}"));
    }
    fn stop_jobs(&self, id: &str, job: Option<&str>) {
        self.log(format!("stop jobs {id} {}", job.unwrap_or("all")));
    }
    fn job_output(&self, id: &str, job: &str) {
        self.log(format!("job output {id} {job}"));
    }
    fn used(&self, id: &str) {
        self.log(format!("used {id}"));
    }
    fn cli_agents(&self, id: &str) {
        self.log(format!("cli agents {id}"));
    }
    fn cli_agent(&self, id: &str, call: &str) {
        self.log(format!("cli agent {id} {call}"));
    }
    fn put_wake(&self, id: &str, at: usize, wake: alpaa_engine::wake::Wake) {
        self.log(format!("put wake {id} {at} {}", wake.name));
    }
    fn schedule_words(&self, from: Option<&str>, words: &str) {
        self.log(format!("schedule {} {words}", from.unwrap_or("-")));
    }
    fn edit_schedule(&self, id: &str, edit: alpaa_engine::schedules::Edit) {
        self.log(format!("edit schedule {id} {edit:?}"));
    }
    fn run_schedule(&self, id: &str) {
        self.log(format!("run schedule {id}"));
    }
    fn remove_schedule(&self, id: &str) {
        self.log(format!("remove schedule {id}"));
    }
    fn put_schedule(&self, at: usize, schedule: alpaa_engine::schedules::Schedule) {
        self.log(format!("put schedule {at} {}", schedule.name));
    }
    fn worklist_new(&self, project: Option<std::path::PathBuf>, title: String) -> Option<String> {
        self.log(format!("worklist new {} {title}", project.is_some()));
        Some("wl1".into())
    }
    fn worklist_add(&self, list: &str, item: alpaa_engine::worklists::NewItem) -> Option<u32> {
        self.log(format!("worklist add {list} {}", item.title));
        Some(1)
    }
    fn worklist_edit(&self, list: &str, edit: alpaa_engine::worklists::Edit) {
        self.log(format!("worklist edit {list} {edit:?}"));
    }
    fn worklist_run(&self, list: &str, on: bool, from: Option<&str>) {
        self.log(format!("worklist run {list} {on} {}", from.unwrap_or("-")));
    }
    fn write_export(&self, path: std::path::PathBuf, text: String) {
        let head = text.lines().next().unwrap_or("");
        self.log(format!("export {} {head}", path.display()));
    }
    fn save_conversation(&self, path: std::path::PathBuf, text: String) {
        let head = text.lines().next().unwrap_or("");
        self.log(format!("save {} {head}", path.display()));
    }
    fn goal_restore(&self, id: &str, goal: Option<alpaa_engine::goal::Goal>) {
        self.log(format!("goal back {id} {}", goal.is_some()));
    }
    fn goal_limit(&self, id: &str, limit: Option<alpaa_engine::goal::Limit>) {
        self.log(format!("goal limit {id} {limit:?}"));
    }
    fn set_snoozed(&self, id: &str, until: Option<i64>) {
        self.log(format!("snoozed {id} {}", until.is_some()));
    }
    fn look_unfinished(&self, id: &str) {
        self.log(format!("look unfinished {id}"));
    }
    fn open_at(&self, target: std::path::PathBuf, line: u32, key: Option<std::path::PathBuf>) {
        let key = key.map(|k| k.display().to_string()).unwrap_or_default();
        self.log(format!("open at {}:{line} {key}", target.display()));
    }
    fn set_settled(&self, id: &str, settled: bool) {
        self.log(format!("settled {id} {settled}"));
    }
    fn set_project(&self, key: &std::path::Path, state: alpaa_engine::projects::ProjectState) {
        self.log(format!(
            "project {} closed {} pinned {}",
            key.display(),
            state.closed,
            state.pinned.is_some()
        ));
        if let Some(account) = &state.account {
            self.log(format!("project {} tied {account}", key.display()));
        }
        if let Some(account) = &state.account {
            self.log(format!("project {} tied {account}", key.display()));
        }
    }
    fn set_project_dev(&self, key: &std::path::Path, dev: bool) {
        self.log(format!("project {} dev {dev}", key.display()));
    }
    fn put_away_days(&self) -> u32 {
        7
    }
    fn trash_settled_days(&self) -> u32 {
        30
    }
    fn wall_clock(&self) -> (i64, chrono::NaiveDate) {
        (at(10), today())
    }
    fn list_grouping(&self) -> alpaa_engine::sections::Grouping {
        alpaa_engine::sections::Grouping::Projects
    }
    fn thread_view(&self) -> alpaa_engine::fold::ThreadView {
        self.thread_view.get()
    }
    fn set_thread_view(&self, view: alpaa_engine::fold::ThreadView) {
        self.thread_view.set(view);
        self.log(format!("thread view {view:?}"));
    }
    fn agent_shell(&self) -> alpaa_engine::config::AgentShell {
        alpaa_engine::config::AgentShell::Bash
    }
    fn set_agent_shell(&self, shell: alpaa_engine::config::AgentShell) {
        self.log(format!("shell {shell:?}"));
    }
    fn found_clis(&self) {
        self.log("found clis".into());
    }
    fn worked_in(&self) {
        self.log("worked in".into());
    }
    fn add_account(&self, kind: ConnectorKind) {
        self.log(format!("add account {kind:?}"));
    }
    fn update_cli(&self, connector: &str) {
        self.log(format!("update cli {connector}"));
    }
    fn sign_in_apart(&self, connector: &str) {
        self.log(format!("sign in apart {connector}"));
    }
    fn install_agent(&self, connector: &str) {
        self.log(format!("install agent {connector}"));
    }
    fn side(&self, id: &str, act: crate::port::Side) {
        self.log(format!("side {id} {act:?}"));
    }
    fn fresh(&self, id: &str, act: crate::port::Fresh) {
        self.log(format!("fresh {id} {act:?}"));
    }
    fn read_usage(&self) {
        self.log("read usage".into());
    }
    fn models_touched(&self, connector: &str) {
        self.log(format!("models touched {connector}"));
    }
    fn switch(&self) -> alpaa_engine::config::SwitchConfig {
        self.switch.borrow().clone()
    }
    fn set_switch(&self, on: bool) {
        self.log(format!("switch {on}"));
        self.switch.borrow_mut().enabled = on;
    }
    fn switch_change(&self, change: alpaa_engine::setting_list::SwitchChange) {
        self.log(format!("switch change {change:?}"));
    }
    fn redirects(&self) -> Vec<alpaa_engine::redirect::ModelRedirect> {
        self.redirects.borrow().clone()
    }
    fn redirect_change(&self, change: alpaa_engine::redirect::RedirectChange) {
        self.log(format!("redirect change {change:?}"));
        let mut cfg = alpaa_engine::config::Config {
            redirects: self.redirects.borrow().clone(),
            ..Default::default()
        };
        change.apply(&mut cfg);
        *self.redirects.borrow_mut() = cfg.redirects;
    }
    fn apply_setting(&self, change: alpaa_engine::setting_list::Change) {
        self.log(format!("setting {change:?}"));
    }
    fn set_image_order(&self, order: Vec<String>) {
        self.log(format!("image order {order:?}"));
    }
    fn set_commit_model(&self, pick: Option<Pick>) {
        self.log(format!("commit model {pick:?}"));
    }
    fn language(&self) -> alpaa_engine::lang::LanguageChoice {
        alpaa_engine::lang::LanguageChoice::System
    }
    fn read_skills(&self, id: &str, n: u64) {
        self.log(format!("read skills {id} {n}"));
    }
    fn open_skills_folder(&self) {
        self.log("open skills folder".to_string());
    }
    fn set_skill(&self, name: &str, mode: alpaa_engine::skills::Mode) {
        self.log(format!("skill {name} {mode:?}"));
    }
    fn recall(&self, query: &str, n: u64) {
        self.log(format!("recall {query:?} {n}"));
    }
    fn keep_cleared(&self, text: String) {
        self.log(format!("keep cleared {text:?}"));
    }
    fn sent_in(&self, id: &str, query: &str, n: u64) {
        self.log(format!("sent in {id} {query:?} {n}"));
    }
    fn sent_text(&self, id: &str, first: u64, n: u64) {
        self.log(format!("sent text {id} {first} {n}"));
    }
    fn files_in(&self, id: &str, query: &str) {
        self.log(format!("files in {id} {query:?}"));
    }
    fn machine(&self) {
        self.log("machine".into());
    }
    fn end_processes(&self, id: &str) {
        self.log(format!("end processes {id}"));
    }
    fn read_load(&self) {
        // Not logged: every tick may ask it, and the tests read the calls that matter.
    }
    fn file_picked(&self, id: &str, path: &str, lines: Option<(u32, u32)>, join: bool) {
        self.log(format!("file picked {id} {path} {lines:?} {join}"));
    }
    fn branch(&self, id: &str, cut: u64, text: String) {
        self.log(format!("branch {id} {cut} {text:?}"));
    }
    fn export(&self, id: &str, format: alpaa_engine::export::Format, steps: bool, save: bool) {
        self.log(format!("export {id} {format:?} {steps} {save}"));
    }
    fn read_mcp(&self, id: Option<&str>, n: u64) {
        self.log(format!("read mcp {id:?} {n}"));
    }
    fn read_scripts(&self, id: &str, n: u64) {
        self.log(format!("read scripts {id} {n}"));
    }
    fn start_script(&self, id: &str, name: &str) {
        self.log(format!("start script {id} {name}"));
    }
    fn stop_script(&self, id: &str, name: &str) {
        self.log(format!("stop script {id} {name}"));
    }
    fn script_output(&self, id: &str, name: &str, seen: u64) {
        self.log(format!("script output {id} {name} {seen}"));
    }
    fn set_mcp_off(&self, id: Option<&str>, name: &str, off: bool) {
        self.log(format!("mcp {id:?} {name} off {off}"));
    }
    fn use_reset(&self, connector: &str) {
        self.log(format!("use reset {connector}"));
    }
    fn analytics(&self, from: i32, to: i32, rank: alpaa_engine::timing::Rank) {
        self.log(format!("analytics {from} {to} {rank:?}"));
    }
    fn instructions(&self, id: &str) {
        self.log(format!("instructions {id}"));
    }
    fn work_in_copy(&self, id: &str, from: alpaa_engine::copies::CopyFrom) {
        match from {
            alpaa_engine::copies::CopyFrom::New => self.log(format!("work_in_copy {id}")),
            from => self.log(format!("work_in_copy {id} {from:?}")),
        }
    }
    fn prepare_copy(&self, id: &str) {
        self.log(format!("prepare_copy {id}"));
    }
    fn optimize(&self, id: &str, pick: Option<Pick>) {
        self.log(format!("optimize {id} {:?}", pick.map(|p| p.connector)));
    }
    fn optimize_undo(&self, id: &str) {
        self.log(format!("optimize undo {id}"));
    }
    fn add_tool_rules(&self, rules: Vec<alpaa_engine::tool_rules::ToolRule>) {
        self.log(format!("add rules {}", rules.len()));
    }
    fn tool_rules_undo(&self, added: Vec<alpaa_engine::tool_rules::add::Added>) {
        self.log(format!("rules undo {}", added.len()));
    }
}

/// 2026-11-08 at `hour`, local time, in ms since the epoch: the fixtures' clock.
pub fn at(hour: u32) -> i64 {
    chrono::Local
        .with_ymd_and_hms(2026, 11, 8, hour, 0, 0)
        .single()
        .map_or(0, |d| d.timestamp_millis())
}

pub fn today() -> chrono::NaiveDate {
    chrono::NaiveDate::from_ymd_opt(2026, 11, 8).unwrap_or_default()
}

/// A conversation's meta as the engine writes it (the fields a test does not name take their
/// defaults).
pub fn meta(id: &str, title: &str, updated: i64) -> Meta {
    let json = serde_json::json!({
        "id": id,
        "title": title,
        "created": updated,
        "updated": updated,
    });
    serde_json::from_value(json).expect("a meta")
}

pub fn root(i: u64, kind: Kind, text: &str) -> Root {
    Root {
        i,
        kind,
        text: text.into(),
        date: at(9),
        images: vec![],
        imported: false,
        more: false,
    }
}

pub fn connector(id: &str, kind: ConnectorKind, name: &str, used: Option<f32>) -> ConnectorView {
    let mut usage = ConnectorUsage::default();
    if let Some(used) = used {
        usage.windows.insert(
            "five_hour".into(),
            Window {
                used,
                resets_at: Some(at(12) + 10 * 60_000),
                seen_at: at(10),
            },
        );
    }
    ConnectorView {
        config: ConnectorConfig {
            id: id.into(),
            kind,
            name: name.into(),
            key: None,
            base_url: None,
            config_dir: None,
            server: None,
            agent: None,
            cli: None,
            own_models: None,
        },
        link: Link::Connected,
        usage,
        limited: None,
        limited_models: Default::default(),
        modes: Vec::new(),
        listing: None,
        offered: Vec::new(),
        commands: Vec::new(),
        in_folders: Vec::new(),
        images: false,
        apart: false,
        follows_cli: false,
        usage_place: 0,
        cli: None,
    }
}

/// The names of files, as the log writes them after a message.
fn names(files: &[Attachment]) -> String {
    files.iter().map(|f| format!(" +{}", f.name)).collect()
}

pub fn queued(id: u64, text: &str) -> alpaa_engine::conversations::Queued {
    alpaa_engine::conversations::Queued {
        id,
        text: text.into(),
        files: Vec::new(),
        from: None,
        also: Vec::new(),
        now: None,
    }
}

pub fn pick(connector: &str, model: &str) -> Pick {
    Pick {
        connector: connector.into(),
        model: model.into(),
        effort: None,
        speed: None,
    }
}

pub const REPLY: &str = "Voici une piste simple et robuste.\n\n## L'idée\n\nOn garde **un seul flux** d'événements, et chaque vue s'y abonne. Rien ne bloque le fil de l'interface.\n\n```rust\nfn spawn_worker(rx: Receiver<Job>) {\n    std::thread::spawn(move || {\n        for job in rx {\n            job.run();\n        }\n    });\n}\n```\n\n- Le fil UI ne fait que **dessiner**.\n- Les entrées partent tout de suite en file.\n- En cas d'erreur, on réessaie *sans* bloquer, avec `retry()`.\n\n> Le plus important : l'utilisateur n'attend jamais.\n\nTu veux que je l'applique au module de synchronisation ?";

/// Three conversations (the first one shown, its messages loaded), two connectors.
pub fn app() -> App<FakePort> {
    let port = FakePort {
        pick: Some(pick("claude", "claude-opus-5-5")),
        ..FakePort::default()
    };
    let list = vec![
        meta("a", "Architecture du flux d'événements", at(11)),
        meta("b", "Plan de migration vers Postgres", at(9)),
        meta("c", "Idées pour le week-end à Lyon", at(9) - 86_400_000),
    ];
    let connectors = vec![
        connector(
            "claude",
            ConnectorKind::AnthropicAccount,
            "Claude Perso",
            Some(0.42),
        ),
        connector("openai", ConnectorKind::OpenaiApi, "OpenAI", None),
    ];
    let mut app = App::new(port, list, connectors);
    app.apply(EngineEvent::Opened {
        id: "a".into(),
        count: 2,
    });
    app.apply(EngineEvent::Messages {
        id: "a".into(),
        from: 0,
        roots: vec![
            root(
                0,
                Kind::User,
                "Comment éviter que l'interface se fige quand un calcul lourd tourne ?",
            ),
            root(1, Kind::Agent, REPLY),
        ],
    });
    app
}

pub fn key(code: KeyCode) -> Event {
    Event::Key(KeyEvent::new(code, KeyModifiers::NONE))
}

pub fn ctrl(c: char) -> Event {
    Event::Key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL))
}

pub fn type_text(app: &mut App<FakePort>, text: &str) {
    for c in text.chars() {
        app.input(key(KeyCode::Char(c)));
    }
}

#[test]
fn starts_on_the_last_conversation_and_loads_its_end() {
    let app = app();
    assert_eq!(app.current.as_deref(), Some("a"));
    assert!(app.port.took("open a"));
    assert!(app.port.took("load a 0..2"));
    assert_eq!(app.thread().map(|t| t.items.len()), Some(2));
}

#[test]
fn an_empty_list_starts_a_conversation() {
    let app = App::new(FakePort::default(), Vec::new(), Vec::new());
    assert_eq!(app.current.as_deref(), Some("new0"));
    assert_eq!(app.thread().and_then(|t| t.count), Some(0));
}

#[test]
fn enter_sends_and_new_lines_come_from_shift_enter_ctrl_j_and_paste() {
    let mut app = app();
    type_text(&mut app, "un");
    app.input(Event::Key(KeyEvent::new(
        KeyCode::Enter,
        KeyModifiers::SHIFT,
    )));
    type_text(&mut app, "deux");
    app.input(ctrl('j'));
    app.input(Event::Paste("trois\r\nquatre".into()));
    assert_eq!(
        app.composer().map(|c| c.text.as_str()),
        Some("un\ndeux\ntrois\nquatre")
    );
    app.input(key(KeyCode::Enter));
    assert!(app.port.took("send a un\ndeux\ntrois\nquatre"));
    assert_eq!(app.composer().map(|c| c.text.as_str()), Some(""));
    // Nothing to send: Enter does nothing.
    app.input(key(KeyCode::Enter));
    assert_eq!(app.port.count("send "), 1);
}

#[test]
fn escape_and_ctrl_c_stop_a_turn_then_ctrl_c_quits() {
    let mut app = app();
    app.apply(EngineEvent::Turn {
        id: "a".into(),
        state: TurnState::Running,
        began: None,
    });
    app.input(key(KeyCode::Esc));
    assert!(app.port.took("stop a"));
    app.input(ctrl('c'));
    assert_eq!(app.port.count("stop a"), 2);
    assert!(!app.quit);
    app.apply(EngineEvent::Turn {
        id: "a".into(),
        state: TurnState::Idle,
        began: None,
    });
    app.input(ctrl('c'));
    assert!(app.quit);
}

#[test]
fn the_queue_goes_now_or_comes_back_to_edit() {
    let mut app = app();
    let mut list = app.list.clone();
    list[0].queue = vec![queued(7, "first"), queued(8, "second")];
    app.apply(EngineEvent::Conversations(list));
    assert_eq!(app.queue(), vec!["first", "second"]);
    // An empty composer: Ctrl+S sends the first queued message now.
    app.input(ctrl('s'));
    assert!(app.port.took("send_queued a 7"));
    // Up in an empty composer takes the last one back.
    app.input(key(KeyCode::Up));
    assert!(app.port.took("unqueue a 8"));
    assert_eq!(app.composer().map(|c| c.text.as_str()), Some("queued 8"));
    // With text, Ctrl+S sends it now, even during a turn.
    app.input(ctrl('s'));
    assert!(app.port.took("send_now a queued 8"));
}

#[test]
fn moving_away_and_back_opens_it_again() {
    let mut app = app();
    app.input(ctrl('n'));
    assert_eq!(app.current.as_deref(), Some("new0"));
    app.input(Event::Key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE)));
    assert_eq!(app.focus, Focus::List);
    app.input(key(KeyCode::Up));
    app.input(key(KeyCode::Enter));
    assert_eq!(app.port.count("open a"), 2);
    assert_eq!(app.focus, Focus::Composer);
}

/// The window saved this conversation's draft: the composer takes it in while it holds nothing
/// this terminal has not saved, never while the user types; holding more, it keeps its text.
#[test]
fn a_draft_another_front_end_saved_is_taken_in_only_if_nothing_more_is_typed() {
    let mut app = app();
    let drafted = |text: &str| EngineEvent::Drafted {
        id: "a".into(),
        text: text.into(),
    };
    let field = |app: &App<FakePort>| app.composer().map(|c| c.text.clone()).unwrap_or_default();
    // Nothing typed here: taken in, and saved as this terminal's own.
    app.apply(drafted("from the window"));
    assert_eq!(field(&app), "from the window");
    assert!(app.port.took("draft a from the window"));
    // Typed more: kept (the engine keeps both at the next save).
    type_text(&mut app, " and me");
    app.apply(drafted("the window again"));
    assert_eq!(field(&app), "from the window and me");
    let later = Instant::now() + Duration::from_secs(1);
    app.tick(later);
    assert!(app.port.took("draft a from the window and me"));
    // Saved, but the user typed a moment ago: it waits for the pause.
    app.apply(drafted("both texts"));
    assert_eq!(field(&app), "from the window and me");
    app.tick(Instant::now() + Duration::from_secs(2));
    assert_eq!(field(&app), "both texts");
}

/// A new link (this terminal hosts now, or is the client of a new host): what streamed is void,
/// the conversation shown opens there; a host of another build is said, then forgotten.
#[test]
fn a_new_link_voids_what_streamed_and_opens_the_conversation_again() {
    let mut app = app();
    app.apply(EngineEvent::Turn {
        id: "a".into(),
        state: TurnState::Running,
        began: None,
    });
    app.apply(EngineEvent::Delta {
        id: "a".into(),
        thought: false,
        text: "half a reply".into(),
    });
    app.handle(Msg::Link(LinkState::OtherBuild {
        theirs: "0.1.0+other".into(),
    }));
    assert!(app.other_build.is_some());
    app.handle(Msg::Link(LinkState::Connected));
    assert!(app.other_build.is_none());
    let t = app.thread().expect("thread");
    assert!(t.streaming.is_empty() && t.turn.is_none());
    assert_eq!(app.port.count("open a"), 2);
}

/// Another process holds it: said calmly, tried again on its own; what is written there goes
/// to the engine as anywhere (it queues the message on disk, merges the draft and the pick).
#[test]
fn a_conversation_open_elsewhere_is_tried_again_and_keeps_what_is_written() {
    let mut app = app();
    app.input(Event::Key(KeyEvent::new(KeyCode::Down, KeyModifiers::ALT)));
    assert_eq!(app.current.as_deref(), Some("b"));
    app.apply(EngineEvent::Failure {
        id: "b".into(),
        failure: Failure {
            kind: FailureKind::Disk,
            text: LOCKED.into(),
            connector: None,
        },
    });
    let t = app.thread().expect("thread");
    assert!(t.elsewhere && t.failure.is_none());
    type_text(&mut app, "hello");
    app.input(key(KeyCode::Enter));
    assert!(app.port.took("send b hello"));
    app.choose(pick("openai", "gpt-6"));
    assert!(app.port.took("pick b openai/gpt-6"));
    type_text(&mut app, "draft");
    app.tick(Instant::now() + Duration::from_secs(1));
    assert!(app.port.took("draft b draft"), "kept on disk");
    // Tried again on its own.
    let before = app.port.count("open b");
    app.tick(Instant::now() + Duration::from_secs(4));
    assert!(app.port.count("open b") > before);
    // Free: shown, its messages loaded.
    app.apply(EngineEvent::Opened {
        id: "b".into(),
        count: 3,
    });
    assert!(!app.thread().expect("thread").elsewhere);
    assert!(app.port.took("load b 0..3"));
    // Letters typed in the list or the keys' dialog land in the composer (the picker and the
    // palette have a field of their own).
    app.input(Event::Key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE)));
    type_text(&mut app, "x");
    assert_eq!(app.focus, Focus::Composer);
    app.input(Event::Key(KeyEvent::new(KeyCode::F(1), KeyModifiers::NONE)));
    type_text(&mut app, "y");
    assert!(app.overlay.is_none());
    assert_eq!(app.composer().map(|c| c.text.as_str()), Some("draftxy"));
    app.input(ctrl('p'));
    // The model's panel, then its list.
    app.input(key(KeyCode::Enter));
    type_text(&mut app, "z");
    assert!(matches!(&app.overlay, Some(Overlay::Picker(p)) if p.filter.text == "z"));
    assert_eq!(app.composer().map(|c| c.text.as_str()), Some("draftxy"));
}

/// Messages a background turn logged before the conversation was shown are not its history:
/// showing it loads its last page all the same.
#[test]
fn a_conversation_shown_after_a_background_turn_loads_its_history() {
    let mut app = app();
    app.apply(EngineEvent::Logged {
        id: "b".into(),
        roots: vec![
            root(50, Kind::User, "queued earlier"),
            root(51, Kind::Agent, "done"),
        ],
    });
    app.apply(EngineEvent::Turn {
        id: "b".into(),
        state: TurnState::Idle,
        began: None,
    });
    app.input(Event::Key(KeyEvent::new(KeyCode::Down, KeyModifiers::ALT)));
    app.apply(EngineEvent::Opened {
        id: "b".into(),
        count: 52,
    });
    assert!(app.port.took("load b 0..52"));
}

#[test]
fn a_draft_given_back_comes_before_what_is_typed() {
    let mut app = app();
    type_text(&mut app, "later");
    app.apply(EngineEvent::Draft {
        id: "a".into(),
        text: "not sent".into(),
    });
    assert_eq!(
        app.composer().map(|c| c.text.as_str()),
        Some("not sent\n\nlater")
    );
    app.save_drafts();
    assert!(app.port.took("draft a not sent\n\nlater"));
}

#[test]
fn picker_and_search() {
    let mut app = app();
    app.input(ctrl('p'));
    // The model's panel, then its list.
    app.input(key(KeyCode::Enter));
    assert!(matches!(app.overlay, Some(Overlay::Picker(_))));
    app.input(key(KeyCode::Down));
    app.input(key(KeyCode::Enter));
    assert!(app.overlay.is_none());
    assert_eq!(app.port.count("pick a "), 1);

    app.input(ctrl('k'));
    type_text(&mut app, "flux");
    app.tick(Instant::now() + Duration::from_millis(200));
    assert!(app.port.took("search flux"));
    app.handle(crate::port::Msg::Found {
        query: "flux".into(),
        found: Found {
            hits: vec![Hit {
                conversation: "b".into(),
                index: 40,
                kind: Kind::Agent,
                date: at(9),
                snippet: "un seul flux d'événements".into(),
                found: std::iter::once(8..12).collect(),
            }],
            partial: false,
        },
    });
    // The conversation whose title matches, then the message.
    app.input(key(KeyCode::Down));
    app.input(key(KeyCode::Enter));
    assert_eq!(app.current.as_deref(), Some("b"));
    assert_eq!(app.thread().and_then(|t| t.reveal), Some(40));
    app.apply(EngineEvent::Opened {
        id: "b".into(),
        count: 300,
    });
    assert!(app.port.took("load b 0..300"));
}

#[test]
fn messages_logged_and_the_reply_streaming() {
    let mut app = app();
    app.apply(EngineEvent::Logged {
        id: "a".into(),
        roots: vec![root(2, Kind::User, "Et la suite ?")],
    });
    app.apply(EngineEvent::Turn {
        id: "a".into(),
        state: TurnState::Running,
        began: None,
    });
    app.apply(EngineEvent::Delta {
        id: "a".into(),
        thought: false,
        text: "Première ligne.\nDeuxi".into(),
    });
    let t = app.thread().expect("thread");
    assert!(t.running());
    assert_eq!(t.items.len(), 3);
    assert_eq!(t.streaming, "Première ligne.\nDeuxi");
    app.apply(EngineEvent::Logged {
        id: "a".into(),
        roots: vec![root(3, Kind::Agent, "Première ligne.\nDeuxième.")],
    });
    let t = app.thread().expect("thread");
    assert!(t.streaming.is_empty());
    assert_eq!(t.count, Some(4));
}

/// Text given back to a conversation this terminal has not shown: the engine put it in its
/// draft, which showing it reads; nothing is saved from here over that draft.
#[test]
fn a_draft_given_back_elsewhere_is_left_to_the_engine() {
    let mut app = app();
    app.apply(EngineEvent::Draft {
        id: "c".into(),
        text: "not sent".into(),
    });
    app.save_drafts();
    assert_eq!(app.port.count("draft c"), 0);
    let mut list = app.list.clone();
    list[2].draft = "not sent\n\ntyped in the window".into();
    app.apply(EngineEvent::Conversations(list));
    app.select("c");
    assert_eq!(
        app.composer().map(|c| c.text.as_str()),
        Some("not sent\n\ntyped in the window")
    );
}

/// The list moves (a conversation updated in the background): the row the keys move stays on
/// its conversation.
#[test]
fn the_list_row_stays_on_its_conversation() {
    let mut app = app();
    app.input(key(KeyCode::Tab));
    app.input(key(KeyCode::Down));
    assert_eq!(app.list_sel, 1);
    let mut list = app.list.clone();
    list[2].updated = at(12);
    app.apply(EngineEvent::Conversations(list));
    let fams = app.families();
    assert_eq!(fams[app.list_sel].latest.id, "b");
}

/// A room is no row of the list: next and previous go past it, and from a room they reach the
/// list's first conversation.
#[test]
fn next_and_previous_never_stop_on_a_room() {
    let mut app = app();
    let mut list = app.list.clone();
    let mut room = meta("room", "Salon", at(10));
    room.room = Some(alpaa_engine::rooms::Room::default());
    list.push(room);
    app.apply(EngineEvent::Conversations(list));
    let alt = |code| Event::Key(KeyEvent::new(code, KeyModifiers::ALT));
    app.input(alt(KeyCode::Down));
    assert_eq!(app.current.as_deref(), Some("b"), "past the room");
    app.input(alt(KeyCode::Up));
    assert_eq!(app.current.as_deref(), Some("a"));
    app.select("room");
    app.input(alt(KeyCode::Down));
    assert_eq!(
        app.current.as_deref(),
        Some("a"),
        "from a room, the list's first"
    );
}

/// The colors chosen from the palette: kept in the settings, drawn at once, held while the
/// settings catch up; the window's dark and light followed.
#[test]
fn the_colors_follow_the_palette_and_the_settings() {
    use alpaa_engine::config::{ThemeChoice, TuiTheme};
    let mut app = app();
    app.setup.truecolor = true;
    assert_eq!(app.look, (ThemeChoice::Dark, TuiTheme::A1pa, None));
    app.input(ctrl('k'));
    type_text(&mut app, crate::texts::action_terminal_colors());
    app.input(key(KeyCode::Enter));
    assert!(app.port.took("colors Terminal"));
    assert_eq!(app.look.1, TuiTheme::Terminal);
    // The settings still say a1pa's a moment later: the choice holds.
    app.tick(Instant::now() + Duration::from_secs(2));
    assert_eq!(app.look.1, TuiTheme::Terminal);
    // The window turned light, the settings have the choice: both followed.
    app.port
        .look
        .set((ThemeChoice::Light, TuiTheme::Terminal, None));
    app.tick(Instant::now() + Duration::from_secs(4));
    assert_eq!(app.look, (ThemeChoice::Light, TuiTheme::Terminal, None));
    // The palette now offers the way back.
    assert!(app.actions().contains(&Action::OwnColors));
}

/// The colors' choice is offered where it changes something: on a terminal with 24-bit colors
/// (else it is drawn with its own named colors, whatever the choice).
#[test]
fn the_colors_choice_needs_24_bit_colors() {
    let mut app = app();
    let colors = |app: &App<FakePort>| {
        app.actions()
            .iter()
            .any(|a| matches!(a, Action::TerminalColors | Action::OwnColors))
    };
    assert!(!colors(&app));
    app.setup.truecolor = true;
    assert!(colors(&app));
}

/// What decides the colors is asked when it does, and again when the terminal comes back in
/// focus (it may have changed its colors meanwhile); what decides nothing is never asked.
#[test]
fn the_colors_are_asked_when_they_decide() {
    use crate::look::Asks;
    use alpaa_engine::config::{ThemeChoice, TuiTheme};
    let mut app = app();
    app.setup.truecolor = true;
    // a1pa's dark: nothing decides.
    app.input(Event::FocusGained);
    assert_eq!(app.asks, Asks::default());
    // The terminal's colors chosen: asked at once, then again on focus.
    app.input(ctrl('k'));
    type_text(&mut app, crate::texts::action_terminal_colors());
    app.input(key(KeyCode::Enter));
    assert!(std::mem::take(&mut app.asks).colors);
    let told = (crate::theme::Rgb(0, 0, 0), crate::theme::Rgb(250, 250, 250));
    app.handle(crate::port::Msg::Colors(told));
    assert_eq!(app.setup.colors, Some(told));
    app.input(Event::FocusGained);
    assert!(std::mem::take(&mut app.asks).colors);
    // a1pa's, following the system: the terminal's background decides, else the system.
    app.port
        .look
        .set((ThemeChoice::System, TuiTheme::A1pa, None));
    app.setup.colors = None;
    app.tick(Instant::now() + Duration::from_secs(10));
    let asks = std::mem::take(&mut app.asks);
    assert!(asks.colors && asks.system, "{asks:?}");
    app.handle(crate::port::Msg::SystemDark(Some(false)));
    assert_eq!(app.setup.system_dark, Some(false));
    // No 24-bit colors: drawn with the named ones, nothing asked.
    app.setup.truecolor = false;
    app.input(Event::FocusGained);
    assert_eq!(app.asks, Asks::default());
}

/// Pinned from the palette, a conversation comes first; unpinned, Ctrl+Z puts it back in its
/// place a moment after, once.
#[test]
fn pinning_comes_first_and_unpinning_undoes() {
    let mut app = App::new(
        FakePort::default(),
        vec![meta("a", "A", at(10)), meta("b", "B", at(9))],
        Vec::new(),
    );
    app.select("b");
    app.run(Action::Pin);
    assert!(app.port.took("pinned b true"));
    let first = |app: &App<FakePort>| {
        let rows = app.listed();
        rows.iter()
            .find_map(|r| r.family())
            .map(|f| f.latest.id.clone())
            .expect("a conversation")
    };
    assert_eq!(first(&app), "b");
    app.run(Action::Unpin);
    assert_eq!(first(&app), "a");
    assert!(app.undo_offered().is_some());
    app.input(ctrl('z'));
    assert_eq!(first(&app), "b");
    assert_eq!(app.port.count("pinned b true"), 2);
    app.input(ctrl('z'));
    assert_eq!(app.port.count("pinned b true"), 2, "undone once");
}

/// The inactive conversations wait in a folded section, which Enter unfolds.
#[test]
fn the_inactive_section_unfolds_with_enter() {
    let now = at(10);
    let day = 86_400_000;
    let mut app = App::new(
        FakePort::default(),
        vec![meta("new", "New", now), meta("old", "Old", now - 30 * day)],
        Vec::new(),
    );
    assert_eq!(
        app.listed().len(),
        2,
        "the new one, then the folded section"
    );
    app.focus = Focus::List;
    app.list_sel = 1;
    app.input(key(KeyCode::Enter));
    assert_eq!(app.listed().len(), 3);
    assert_eq!(app.focus, Focus::List, "the list keeps the focus");
    app.input(key(KeyCode::Left));
    assert_eq!(app.listed().len(), 2, "Left folds it again");
    assert_eq!(app.focus, Focus::List);
}

/// From the palette, the conversation shown is snoozed (it leaves the list's active rows for
/// the folded snoozed section) and Ctrl+Z wakes it; in a project, a new conversation goes in its
/// folder, and Enter on the project's row closes it for every interface.
#[test]
fn the_palette_snoozes_and_a_project_takes_its_new_conversation() {
    let now = at(10);
    let mut a = meta("a", "A", now);
    a.folders = vec!["/work/app".into()];
    let mut app = App::new(
        FakePort::default(),
        vec![a, meta("b", "B", now - 1)],
        Vec::new(),
    );
    app.select("b");
    let actions = app.actions();
    assert!(actions.contains(&Action::Snooze(alpaa_engine::sections::Snooze::Hour)));
    assert!(!actions.contains(&Action::NewInProject), "b has no folder");
    app.run(Action::Snooze(alpaa_engine::sections::Snooze::Hour));
    assert!(app.port.took("snoozed b true"));
    let shown = |app: &App<FakePort>| -> Vec<String> {
        app.listed()
            .iter()
            .filter_map(|r| r.family())
            .map(|f| f.latest.id.clone())
            .collect()
    };
    assert_eq!(shown(&app), ["a"], "b waits in the folded snoozed section");
    app.input(ctrl('z'));
    assert!(app.port.took("snoozed b false"));
    assert_eq!(shown(&app), ["a", "b"]);
    app.select("a");
    assert!(app.actions().contains(&Action::NewInProject));
    app.run(Action::NewInProject);
    assert!(app.port.took("create new0 in /work/app"));
    let k = app
        .listed()
        .iter()
        .position(|r| matches!(r, crate::items::Listed::Project { .. }))
        .expect("the project's row");
    app.focus = Focus::List;
    app.list_sel = k;
    app.input(key(KeyCode::Enter));
    assert!(app.port.took("project /work/app closed true pinned false"));
}

/// Ctrl+E asks the editor for the conversation's folders: what it brings joins the draft, and
/// a read that brings nothing says why under the composer until the next send.
#[test]
fn the_editors_selection_joins_on_ctrl_e_or_says_why_not() {
    use alpaa_engine::clip::Clip;
    use alpaa_engine::editor::Miss;
    let mut app = app();
    let id = app.current.clone().unwrap();
    app.input(ctrl('e'));
    assert_eq!(app.port.count(&format!("editor {id}")), 1);
    assert_eq!(app.joining(), 1);
    app.handle(Msg::Editor {
        id: id.clone(),
        picked: Ok(vec![Clip::Excerpt {
            name: "src/main.rs:3-9".into(),
            text: "fn main() {}".into(),
        }]),
    });
    assert_eq!(app.port.count(&format!("join {id}")), 1);
    assert_eq!(app.joining(), 1);
    app.input(ctrl('e'));
    app.handle(Msg::Editor {
        id: id.clone(),
        picked: Err(Miss::NothingOpen {
            editor: "Zed".into(),
        }),
    });
    assert_eq!(
        app.editor_line().as_deref(),
        Some(
            Miss::NothingOpen {
                editor: "Zed".into()
            }
            .said()
            .as_str()
        )
    );
    app.input(Event::Paste("hello".into()));
    app.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    // The piece kept: the message waiting for it goes, with it.
    app.handle(Msg::Joined {
        id: id.clone(),
        files: vec![Attachment {
            id: "x".into(),
            name: "src/main.rs:3-9".into(),
        }],
        failed: 0,
    });
    assert!(app.port.took(&format!("send {id} hello +src/main.rs:3-9")));
    assert_eq!(app.editor_line(), None);
    // Sent while the editor is read, which then brings nothing: the message waits in the
    // field, and the line says why.
    app.input(ctrl('e'));
    assert_eq!(
        app.editor_line().as_deref(),
        Some(crate::texts::editor_reading())
    );
    app.input(Event::Paste("again".into()));
    app.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    app.handle(Msg::Editor {
        id: id.clone(),
        picked: Err(Miss::NoEditor),
    });
    assert_eq!(app.port.count(&format!("send {id} again")), 0);
    assert_eq!(app.composer().map(|c| c.text.as_str()), Some("again"));
    assert_eq!(app.editor_line(), Some(Miss::NoEditor.said()));
}

/// A drop pastes the file's path: it joins the draft, and goes with the message; Backspace in
/// an empty field takes the last one back out.
#[test]
fn a_pasted_path_joins_the_draft_and_goes_with_the_message() {
    let dir = tempfile::tempdir().unwrap();
    let shot = dir.path().join("shot one.png");
    std::fs::write(&shot, b"\x89PNG\r\n\x1a\n").unwrap();
    let mut app = app();
    let id = app.current.clone().unwrap();
    app.input(Event::Paste(format!("\"{}\"", shot.display())));
    assert_eq!(app.port.count(&format!("join {id}")), 1);
    assert_eq!(app.joining(), 1);
    let file = |name: &str| Attachment {
        id: name.into(),
        name: name.into(),
    };
    // Sent while the file is still being kept: it waits for it, then goes with it.
    app.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert_eq!(app.port.count(&format!("send {id}")), 0);
    assert!(app.sends_after_files());
    app.handle(Msg::Joined {
        id: id.clone(),
        files: vec![file("shot one.png")],
        failed: 0,
    });
    assert_eq!(app.joining(), 0);
    assert!(app.port.took(&format!("send {id}  +shot one.png")));
    assert!(app.files().is_empty() && !app.sends_after_files());
    // Backspace in an empty field takes the last file out, once per press; Ctrl+Z brings it
    // back at its place.
    app.handle(Msg::Joined {
        id: id.clone(),
        files: vec![file("a.png"), file("notes.md")],
        failed: 0,
    });
    let mut held = KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE);
    app.key(held);
    held.kind = crossterm::event::KeyEventKind::Repeat;
    app.key(held);
    assert_eq!(app.files().len(), 1);
    app.key(KeyEvent::new(KeyCode::Char('z'), KeyModifiers::CONTROL));
    let names: Vec<&str> = app.files().iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, ["a.png", "notes.md"]);
    // Words with a path in them stay words.
    app.input(Event::Paste("see C:\\x.pdf".into()));
    assert_eq!(
        app.composer().map(|c| c.text.as_str()),
        Some("see C:\\x.pdf")
    );
}

#[test]
fn alt_e_writes_the_draft_in_an_editor_and_takes_back_what_it_left() {
    use crate::own_editor::{Ask, Back, Miss};
    let mut app = app();
    type_text(&mut app, "a long draft written here");
    app.key(KeyEvent::new(KeyCode::Char('e'), KeyModifiers::ALT));
    assert_eq!(app.outside, Some(Ask::Edit("a".into())));
    assert_eq!(app.draft_of("a"), "a long draft written here");
    // The screen's loop ran it: its text is the draft from now on, the former in the history.
    app.outside = None;
    let back = Back::Text {
        text: "written at ease".into(),
        failed: false,
    };
    app.wrote_outside("a".into(), Ok(back));
    assert_eq!(
        app.composer().map(|c| c.text.as_str()),
        Some("written at ease")
    );
    assert!(app.port.took("keep cleared \"a long draft written here\""));
    // Back at once, the file open there: the next Alt+E takes its text.
    let at = std::path::PathBuf::from("a-1.md");
    app.wrote_outside("a".into(), Ok(Back::Open(at.clone())));
    app.key(KeyEvent::new(KeyCode::Char('e'), KeyModifiers::ALT));
    assert_eq!(app.outside, Some(Ask::Take("a".into(), at)));
    // Closed on a failure: the draft as it was, and why under the field.
    app.wrote_outside("a".into(), Err(Miss::Failed));
    assert_eq!(
        app.composer().map(|c| c.text.as_str()),
        Some("written at ease")
    );
    assert_eq!(app.said_line.as_deref(), Some(Miss::Failed.said().as_str()));
}
