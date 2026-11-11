//! The server being added or edited (docs/CONNECTORS.md §1.3): the services to start from, then
//! its name, address, key and protocol, and what more there is (headers, timeout).

use alpaa_engine::config::Protocol;
use alpaa_engine::providers::{KeyCheck, ProviderId, entry, said};
use alpaa_ui::{
    ActiveTheme, Button, ButtonVariant, IconName, StyledExt, TextArea, TextSize, radius, space,
};
use gpui::{Context, Div, Entity, ParentElement, Styled, div};

use super::Settings;
use super::servers::{ServerPanel, protocol_label};
use crate::strings as s;

impl Settings {
    pub(super) fn labeled(
        label: &'static str,
        field: &Entity<TextArea>,
        cx: &Context<Self>,
    ) -> Div {
        let theme = cx.theme();
        div()
            .flex()
            .flex_col()
            .gap(space::S1)
            .child(
                div()
                    .text_scale(TextSize::Xs)
                    .text_color(theme.text_faint)
                    .child(label),
            )
            .child(Self::field_box(field, cx))
    }

    /// A text field on its box, across its column. In a row, as the growing child: stretched
    /// in a column, a field was laid out at its text's narrowest width and wrapped every word
    /// onto a line of its own, the last one alone in view.
    pub(super) fn field_box(field: &Entity<TextArea>, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        div().flex().child(
            div()
                .flex_1()
                .min_w_0()
                .px(space::S3)
                .py(space::S2)
                .rounded(radius::SM)
                .bg(theme.bg_app)
                .child(field.clone()),
        )
    }

    /// The protocol choices, the one picked raised.
    pub(super) fn render_protocols(&self, picked: Protocol, cx: &mut Context<Self>) -> Div {
        Self::field_row(s::server_protocol(), cx).child(
            div().flex().gap(space::S2).children(
                [Protocol::Chat, Protocol::Responses, Protocol::Messages]
                    .into_iter()
                    .enumerate()
                    .map(|(k, p)| {
                        Button::new(("server-protocol", k), protocol_label(p))
                            .variant(if p == picked {
                                ButtonVariant::Secondary
                            } else {
                                ButtonVariant::Ghost
                            })
                            .small()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let ServerPanel::Adding { protocol, .. }
                                | ServerPanel::Editing { protocol, .. } = &mut this.server_panel
                                {
                                    *protocol = p;
                                }
                                cx.notify();
                            }))
                    }),
            ),
        )
    }

    pub(super) fn field_row(label: &'static str, cx: &Context<Self>) -> Div {
        div().flex().flex_col().gap(space::S1).child(
            div()
                .text_scale(TextSize::Xs)
                .text_color(cx.theme().text_faint)
                .child(label),
        )
    }

    /// The server being added or edited: its fields, its protocol, what more there is, and
    /// for one being edited, its models.
    pub(super) fn render_form(&self, cx: &mut Context<Self>) -> Option<Div> {
        let (protocol, more, editing, local, preset_id) = match &self.server_panel {
            ServerPanel::Adding {
                preset,
                protocol,
                more,
            } => (
                *protocol,
                *more,
                None,
                preset.is_none_or(|p| p.local),
                preset.map(|p| p.id),
            ),
            ServerPanel::Editing {
                id, protocol, more, ..
            } => {
                // A server on this machine, or one set up from nothing, may take no key.
                let local = self
                    .model
                    .read(cx)
                    .connectors
                    .iter()
                    .find(|c| &c.config.id == id)
                    .and_then(|c| c.config.server.as_ref())
                    .and_then(|s| s.preset.as_deref())
                    .and_then(alpaa_engine::servers::preset)
                    .is_none_or(|p| p.local);
                (*protocol, *more, Some(id.as_str()), local, None)
            }
            ServerPanel::Closed => return None,
        };
        let theme = cx.theme().clone();
        let f = &self.server_fields;
        let key_label = if local {
            s::server_key_optional()
        } else {
            s::api_key_short()
        };
        // Where the service's owner makes a key, beside its field.
        let console = preset_id
            .map(ProviderId::Server)
            .as_ref()
            .and_then(entry)
            .and_then(|e| e.keys_at)
            .map(|url| {
                Button::new("server-get-key", said::get_key())
                    .link()
                    .small()
                    .trail(Some(IconName::ExternalLink))
                    .tooltip(url)
                    .on_click(move |_, _, cx| cx.open_url(url))
            });
        let key = div()
            .flex()
            .flex_col()
            .gap(space::S1)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(space::S3)
                    .child(
                        div()
                            .text_scale(TextSize::Xs)
                            .text_color(theme.text_faint)
                            .child(key_label),
                    )
                    .children(console),
            )
            .child(
                div()
                    .px(space::S3)
                    .py(space::S2)
                    .rounded(radius::SM)
                    .bg(theme.bg_app)
                    .child(f.key.clone()),
            );
        // Already in a row's card: the form adds no surface of its own. A service online from
        // its preset asks for its key first; its address and protocol wait under "More".
        let key_first = !local && editing.is_none() && !more;
        let mut form = div().flex().flex_col().gap(space::S3);
        form = if key_first {
            form.child(key)
        } else {
            form.child(Self::labeled(s::server_name(), &f.name, cx))
                .child(Self::labeled(s::server_address(), &f.url, cx))
                .child(key)
                .child(self.render_protocols(protocol, cx))
        };
        form = if more {
            // A line no request could carry is said right under the field it is in (copied for
            // the frame: one line, while it stands).
            form.child(Self::labeled(s::server_headers(), &f.headers, cx))
                .children(f.error.clone().map(|error| {
                    div()
                        .text_scale(TextSize::Sm)
                        .text_color(theme.danger)
                        .child(error)
                }))
                .child(Self::labeled(s::server_timeout(), &f.timeout, cx))
        } else {
            form.child(
                div().flex().child(
                    Button::new("server-more", s::server_more())
                        .ghost()
                        .small()
                        .icon(IconName::ChevronDown)
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let ServerPanel::Adding { more, .. }
                            | ServerPanel::Editing { more, .. } = &mut this.server_panel
                            {
                                *more = true;
                            }
                            cx.notify();
                        })),
                ),
            )
        };
        if let Some(id) = editing {
            form = form.child(self.render_models(id, cx));
        }
        let checking = f.check.is_some();
        let save = if editing.is_some() {
            s::server_save()
        } else if checking {
            said::checking_key()
        } else {
            s::add()
        };
        // What the service said of the key, in its words, and the choice to add it anyway.
        let said_line = f.said.as_ref().and_then(|said| {
            let name = preset_id
                .and_then(alpaa_engine::servers::preset)
                .map_or("", |p| p.name);
            let (text, color) = match said {
                KeyCheck::Refused(why) => (
                    said::key_refused_by()
                        .replace("{provider}", name)
                        .replace("{why}", why),
                    theme.danger,
                ),
                KeyCheck::Unsure(why) => (
                    said::key_unsure()
                        .replace("{provider}", name)
                        .replace("{why}", why),
                    theme.text_muted,
                ),
                KeyCheck::NoCredit(_) | KeyCheck::Taken => return None,
            };
            Some(
                div()
                    .flex()
                    .items_center()
                    .gap(space::S3)
                    .text_scale(TextSize::Sm)
                    .child(div().flex_1().min_w_0().text_color(color).child(text))
                    .child(
                        Button::new("server-anyway", said::add_anyway())
                            .ghost()
                            .small()
                            .on_click(cx.listener(|this, _, _, cx| this.keep_server(cx))),
                    ),
            )
        });
        form = form.children(said_line);
        Some(
            form.child(
                div()
                    .flex()
                    .justify_end()
                    .gap(space::S2)
                    .child(
                        Button::new("server-cancel", s::close())
                            .ghost()
                            .small()
                            .on_click(cx.listener(|this, _, _, cx| this.cancel_server(cx))),
                    )
                    .child(
                        Button::new("server-save", save)
                            .primary()
                            .small()
                            .busy(checking)
                            .on_click(cx.listener(|this, _, _, cx| this.save_server(cx))),
                    ),
            ),
        )
    }
}
