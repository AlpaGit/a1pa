//! The coding agents of the user's own in the settings (docs/CONNECTORS.md §1.4): the presets
//! and a command line to add one, and what an agent's card adds (how it starts, what it offers,
//! reading it again, its own settings: `instance`).

use std::sync::Arc;

use alpaa_engine::agents::Preset;
use alpaa_ui::{ActiveTheme, Button, TextArea, TextAreaEvent, radius, space};
use gpui::{AppContext, Context, Div, Entity, ParentElement, Styled, Subscription, Window, div};

use super::{Settings, servers};
use crate::strings as s;

/// The agents' panel: open or not, and the command line of an agent no preset knows.
pub(super) struct AgentPanel {
    pub(super) open: bool,
    line: Entity<TextArea>,
}

impl AgentPanel {
    pub(super) fn new(
        window: &mut Window,
        cx: &mut Context<Settings>,
    ) -> (AgentPanel, Vec<Subscription>) {
        let line = cx.new(|cx| {
            TextArea::new(window, cx)
                .placeholder_fn(s::acp_command)
                .max_lines(1)
                .submit_on_enter(true)
        });
        let on_line = cx.subscribe(
            &line,
            |this: &mut Settings, _, ev: &TextAreaEvent, cx| match ev {
                TextAreaEvent::Submit => this.add_agent(None, cx),
                TextAreaEvent::Cancel => this.close_agents(cx),
                _ => {}
            },
        );
        let panel = AgentPanel { open: false, line };
        (panel, vec![on_line])
    }
}

impl Settings {
    /// Opens the agents to add one from; again, closes them. The command line takes the keys:
    /// a preset is a click away, a command is typed.
    pub(super) fn open_agents(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.agents.open = !self.agents.open;
        if self.agents.open {
            self.server_panel = servers::ServerPanel::Closed;
            self.adding = None;
            self.close_instance(cx);
            self.agents.line.update(cx, |t, cx| t.clear(cx));
            self.agents.line.read(cx).focus(window);
            self.reveal_row();
        }
        cx.notify();
    }

    fn close_agents(&mut self, cx: &mut Context<Self>) {
        self.agents.open = false;
        cx.notify();
    }

    /// Adds an agent from `preset`, else from the command line typed; what it offers is read
    /// at once (`Engine::add_connector`). Nothing typed and no preset: nothing happens.
    pub(crate) fn add_agent(&mut self, preset: Option<&'static Preset>, cx: &mut Context<Self>) {
        // Shared: the engine outlives this borrow of the model.
        let engine = std::sync::Arc::clone(&self.model.read(cx).engine);
        // Copied: the field keeps its text until the agent is in.
        let typed = self.agents.line.read(cx).text().to_string();
        let config = engine.config();
        let taken = |id: &str| config.connectors.iter().any(|c| c.id == id);
        let line = preset.is_none().then_some(typed.as_str());
        let Some(c) = alpaa_engine::agents::new_agent(preset, taken, line) else {
            return;
        };
        engine.add_connector(c);
        self.agents.open = false;
        self.agents.line.update(cx, |t, cx| t.clear(cx));
        cx.notify();
    }

    /// An agent of the user's own, added by its command line (the row "Other agent"): the
    /// line, its button, and the ACP registry under them (`registry`).
    pub(super) fn render_agent_line(&self, cx: &mut Context<Self>) -> Option<Div> {
        if !self.agents.open {
            return None;
        }
        // Shared: the theme (a count), read past the borrow of `cx` the registry takes.
        let theme = Arc::clone(cx.theme());
        let registry = self.render_registry(cx);
        Some(
            div()
                .flex()
                .flex_col()
                .gap(space::S3)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(space::S2)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .px(space::S3)
                                .py(space::S2)
                                .rounded(radius::SM)
                                .bg(theme.bg_app)
                                .child(self.agents.line.clone()),
                        )
                        .child(
                            Button::new("agent-add", s::acp_add())
                                .primary()
                                .small()
                                .on_click(cx.listener(|this, _, _, cx| this.add_agent(None, cx))),
                        ),
                )
                .child(registry),
        )
    }
}
