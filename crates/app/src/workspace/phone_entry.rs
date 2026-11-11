//! "Connect your phone" at the foot of the list (docs/MOBILE.md §4): the real QR code, small but
//! read by a camera held close, while no phone is paired; a click shows it larger (the phone's
//! page). The code exists only while the row is there in a window shown and active, and changes
//! every few minutes (`follow_pairing`). A phone that spent it waits for the user's click: the
//! card "A phone wants to connect" takes the row's place, Accept its main action, Refuse beside
//! it. It takes neither the focus nor the Enter key: only a click answers it (AGENTS.md §3). In a
//! short window the row keeps to one line, like the others of the foot: the code waits on the
//! phone's page, and the conversations keep their room.

use std::sync::Arc;

use alpaa_engine::Engine;
use alpaa_engine::config::ENTRY_PHONE;
use alpaa_engine::phone::PhonesView;
use alpaa_ui::{
    ActiveTheme, Button, Icon, IconName, IconSize, MenuEntry, MenuItem, OneLine, PointerMenu,
    StyledExt, TextSize, radius, size, space,
};
use gpui::{
    AnyElement, App, Context, InteractiveElement, IntoElement, MouseButton, ParentElement, Pixels,
    Point, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder,
};

use super::notice::Undoable;
use super::row_menu::RowMenu;
use super::{Page, Workspace};
use crate::phone::{Modules, blurred, painted};
use crate::strings as s;

/// Whether the foot's code opens the local route as soon as the row shows, or only after a first
/// click on it: the first time the route listens, the system's firewall may ask about it, a
/// question nobody asked for on a fresh install. Once clicked, or once this PC opened a pairing
/// before (`PhonesView::known`), the code shows with the row.
const OPEN_ON_SIGHT: bool = false;

impl Workspace {
    /// The list shows: a wide window and a narrow one each keep their own choice.
    pub(super) fn list_open(&self) -> bool {
        if self.narrow {
            self.sidebar_narrow
        } else {
            self.sidebar
        }
    }

    /// What the foot shows of the phones now.
    pub(super) fn phone_foot(&self, cx: &App) -> PhoneFoot {
        let model = self.model.read(cx);
        phone_foot(
            &model.phones,
            model.engine.entry_hidden(ENTRY_PHONE),
            self.list_open(),
            self.phone_reveal,
            self.viewport.height < size::SHORT_WINDOW,
        )
    }

    /// The phones changed: the small code follows the address the engine gives (encoded once
    /// per address), and the pairing whether the row still has its place.
    pub(super) fn follow_phones(&mut self, cx: &mut Context<Self>) {
        let model = self.model.read(cx);
        match &model.phones.pairing {
            Some(url) if self.phone_code.as_ref().is_none_or(|c| c.of != *url) => {
                self.phone_code = Modules::encode(url);
            }
            Some(_) => {}
            None => self.phone_code = None,
        }
        self.follow_pairing(cx);
    }

    /// A click on the row: a code still blurred shows in place (the pairing opens now), a live
    /// one opens larger.
    fn phone_row_clicked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.phone_foot(cx).row == Some(true) {
            self.show(Page::Phone, window, cx);
        } else {
            self.phone_reveal = true;
            self.follow_pairing(cx);
            cx.notify();
        }
    }

    /// The menu of the foot's phone row (`ENTRY_PHONE`), at the pointer: "Hide".
    pub(super) fn open_entry_menu(
        &mut self,
        entry: &'static str,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(open) = self.row_menu.take() {
            open.menu.close(window, cx);
        }
        let weak = cx.entity().downgrade();
        // The menu owns its one item.
        let entries: Vec<MenuEntry> = vec![
            MenuItem::new(s::entry_hide())
                .icon(IconName::EyeOff)
                .on_select(move |_, cx| {
                    weak.update(cx, |this, cx| this.hide_entry(entry, cx)).ok();
                })
                .into(),
        ];
        let menu = PointerMenu::open(
            entries,
            Some(at),
            window,
            cx,
            |this: &mut Workspace, window, cx| this.close_row_menu(window, cx),
        );
        self.row_menu = Some(RowMenu {
            // Owned: the menu's family, compared with the rows' (a few bytes, once per opening).
            root: format!("entry:{entry}"),
            menu,
        });
        cx.notify();
    }

    /// Hides a foot row at once, with Undo; the palette shows it again later.
    pub(super) fn hide_entry(&mut self, entry: &'static str, cx: &mut Context<Self>) {
        self.model.read(cx).engine.hide_entry(entry, true);
        // Paired: the icon beside Settings is what goes.
        let text = match self.phone_foot(cx).icon {
            true => s::entry_hidden_phone_icon(),
            false => s::entry_hidden_phone(),
        };
        self.notify(text, Some(Undoable::Entry(entry)), cx);
        // The settings change comes back as an event too; the code goes now.
        self.follow_pairing(cx);
        cx.notify();
    }

    /// A right click on a foot row: its menu, where the pointer is.
    pub(super) fn entry_menu_listener(
        &self,
        entry: &'static str,
        cx: &mut Context<Self>,
    ) -> impl Fn(&gpui::MouseDownEvent, &mut Window, &mut App) + 'static {
        cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
            cx.stop_propagation();
            alpaa_ui::focus::note_pointer(window, cx);
            this.open_entry_menu(entry, event.position, window, cx)
        })
    }

    /// The card of a phone waiting for the user's answer: in the foot, unless the phone's page
    /// shows it.
    pub(super) fn render_phone_asking(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.page == Page::Phone || !self.phone_foot(cx).asking {
            return None;
        }
        // A copy: the card's buttons borrow the context while it is read (a key and a name).
        let asking = self.model.read(cx).phones.asking.clone()?;
        Some(
            div()
                .mx(space::S3)
                .mb(space::S2)
                .child(asking_card(&asking, &self.model.read(cx).engine, cx))
                .into_any_element(),
        )
    }

    /// The foot's phone row, while it has its place.
    pub(super) fn render_phone_row(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        // The page shows the code larger: one code at a time.
        if self.page == Page::Phone {
            return None;
        }
        let foot = self.phone_foot(cx);
        if foot.line {
            return Some(self.render_phone_line(cx));
        }
        let live = foot.row?;
        // A copy of the theme: the row's listeners borrow the context below (a few colors).
        let theme = cx.theme().clone();
        let (light, dark) = if theme.is_dark() {
            (theme.text, theme.bg_app)
        } else {
            (theme.bg_app, theme.text)
        };
        let code = self
            .phone_code
            .as_ref()
            .filter(|_| live && self.model.read(cx).phones.pairing.is_some());
        // The code's place, kept while it is made: nothing moves when it comes.
        let tile = div()
            .relative()
            .size(size::QR_SMALL)
            .flex_none()
            .rounded(radius::MD)
            .overflow_hidden()
            .bg(theme.bg_surface)
            .when_some(code, |d, code| {
                d.child(painted(code, light, dark, radius::MD))
            })
            .when(!live, |d| {
                d.child(blurred(light, dark, radius::MD)).child(
                    // The word over the blur: what a click does.
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            div()
                                .px(space::S3)
                                .py(space::S1)
                                .rounded(radius::MD)
                                .bg(theme.bg_raised)
                                .text_scale(TextSize::Sm)
                                .text_color(theme.text)
                                .child(s::phone_reveal()),
                        ),
                )
            });
        Some(
            div()
                .id("phone-entry")
                .mx(space::S3)
                .mb(space::S2)
                .p(space::S2)
                .rounded(radius::LG)
                .flex()
                .items_center()
                .gap(space::S3)
                .cursor_pointer()
                .hover(|d| d.bg(theme.bg_hover))
                .child(tile)
                .child(entry_words(
                    s::phone_entry_title(),
                    if live {
                        s::phone_entry_body()
                    } else {
                        s::phone_reveal_body()
                    },
                    cx,
                ))
                .on_mouse_down(
                    MouseButton::Right,
                    self.entry_menu_listener(ENTRY_PHONE, cx),
                )
                .on_click(cx.listener(|this, _, window, cx| this.phone_row_clicked(window, cx)))
                .into_any_element(),
        )
    }
}

/// What the foot shows of the phones.
// Copy: three flags, read once per frame where the foot is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct PhoneFoot {
    /// The card of a phone waiting for the user's answer.
    pub asking: bool,
    /// The row "Connect your phone", and whether its code is live (else blurred, until a click).
    pub row: Option<bool>,
    /// The same row on one line, without its code (a short window): a click opens the page.
    pub line: bool,
    /// The small phone icon beside Settings.
    pub icon: bool,
}

/// The foot from the phones' view: the row while no phone is paired, live once clicked
/// (`revealed`) or once this PC paired before; the icon in its place after; nothing of either
/// when the user hid them, nor where this process does not host the engine. The card of a phone
/// waiting shows whatever the rest says: it is the answer to what the user started. In a
/// `short` window, the row is one line without its code.
pub(super) fn phone_foot(
    v: &PhonesView,
    hidden: bool,
    list_open: bool,
    revealed: bool,
    short: bool,
) -> PhoneFoot {
    let ours = v.loaded && v.hosting && !hidden;
    let asking = v.asking.is_some();
    let placed = ours && list_open && v.phones.is_empty() && !asking;
    PhoneFoot {
        asking,
        row: (placed && !short).then_some(OPEN_ON_SIGHT || revealed || v.known),
        line: placed && short,
        icon: ours && !v.phones.is_empty(),
    }
}

/// A foot row's title and line under it, wrapped within the row's width, never past the list's
/// edge.
pub(super) fn entry_words(title: &'static str, body: &'static str, cx: &App) -> gpui::Div {
    let theme = cx.theme();
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(space::S1)
        .child(
            div()
                .w_full()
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
}

/// "A phone wants to connect": its name, Refuse, and Accept as the main action. Clicks only:
/// nothing here takes the focus or the Enter key (AGENTS.md §3).
pub(crate) fn asking_card(
    asking: &alpaa_engine::phone::AskingPhone,
    engine: &Arc<Engine>,
    cx: &App,
) -> gpui::Div {
    let theme = cx.theme();
    // Owned by the click handlers, which outlive this frame's borrow (a 43-character key and a
    // share of the engine each, once per frame while a phone waits).
    let (yes, no) = (asking.key.clone(), asking.key.clone());
    let (e_yes, e_no) = (Arc::clone(engine), Arc::clone(engine));
    // The name the phone gives (a few bytes, copied for the line), or a fixed text.
    let name: gpui::SharedString = asking
        .name
        .as_deref()
        .filter(|n| !n.is_empty())
        .map_or_else(
            || s::phone_asking_unnamed().into(),
            |n| n.to_string().into(),
        );
    div()
        .p(space::S3)
        .rounded(radius::LG)
        .bg(theme.bg_surface)
        .flex()
        .flex_col()
        .gap(space::S2)
        .child(
            div()
                .flex()
                .items_start()
                .gap(space::S2)
                .text_scale(TextSize::Md)
                .text_color(theme.text)
                .child(
                    Icon::new(IconName::Smartphone)
                        .size(IconSize::Md)
                        .color(theme.text_muted),
                )
                // Wraps within the card: the whole question is read.
                .child(div().flex_1().min_w_0().child(s::phone_asking_title())),
        )
        .child(
            div()
                .text_scale(TextSize::Sm)
                .text_color(theme.text_muted)
                .child(OneLine::new(name)),
        )
        .child(
            div()
                .flex()
                .justify_end()
                .gap(space::S2)
                .child(
                    Button::new("phone-refuse", s::phone_refuse())
                        .ghost()
                        .small()
                        .on_click(move |_, _, _| e_no.answer_phone(&no, false)),
                )
                .child(
                    Button::new("phone-accept", s::phone_accept())
                        .primary()
                        .small()
                        .on_click(move |_, _, _| e_yes.answer_phone(&yes, true)),
                ),
        )
}

#[cfg(test)]
mod tests {
    use alpaa_engine::phone::{AskingPhone, PhoneView};

    use super::*;

    #[test]
    fn the_row_shows_blurred_until_a_click_and_gives_way_to_the_icon_once_paired() {
        let mut v = PhonesView {
            loaded: true,
            hosting: true,
            ..PhonesView::default()
        };
        let foot =
            |v: &PhonesView, hidden, open, revealed| phone_foot(v, hidden, open, revealed, false);
        assert_eq!(
            foot(&v, false, true, false).row,
            Some(false),
            "a fresh install: blurred"
        );
        assert_eq!(foot(&v, false, true, true).row, Some(true), "clicked: live");
        assert_eq!(foot(&v, false, false, true).row, None, "the list folded");
        let short = phone_foot(&v, false, true, true, true);
        assert!(
            short.line && short.row.is_none(),
            "a short window: one line, no code held"
        );
        assert_eq!(foot(&v, true, true, true), PhoneFoot::default(), "hidden");
        v.known = true;
        assert_eq!(
            foot(&v, false, true, false).row,
            Some(true),
            "paired here before: live at once"
        );
        v.asking = Some(AskingPhone {
            key: "k".into(),
            name: None,
        });
        let asked = foot(&v, true, true, true);
        assert!(
            asked.asking && asked.row.is_none(),
            "the card takes the row's place"
        );
        v.asking = None;
        v.phones.push(PhoneView {
            key: "k".into(),
            since: 1,
            online: false,
        });
        let paired = foot(&v, false, true, false);
        assert_eq!(
            (paired.row, paired.icon),
            (None, true),
            "the icon after pairing"
        );
        assert!(!foot(&v, true, true, false).icon);
        v.hosting = false;
        assert!(
            !foot(&v, false, true, false).icon,
            "no phone joins a client"
        );
    }
}
