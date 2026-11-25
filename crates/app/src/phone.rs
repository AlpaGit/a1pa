//! "Connect a phone" (docs/MOBILE.md §4): a page with a QR code to scan with the phone's
//! camera. It carries the routes and a one-time token, valid as long as the page is shown
//! (`Workspace` opens and closes the pairing with the page). Once a phone used it, the page
//! says so; the phones are listed in the settings.

use alpaa_ui::Autoscroll;
use alpaa_ui::scrollbar::Scrollbars;
use std::time::Duration;

use alpaa_engine::phone::{PhonesView, RouteState};
use alpaa_ui::{
    ActiveTheme, Button, Icon, IconButton, IconName, IconSize, StyledExt, TextSize, radius, size,
    space,
};
use gpui::{
    AnyElement, Context, Entity, EventEmitter, InteractiveElement, IntoElement, ParentElement,
    Render, StatefulInteractiveElement, Styled, Subscription, Task, Window, div,
    prelude::FluentBuilder,
};

use crate::model::{Change, Model};
pub(crate) use crate::phone_code::{Modules, painted};
use crate::strings as s;

/// With the code shown this long and no phone having loaded the page, the page says what may
/// stand in the way (another network, the system's firewall).
const NO_PAGE_AFTER: Duration = Duration::from_secs(15);

pub enum PhoneEvent {
    Close,
    /// The user asked for a code to connect another phone: the pairing follows.
    Another,
}

/// What the page shows, from the phones' view.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Shown<'a> {
    /// The code is being made (the identity the first time, the token, the route listening): a
    /// moment, in the code's own place.
    Preparing,
    /// The code to scan: what it opens.
    Code(&'a str),
    /// The local route listens, but this PC has no address on a network.
    NoNetwork,
    /// A phone used the code.
    Paired,
    /// This process does not host the engine: no phone can join it.
    Unavailable,
}

pub(crate) fn shown(v: &PhonesView) -> Shown<'_> {
    if v.loaded && !v.hosting {
        return Shown::Unavailable;
    }
    if v.paired_now.is_some() {
        return Shown::Paired;
    }
    if let Some(url) = &v.pairing {
        return Shown::Code(url);
    }
    if v.lan == RouteState::On && v.lan_at.is_none() {
        return Shown::NoNetwork;
    }
    Shown::Preparing
}

pub struct PhonePage {
    model: Entity<Model>,
    /// The page's scroll, for the middle button's autoscroll.
    /// Allocated once with the view (an `Rc` the area and autoscroll share): one made at each
    /// drawing would be another each frame.
    scroll: gpui::ScrollHandle,
    /// The page shows a code although phones are paired: opened with none paired, or the user
    /// asked for another. Else it lists the paired phones (`opened`).
    more: bool,
    code: Option<Modules>,
    /// The code has been shown long enough with no page loaded to say what may block it.
    no_page: bool,
    /// Counts `NO_PAGE_AFTER` from the code's showing; dropped (cancelled) with the code.
    _no_page: Option<Task<()>>,
    _subs: Vec<Subscription>,
}

impl EventEmitter<PhoneEvent> for PhonePage {}

impl PhonePage {
    pub fn new(model: Entity<Model>, cx: &mut Context<Self>) -> Self {
        // The page's one subscription, kept as long as the page lives.
        let subs = vec![cx.subscribe(&model, |this: &mut PhonePage, model, ch, cx| {
            if *ch == Change::Phones {
                // A copy: `follow` needs the context while it reads the view (a few short
                // strings, once per change of the phones).
                let view = model.read(cx).phones.clone();
                this.follow(&view, cx);
                cx.notify();
            }
        })];
        PhonePage {
            model,
            scroll: gpui::ScrollHandle::new(),
            more: true,
            code: None,
            no_page: false,
            _no_page: None,
            _subs: subs,
        }
    }

    /// The page opens: a code at once while no phone is paired, else the phones and a button for
    /// another.
    pub fn opened(&mut self, cx: &mut Context<Self>) {
        self.more = self.model.read(cx).phones.phones.is_empty();
        self.scroll.set_offset(gpui::Point::default());
        cx.notify();
    }

    /// The page wants a code (the pairing open while it shows).
    pub fn wants_code(&self) -> bool {
        self.more
    }

    /// Encodes the code again only when its address changed; counts the time it stays shown.
    fn follow(&mut self, view: &PhonesView, cx: &mut Context<Self>) {
        match &view.pairing {
            Some(url) if self.code.as_ref().is_none_or(|c| c.of != *url) => {
                let first = self.code.is_none();
                self.code = Modules::encode(url);
                if first {
                    self.no_page = false;
                    self._no_page = Some(cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(NO_PAGE_AFTER).await;
                        let _ = this.update(cx, |this, cx| {
                            this.no_page = true;
                            cx.notify();
                        });
                    }));
                }
            }
            Some(_) => {}
            None => {
                self.code = None;
                self.no_page = false;
                self._no_page = None;
            }
        }
    }
}

impl PhonePage {
    /// The paired phones, then "Connect another phone": what the foot's phone icon opens.
    fn render_list(&self, view: &PhonesView, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(space::S2)
            .children(view.phones.iter().map(|phone| {
                div()
                    .flex()
                    .items_center()
                    .gap(space::S3)
                    .px(space::S4)
                    .py(space::S3)
                    .rounded(radius::MD)
                    .bg(theme.bg_surface)
                    .child(
                        Icon::new(IconName::Smartphone)
                            .size(IconSize::Md)
                            .color(theme.text_muted),
                    )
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
            }))
            .child(
                div().pt(space::S2).flex().child(
                    Button::new("phone-more", s::phone_another())
                        .primary()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.more = true;
                            cx.emit(PhoneEvent::Another);
                            cx.notify();
                        })),
                ),
            )
            .into_any_element()
    }

    /// The code, or what stands in its place, with the line under it.
    fn render_code(&self, view: &PhonesView, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let relay = self.model.read(cx).engine.phone_config().relay;
        let state = shown(view);
        let (light, dark) = if theme.is_dark() {
            (theme.text, theme.bg_app)
        } else {
            (theme.bg_app, theme.text)
        };
        let paired = state == Shown::Paired;
        let tile = div()
            .size(size::QR_CODE)
            .flex_none()
            .rounded(radius::LG)
            .overflow_hidden()
            .map(|d| match (&state, &self.code) {
                (Shown::Code(_), Some(code)) => d.child(painted(code, light, dark, radius::LG)),
                (Shown::Paired, _) => d
                    .bg(theme.bg_surface)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        Icon::new(IconName::Check)
                            .size(IconSize::Lg)
                            .color(theme.success),
                    ),
                (other, _) => d
                    .bg(theme.bg_surface)
                    .flex()
                    .items_center()
                    .justify_center()
                    .p(space::S6)
                    .text_scale(TextSize::Sm)
                    .text_color(theme.text_muted)
                    .text_center()
                    .child(match other {
                        Shown::NoNetwork => s::phone_no_network(),
                        Shown::Unavailable => s::phone_unavailable(),
                        _ => s::phone_preparing(),
                    }),
            });
        // The relay off and the code shown from this PC: it turns on from here, in one click.
        let offer_relay =
            !relay && !paired && !view.pairing_on_relay && !matches!(state, Shown::Unavailable);
        let below = if paired {
            s::phone_paired()
        } else if view.pairing_on_relay {
            // The page comes from the relay's host: nothing to wait for on this PC.
            s::phone_relay_app()
        } else if self.no_page && !view.page_served && matches!(state, Shown::Code(_)) {
            s::phone_no_page()
        } else if relay {
            s::phone_anywhere()
        } else {
            s::phone_same_network()
        };
        div()
            .w_full()
            .flex()
            .flex_col()
            .items_center()
            .gap(space::S4)
            .child(tile)
            .child(
                div()
                    .w_full()
                    .text_scale(TextSize::Md)
                    .text_color(if paired { theme.text } else { theme.text_muted })
                    .child(below),
            )
            .when(offer_relay, |d| {
                d.child(
                    div().w_full().flex().child(
                        Button::new("phone-relay-on", s::phone_relay_turn_on())
                            .ghost()
                            .small()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.model
                                    .read(cx)
                                    .engine
                                    .set_config(|c| c.phone.relay = true);
                                cx.notify();
                            })),
                    ),
                )
            })
            .when(paired, |d| {
                d.child(
                    div()
                        .flex()
                        .gap(space::S3)
                        .child(Button::new("phone-another", s::phone_another()).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.model.read(cx).engine.open_pairing();
                            }),
                        ))
                        .child(
                            Button::new("phone-done", s::phone_done())
                                .primary()
                                .on_click(cx.listener(|_, _, _, cx| cx.emit(PhoneEvent::Close))),
                        ),
                )
            })
            .into_any_element()
    }
}

impl Render for PhonePage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // A copy: the parts below borrow the context for their buttons (a few phones, short
        // strings, once per frame of the page).
        let view = self.model.read(cx).phones.clone();
        let listing = !self.more && !view.phones.is_empty() && view.paired_now.is_none();
        let (head, body) = if let Some(asking) = &view.asking {
            let engine = &self.model.read(cx).engine;
            (
                s::phone_scan(),
                div()
                    .w_full()
                    .child(crate::workspace::asking_card(asking, engine, cx))
                    .into_any_element(),
            )
        } else if listing {
            (s::phones_list_head(), self.render_list(&view, cx))
        } else {
            (s::phone_scan(), self.render_code(&view, cx))
        };
        let theme = cx.theme();
        // The title bar names the page: the sentence takes the header's place, so the code fits
        // whole in the smallest window.
        let header = div()
            .w_full()
            .flex()
            .items_start()
            .gap(space::S4)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_scale(TextSize::Md)
                    .text_color(theme.text_muted)
                    .child(head),
            )
            .child(
                IconButton::new("close-phone", IconName::X, s::close())
                    .shortcut("escape")
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(PhoneEvent::Close))),
            );
        div()
            .id("phone-page")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .autoscroll(&self.scroll)
            .scrollbar("phone-bar", &self.scroll)
            .child(
                div()
                    .w_full()
                    .flex()
                    .justify_center()
                    .px(space::S6)
                    .py(space::S6)
                    .child(
                        div()
                            .w(size::PAGE_NARROW)
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(space::S4)
                            .child(header)
                            .child(body),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_follows_the_pairing() {
        let mut v = PhonesView {
            hosting: true,
            ..PhonesView::default()
        };
        assert_eq!(shown(&v), Shown::Preparing, "the route not listening yet");
        v.lan = RouteState::On;
        assert_eq!(
            shown(&v),
            Shown::NoNetwork,
            "listening, but no address to give"
        );
        v.lan_at = Some("192.168.1.20:24567".into());
        assert_eq!(shown(&v), Shown::Preparing);
        v.pairing = Some("http://192.168.1.20:24567/#v=1".into());
        assert_eq!(shown(&v), Shown::Code("http://192.168.1.20:24567/#v=1"));
        v.pairing = None;
        v.paired_now = Some("key".into());
        assert_eq!(shown(&v), Shown::Paired, "the token spent: the phone is in");
        v.loaded = true;
        v.hosting = false;
        assert_eq!(shown(&v), Shown::Unavailable, "a window that does not host");
    }
}
