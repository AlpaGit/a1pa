//! A connector's own settings, edited under its card (docs/CONNECTORS.md §1.5): for an account,
//! its CLI's program, folder and arguments; for an agent, its command line; for both, the
//! environment (`env_rows`) and the models added or named by hand (`alpaa_engine::own_models`).

use alpaa_engine::config::{ConnectorConfig, ConnectorKind};
use alpaa_ui::{ActiveTheme, Button, StyledExt, TextArea, TextAreaEvent, TextSize, radius, space};
use gpui::{
    AppContext, Context, Div, Entity, ParentElement, Styled, Subscription, Window, div,
    prelude::FluentBuilder,
};

use super::Settings;
use super::env_rows::EnvRows;
use crate::strings as s;

/// The editor: which connector, its fields, and what is wrong with them.
pub(super) struct InstancePanel {
    /// The connector being edited, its kind and its name for the title; None: closed.
    editing: Option<(String, ConnectorKind, String)>,
    /// An account's program, or an agent's whole command line.
    program: Entity<TextArea>,
    /// An account's folder.
    folder: Entity<TextArea>,
    /// An account's arguments added to each call.
    args: Entity<TextArea>,
    models: Entity<TextArea>,
    pub(super) env: EnvRows,
    error: Option<&'static str>,
    /// The agent's "command" is a server's address (OpenCode's server).
    address: bool,
}

impl InstancePanel {
    pub(super) fn new(
        window: &mut Window,
        cx: &mut Context<Settings>,
    ) -> (InstancePanel, Vec<Subscription>) {
        let line = |window: &mut Window, cx: &mut Context<Settings>| {
            cx.new(|cx| TextArea::new(window, cx).max_lines(1).submit_on_enter(true))
        };
        let (program, folder, args) = (line(window, cx), line(window, cx), line(window, cx));
        let models = cx.new(|cx| TextArea::new(window, cx).max_lines(6));
        let keys = |this: &mut Settings,
                    _: Entity<TextArea>,
                    ev: &TextAreaEvent,
                    cx: &mut Context<Settings>| match ev {
            TextAreaEvent::Submit => this.save_instance(cx),
            TextAreaEvent::Cancel => this.close_instance(cx),
            // What was said wrong is being fixed: its message goes.
            TextAreaEvent::Changed if this.instance.error.take().is_some() => cx.notify(),
            _ => {}
        };
        let subs = vec![
            cx.subscribe(&program, keys),
            cx.subscribe(&folder, keys),
            cx.subscribe(&args, keys),
            cx.subscribe(&models, |this: &mut Settings, _, ev: &TextAreaEvent, cx| {
                if matches!(ev, TextAreaEvent::Cancel) {
                    this.close_instance(cx);
                }
            }),
        ];
        let panel = InstancePanel {
            editing: None,
            program,
            folder,
            args,
            models,
            env: EnvRows::default(),
            error: None,
            address: false,
        };
        (panel, subs)
    }

    /// Lets go of what was said wrong; whether something was said.
    pub(super) fn clear_error(&mut self) -> bool {
        self.error.take().is_some()
    }
}

impl Settings {
    /// Whether connector `id`'s own settings are open under its card.
    pub(super) fn instance_edits(&self, id: &str) -> bool {
        self.instance
            .editing
            .as_ref()
            .is_some_and(|(e, _, _)| e == id)
    }

    /// Opens `c`'s own settings as they are; again, closes them. The first field takes the keys.
    pub(super) fn edit_instance(
        &mut self,
        c: &ConnectorConfig,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.instance_edits(&c.id) {
            self.close_instance(cx);
            return;
        }
        // Empty, no allocation: what an account without variables shows.
        let empty = std::collections::BTreeMap::new();
        let (program, env, sensitive) = match (&c.agent, &c.cli) {
            (Some(a), _) if c.kind == ConnectorKind::Agent => (
                alpaa_engine::agents::line(&a.command, &a.args),
                &a.env,
                a.sensitive.as_slice(),
            ),
            (_, Some(l)) => (
                // Copied: the field owns its text.
                l.program.clone().unwrap_or_default(),
                &l.env,
                l.sensitive.as_slice(),
            ),
            _ => (String::new(), &empty, &[][..]),
        };
        // Owned: the field keeps its text (a line, once per opening).
        let args = c
            .cli
            .as_ref()
            .map(|l| alpaa_engine::agents::args_line(&l.args))
            .unwrap_or_default();
        // The folder as it is, else where a1pa keeps this account's: what an empty field means.
        // Owned: the field keeps its text (a path, once per opening).
        let folder = c
            .config_dir
            .as_ref()
            .map(|d| d.display().to_string())
            .unwrap_or_default();
        let engine = std::sync::Arc::clone(&self.model.read(cx).engine);
        let own_folder = alpaa_engine::connect::account_dir(
            &ConnectorConfig {
                config_dir: None,
                // Copied: a bare copy of the connector, for the folder a1pa would give it.
                ..c.clone()
            },
            engine.paths(),
        );
        let cli_name = match c.kind {
            ConnectorKind::AnthropicAccount => "claude",
            ConnectorKind::ChatgptAccount => "codex",
            ConnectorKind::GoogleAccount => alpaa_engine::google::PROGRAM,
            _ => "",
        };
        let address = alpaa_engine::agents::speaks_http(c);
        self.instance.address = address;
        self.instance.program.update(cx, |t, cx| {
            t.set_text(program, cx);
            t.set_placeholder(
                if address {
                    s::acp_server_address()
                } else if c.kind == ConnectorKind::Agent {
                    s::acp_command_edit()
                } else {
                    cli_name
                },
                cx,
            );
        });
        self.instance.folder.update(cx, |t, cx| {
            t.set_text(folder, cx);
            // Owned: the field keeps its placeholder while the editor is open.
            t.set_placeholder(own_folder.display().to_string(), cx);
        });
        self.instance.args.update(cx, |t, cx| t.set_text(args, cx));
        // Owned: the field keeps its text (a few lines, once per opening).
        let models = alpaa_engine::own_models::text(c);
        self.instance
            .models
            .update(cx, |t, cx| t.set_text(models, cx));
        self.instance.env.set(env, sensitive, window, cx);
        self.instance.program.read(cx).focus(window);
        // Owned: the editor keeps which connector it edits while it is open.
        self.instance.editing = Some((c.id.clone(), c.kind, c.name.clone()));
        self.instance.error = None;
        self.agents.open = false;
        self.server_panel = super::servers::ServerPanel::Closed;
        self.adding = None;
        cx.notify();
    }

    pub(super) fn close_instance(&mut self, cx: &mut Context<Self>) {
        self.instance.editing = None;
        self.instance.error = None;
        cx.notify();
    }

    /// Saves the connector being edited (`alpaa_engine::instance`): an agent is read again when
    /// how it starts changed, an account's sign-in checked again; a variable with a value and no
    /// name is said, never dropped.
    pub(super) fn save_instance(&mut self, cx: &mut Context<Self>) {
        // Copied: the settings are written after this borrow of the editor (an id and a name).
        let Some((id, _, _)) = self.instance.editing.clone() else {
            return;
        };
        let Some((env, sensitive)) = self.instance.env.read(cx) else {
            self.instance.error = Some(s::env_nameless());
            cx.notify();
            return;
        };
        // Owned: moved into the edit, read after these borrows of the fields.
        let edit = alpaa_engine::instance::InstanceEdit {
            program: self.instance.program.read(cx).text().to_string(),
            folder: self.instance.folder.read(cx).text().to_string(),
            args: self.instance.args.read(cx).text().to_string(),
            env: env.into_iter().map(|(k, v)| (k, Some(v))).collect(),
            sensitive,
            models: self.instance.models.read(cx).text().to_string(),
        };
        self.model.read(cx).engine.edit_instance(&id, edit);
        self.close_instance(cx);
    }

    /// The editor of the connector being edited, under its card.
    pub(super) fn render_instance(&self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let (_, kind, name) = self.instance.editing.as_ref()?;
        let theme = cx.theme().clone();
        let account = kind.is_account();
        Some(
            div()
                .flex()
                .flex_col()
                .gap(space::S3)
                .px(space::S4)
                .py(space::S3)
                .rounded(radius::MD)
                .bg(theme.bg_surface)
                .child(
                    div()
                        .text_scale(TextSize::Md)
                        .text_color(theme.text)
                        .child(s::inst_editing().replace("{name}", name)),
                )
                .child(Self::labeled(
                    if account {
                        s::inst_program()
                    } else if self.instance.address {
                        s::acp_server_address()
                    } else {
                        s::acp_command_edit()
                    },
                    &self.instance.program,
                    cx,
                ))
                // A Google account has no folder of its own: agy's is a1pa's, its sign-in the
                // system's.
                .when(account && *kind != ConnectorKind::GoogleAccount, |d| {
                    d.child(Self::labeled(s::inst_folder(), &self.instance.folder, cx))
                })
                .when(account, |d| {
                    d.child(Self::labeled(s::inst_args(), &self.instance.args, cx))
                })
                .child(self.instance.env.render(window, cx))
                .child(Self::labeled(s::inst_models(), &self.instance.models, cx))
                // What is wrong beside the button, on its line: nothing moves when it is said.
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(space::S3)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_scale(TextSize::Sm)
                                .text_color(theme.danger)
                                .children(self.instance.error),
                        )
                        .child(
                            Button::new("instance-save", s::acp_save())
                                .primary()
                                .small()
                                .on_click(cx.listener(|this, _, _, cx| this.save_instance(cx))),
                        ),
                ),
        )
    }
}
