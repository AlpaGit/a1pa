//! The empty state with no connector: the providers' rows of the settings (docs/CONNECTORS.md
//! §1.6), drawn the same way (`crate::providers`): Anthropic and OpenAI, each with what its CLI
//! is on the machine and the one action that follows (connect, sign in, install), and the
//! servers that answer on this machine. Opening a row goes to it in the settings (AGENTS.md §3:
//! an empty state teaches, in one sentence and one action).

use std::rc::Rc;

use alpaa_engine::providers::{self, Action, Group, ProviderId, State};
use alpaa_ui::size;
use alpaa_ui::space;
use gpui::{AnyElement, Context, InteractiveElement, IntoElement, ParentElement, Styled, div};

use super::ThreadView;
use crate::providers::{OnAction, OnToggle, RowParts, draw_row};

impl ThreadView {
    /// The rows of the welcome; and whether one of them can be used at once (a CLI signed in, a
    /// server that answers), which then takes the main action from "Add a connector".
    pub(super) fn render_found(&self, cx: &mut Context<Self>) -> (AnyElement, bool) {
        let model = self.model.read(cx);
        let rows = providers::list(&model.connectors, &model.found.machine());
        let shown: Vec<&providers::Row> = rows
            .iter()
            .filter(|r| r.group == Group::Main || r.state == State::Answering)
            .collect();
        let ready = shown
            .iter()
            .any(|r| matches!(r.state, State::Ready | State::Answering));
        let weak = cx.entity().downgrade();
        // Shared by the rows' buttons of this frame; each holds the view weakly.
        let on_action: OnAction = {
            let weak = weak.clone();
            Rc::new(move |action, window, cx| {
                let _ = weak.update(cx, |this, cx| this.run_provider(action, window, cx));
            })
        };
        let on_toggle: OnToggle = Rc::new(move |id, window, cx| {
            let _ = weak.update(cx, |this, cx| this.open_provider(id, window, cx));
        });
        let now = chrono::Utc::now().timestamp_millis();
        // The first row usable at once takes the welcome's main action (AGENTS.md §3.3).
        let lead = shown
            .iter()
            .position(|r| matches!(r.state, State::Ready | State::Answering));
        let drawn: Vec<_> = shown
            .into_iter()
            .enumerate()
            .map(|(i, row)| {
                draw_row(
                    RowParts {
                        row,
                        views: &model.connectors,
                        found: &model.found,
                        now,
                        open: false,
                        stayed: false,
                        lead: lead == Some(i),
                    },
                    &on_action,
                    Some(&on_toggle),
                    None,
                    cx,
                )
            })
            .collect();
        // As wide as the reading column, never wider than the page: rows that change (looked
        // for, then found) move nothing, and a narrow window cuts a hint, never the page's edge.
        // Its rows' actions are kept clear of the notice (`crate::clear`).
        let list = div()
            .id("found")
            .relative()
            .w(size::READING_WIDTH)
            .max_w_full()
            .pt(space::S3)
            .flex()
            .flex_col()
            .gap(space::S1)
            .children(drawn)
            .child(crate::clear::keep_clear(false))
            .into_any_element();
        (list, ready)
    }

    /// Runs a row's action from the welcome; one that needs the row's details (a key, an
    /// address) opens it in the settings.
    fn run_provider(&mut self, action: &Action, window: &mut gpui::Window, cx: &mut Context<Self>) {
        let model = self.model.clone();
        match action {
            Action::Connect(kind) | Action::SignIn(kind) => {
                model.update(cx, |m, cx| m.add_account(*kind, cx))
            }
            Action::Install(kind) => model.update(cx, |m, cx| m.install_cli(*kind, cx)),
            Action::AddLocal(preset) => {
                let Some(p) = alpaa_engine::servers::preset(preset) else {
                    return;
                };
                let engine = &model.read(cx).engine;
                let config = engine.config();
                let c = alpaa_engine::servers::new_server(
                    Some(p),
                    |id| config.connectors.iter().any(|c| c.id == id),
                    None,
                    None,
                );
                engine.add_connector(c);
            }
            Action::Open => {
                if let Some(f) = &self.on_settings {
                    f(window, cx);
                }
            }
            // A welcome has no connector yet: nothing to sign in again, renew or update.
            Action::Reconnect(_)
            | Action::Apart(_)
            | Action::NewKey(_)
            | Action::Update(_)
            | Action::AddAgent(_)
            | Action::InstallAgent(_) => {}
        }
    }

    /// A row opened: in the settings, where its details are.
    fn open_provider(
        &mut self,
        id: &ProviderId,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(f) = &self.on_provider {
            f(id, window, cx);
        }
    }
}
