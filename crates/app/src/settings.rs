//! Settings, grouped by subject in sections with an index beside them (`page`, `index`): the
//! providers, one row each (`connectors`, docs/CONNECTORS.md §1.6), the models hidden from the
//! picker (`models`), appearance and language (`prefs`), the signature color (`signature`), the
//! user's instructions, the automatic switch, the coding agents' default mode (`mode`), memory,
//! the phones, conversations to import from other apps (`import`). Everything works without
//! touching them (AGENTS.md §3).

mod agents;
mod connectors;
mod dictation;
mod env_rows;
mod import;
mod index;
mod instance;
mod keys;
mod mode;
mod models;
mod opened;
mod outside;
mod own_theme;
mod page;
mod phone;
mod prefs;
mod presets;
mod registry;
mod resume;
mod review;
mod schedules;
mod server_form;
mod server_models;
mod servers;
mod shell;
pub(crate) mod signature;
mod skills;
mod smart;
mod switch;

pub use prefs::set_text_scale;
pub use signature::{follow_signature, set_signature};

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use alpaa_engine::config::ConnectorKind;
use alpaa_engine::providers::{KeyCheck, ProviderId};
use alpaa_engine::setting_list::{Section, Setting};
use alpaa_ui::{ActiveTheme, StyledExt, TextArea, TextAreaEvent, TextSize, space};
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
    /// A connector to remove: the window removes it and offers to undo it.
    Remove(String),
    /// The last import undone: the window puts what it made in the trash, and offers to undo it.
    UndoImport,
    /// A phone to remove (by its key): the window removes it and offers to undo it.
    RemovePhone(String),
    /// A preset to remove (`presets`): the window removes it and offers to undo it.
    RemovePreset(String),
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
    /// The section in view, as the last frame found it.
    active_section: Option<Section>,
    rules: Entity<TextArea>,
    rules_save: Option<Task<()>>,
    /// The presets' fields (`presets`).
    presets: presets::PresetRows,
    /// The scheduled tasks' rows (`schedules`).
    tasks: schedules::TaskRows,
    /// Dictation's section: its words' field, its models shown (`dictation`).
    dictation: dictation::DictationFields,
    /// The field for a signature color of one's own (`signature`).
    own: Entity<TextArea>,
    /// The two colors of a theme of one's own (`own_theme`).
    own_theme: own_theme::ThemeFields,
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
    /// The account whose menu of thresholds is open in the automatic switch's list.
    line_menu: Option<(String, alpaa_ui::PointerMenu)>,
    /// A setting the palette asked for, and how many frames more its section is brought to
    /// the top: the sections above settle over the first frames (fields, gauges measured).
    revealing_setting: Option<(Setting, u8)>,
    /// A section the index asked for, and how many frames more it is brought to the top.
    revealing_section: Option<(Section, u8)>,
    /// How many frames more the row just opened is brought into view (`open_bounds`): low on
    /// the page, or at the smallest size, it opens below the fold.
    pub(super) revealing_row: u8,
    /// Where the open row was drawn on the last frame, written as it is drawn.
    // Rc: shared between the page and the row's measuring element, on the UI thread.
    pub(super) open_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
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
                    Change::Connectors | Change::Import | Change::Phones | Change::GitBash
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
            active_section: None,
            rules,
            rules_save: None,
            presets: Default::default(),
            tasks: Default::default(),
            dictation,
            own,
            own_theme,
            server_fields,
            server_panel: servers::ServerPanel::Closed,
            agents,
            registry: Default::default(),
            instance,
            relay,
            scroll: ScrollHandle::new(),
            revealing: false,
            copied_install: None,
            copied_seen: None,
            _copied_reset: None,
            outside,
            copied_outside: None,
            skills: Default::default(),
            skills_read: None,
            skill_menu: None,
            line_menu: None,
            revealing_setting: None,
            revealing_section: None,
            revealing_row: 0,
            open_bounds: Rc::default(),
            _subs: subs,
        };
        this.sync_presets(window, cx);
        this.sync_tasks(window, cx);
        this
    }

    /// Brings a setting's section into view, at the top (the palette's "Settings: ...").
    /// The instructions take the keys at once: they are opened to be written.
    pub fn reveal(&mut self, setting: Setting, window: &mut Window, cx: &mut Context<Self>) {
        self.revealing_setting = Some((setting, REVEAL_FRAMES));
        if setting == Setting::Rules {
            self.rules.read(cx).focus(window);
        }
        cx.notify();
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
        }
        self.model.update(cx, |m, cx| m.show_providers(shown, cx));
    }

    /// Brings the imports into view (the palette's "Import conversations"): they come last.
    pub fn reveal_import(&mut self, cx: &mut Context<Self>) {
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

    fn section(title: &'static str, cx: &Context<Self>) -> gpui::Div {
        let theme = cx.theme().clone();
        div().flex().flex_col().gap(space::S3).child(
            div()
                .text_scale(TextSize::Sm)
                .text_color(theme.text_muted)
                .child(title),
        )
    }

    /// A setting alone in its section: the section's title says what it is.
    fn untitled() -> gpui::Div {
        div().flex().flex_col().gap(space::S3)
    }
}
