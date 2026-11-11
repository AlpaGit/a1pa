//! An API key given in a provider's row (docs/CONNECTORS.md §1.6): pasted, checked on the spot by
//! one light request to its provider, then kept. Refused, or left unanswered, the provider's
//! words say why under the field, which keeps the key, and it can be kept all the same: only
//! the user knows (AGENTS.md §3, no police). Out of credit, it is kept, and the row says so.

use alpaa_engine::config::ConnectorKind;
use alpaa_engine::providers::{KeyCheck, KeyGiven, ProviderId, entry, provider_of, said};
use alpaa_ui::{ActiveTheme, Button, IconName, StyledExt, TextSize, space};
use gpui::{Context, Div, ParentElement, SharedString, Styled, Window, div};

use super::{Settings, servers, wrapping};
use crate::connect;
use crate::providers::key;
use crate::strings as s;

impl Settings {
    /// Opens the key field for a connector of `kind`: a new one, or `replacing`'s refused key.
    pub(super) fn ask_key(
        &mut self,
        kind: ConnectorKind,
        replacing: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The same field asked for again keeps what was typed in it (AGENTS.md §3.6).
        let same = self.adding == Some(kind) && self.replacing == replacing;
        self.adding = Some(kind);
        self.replacing = replacing;
        self.server_panel = servers::ServerPanel::Closed;
        if !same {
            self.key_check = None;
            self.key_said = None;
            self.key.update(cx, |k, cx| k.clear(cx));
        }
        self.key.read(cx).focus(window);
        cx.notify();
    }

    /// Closes the key field, the key typed dropped and its check, if any, let go.
    pub(super) fn close_key(&mut self, cx: &mut Context<Self>) {
        self.adding = None;
        self.replacing = None;
        self.key_check = None;
        self.key_said = None;
        cx.notify();
    }

    /// Escape in the key field: closed, and its row with it when the field was all it held (a
    /// provider not set up), so that no empty row stays open.
    pub(super) fn cancel_key(&mut self, cx: &mut Context<Self>) {
        if let Some(kind) = self.adding {
            let id = super::connectors::provider_of_kind(kind);
            let set_up = self
                .model
                .read(cx)
                .connectors
                .iter()
                .any(|v| provider_of(&v.config) == id);
            if !set_up && self.open_provider.as_ref() == Some(&id) {
                self.open_provider = None;
            }
        }
        self.close_key(cx);
    }

    /// Checks the key typed with its provider; taken (or only short of credit), it is kept.
    pub(super) fn save_key(&mut self, cx: &mut Context<Self>) {
        let Some(kind) = self.adding else { return };
        if self.key_check.is_some() {
            return;
        }
        // Owned: the check takes the key across to the engine's runtime.
        let key = self.key.read(cx).text().trim().to_string();
        if key.is_empty() {
            return;
        }
        // Shared: the engine is read below while the page is borrowed mutably.
        let engine = std::sync::Arc::clone(&self.model.read(cx).engine);
        // A key replaced goes where its connector goes (another endpoint, a test server).
        let base_url = self.replacing.as_deref().and_then(|id| {
            engine
                .config()
                .connectors
                .into_iter()
                .find(|c| c.id == id)
                .and_then(|c| c.base_url)
        });
        let Some(given) = KeyGiven::of_kind(kind, key, base_url) else {
            self.keep_key(cx);
            return;
        };
        // Owned: the key checked is the one kept, whatever the field holds once it answers.
        let checked = given.key.clone();
        let check = engine.check_key(given);
        self.key_said = None;
        self.key_check = Some(cx.spawn(async move |this, cx| {
            let said = check.await;
            let _ = this.update(cx, |this, cx| {
                this.key_check = None;
                match said {
                    KeyCheck::Taken => this.keep(checked, cx),
                    KeyCheck::NoCredit(why) => {
                        this.keep(checked, cx);
                        this.key_said = Some(KeyCheck::NoCredit(why));
                    }
                    other => this.key_said = Some(other),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Keeps the key the field holds, unchecked ("Add anyway").
    pub(super) fn keep_key(&mut self, cx: &mut Context<Self>) {
        // Owned: the settings keep the key.
        let key = self.key.read(cx).text().trim().to_string();
        self.keep(key, cx);
    }

    /// Keeps `key`: in a new connector (the default pick when there is none), or in place of
    /// `replacing`'s refused key (what waited on it goes again).
    fn keep(&mut self, key: String, cx: &mut Context<Self>) {
        let Some(kind) = self.adding else { return };
        if key.is_empty() {
            return;
        }
        // A check still under way is let go: the key is kept as it is.
        self.key_check = None;
        // Shared: the engine is read below while the page is borrowed mutably.
        let engine = std::sync::Arc::clone(&self.model.read(cx).engine);
        match self.replacing.take() {
            Some(id) => engine.set_config(|cfg| {
                if let Some(c) = cfg.connectors.iter_mut().find(|c| c.id == id) {
                    c.key = Some(key);
                }
            }),
            None => {
                let c = connect::new_connector(kind, &engine.config().connectors, Some(key));
                self.stay(provider_of(&c), cx);
                // The settings keep one copy; this one names the default pick.
                engine.add_connector(c.clone());
                if engine.config().default_pick.is_none() {
                    engine.set_config(|cfg| {
                        cfg.default_pick = Some(alpaa_core::Pick {
                            connector: c.id.clone(),
                            model: connect::default_model(&c),
                            effort: None,
                            speed: None,
                        })
                    });
                }
            }
        }
        self.adding = None;
        self.key_said = None;
        self.key.update(cx, |k, cx| k.clear(cx));
        cx.notify();
    }

    /// A provider about to be set up keeps its place on the page until it is opened again,
    /// when it was not set up before: nothing moves under the pointer.
    pub(super) fn stay(&mut self, id: ProviderId, cx: &mut Context<Self>) {
        let set_up = self
            .model
            .read(cx)
            .connectors
            .iter()
            .any(|v| provider_of(&v.config) == id);
        if !set_up && !self.stayed.contains(&id) {
            self.stayed.push(id);
        }
    }

    /// The key field of a row: its label and the provider's console, the field and its button,
    /// then the check under way or what the provider said.
    pub(super) fn key_block(&self, kind: ConnectorKind, cx: &mut Context<Self>) -> Div {
        // Copied once per frame: the buttons below borrow the page's context mutably.
        let theme = cx.theme().clone();
        let provider = match kind {
            ConnectorKind::OpenaiApi => ProviderId::OpenAi,
            _ => ProviderId::Anthropic,
        };
        let keys_at = entry(&provider).and_then(|e| e.keys_at);
        let checking = self.key_check.is_some();
        let k = key(&provider);
        let console = keys_at.map(|url| {
            Button::new(SharedString::from(format!("{k}-get-key")), said::get_key())
                .link()
                .small()
                .trail(Some(IconName::ExternalLink))
                .tooltip(url)
                .on_click(move |_, _, cx| cx.open_url(url))
        });
        let field = Self::field_box(&self.key, cx);
        let save = Button::new(
            SharedString::from(format!("{k}-save-key")),
            if checking {
                said::checking_key()
            } else {
                s::add()
            },
        )
        .primary()
        .small()
        .busy(checking)
        .on_click(cx.listener(|this, _, _, cx| this.save_key(cx)));
        let said_line = self.key_said.as_ref().and_then(|said| {
            let name = entry(&provider).map_or("", |e| e.name);
            let (text, color, anyway) = match said {
                KeyCheck::Refused(why) => (
                    said::key_refused_by()
                        .replace("{provider}", name)
                        .replace("{why}", why),
                    theme.danger,
                    true,
                ),
                KeyCheck::Unsure(why) => (
                    said::key_unsure()
                        .replace("{provider}", name)
                        .replace("{why}", why),
                    theme.text_muted,
                    true,
                ),
                KeyCheck::NoCredit(_) | KeyCheck::Taken => return None,
            };
            Some((text, color, anyway))
        });
        // Under the field: what the provider said, the choice to add the key anyway, and the
        // field's own button at the end.
        // Kept unchecked on a click: once the provider refused it or said nothing clear, and
        // while it is checked (an answer can take a while; only the user knows the key).
        let (said_text, anyway) = match said_line {
            Some((text, color, anyway)) => (Some(div().text_color(color).child(text)), anyway),
            None => (None, checking),
        };
        let anyway = anyway.then(|| {
            Button::new(
                SharedString::from(format!("{k}-anyway")),
                said::add_anyway(),
            )
            .ghost()
            .small()
            .on_click(cx.listener(|this, _, _, cx| this.keep_key(cx)))
        });
        let under = div()
            .flex()
            .items_center()
            .gap(space::S3)
            .text_scale(TextSize::Sm)
            .child(div().flex_1().min_w_0().children(said_text))
            .children(anyway)
            .child(save);
        div()
            .flex()
            .flex_col()
            .gap(space::S2)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(space::S3)
                    .child(
                        div()
                            .text_scale(TextSize::Sm)
                            .text_color(theme.text_muted)
                            .child(s::api_key_short()),
                    )
                    .children(console),
            )
            .child(field)
            .child(under)
    }

    /// A key kept short of credit: the provider's words, once.
    pub(super) fn key_note(&self, cx: &Context<Self>) -> Option<Div> {
        let Some(KeyCheck::NoCredit(why)) = &self.key_said else {
            return None;
        };
        let theme = cx.theme();
        Some(
            wrapping(said::key_no_credit().replace("{why}", why))
                .text_scale(TextSize::Sm)
                .text_color(theme.warning),
        )
    }
}
