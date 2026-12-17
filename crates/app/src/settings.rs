//! Settings, one section at a time (`page`), their index in the conversation list's place or the
//! narrow page's first screen (`index`, `nav`), each setting a row of a card (`rows`): the
//! providers, one row each, and the automatic switch (`connectors`, `switch`, docs/CONNECTORS.md
//! §1.6), the background tasks' models and those hidden from the picker (`models`, `images`),
//! the appearance and the conversations (`prefs`, `signature`), dictation (`dictation`), the
//! agents (`mode`), memory, the phones, the imports, "About" (`about`). Everything works without
//! touching them (AGENTS.md §3).

mod about;
mod agent_apps;
mod agents;
mod browser;
mod browser_fields;
mod browser_import;
mod connectors;
mod dictation;
mod dictation_sheet;
mod disk;
mod env_rows;
mod images;
mod import;
mod index;
mod instance;
mod keys;
mod mcp;
mod mode;
mod models;
mod nav;
mod opened;
mod outside;
mod own_theme;
mod page;
mod phone;
mod prefs;
mod presets;
mod ready;
mod redirects;
mod registry;
mod resume;
mod review;
mod rows;
mod schedules;
mod server_form;
mod server_models;
mod servers;
mod shell;
mod shortcuts;
pub(crate) mod signature;
mod signed;
mod skills;
mod switch;

pub use nav::SettingsNav;
pub(crate) use page::wide;
pub use prefs::set_text_scale;
pub use signature::{follow_signature, set_signature};

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use alpaa_engine::config::ConnectorKind;
use alpaa_engine::providers::{KeyCheck, ProviderId};
use alpaa_engine::setting_list::{Section, Setting};
use alpaa_ui::{TextArea, TextAreaEvent};
use gpui::{
    AppContext, Bounds, Context, Entity, EventEmitter, FocusHandle, ParentElement, Pixels,
    ScrollHandle, Styled, Subscription, Task, Window, div,
};

use crate::model::{Change, Model};
use crate::strings as s;

/// Frames a section asked for by the palette is brought to the top (about 50 ms).
pub(super) const REVEAL_FRAMES: u8 = 3;

/// Frames a row just opened is brought into view: after a setting brought up first (the
/// welcome's rows), and once its fields are measured.
pub(super) const ROW_FRAMES: u8 = 8;

/// Words that wrap, in a row of their own: a paragraph laid out straight in a column measured
/// wrong in GPUI 0.2.2 (its text keeps the height of a narrower measure) and left an empty gap
/// under it; in a row, it is measured at its final width.
pub(crate) fn wrapping(text: impl gpui::IntoElement) -> gpui::Div {
    div()
        .w_full()
        .flex()
        .child(div().flex_1().min_w_0().child(text))
}

pub enum SettingsEvent {
    Close,
    /// Return to the conversation and reveal the shared browser for direct sign-in.
    Browser,
    /// A connector to remove: the window removes it and offers to undo it.
    Remove(String),
    /// The last import undone: the window puts what it made in the trash, and offers to undo it.
    UndoImport,
    /// A phone to remove (by its key): the window removes it and offers to undo it.
    RemovePhone(String),
    /// A preset to remove (`presets`): the window removes it and offers to undo it.
    RemovePreset(String),
    /// A permanent model redirect to remove by its `from` key: the window removes it and offers undo.
    RemoveRedirect(String),
    /// A ready-made agent back to a1pa's (`ready`): the window does it and offers to undo it.
    ReadyBack(alpaa_engine::ready::Agent),
    /// A scheduled task to remove (`schedules`): the window removes it and offers to undo it.
    RemoveSchedule(String),
    /// A conversation to open (a scheduled task's run).
    Open(String),
    /// A scheduled task was run now: the window says so, with its run's title.
    Started(String),
    /// A model to remove from a server: the window removes it and offers to undo it.
    RemoveModel {
        connector: String,
        model: String,
    },
    /// An action's keys changed in the Shortcuts section (empty: none; None: a1pa's own again),
    /// and what the palette calls it: the window writes them and offers to undo it.
    SetKeys {
        action: &'static str,
        label: gpui::SharedString,
        keys: Option<Vec<String>>,
    },
}

pub struct Settings {
    model: Entity<Model>,
    /// An API key being given in an opened row: its kind, and the field for it (`keys`).
    adding: Option<ConnectorKind>,
    key: Entity<TextArea>,
    /// The connector whose refused key is being replaced, rather than a connector added.
    replacing: Option<String>,
    /// The connectors whose program's diagnostic shows (`opened::seen_lines`): a click on its
    /// button, or the program not found.
    diagnosing: std::collections::HashSet<String>,
    /// The key being checked with its provider, until it answers.
    key_check: Option<Task<()>>,
    /// What the provider said of the key, when it did not simply take it.
    key_said: Option<KeyCheck>,
    /// The provider row opened in place for its details (`opened`).
    open_provider: Option<ProviderId>,
    /// The providers set up while the page was open: they keep their place until it is opened
    /// again, so nothing moves under the pointer (AGENTS.md §3.5).
    stayed: Vec<ProviderId>,
    /// The index of the sections (`index`).
    index: index::Index,
    /// The section shown, one at a time.
    section: Section,
    /// In a narrow window, the list of the sections shows rather than one of them.
    listing: bool,
    /// What holds the section's page for the keyboard, once opened from the narrow list.
    page_focus: FocusHandle,
    /// Held by the row the palette brought into view (`tagged`), never a tab stop itself: Tab
    /// from the page goes on from that row, not from the section's top.
    reveal_focus: FocusHandle,
    /// Whether the version before this one is kept beside it, read when the page is shown
    /// (`about`): None until then.
    previous_kept: Option<bool>,
    rules: Entity<TextArea>,
    rules_save: Option<Task<()>>,
    /// The presets' fields (`presets`).
    presets: presets::PresetRows,
    /// Inline form state while adding a permanent model redirect (`redirects`).
    redirect_draft: redirects::RedirectDraft,
    /// The ready-made agents' card: the one opened, its note (`ready`).
    ready: ready::ReadyRows,
    subagents: Entity<crate::subagent_limits::Editor>,
    /// The scheduled tasks' rows (`schedules`).
    tasks: schedules::TaskRows,
    /// Dictation's section: its words' field, its models shown (`dictation`).
    dictation: dictation::DictationFields,
    /// The field for a signature color of one's own (`signature`).
    own: Entity<TextArea>,
    /// The two colors of a theme of one's own (`own_theme`).
    own_theme: own_theme::ThemeFields,
    browser_fields: browser_fields::Fields,
    browser_import: browser_import::State,
    /// A server of the user's own being chosen, added or edited (`servers`).
    server_fields: servers::ServerFields,
    server_panel: servers::ServerPanel,
    /// A coding agent of the user's own being added (`agents`).
    agents: agents::AgentPanel,
    /// The ACP registry, read on a gesture under "Other agent" (`registry`).
    registry: registry::Registry,
    /// An account's or an agent's own settings being edited (`instance`).
    instance: instance::InstancePanel,
    /// The field for the relay's address (`phone`).
    relay: Entity<TextArea>,
    scroll: ScrollHandle,
    /// The dictation sheet's models, for the middle button's autoscroll.
    /// Allocated once with the view (an `Rc` the area and autoscroll share): one made at each
    /// drawing would be another each frame.
    dictation_scroll: ScrollHandle,
    /// The imports were asked for: they stay in view until the sources found are shown.
    revealing: bool,
    /// The install command just copied (`opened::install_line`), and what takes the check back
    /// after a moment, as on a message's copy button.
    copied_install: Option<&'static str>,
    /// The connector whose diagnostic was just copied (`opened::seen_lines`).
    copied_seen: Option<String>,
    _copied_reset: Option<Task<()>>,
    /// The commands that tie a CLI started outside a1pa to it (`outside`), made with the page,
    /// and the one just copied.
    outside: [(alpaa_engine::outside::Cli, gpui::SharedString); 2],
    copied_outside: Option<alpaa_engine::outside::Cli>,
    /// The skills and their states in the conversation shown, as last read (`skills`), the
    /// read under way, and the skill whose menu of modes is open.
    skills: alpaa_engine::skills::Skills,
    skills_read: Option<Task<()>>,
    skill_menu: Option<(String, alpaa_ui::PointerMenu)>,
    /// The user's MCP servers for the conversation shown, as last read (None: not read yet),
    /// and the read under way.
    mcp: Option<alpaa_engine::user_mcp::McpList>,
    mcp_read: Option<Task<()>>,
    /// The writes of the servers' switches, one after the other (`mcp`).
    mcp_write: Option<Task<()>>,
    /// A setting the palette asked for, and how many frames more it is brought to the top:
    /// the groups above settle over the first frames (fields, gauges measured).
    revealing_setting: Option<(Setting, u8)>,
    /// How many frames more the row just opened is brought into view (`open_bounds`): low on
    /// the page, or at the smallest size, it opens below the fold.
    pub(super) revealing_row: u8,
    /// The setting the palette brought into view: its row is measured (`Settings::tagged`).
    reveal_target: Option<Setting>,
    /// Where the open row was drawn on the last frame, written as it is drawn.
    // Rc: shared between the page and the row's measuring element, on the UI thread.
    pub(super) open_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// The Shortcuts section: its actions, and the one listening for keys.
    shortcuts: shortcuts::Shortcuts,
    /// The Conversations section's "Disk space" card (`disk`).
    disk: disk::Disk,
    _subs: Vec<Subscription>,
}

impl EventEmitter<SettingsEvent> for Settings {}

impl Settings {
    pub fn new(model: Entity<Model>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let key = cx.new(|cx| {
            TextArea::new(window, cx)
                .placeholder_fn(s::key_placeholder)
                // A real key runs past 100 characters: up to three lines show it whole.
                .max_lines(3)
                .submit_on_enter(true)
        });
        let rules = cx.new(|cx| {
            TextArea::new(window, cx)
                .placeholder_fn(s::instructions_placeholder)
                .min_lines(3)
                .max_lines(10)
                .submit_on_enter(false)
        });
        let current = model.read(cx).engine.config().rules;
        rules.update(cx, |r, cx| r.set_text(current, cx));
        let (own, mut subs) = signature::own_field(&model, window, cx);
        let (own_theme, theme_subs) = own_theme::ThemeFields::new(&model, window, cx);
        subs.extend(theme_subs);
        let (browser_fields, browser_subs) = browser_fields::Fields::new(&model, window, cx);
        subs.extend(browser_subs);
        let (server_fields, server_subs) = servers::ServerFields::new(window, cx);
        subs.extend(server_subs);
        let (agents, agents_subs) = agents::AgentPanel::new(window, cx);
        subs.extend(agents_subs);
        let (instance, instance_subs) = instance::InstancePanel::new(window, cx);
        subs.extend(instance_subs);
        let (relay, relay_subs) = phone::relay_field(&model, window, cx);
        subs.extend(relay_subs);
        let (dictation, dictation_subs) = dictation::DictationFields::new(&model, window, cx);
        subs.extend(dictation_subs);
        subs.extend([
            cx.subscribe(
                &key,
                |this: &mut Settings, _, ev: &TextAreaEvent, cx| match ev {
                    TextAreaEvent::Submit => this.save_key(cx),
                    TextAreaEvent::Cancel => this.cancel_key(cx),
                    // The key being fixed: what the provider said of the last one goes, and a
                    // check of the last one still under way is let go (the new one is checked
                    // when it is saved).
                    TextAreaEvent::Changed => {
                        let said = this.key_said.take().is_some();
                        let checking = this.key_check.take().is_some();
                        if said || checking {
                            cx.notify();
                        }
                    }
                    _ => {}
                },
            ),
            cx.subscribe(&rules, |this: &mut Settings, _, ev: &TextAreaEvent, cx| {
                if matches!(ev, TextAreaEvent::Changed) {
                    this.save_rules(cx);
                }
            }),
            cx.subscribe(&model, |this: &mut Settings, model, ch: &Change, cx| {
                // The sources found come a moment after the imports were asked for: the view
                // keeps them in sight.
                if *ch == Change::Import && this.revealing {
                    this.scroll.scroll_to_bottom();
                    this.revealing = !model.read(cx).import.scanned;
                }
                if matches!(
                    ch,
                    Change::Connectors
                        | Change::Import
                        | Change::Phones
                        | Change::GitBash
                        | Change::Update
                ) {
                    cx.notify();
                }
            }),
        ]);
        // The presets' rows follow the settings (`presets`): a change comes as the connectors'.
        subs.push(cx.subscribe_in(
            &model,
            window,
            |this: &mut Settings, _, ch: &Change, window, cx| {
                if *ch == Change::Connectors {
                    this.sync_presets(window, cx);
                    this.sync_ready(window, cx);
                }
                // The tasks' rows follow the engine's list, and their runs the conversations'.
                match ch {
                    Change::Schedules => this.sync_tasks(window, cx),
                    Change::List => cx.notify(),
                    _ => {}
                }
            },
        ));
        let index = index::Index::new(cx);
        let outside = outside::commands(&model.read(cx).engine.paths().data);
        // Shared: the embedded editor follows the same model as the settings page.
        let subagents =
            cx.new(|cx| crate::subagent_limits::Editor::new(model.clone(), None, window, cx));
        let mut this = Settings {
            model,
            adding: None,
            key,
            replacing: None,
            diagnosing: std::collections::HashSet::new(),
            key_check: None,
            key_said: None,
            open_provider: None,
            stayed: Vec::new(),
            index,
            section: Section::Connectors,
            listing: true,
            page_focus: cx.focus_handle(),
            reveal_focus: cx.focus_handle(),
            previous_kept: None,
            rules,
            rules_save: None,
            presets: Default::default(),
            redirect_draft: Default::default(),
            ready: Default::default(),
            subagents,
            tasks: Default::default(),
            dictation,
            own,
            own_theme,
            browser_fields,
            browser_import: browser_import::State::new(),
            server_fields,
            server_panel: servers::ServerPanel::Closed,
            agents,
            registry: Default::default(),
            instance,
            relay,
            scroll: ScrollHandle::new(),
            dictation_scroll: ScrollHandle::new(),
            revealing: false,
            copied_install: None,
            copied_seen: None,
            _copied_reset: None,
            outside,
            copied_outside: None,
            skills: Default::default(),
            skills_read: None,
            skill_menu: None,
            mcp: None,
            mcp_read: None,
            mcp_write: None,
            revealing_setting: None,
            revealing_row: 0,
            reveal_target: None,
            open_bounds: Rc::default(),
            shortcuts: Default::default(),
            disk: Default::default(),
            _subs: subs,
        };
        this.sync_presets(window, cx);
        this.sync_tasks(window, cx);
        // Read with the page, off the window's thread: "About" says it from its first frame
        // (read again each time the page shows).
        this.read_previous(cx);
        this
    }

    /// Opens a setting's section and brings the setting to the top (the palette's "Settings:
    /// ..."). The instructions take the keys at once: they are opened to be written; anything
    /// else gives them to the page, where Tab and the arrows go on from (what had them, the
    /// palette or the dictation's sheet, is gone).
    pub fn reveal(&mut self, setting: Setting, window: &mut Window, cx: &mut Context<Self>) {
        self.show_section(alpaa_engine::setting_list::section_of(setting), cx);
        self.revealing_setting = Some((setting, REVEAL_FRAMES));
        self.reveal_target = Some(setting);
        self.open_bounds.set(None);
        match setting {
            Setting::Rules => self.rules.read(cx).focus(window),
            _ => window.focus(&self.page_focus),
        }
        cx.notify();
    }

    /// What holds the keys while a sheet is open over the page (the dictation's models): the
    /// palette closed above it gives them back there.
    pub fn sheet_focus(&self) -> Option<FocusHandle> {
        // A handle is a shared count: the window focuses its own.
        self.dictation
            .sheet
            .then(|| self.dictation.sheet_focus.clone())
    }

    /// What holds the index of the sections for the keyboard: a zone of F6.
    pub fn index_focus(&self) -> FocusHandle {
        // A handle is a shared count: the window's zones keep their own.
        self.index.focus.clone()
    }

    /// The page is shown, or no longer is: shown, the providers set up while it was away take
    /// their place first, and the machine is looked at for the rows not set up.
    pub fn shown(&mut self, shown: bool, cx: &mut Context<Self>) {
        if shown {
            self.stayed.clear();
            self.read_skills(cx);
            self.read_mcp(cx);
            self.read_previous(cx);
            if self.section == Section::Conversations {
                self.measure_disk(cx);
            }
        } else {
            // The dictation's sheet does not outlive the page, nor where the keys were before
            // it; nor does listening for an action's keys.
            self.dictation.sheet = false;
            self.dictation.back = None;
            self.shortcuts = Default::default();
            self.redirect_draft.reset();
        }

        self.model.update(cx, |m, cx| m.show_providers(shown, cx));
    }

    /// Closes an open inline form in Settings before Escape leaves the Settings page.
    pub fn escape(&mut self, cx: &mut Context<Self>) -> bool {
        if self.redirect_draft.open {
            self.redirect_draft.reset();
            cx.notify();
            return true;
        }
        false
    }

    /// Opens the imports (the palette's "Import conversations"): the sources found, once the
    /// machine is read, are kept in view.
    pub fn reveal_import(&mut self, cx: &mut Context<Self>) {
        self.show_section(Section::Import, cx);
        self.scroll.scroll_to_bottom();
        self.revealing = !self.model.read(cx).import.scanned;
        cx.notify();
    }

    fn save_rules(&mut self, cx: &mut Context<Self>) {
        let text = self.rules.read(cx).text().to_string();
        let engine = self.model.read(cx).engine.clone();
        self.rules_save = Some(cx.spawn(async move |_, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(600))
                .await;
            engine.set_config(|c| c.rules = text);
        }));
    }
}
