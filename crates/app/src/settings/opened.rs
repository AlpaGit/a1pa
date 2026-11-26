//! A provider's row opened in place: each of its connectors with its own tools (its settings,
//! its key, read again, removed with Undo), its models and what its CLI needs; then how to add
//! more: a key pasted and checked with a link to the provider's console, another account, a
//! server from its preset, an agent's command line.

use alpaa_engine::config::ConnectorKind;
use alpaa_engine::connect::Offering;
use alpaa_engine::providers::{ProviderId, Row, State, entry, said};
use alpaa_engine::{ConnectorView, Link};
use alpaa_ui::{
    ActiveTheme, Button, ButtonVariant, IconButton, IconName, OneLine, StyledExt, TextSize, radius,
    space,
};
use gpui::{
    Context, Div, ParentElement, SharedString, Styled, Window, div, prelude::FluentBuilder,
};

use super::{Settings, SettingsEvent};
use crate::providers::{connector_line, key};
use crate::strings as s;

/// The models an opened connector names on its one line: more never fit its width.
const MODELS_NAMED: usize = 24;

impl Settings {
    /// The details of an opened row.
    pub(super) fn render_opened(
        &mut self,
        row: &Row,
        views: &[ConnectorView],
        now: i64,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut details = div().flex().flex_col().gap(space::S3);
        let name = said::name(row);
        for &i in &row.connectors {
            if let Some(v) = views.get(i) {
                details = details.child(self.connector_block(v, views, &name, now, window, cx));
            }
        }
        details.children(self.adding_more(row, cx))
    }

    /// A connector of an opened row: its line and its tools, who it is signed in as (`signed`),
    /// its models, its agent's command, what its CLI needs, and its editor while it is open.
    fn connector_block(
        &mut self,
        v: &ConnectorView,
        views: &[ConnectorView],
        row_name: &str,
        now: i64,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = cx.theme().clone();
        let signing_in = self.model.read(cx).found.signs_in(&v.config.id);
        let o = Offering::of(v);
        // The models' names joined, built for the frame: one line, cut where it ends, so the
        // first ones are all it can show (a service lists hundreds).
        let models: Vec<String> = o
            .models()
            .iter()
            .take(MODELS_NAMED)
            .map(|m| o.label(m, s::demo()))
            .collect();
        // An agent's own command; a Google account keeps only what a read of agy found there,
        // its program being its CLI's (the diagnostic shows it).
        let command = v
            .config
            .agent
            .as_ref()
            .filter(|_| v.config.kind == ConnectorKind::Agent)
            .map(|a| alpaa_engine::agents::line(&a.command, &a.args));
        let mut block = div()
            .flex()
            .flex_col()
            .gap(space::S1)
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(space::S2)
                    .child(div().flex_1().min_w_0().flex().flex_col().child(
                        // Nothing to say of it: its name, beside its tools.
                        connector_line(v, &[], row_name, now, signing_in, cx).unwrap_or_else(
                            || {
                                div()
                                    .text_scale(TextSize::Sm)
                                    .text_color(theme.text_muted)
                                    .child(v.config.name.clone())
                            },
                        ),
                    ))
                    .child(self.tools(v, cx)),
            )
            .children(self.signed_lines(v, views, now, cx))
            .when(!models.is_empty(), |d| {
                d.child(
                    div()
                        .flex()
                        .text_scale(TextSize::Sm)
                        .text_color(theme.text_faint)
                        .child(OneLine::new(
                            s::provider_models().replace("{models}", &models.join(", ")),
                        )),
                )
            })
            .when_some(command, |d, command| {
                d.child(
                    div()
                        .flex()
                        .text_scale(TextSize::Sm)
                        .text_color(theme.text_faint)
                        // A shared string: a count, not a copy.
                        .font_family(theme.font_mono.clone())
                        .child(OneLine::new(command)),
                )
            })
            .children(Self::cli_line(v, cx))
            .children(self.seen_lines(v, cx))
            .children(
                (v.link == Link::Missing)
                    .then(|| self.install_line(v.config.kind, cx))
                    .flatten(),
            );
        // A refused key being replaced: its field under its connector.
        if self.replacing.as_deref() == Some(v.config.id.as_str()) {
            block = block.child(self.key_block(v.config.kind, cx));
        }
        if self.edits(&v.config.id)
            && let Some(form) = self.render_server_panel(cx)
        {
            block = block.child(form);
        }
        if self.instance_edits(&v.config.id)
            && let Some(form) = self.render_instance(window, cx)
        {
            block = block.child(form);
        }
        block
    }

    /// A connector's own tools: read it again, its settings, its key, removed (with Undo).
    fn tools(&self, v: &ConnectorView, cx: &mut Context<Self>) -> Div {
        let kind = v.config.kind;
        // Shared: the buttons' handlers keep the engine.
        let engine = std::sync::Arc::clone(&self.model.read(cx).engine);
        // Copied: each button's handler owns the id of what it acts on; the buttons' own ids
        // are made of it, stable whatever comes and goes around them (AGENTS.md §7).
        let id = v.config.id.clone();
        // Built for the frame: one id per button.
        let named = |what: &str| SharedString::from(format!("provider-{what}-{id}"));
        let refresh = (kind == ConnectorKind::Server || kind.speaks_acp()).then(|| {
            // Copied: the handler owns the id it reads again.
            let id = id.clone();
            let label = match kind {
                ConnectorKind::Agent => s::acp_refresh(),
                ConnectorKind::GoogleAccount => s::google_refresh(),
                _ => s::server_refresh(),
            };
            IconButton::new(named("refresh"), IconName::RefreshCw, label)
                .on_click(move |_, _, _| engine.refresh_models(&id))
        });
        let edit = match kind {
            ConnectorKind::Server => Some((s::server_edit(), true)),
            ConnectorKind::Agent => Some((s::acp_edit(), false)),
            k if k.is_account() => Some((s::inst_edit_account(), false)),
            _ => None,
        }
        .map(|(label, server)| {
            // Copied: the handler owns the id; the settings are looked up on the click.
            let id = id.clone();
            IconButton::new(named("edit"), IconName::Pencil, label).on_click(cx.listener(
                move |this, _, window, cx| {
                    // Copied out of the model: the editor fills its fields from it.
                    let cfg = this
                        .model
                        .read(cx)
                        .connectors
                        .iter()
                        .find(|c| c.config.id == id)
                        .map(|c| c.config.clone());
                    match (cfg, server) {
                        (Some(cfg), true) => this.edit_server(&cfg, window, cx),
                        (Some(cfg), false) => this.edit_instance(&cfg, window, cx),
                        (None, _) => {}
                    }
                },
            ))
        });
        let key =
            matches!(kind, ConnectorKind::AnthropicApi | ConnectorKind::OpenaiApi).then(|| {
                // Copied: the handler owns the connector whose key it replaces.
                let id = id.clone();
                IconButton::new(named("key"), IconName::Key, said::new_key()).on_click(cx.listener(
                    move |this, _, window, cx| this.ask_key(kind, Some(id.clone()), window, cx),
                ))
            });
        // What a1pa sees of its program: an account's CLI, an agent's command.
        let diagnose = (kind.is_account() || kind == ConnectorKind::Agent).then(|| {
            // Copied: the handler owns the id it shows the diagnostic of.
            let id = id.clone();
            let shown = self.seen_shown(v);
            IconButton::new(
                named("seen"),
                IconName::Stethoscope,
                alpaa_engine::providers::said::seen_button(),
            )
            .selected(shown)
            .on_click(cx.listener(move |this, _, _, cx| this.toggle_seen(&id, cx)))
        });
        div()
            .flex()
            .flex_none()
            .gap(space::S1)
            .children(refresh)
            .children(diagnose)
            .children(edit)
            .children(key)
            .child(
                IconButton::new(named("remove"), IconName::Trash, s::remove()).on_click(
                    cx.listener(move |_, _, _, cx| cx.emit(SettingsEvent::Remove(id.clone()))),
                ),
            )
    }

    /// How to add more to an opened row: a key, another account, a server, an agent's command.
    fn adding_more(&mut self, row: &Row, cx: &mut Context<Self>) -> Option<Div> {
        let set_up = row.set_up();
        match &row.id {
            ProviderId::Anthropic | ProviderId::OpenAi => {
                let e = entry(&row.id)?;
                let (account, key_kind) = (e.account?, e.key?);
                // Its CLI to install by hand, from the row not set up whose install is offered.
                let install = matches!(row.state, State::NotInstalled | State::InstallFailed(_))
                    .then(|| self.install_line(account, cx))
                    .flatten();
                let key_open = self.adding == Some(key_kind) && self.replacing.is_none();
                let more = (set_up && !key_open).then(|| {
                    let k = key(&row.id);
                    // One line, never wrapped: a row that wraps kept the height of its narrowest
                    // measure, an empty gap under it.
                    div()
                        .flex()
                        .gap(space::S2)
                        .child(
                            Button::new(
                                SharedString::from(format!("{k}-add-account")),
                                s::provider_add_account(),
                            )
                            .variant(ButtonVariant::Ghost)
                            .small()
                            .icon(IconName::Plus)
                            .on_click(cx.listener(
                                move |this, _, window, cx| {
                                    this.run(
                                        &alpaa_engine::providers::Action::SignIn(account),
                                        window,
                                        cx,
                                    )
                                },
                            )),
                        )
                        .child(
                            Button::new(
                                SharedString::from(format!("{k}-add-key")),
                                s::provider_add_key(),
                            )
                            .variant(ButtonVariant::Ghost)
                            .small()
                            .icon(IconName::Key)
                            .on_click(cx.listener(
                                move |this, _, window, cx| this.ask_key(key_kind, None, window, cx),
                            )),
                        )
                });
                let key_block = key_open.then(|| self.key_block(key_kind, cx));
                // What the provider said of a key kept short of credit, once the field closed.
                let note = (!key_open).then(|| self.key_note(cx)).flatten();
                Some(
                    div()
                        .flex()
                        .flex_col()
                        .gap(space::S3)
                        .children(install)
                        .children(key_block)
                        .children(note)
                        .children(more),
                )
            }
            ProviderId::Google => {
                let install = matches!(row.state, State::NotInstalled | State::InstallFailed(_))
                    .then(|| self.install_line(ConnectorKind::GoogleAccount, cx))
                    .flatten();
                let more = set_up.then(|| {
                    div().flex().child(
                        Button::new("google-add-account", s::provider_add_account())
                            .variant(ButtonVariant::Ghost)
                            .small()
                            .icon(IconName::Plus)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.run(
                                    &alpaa_engine::providers::Action::SignIn(
                                        ConnectorKind::GoogleAccount,
                                    ),
                                    window,
                                    cx,
                                )
                            })),
                    )
                });
                if install.is_none() && more.is_none() {
                    return None;
                }
                Some(
                    div()
                        .flex()
                        .flex_col()
                        .gap(space::S3)
                        .children(install)
                        .children(more),
                )
            }
            ProviderId::Server(_) | ProviderId::OwnServer(None) => {
                if !self.editing_server()
                    && let Some(form) = self.render_server_panel(cx)
                {
                    return Some(form);
                }
                // Another key of a service set up: another connector from its preset.
                let preset = match &row.id {
                    ProviderId::Server(p) => alpaa_engine::servers::preset(p),
                    _ => None,
                }
                .filter(|p| set_up && !p.local)?;
                let k = key(&row.id);
                Some(
                    div().flex().child(
                        Button::new(
                            SharedString::from(format!("{k}-add-key")),
                            s::provider_add_key(),
                        )
                        .variant(ButtonVariant::Ghost)
                        .small()
                        .icon(IconName::Key)
                        .on_click(cx.listener(
                            move |this, _, window, cx| this.start_server(Some(preset), window, cx),
                        )),
                    ),
                )
            }
            ProviderId::Agent(p) if !set_up => {
                let preset = alpaa_engine::agents::preset(p)?;
                let theme = cx.theme();
                let args: Vec<String> = preset.args.iter().map(|a| a.to_string()).collect();
                Some(
                    div()
                        .flex()
                        .text_scale(TextSize::Sm)
                        .text_color(theme.text_faint)
                        // A shared string: a count, not a copy.
                        .font_family(theme.font_mono.clone())
                        .child(OneLine::new(alpaa_engine::agents::line(
                            preset.command,
                            &args,
                        ))),
                )
            }
            ProviderId::OwnAgent(None) => self.render_agent_line(cx),
            _ => None,
        }
    }

    /// An account whose CLI is not on this computer: the command that installs it, as its
    /// makers document it, ready to copy (to run it by hand, or after an install that failed).
    fn install_line(&self, kind: ConnectorKind, cx: &mut Context<Self>) -> Option<Div> {
        let command = alpaa_engine::detect::install_command(kind)?;
        // Copied: the button's handler below borrows the view's context mutably.
        let theme = cx.theme().clone();
        let copied = self.copied_install == Some(command);
        let (icon, label) = if copied {
            (IconName::Check, s::copied())
        } else {
            (IconName::Copy, s::found_copy())
        };
        Some(
            div()
                .flex()
                .items_center()
                .gap(space::S1)
                .child(
                    div()
                        .min_w_0()
                        .flex()
                        .px(space::S2)
                        .rounded(radius::SM)
                        // The app's own ground: the card's surface is the code's in dark.
                        .bg(theme.bg_app)
                        // A shared string: a count, not a copy.
                        .font_family(theme.font_mono.clone())
                        .text_scale(TextSize::Sm)
                        .text_color(theme.text)
                        .child(OneLine::new(command)),
                )
                .child(
                    IconButton::new(("install-copy", kind as usize), icon, label).on_click(
                        cx.listener(move |this, _, _, cx| {
                            // The clipboard takes an owned string; the command is static text.
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                command.to_string(),
                            ));
                            this.copied_install = Some(command);
                            this.copied_outside = None;
                            this.copied_seen = None;
                            // Kept: dropped, the task would never take the check back; a new
                            // click replaces it, and its own timer.
                            this._copied_reset = Some(cx.spawn(async move |this, cx| {
                                cx.background_executor()
                                    .timer(crate::clock::COPIED_FOR)
                                    .await;
                                this.update(cx, |this, cx| {
                                    this.copied_install = None;
                                    this.copied_outside = None;
                                    this.copied_seen = None;
                                    cx.notify();
                                })
                                .ok();
                            }));
                            cx.notify();
                        }),
                    ),
                ),
        )
    }

    /// Whether connector `v`'s diagnostic shows: asked, or its program not found.
    fn seen_shown(&self, v: &ConnectorView) -> bool {
        self.diagnosing.contains(&v.config.id) || alpaa_engine::providers::seen::missing(v)
    }

    /// Shows what a1pa sees of connector `id`'s program (read again), or no longer; a program
    /// not found keeps showing it, read again.
    fn toggle_seen(&mut self, id: &str, cx: &mut Context<Self>) {
        let missing = self
            .model
            .read(cx)
            .connectors
            .iter()
            .any(|v| v.config.id == id && alpaa_engine::providers::seen::missing(v));
        if !missing && self.diagnosing.remove(id) {
            cx.notify();
            return;
        }
        self.diagnose(id, cx);
    }

    /// Shows what a1pa sees of connector `id`'s program, read again (its button, the palette's
    /// "Program diagnostic").
    pub(crate) fn diagnose(&mut self, id: &str, cx: &mut Context<Self>) {
        // Owned: the page remembers which connector shows it.
        self.diagnosing.insert(id.to_string());
        self.model.update(cx, |m, cx| m.look_at_program(id, cx));
        cx.notify();
    }

    /// What a1pa sees of a connector's program, a line each (`providers::seen::lines`), wrapped
    /// whole (the PATH too): shown once asked, or by itself when the program was not found; a
    /// button copies them. While it is read for the first time, the room of its three lines is
    /// kept, so what is under it moves as little as it can when they come.
    fn seen_lines(&self, v: &ConnectorView, cx: &mut Context<Self>) -> Option<Div> {
        use alpaa_engine::providers::{said, seen};
        if !self.seen_shown(v) {
            return None;
        }
        // Copied: the copy button's handler below borrows the view's context mutably.
        let theme = cx.theme().clone();
        // Copied: the button's handler owns the id it names.
        let id = v.config.id.clone();
        let found = &self.model.read(cx).found;
        let line = |text: String| {
            div()
                .min_w_0()
                .text_scale(TextSize::Sm)
                .text_color(theme.text_faint)
                .child(text)
        };
        let room = TextSize::Sm.line_height() * 3.;
        let Some(Some(s)) = found.seen.get(&id) else {
            // Read for the first time: said, its lines' room kept.
            return found.seeing.contains(&id).then(|| {
                div()
                    .min_h(room)
                    .child(line(said::seen_reading().to_string()))
            });
        };
        let lines = seen::lines(s);
        // Built for the clipboard: the lines as shown, once per drawing.
        let text = lines
            .iter()
            .filter(|l| !l.is_empty())
            .cloned()
            .collect::<Vec<_>>()
            .join("\n");
        let copied = self.copied_seen.as_deref() == Some(id.as_str());
        let (icon, label) = if copied {
            (IconName::Check, s::copied())
        } else {
            (IconName::Copy, s::found_copy())
        };
        Some(
            div()
                .flex()
                .items_start()
                .gap(space::S1)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .children(lines.into_iter().filter(|l| !l.is_empty()).map(line)),
                )
                .child(
                    IconButton::new(SharedString::from(format!("seen-copy-{id}")), icon, label)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            // The clipboard takes its own copy of the lines.
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(text.clone()));
                            // Owned: the view remembers which connector's lines were copied.
                            this.copied_seen = Some(id.clone());
                            this.copied_install = None;
                            this.copied_outside = None;
                            // Kept: dropped, the task would never take the check back.
                            this._copied_reset = Some(cx.spawn(async move |this, cx| {
                                cx.background_executor()
                                    .timer(crate::clock::COPIED_FOR)
                                    .await;
                                this.update(cx, |this, cx| {
                                    this.copied_install = None;
                                    this.copied_outside = None;
                                    this.copied_seen = None;
                                    cx.notify();
                                })
                                .ok();
                            }));
                            cx.notify();
                        })),
                ),
        )
    }

    /// Its CLI at a version a1pa cannot work with: one sentence, and the update by the manager
    /// that installed it, on the user's click (the network is theirs to use). None: it works.
    fn cli_line(v: &ConnectorView, cx: &Context<Self>) -> Option<Div> {
        use alpaa_engine::clis::CliState;
        let cli = v.cli.as_ref()?;
        let theme = cx.theme();
        let said = alpaa_engine::clis::said(cli);
        let button = cli.update.clone().map(|line| {
            let updating = cli.state == CliState::Updating;
            let label = if updating {
                s::cli_updating()
            } else {
                s::cli_update()
            };
            // Owned by the click handler, which outlives this frame: the id copied.
            let id = v.config.id.clone();
            Button::new(SharedString::from(format!("update-cli-{id}")), label)
                .variant(ButtonVariant::Secondary)
                .small()
                .icon(IconName::RefreshCw)
                .busy(updating)
                .tooltip(line)
                .on_click(
                    cx.listener(move |this, _, _, cx| this.model.read(cx).engine.update_cli(&id)),
                )
        });
        Some(
            div()
                .flex()
                .items_center()
                .gap(space::S3)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_scale(TextSize::Sm)
                        .text_color(theme.text_muted)
                        .child(said),
                )
                .children(button),
        )
    }
}
