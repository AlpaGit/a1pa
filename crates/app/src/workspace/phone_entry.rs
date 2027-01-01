//! The phone at the foot of the list (docs/MOBILE.md §4): its icon in the foot's row, which opens
//! the phone's page, where the code shows (the code lives only while that page shows it,
//! `view::follow_pairing`). A phone that spent the code waits for the user's click: the card "A
//! phone wants to connect" shows above the foot's row, Accept its main action, Refuse beside it.
//! It takes neither the focus nor the Enter key: only a click answers it (AGENTS.md §3).

use std::sync::Arc;

use alpaa_engine::Engine;
use alpaa_engine::config::{ENTRY_MACHINE, ENTRY_PHONE};
use alpaa_engine::phone::PhonesView;
use alpaa_ui::{
    ActiveTheme, Button, Icon, IconName, IconSize, MenuEntry, MenuItem, OneLine, PointerMenu,
    StyledExt, TextSize, radius, space,
};
use gpui::{
    AnyElement, App, Context, IntoElement, ParentElement, Pixels, Point, Styled, Window, div,
};

use super::notice::Undoable;
use super::row_menu::RowMenu;
use super::{Page, Workspace};
use crate::strings as s;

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
        phone_foot(&model.phones, model.engine.entry_hidden(ENTRY_PHONE))
    }

    /// The phones changed: the pairing follows (a page that wanted the code, a phone that asks).
    pub(super) fn follow_phones(&mut self, cx: &mut Context<Self>) {
        self.follow_pairing(cx);
    }

    /// The menu of a foot row (`ENTRY_PHONE`, `ENTRY_MACHINE`), at the pointer: "Hide".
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
        let said = match entry {
            ENTRY_MACHINE => s::meter_hidden(),
            _ => s::entry_hidden_phone_icon(),
        };
        self.notify(said, Some(Undoable::Entry(entry)), cx);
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
}

/// What the foot shows of the phones.
// Copy: two flags, read once per frame where the foot is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct PhoneFoot {
    /// The card of a phone waiting for the user's answer.
    pub asking: bool,
    /// The phone's icon in the foot's row, paired or not.
    pub icon: bool,
}

/// The foot from the phones' view: the icon, unless the user hid it or this process does not
/// host the engine. The card of a phone waiting shows whatever the rest says: it is the answer
/// to what the user started.
pub(super) fn phone_foot(v: &PhonesView, hidden: bool) -> PhoneFoot {
    PhoneFoot {
        asking: v.asking.is_some(),
        icon: v.loaded && v.hosting && !hidden,
    }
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
    use alpaa_engine::phone::AskingPhone;

    use super::*;

    /// The icon shows, paired or not, where this process hosts the engine and the user did not
    /// hide it; the card of a phone waiting shows even then.
    #[test]
    fn the_foot_shows_the_phone_where_it_hosts_and_the_card_of_one_asking() {
        let mut v = PhonesView {
            loaded: true,
            hosting: true,
            ..PhonesView::default()
        };
        assert!(phone_foot(&v, false).icon);
        assert!(!phone_foot(&v, true).icon, "hidden");
        v.asking = Some(AskingPhone {
            key: "k".into(),
            name: None,
        });
        assert!(phone_foot(&v, true).asking);
        v.hosting = false;
        assert!(!phone_foot(&v, false).icon, "no phone joins a client");
    }
}
