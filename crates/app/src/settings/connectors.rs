//! The connectors section: one row per provider (docs/CONNECTORS.md §1.6), the ones set up first,
//! then the others, quiet, in their groups. A row's one action follows its state (connect, sign
//! in, install, sign in again, a new key); a row opens in place for its details (`opened`).

use std::rc::Rc;

use alpaa_engine::config::ConnectorKind;
use alpaa_engine::providers::{self, Action, ProviderId, provider_of, said};
use alpaa_ui::{ActiveTheme, StyledExt, TextSize, space};

use gpui::{Context, Div, IntoElement, ParentElement, Styled, Window, div, prelude::FluentBuilder};

use super::{ROW_FRAMES, Settings, servers};
use crate::providers::{OnAction, OnToggle, RowParts, draw_row};

impl Settings {
    /// Runs a row's action.
    pub(super) fn run(&mut self, action: &Action, window: &mut Window, cx: &mut Context<Self>) {
        let model = self.model.clone();
        match action {
            Action::Connect(kind) | Action::SignIn(kind) => {
                self.stay(provider_of_kind(*kind), cx);
                model.update(cx, |m, cx| m.add_account(*kind, cx));
            }
            Action::Install(kind) => model.update(cx, |m, cx| m.install_cli(*kind, cx)),
            Action::Reconnect(id) => model.update(cx, |m, cx| m.sign_in_again(id, cx)),
            Action::Apart(id) => model.read(cx).engine.sign_in_apart(id),
            Action::NewKey(id) => {
                let kind = model
                    .read(cx)
                    .connectors
                    .iter()
                    .find(|v| &v.config.id == id)
                    .map(|v| (v.config.kind, provider_of(&v.config)));
                match kind {
                    // A server's key is in its editor.
                    Some((ConnectorKind::Server, provider)) => {
                        self.open_provider = Some(provider);
                        let cfg = model
                            .read(cx)
                            .connectors
                            .iter()
                            .find(|v| &v.config.id == id)
                            .map(|v| v.config.clone());
                        if let Some(cfg) = cfg {
                            self.edit_server(&cfg, window, cx);
                        }
                    }
                    Some((kind, provider)) => {
                        self.open_provider = Some(provider);
                        // Its row opened: a key its provider refused its list is read again.
                        model.read(cx).engine.models_touched(id);
                        // Owned: the field remembers which connector it replaces the key of.
                        self.ask_key(kind, Some(id.clone()), window, cx);
                    }
                    None => {}
                }
            }
            Action::Update(id) => model.read(cx).engine.update_cli(id),
            Action::InstallAgent(id) => model.read(cx).engine.install_agent(id),
            Action::AddLocal(preset) => {
                self.stay(ProviderId::Server(preset), cx);
                self.add_local(preset, cx);
            }
            Action::AddAgent(preset) => {
                self.stay(ProviderId::Agent(preset), cx);
                if let Some(p) = alpaa_engine::agents::preset(preset) {
                    self.add_agent(Some(p), cx);
                }
            }
            Action::Open => {}
        }
        cx.notify();
    }

    /// Opens a row in place, closing the one open (and what it held open); again, closes it.
    /// Opened, a row is ready for what it is opened for: a key field takes the keys, a server
    /// starts from its preset, an agent's command line waits.
    pub(super) fn toggle_provider(
        &mut self,
        id: &ProviderId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let closing = self.open_provider.as_ref() == Some(id);
        self.close_key(cx);
        self.close_server(cx);
        self.close_instance(cx);
        self.agents.open = false;
        if closing {
            self.open_provider = None;
            cx.notify();
            return;
        }
        // Copied: the page remembers which row is open.
        self.open_provider = Some(id.clone());
        self.reveal_row();
        let model = self.model.read(cx);
        let mut set_up = false;
        // Owned: the ids of the connectors whose program shows what a1pa sees of it, read by
        // the model after this borrow.
        let mut look: Vec<String> = Vec::new();
        for v in model
            .connectors
            .iter()
            .filter(|v| provider_of(&v.config) == *id)
        {
            set_up = true;
            // Its row opened: a key its provider refused its list is read again.
            model.engine.models_touched(&v.config.id);
            // A program not found: what a1pa sees of it, at once.
            if alpaa_engine::providers::seen::missing(v) || self.diagnosing.contains(&v.config.id) {
                // Owned: the model reads it after this borrow.
                look.push(v.config.id.clone());
            }
        }
        if !look.is_empty() {
            self.model.update(cx, |m, cx| {
                for id in &look {
                    m.look_at_program(id, cx);
                }
            });
        }
        if !set_up {
            match id {
                ProviderId::Anthropic => {
                    self.ask_key(ConnectorKind::AnthropicApi, None, window, cx)
                }
                ProviderId::OpenAi => self.ask_key(ConnectorKind::OpenaiApi, None, window, cx),
                ProviderId::Server(p) => {
                    let preset = alpaa_engine::servers::preset(p);
                    self.start_server(preset, window, cx);
                }
                ProviderId::OwnServer(None) => self.start_server(None, window, cx),
                ProviderId::OwnAgent(None) => self.open_agents(window, cx),
                _ => {}
            }
        }
        cx.notify();
    }

    /// The row of a server's preset opened on its form, ready to add one (from nothing: the
    /// row "Other server"): the palette's "Add a server".
    pub(crate) fn open_server(
        &mut self,
        preset: Option<&'static alpaa_engine::servers::Preset>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_key(cx);
        self.close_instance(cx);
        self.agents.open = false;
        self.open_provider = Some(match preset {
            Some(p) => ProviderId::Server(p.id),
            None => ProviderId::OwnServer(None),
        });
        self.reveal_row();
        self.start_server(preset, window, cx);
    }

    /// The row just opened is brought into view over the next frames, once measured (in place
    /// of a setting the palette brought).
    pub(super) fn reveal_row(&mut self) {
        self.open_bounds.set(None);
        self.reveal_target = None;
        self.revealing_row = ROW_FRAMES;
    }

    /// A row opened, unless it already is (the welcome's rows, the palette).
    pub(crate) fn open_row(
        &mut self,
        id: &ProviderId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.open_provider.as_ref() != Some(id) {
            self.toggle_provider(id, window, cx);
        }
    }

    /// The connectors section, as the page lays it out: the providers set up, as cards (none
    /// while nothing is), then the others, quiet, under their groups' titles (the automatic
    /// switch goes between the two).
    pub(super) fn render_connectors(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> (Option<Div>, Div) {
        // Copied out of the model: the rows' details borrow the page's context below (the views
        // of a handful of connectors, once per frame).
        let views = self.model.read(cx).connectors.clone();
        let rows = {
            let model = self.model.read(cx);
            providers::placed(
                providers::list(&views, &model.found.machine()),
                &self.stayed,
            )
        };
        let now = chrono::Utc::now().timestamp_millis();
        let weak = cx.entity().downgrade();
        // Shared by every row's buttons of this frame; each holds the page weakly.
        let on_action: OnAction = {
            let weak = weak.clone();
            Rc::new(move |action, window, cx| {
                let _ = weak.update(cx, |this, cx| this.run(action, window, cx));
            })
        };
        let on_toggle: OnToggle = Rc::new(move |id, window, cx| {
            let _ = weak.update(cx, |this, cx| this.toggle_provider(id, window, cx));
        });
        // A provider set up during this visit stays among the others: it counts only once the
        // page opens again.
        let any_set_up = rows
            .iter()
            .any(|r| r.set_up() && !self.stayed.contains(&r.id));
        // The providers set up, as cards a little apart; the others, a tight list of quiet
        // rows under their groups' titles.
        let mut cards = div().flex().flex_col().gap(space::S2);
        let mut quiet = div().flex().flex_col().gap(space::S1);
        let mut last_group = None;
        for row in &rows {
            let stayed = self.stayed.contains(&row.id);
            let open = self.open_provider.as_ref() == Some(&row.id);
            let details = open.then(|| self.render_opened(row, &views, now, window, cx));
            let found = &self.model.read(cx).found;
            let drawn = draw_row(
                RowParts {
                    row,
                    views: &views,
                    found,
                    now,
                    open,
                    stayed,
                    lead: false,
                },
                &on_action,
                Some(&on_toggle),
                details.map(IntoElement::into_any_element),
                cx,
            );
            // The open row measured as it is drawn, for the page to bring it into view.
            let drawn = if open && self.reveal_target.is_none() {
                super::rows::measured(drawn, &self.open_bounds)
            } else {
                drawn
            };
            if row.set_up() && !stayed {
                cards = cards.child(drawn);
                continue;
            }
            if last_group != Some(row.group) {
                let first = last_group.is_none();
                last_group = Some(row.group);
                // Under a title once something is set up, then each group's own.
                if first && any_set_up {
                    quiet = quiet.child(Self::group_title(said::add_provider(), true, cx));
                }
                if let Some(title) = said::group(row.group) {
                    quiet = quiet.child(Self::group_title(title, false, cx));
                }
            }
            quiet = quiet.child(drawn);
        }
        (any_set_up.then_some(cards), quiet)
    }

    /// A title over the providers not set up (`first`: the one over all of them), or over one of
    /// their groups.
    fn group_title(title: &'static str, first: bool, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        div()
            // The first opens its own group of the page, already apart from the one above.
            .when(!first, |d| d.pt(space::S3))
            .px(space::S4)
            .text_scale(if first { TextSize::Sm } else { TextSize::Xs })
            .text_color(if first {
                theme.text_muted
            } else {
                theme.text_faint
            })
            .child(title)
    }

    /// Adds a server of this machine that answers: no key, its models read from it at once.
    fn add_local(&mut self, preset: &str, cx: &mut Context<Self>) {
        let Some(p) = alpaa_engine::servers::preset(preset) else {
            return;
        };
        let engine = &self.model.read(cx).engine;
        let config = engine.config();
        let c = alpaa_engine::servers::new_server(
            Some(p),
            |id| config.connectors.iter().any(|c| c.id == id),
            None,
            None,
        );
        engine.add_connector(c);
        self.server_panel = servers::ServerPanel::Closed;
    }
}

/// The provider of an account or key kind.
pub(super) fn provider_of_kind(kind: ConnectorKind) -> ProviderId {
    match kind {
        ConnectorKind::ChatgptAccount | ConnectorKind::OpenaiApi => ProviderId::OpenAi,
        ConnectorKind::GoogleAccount => ProviderId::Google,
        _ => ProviderId::Anthropic,
    }
}
