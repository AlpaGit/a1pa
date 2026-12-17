//! Right-hand panel showing pending external requests for the active project (`alpaa_engine::requests`):
//! displays the project's linked orchestrator, auto-relay toggle, optional local endpoint/token
//! settings, pending requests (`todo`) and in-progress requests (`doing`), per-request model
//! selection (Alpa only, local to a1pa), technical rephrase via a fast side model, and 1-click
//! preparation into the composer or direct send to the orchestrator.

mod items;
mod view;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use alpaa_core::Pick;
use alpaa_engine::connect::Offering;
use alpaa_engine::projects::ProjectState;
use alpaa_engine::requests::{ProjectRequests, RephraseUpdate, RequestItem, format_prompt};
use alpaa_ui::{Menu, MenuDismissed, MenuEntry, MenuItem, TextArea, TextAreaEvent, TextSize};
use gpui::{AppContext, Context, Entity, EventEmitter, FocusHandle, Subscription, Window};

use crate::model::{Change, Model};
use crate::strings as s;

/// Shortcut that toggles the requests panel (`ToggleRequests`).
pub const TOGGLE_KEYS: &str = "secondary-shift-q";

pub enum RequestsEvent {
    Close,
    /// Opens an existing conversation (the project's orchestrator).
    Open(String),
    /// Prepares a request in the composer of the project's orchestrator (or a new conversation
    /// in `project` if none is linked), allowing Alpa to paste images, edit context, and send.
    Prepare {
        project: PathBuf,
        id: i64,
        pick: Option<Pick>,
        text: String,
    },
    /// Sends a request directly to the orchestrator (or a new conversation in `project`) and
    /// marks it as started on the tracker.
    Send {
        project: PathBuf,
        id: i64,
        pick: Option<Pick>,
        text: String,
    },
    /// Calm bottom-right notice text.
    Notice(String),
}

struct OpenMenu {
    menu: Entity<Menu>,
    _dismissed: Subscription,
}

pub struct RequestsPanel {
    model: Entity<Model>,
    open: bool,
    /// Explicitly chosen project root; when None, follows the active conversation's project.
    shown: Option<PathBuf>,
    /// Unfolded request ID.
    unfolded: Option<i64>,
    /// Whether the collapsible "In progress" section is expanded.
    show_doing: bool,
    /// Whether the inline source URL/token form is open.
    configuring: bool,
    url_field: Entity<TextArea>,
    token_field: Entity<TextArea>,
    /// Editable draft field for the currently unfolded request (also receives streamed rephrase).
    draft_field: Entity<TextArea>,
    /// Request ID whose text is currently loaded in `draft_field`.
    draft_for: Option<(PathBuf, i64)>,
    /// Model pick chosen locally by Alpa for each request ID.
    picks: HashMap<i64, (Pick, String)>,
    /// Active technical rephrase sequence `(project, seq)` while running.
    rephrasing: Option<(PathBuf, u64)>,
    rephrase_err: Option<String>,
    /// Open dropdown menu (model picker or project switcher).
    model_menu: Option<OpenMenu>,
    project_menu: Option<OpenMenu>,
    focus: FocusHandle,
    _subs: Vec<Subscription>,
}

impl EventEmitter<RequestsEvent> for RequestsPanel {}

impl RequestsPanel {
    pub fn new(model: Entity<Model>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let url_field = cx.new(|cx| {
            TextArea::new(window, cx)
                .placeholder_fn(s::requests_url_hint)
                .min_lines(1)
                .max_lines(2)
                .submit_on_enter(true)
                .text_size(TextSize::Xs)
        });
        let token_field = cx.new(|cx| {
            TextArea::new(window, cx)
                .placeholder_fn(s::requests_token_hint)
                .min_lines(1)
                .max_lines(1)
                .submit_on_enter(true)
                .text_size(TextSize::Xs)
        });
        let draft_field = cx.new(|cx| {
            TextArea::new(window, cx)
                .min_lines(3)
                .max_lines(10)
                .submit_on_enter(false)
                .text_size(TextSize::Xs)
        });
        let subs = vec![
            cx.subscribe_in(&url_field, window, |this: &mut Self, _, ev, _, cx| {
                if matches!(ev, TextAreaEvent::Submit) {
                    this.save_config(cx);
                }
            }),
            cx.subscribe_in(&token_field, window, |this: &mut Self, _, ev, _, cx| {
                if matches!(ev, TextAreaEvent::Submit) {
                    this.save_config(cx);
                }
            }),
            cx.subscribe(&model, |this: &mut Self, _, ch: &Change, cx| match ch {
                Change::Requests | Change::List | Change::Connectors => cx.notify(),
                Change::RequestRephrase {
                    project,
                    seq,
                    update,
                } => this.apply_rephrase(project, *seq, update, cx),
                _ => {}
            }),
        ];
        RequestsPanel {
            model,
            open: false,
            shown: None,
            unfolded: None,
            show_doing: false,
            configuring: false,
            url_field,
            token_field,
            draft_field,
            draft_for: None,
            picks: HashMap::new(),
            rephrasing: None,
            rephrase_err: None,
            model_menu: None,
            project_menu: None,
            focus: cx.focus_handle().tab_stop(true),
            _subs: subs,
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn set_open(&mut self, open: bool, cx: &mut Context<Self>) {
        self.open = open;
        if !open {
            self.model_menu = None;
            self.project_menu = None;
        }
        cx.notify();
    }

    pub fn focus(&self, window: &mut Window) {
        window.focus(&self.focus);
    }

    /// Opens the panel focused on `project` and triggers a refresh of its board.
    pub fn show_project(&mut self, project: PathBuf, cx: &mut Context<Self>) {
        self.shown = Some(project.clone());
        self.unfolded = None;
        self.draft_for = None;
        self.configuring = false;
        self.model_menu = None;
        self.project_menu = None;
        self.open = true;
        self.load_config_fields(&project, cx);
        self.model.read(cx).engine.refresh_requests(Some(project));
        cx.notify();
    }

    /// Active project root shown in the panel: explicit choice, else current conversation's
    /// project, else first project with requests.
    pub(super) fn project(&self, cx: &gpui::App) -> Option<PathBuf> {
        let m = self.model.read(cx);
        if let Some(p) = &self.shown {
            // Cloned: short path returned for callers.
            return Some(p.clone());
        }
        if let Some(folder) = m.folder() {
            return Some(m.projects.of(&folder).to_path_buf());
        }
        m.requests.keys().next().cloned()
    }

    pub(super) fn board<'a>(
        &self,
        project: &Path,
        cx: &'a gpui::App,
    ) -> Option<&'a ProjectRequests> {
        self.model.read(cx).requests.get(project)
    }

    pub(super) fn load_config_fields(&mut self, project: &Path, cx: &mut Context<Self>) {
        let state = self.model.read(cx).projects.state(project);
        let url = state.requests_url.unwrap_or_default();
        let token = state.requests_token.unwrap_or_default();
        self.url_field.update(cx, |f, cx| f.set_text(&url, cx));
        self.token_field.update(cx, |f, cx| f.set_text(&token, cx));
    }

    pub(super) fn toggle_config(&mut self, cx: &mut Context<Self>) {
        self.configuring = !self.configuring;
        if self.configuring
            && let Some(project) = self.project(cx)
        {
            self.load_config_fields(&project, cx);
        }
        cx.notify();
    }

    pub(super) fn save_config(&mut self, cx: &mut Context<Self>) {
        let Some(project) = self.project(cx) else {
            return;
        };
        let url = self.url_field.read(cx).full_text().trim().to_string();
        let token = self.token_field.read(cx).full_text().trim().to_string();
        let was = self.model.read(cx).projects.state(&project);
        let next = ProjectState {
            requests_url: (!url.is_empty()).then_some(url),
            requests_token: (!token.is_empty()).then_some(token),
            ..was
        };
        let engine = Arc::clone(&self.model.read(cx).engine);
        engine.set_project(&project, next);
        engine.refresh_requests(Some(project));
        self.configuring = false;
        cx.emit(RequestsEvent::Notice(s::requests_saved().to_string()));
        cx.notify();
    }

    pub(super) fn toggle_auto_relay(&mut self, cx: &mut Context<Self>) {
        let Some(project) = self.project(cx) else {
            return;
        };
        let was = self.model.read(cx).projects.state(&project);
        let next = ProjectState {
            requests_auto_relay_off: !was.requests_auto_relay_off,
            ..was
        };
        let engine = Arc::clone(&self.model.read(cx).engine);
        engine.set_project(&project, next);
        cx.notify();
    }

    pub(super) fn link_current_as_orchestrator(&mut self, cx: &mut Context<Self>) {
        let Some(project) = self.project(cx) else {
            return;
        };
        let (current, project_name) = {
            let m = self.model.read(cx);
            (m.current.clone(), m.projects.name(&project))
        };
        let Some(conv_id) = current else {
            return;
        };
        let was = self.model.read(cx).projects.state(&project);
        let next = ProjectState {
            orchestrator: Some(conv_id),
            ..was
        };
        let engine = Arc::clone(&self.model.read(cx).engine);
        engine.set_project(&project, next);
        cx.emit(RequestsEvent::Notice(
            s::requests_orchestrator_set().replace("{project}", &project_name),
        ));
        cx.notify();
    }

    pub(super) fn select_item(
        &mut self,
        project: &Path,
        item: &RequestItem,
        cx: &mut Context<Self>,
    ) {
        if self.unfolded == Some(item.id) {
            self.unfolded = None;
            self.model_menu = None;
            cx.notify();
            return;
        }
        self.unfolded = Some(item.id);
        self.model_menu = None;
        self.rephrase_err = None;
        let project_name = self.model.read(cx).projects.name(project);
        let hint = self.picks.get(&item.id).map(|(_, label)| label.as_str());
        let text = format_prompt(&project_name, item, hint);
        self.draft_field.update(cx, |f, cx| f.set_text(&text, cx));
        // Owned: tracks which request the draft field belongs to.
        self.draft_for = Some((project.to_path_buf(), item.id));
        cx.notify();
    }

    pub(super) fn current_draft(
        &self,
        project: &Path,
        item: &RequestItem,
        cx: &gpui::App,
    ) -> String {
        if self
            .draft_for
            .as_ref()
            .is_some_and(|(p, id)| p == project && *id == item.id)
        {
            let text = self.draft_field.read(cx).full_text().trim().to_string();
            if !text.is_empty() {
                return text;
            }
        }
        let project_name = self.model.read(cx).projects.name(project);
        let hint = self.picks.get(&item.id).map(|(_, label)| label.as_str());
        format_prompt(&project_name, item, hint)
    }

    pub(super) fn start_rephrase(
        &mut self,
        project: PathBuf,
        item: &RequestItem,
        cx: &mut Context<Self>,
    ) {
        let draft = self.current_draft(&project, item, cx);
        let pick = self.picks.get(&item.id).map(|(p, _)| p.clone());
        self.rephrase_err = None;
        let seq =
            self.model
                .read(cx)
                .engine
                .rephrase_request(project.clone(), item.id, draft, pick);
        self.rephrasing = Some((project, seq));
        cx.notify();
    }

    pub(super) fn stop_rephrase(&mut self, cx: &mut Context<Self>) {
        if let Some((project, _)) = self.rephrasing.take() {
            self.model.read(cx).engine.stop_rephrase_request(project);
            cx.notify();
        }
    }

    fn apply_rephrase(
        &mut self,
        project: &Path,
        seq: u64,
        update: &RephraseUpdate,
        cx: &mut Context<Self>,
    ) {
        if !self
            .rephrasing
            .as_ref()
            .is_some_and(|(p, s)| p == project && *s == seq)
        {
            return;
        }
        match update {
            RephraseUpdate::Working => {}
            RephraseUpdate::Text(text) => {
                self.draft_field.update(cx, |f, cx| f.set_text(text, cx));
            }
            RephraseUpdate::Done(text) => {
                self.draft_field.update(cx, |f, cx| f.set_text(text, cx));
                self.rephrasing = None;
                self.rephrase_err = None;
            }
            RephraseUpdate::Failed(msg) => {
                self.rephrasing = None;
                // Owned: displayed under the draft field.
                self.rephrase_err = Some(msg.clone());
            }
            RephraseUpdate::Stopped => {
                self.rephrasing = None;
            }
        }
        cx.notify();
    }

    /// Opens the model dropdown for request `id`, listing models from connected providers.
    pub(super) fn toggle_model_menu(
        &mut self,
        project: PathBuf,
        item: RequestItem,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.model_menu.take().is_some() {
            cx.notify();
            return;
        }
        let weak = cx.entity().downgrade();
        let req_id = item.id;
        // Allocated: menu entries for the available models.
        let mut entries: Vec<MenuEntry> = Vec::new();
        {
            let (p0, i0, w0) = (project.clone(), item.clone(), weak.clone());
            entries.push(
                MenuItem::new(s::requests_model_default())
                    .on_select(move |_, cx| {
                        w0.update(cx, |this, cx| {
                            this.picks.remove(&req_id);
                            this.refresh_draft_hint(&p0, &i0, cx);
                            this.model_menu = None;
                            cx.notify();
                        })
                        .ok();
                    })
                    .into(),
            );
        }
        let choices: Vec<(Pick, String)> = {
            let m = self.model.read(cx);
            let mut out = Vec::new();
            for c in &m.connectors {
                if !c.link.reachable() {
                    continue;
                }
                let offer = Offering::of(c);
                for model_id in offer.models().into_iter().take(6) {
                    let label = format!("{} ({})", offer.label(model_id, s::demo()), c.config.name);
                    out.push((
                        Pick {
                            // Owned: Pick stores connector and model IDs.
                            connector: c.config.id.clone(),
                            model: model_id.to_string(),
                            effort: None,
                            speed: None,
                        },
                        label,
                    ));
                    if out.len() >= 18 {
                        break;
                    }
                }
                if out.len() >= 18 {
                    break;
                }
            }
            out
        };
        for (pick, label) in choices {
            let (p_clone, i_clone, w_clone) = (project.clone(), item.clone(), weak.clone());
            let label_for_cb = label.clone();
            entries.push(
                MenuItem::new(label)
                    .on_select(move |_, cx| {
                        w_clone
                            .update(cx, |this, cx| {
                                this.picks
                                    .insert(req_id, (pick.clone(), label_for_cb.clone()));
                                this.refresh_draft_hint(&p_clone, &i_clone, cx);
                                this.model_menu = None;
                                cx.notify();
                            })
                            .ok();
                    })
                    .into(),
            );
        }
        let menu = cx.new(|cx| Menu::new(entries, window, cx));
        let sub = cx.subscribe(&menu, |this: &mut Self, _, _: &MenuDismissed, cx| {
            this.model_menu = None;
            cx.notify();
        });
        self.model_menu = Some(OpenMenu {
            menu,
            _dismissed: sub,
        });
        cx.notify();
    }

    fn refresh_draft_hint(&mut self, project: &Path, item: &RequestItem, cx: &mut Context<Self>) {
        if self.rephrasing.is_some() {
            return;
        }
        let project_name = self.model.read(cx).projects.name(project);
        let hint = self.picks.get(&item.id).map(|(_, label)| label.as_str());
        let text = format_prompt(&project_name, item, hint);
        self.draft_field.update(cx, |f, cx| f.set_text(&text, cx));
        self.draft_for = Some((project.to_path_buf(), item.id));
    }

    pub(super) fn toggle_project_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.project_menu.take().is_some() {
            cx.notify();
            return;
        }
        let projects: Vec<(PathBuf, String, usize)> = {
            let m = self.model.read(cx);
            let mut roots: std::collections::BTreeSet<PathBuf> = std::collections::BTreeSet::new();
            for k in m.projects.keys.values() {
                roots.insert(k.clone());
            }
            for k in m.projects.states.keys() {
                roots.insert(k.clone());
            }
            for k in m.requests.keys() {
                roots.insert(k.clone());
            }
            roots
                .into_iter()
                .map(|root| {
                    let name = m.projects.name(&root);
                    let count = m
                        .requests
                        .get(&root)
                        .map_or(0, ProjectRequests::pending_count);
                    (root, name, count)
                })
                .collect()
        };
        if projects.is_empty() {
            return;
        }
        let weak = cx.entity().downgrade();
        let entries: Vec<MenuEntry> = projects
            .into_iter()
            .map(|(root, name, count)| {
                let label = if count > 0 {
                    format!("{name} ({count})")
                } else {
                    name
                };
                let w = weak.clone();
                MenuItem::new(label)
                    .on_select(move |_, cx| {
                        w.update(cx, |this, cx| {
                            this.show_project(root.clone(), cx);
                        })
                        .ok();
                    })
                    .into()
            })
            .collect();
        let menu = cx.new(|cx| Menu::new(entries, window, cx));
        let sub = cx.subscribe(&menu, |this: &mut Self, _, _: &MenuDismissed, cx| {
            this.project_menu = None;
            cx.notify();
        });
        self.project_menu = Some(OpenMenu {
            menu,
            _dismissed: sub,
        });
        cx.notify();
    }
}
