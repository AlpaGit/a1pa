//! The phones (docs/MOBILE.md): "Connect a phone", the phones paired (each removed at once,
//! with Undo), and the two routes: the relay (off until turned on, its address editable) and
//! the local network (open once a phone is paired).

use alpaa_engine::phone::{RelayApp, RouteState};
use alpaa_ui::{
    ActiveTheme, Button, ButtonVariant, IconName, StyledExt, TextArea, TextAreaEvent, TextSize,
    radius, space,
};
use gpui::{
    AppContext, Context, Div, Entity, ParentElement, SharedString, Styled, Subscription, Window,
    div, prelude::FluentBuilder,
};

use super::{Settings, SettingsEvent};
use crate::actions::ConnectPhone;
use crate::model::Model;
use crate::strings as s;

/// The field for the relay's address: written to the settings when left or submitted, empty
/// meaning the default relay.
pub(super) fn relay_field(
    model: &Entity<Model>,
    window: &mut Window,
    cx: &mut Context<Settings>,
) -> (Entity<TextArea>, Vec<Subscription>) {
    let field = cx.new(|cx| {
        TextArea::new(window, cx)
            .placeholder_fn(default_relay)
            .text_size(TextSize::Sm)
            .max_lines(1)
            .submit_on_enter(true)
    });
    let own = model.read(cx).engine.phone_config().relay_address;
    if let Some(own) = own {
        field.update(cx, |f, cx| f.set_text(own, cx));
    }
    let typed = cx.subscribe(
        &field,
        |this: &mut Settings, field, ev: &TextAreaEvent, cx| {
            if !matches!(ev, TextAreaEvent::Submit | TextAreaEvent::Blurred) {
                return;
            }
            // Owned: it goes into the settings when it differs (a short address).
            let text = field.read(cx).text().trim().to_string();
            let address = (!text.is_empty() && text != default_relay()).then_some(text);
            let engine = &this.model.read(cx).engine;
            if engine.phone_config().relay_address != address {
                engine.set_config(|c| c.phone.relay_address = address);
                cx.notify();
            }
        },
    );
    // Kept with the settings page, as long as it lives.
    (field, vec![typed])
}

/// The relay phones meet this PC on unless the user names another.
fn default_relay() -> &'static str {
    alpaa_engine::phone::DEFAULT_RELAY
}

impl Settings {
    pub(super) fn render_phone(&self, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        // Copies out of the model: the section's buttons borrow the context below (a few
        // phones, the settings' small `[phone]` table).
        let view = self.model.read(cx).phones.clone();
        let cfg = self.model.read(cx).engine.phone_config();
        let mut section = Self::untitled();
        if view.phones.is_empty() {
            section = section.child(
                div()
                    .text_scale(TextSize::Md)
                    .text_color(theme.text_muted)
                    .child(s::phones_empty()),
            );
        }
        for phone in &view.phones {
            // The button's own copy of its phone's key (its handler runs at each click).
            let key = phone.key.clone();
            section = section.child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::S3)
                    .px(space::S4)
                    .py(space::S2)
                    .rounded(radius::MD)
                    .bg(theme.bg_surface)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_scale(TextSize::Md)
                            .text_color(theme.text)
                            .child(s::phone_paired_on(phone.since)),
                    )
                    .when(phone.online, |d| {
                        d.child(
                            div()
                                .text_scale(TextSize::Sm)
                                .text_color(theme.success)
                                .child(s::phone_online()),
                        )
                    })
                    .child(
                        Button::new(
                            // A stable id per phone, built once per frame of the page.
                            SharedString::from(format!("remove-phone-{key}")),
                            s::phone_remove(),
                        )
                        .variant(ButtonVariant::Ghost)
                        .small()
                        .on_click(cx.listener(move |_, _, _, cx| {
                            cx.emit(SettingsEvent::RemovePhone(key.clone()))
                        })),
                    ),
            );
        }
        section = section.child(
            // Sized to its label, not to the column.
            div().flex().child(
                // The section's main action until a phone is paired; quieter after.
                Button::new("connect-phone", s::connect_phone())
                    .variant(if view.phones.is_empty() {
                        ButtonVariant::Primary
                    } else {
                        ButtonVariant::Secondary
                    })
                    .small()
                    .on_click(|_, window, cx| window.dispatch_action(Box::new(ConnectPhone), cx)),
            ),
        );
        let relay_line = match (cfg.relay, view.relay) {
            (false, _) => None,
            (true, RouteState::On) if view.relay_app == RelayApp::Missing => {
                Some(s::relay_no_app())
            }
            (true, RouteState::On) => Some(s::relay_online()),
            (true, RouteState::Starting) => Some(s::relay_connecting()),
            (true, RouteState::Retrying) => Some(s::relay_retrying()),
            (true, RouteState::BadAddress) => Some(s::relay_bad_address()),
            (true, RouteState::Off | RouteState::Busy | RouteState::Unavailable) => {
                Some(s::relay_idle())
            }
        };
        let relay_on = cfg.relay;
        section = section.child(self.route(
            "phone-relay",
            s::relay_title(),
            s::relay_body().into(),
            relay_on,
            relay_line.map(SharedString::from),
            move |this, cx| {
                this.model
                    .read(cx)
                    .engine
                    .set_config(|c| c.phone.relay = !relay_on);
            },
            cx,
        ));
        if relay_on {
            section = section.child(
                div()
                    .px(space::S4)
                    .py(space::S2)
                    .rounded(radius::MD)
                    .bg(theme.bg_surface)
                    // A handle on the field (not a copy of it).
                    .child(self.relay.clone()),
            );
        }
        let any = !view.phones.is_empty();
        let lan_on = cfg.lan_on(any);
        let lan_line: SharedString = match (view.lan, &view.lan_at) {
            // Formatted once per frame of the settings: one short line.
            (RouteState::On, Some(at)) => s::lan_open().replace("{at}", at).into(),
            (RouteState::Busy, _) => s::lan_busy().into(),
            (RouteState::Unavailable, _) => s::lan_unavailable().into(),
            (RouteState::BadAddress, _) => s::lan_bad_address().into(),
            (RouteState::Starting, _) => s::lan_starting().into(),
            _ if cfg.lan == Some(false) => s::lan_off().into(),
            _ => s::lan_auto().into(),
        };
        section.child(self.route(
            "phone-lan",
            s::lan_title(),
            lan_line,
            lan_on,
            None,
            move |this, cx| {
                this.model
                    .read(cx)
                    .engine
                    .set_config(|c| c.phone.lan = Some(!lan_on));
            },
            cx,
        ))
    }

    /// A route: its name and what it is, its state, and its switch.
    #[allow(clippy::too_many_arguments)]
    fn route(
        &self,
        id: &'static str,
        title: &'static str,
        body: SharedString,
        on: bool,
        state: Option<SharedString>,
        toggle: impl Fn(&mut Settings, &mut Context<Settings>) + 'static,
        cx: &Context<Self>,
    ) -> Div {
        let theme = cx.theme();
        div()
            .flex()
            .items_center()
            .gap(space::S3)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(space::S1)
                    .child(
                        div()
                            .text_scale(TextSize::Md)
                            .text_color(theme.text)
                            .child(title),
                    )
                    .child(
                        div()
                            .text_scale(TextSize::Sm)
                            .text_color(theme.text_muted)
                            .child(body),
                    )
                    .when_some(state, |d, state| {
                        d.child(
                            div()
                                .text_scale(TextSize::Sm)
                                .text_color(theme.text_faint)
                                .child(state),
                        )
                    }),
            )
            .child(
                // A box ticked or not, as the imports' (no accent: the section's one main
                // action is "Connect a phone"), the same button either way.
                Button::new(id, s::route_enable())
                    .variant(ButtonVariant::Secondary)
                    .small()
                    .icon(if on {
                        IconName::SquareCheck
                    } else {
                        IconName::Square
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        toggle(this, cx);
                        cx.notify();
                    })),
            )
    }
}
