//! The phones (docs/MOBILE.md): "Connect a phone", the phones paired (each removed at once,
//! with Undo), and the two routes: the relay (off until turned on, its address editable) and
//! the local network (open once a phone is paired).

use alpaa_engine::phone::{RelayApp, RouteState};
use alpaa_ui::{Button, ButtonVariant, TextArea, TextAreaEvent, TextSize, space};
use gpui::{
    AnyElement, AppContext, Context, Div, Entity, IntoElement, ParentElement, SharedString, Styled,
    Subscription, Window, div,
};

use super::{Settings, SettingsEvent, rows};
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
    /// Two cards: the phones (each paired one a row with its removal, then the row that connects
    /// one, the section's main action until one is paired), and the two routes to this PC, each
    /// a row with its switch, the relay's address under its row while it is on.
    pub(super) fn render_phone(&self, cx: &Context<Self>) -> Div {
        // Copies out of the model: the section's buttons borrow the context below (a few
        // phones, the settings' small `[phone]` table).
        let view = self.model.read(cx).phones.clone();
        let cfg = self.model.read(cx).engine.phone_config();
        // Allocated: a row per phone and the connecting one, once per frame.
        let mut phones: Vec<AnyElement> = Vec::with_capacity(view.phones.len() + 1);
        for phone in &view.phones {
            // The button's own copy of its phone's key (its handler runs at each click).
            let key = phone.key.clone();
            let remove = Button::new(
                // A stable id per phone, built once per frame of the page.
                SharedString::from(format!("remove-phone-{key}")),
                s::phone_remove(),
            )
            .variant(ButtonVariant::Ghost)
            .small()
            .on_click(
                cx.listener(move |_, _, _, cx| cx.emit(SettingsEvent::RemovePhone(key.clone()))),
            );
            let online = phone
                .online
                .then(|| SharedString::new_static(s::phone_online()));
            phones.push(
                rows::row_owned(s::phone_paired_on(phone.since).into(), online, remove, cx)
                    .into_any_element(),
            );
        }
        let none = view.phones.is_empty();
        let connect = Button::new("connect-phone", s::connect_phone())
            // The section's main action until a phone is paired; quieter after.
            .variant(match none {
                true => ButtonVariant::Primary,
                false => ButtonVariant::Secondary,
            })
            .small()
            .on_click(|_, window, cx| window.dispatch_action(Box::new(ConnectPhone), cx));
        phones.push(
            match none {
                true => rows::row(s::phones_none(), Some(s::phones_empty()), connect, cx),
                false => rows::under(div().flex().child(connect)),
            }
            .into_any_element(),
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
        // Allocated: the routes' rows, once per frame.
        let mut routes: Vec<AnyElement> = Vec::with_capacity(3);
        routes.push(
            self.route(
                "phone-relay",
                s::relay_title(),
                s::relay_body().into(),
                relay_on,
                relay_line.map(SharedString::new_static),
                move |this, cx| {
                    this.model
                        .read(cx)
                        .engine
                        .set_config(|c| c.phone.relay = !relay_on);
                },
                cx,
            )
            .into_any_element(),
        );
        if relay_on {
            // A handle on the field (a count), drawn where it is placed.
            routes.push(rows::under(rows::field(self.relay.clone(), cx)).into_any_element());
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
        routes.push(
            self.route(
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
            )
            .into_any_element(),
        );
        div()
            .flex()
            .flex_col()
            .gap(space::S6)
            .child(rows::card(None, phones, cx))
            .child(rows::card(Some(s::phone_routes()), routes, cx))
    }

    /// A route: its name, what it is and its state under it, its switch on the right.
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
        // A switch, as every setting on or off.
        let switch = alpaa_ui::Switch::new(id, on)
            .tooltip(s::route_enable())
            .on_toggle(cx.listener(move |this, _: &bool, _, cx| {
                toggle(this, cx);
                cx.notify();
            }));
        rows::row(title, None, switch, cx)
            .child(rows::hint_line(body, cx))
            .children(state.map(|state| rows::hint_line(state, cx)))
    }
}
