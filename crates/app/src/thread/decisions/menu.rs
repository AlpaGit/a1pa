//! The menu of words selected in a decision's card (a right click on them, Shift+F10 or the Menu
//! key): copy them, or quote them in the message being written, as for a reply's.

use alpaa_ui::markdown::{QuoteSelection, held_selection};
use alpaa_ui::{IconName, MenuEntry, MenuItem, Pointed, PointerMenu};
use gpui::{ClipboardItem, Context, Pixels, Point, Window};

use crate::strings as s;
use crate::thread::ThreadView;

impl ThreadView {
    /// A right press in the decisions' block: on words selected in a card, their menu.
    pub(super) fn card_right_press(
        &mut self,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(Pointed::Selection(text)) = alpaa_ui::pointed(at) else {
            return;
        };
        alpaa_ui::focus::note_pointer(window, cx);
        // Owned: the menu's items outlive the card's borrow.
        self.open_card_menu(at, text.to_string(), window, cx);
    }

    /// Shift+F10 or the Menu key with words selected in a card: their menu, under the
    /// selection's end. False when no card holds the window's selection.
    pub(in crate::thread) fn open_card_menu_by_keys(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(held) = held_selection(cx).filter(|held| self.cards.holds(held)) else {
            return false;
        };
        let (text, at) = {
            let md = held.read(cx);
            (md.selected_text(), md.selection_end())
        };
        let (Some(text), Some(at)) = (text, at) else {
            return false;
        };
        self.open_card_menu(at, text, window, cx);
        true
    }

    fn open_card_menu(
        &mut self,
        at: Point<Pixels>,
        text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(open) = self.cards.menu.take() {
            open.close(window, cx);
        }
        let copy = MenuItem::new(s::copy())
            .icon(IconName::Copy)
            .shortcut("secondary-c")
            .on_select(move |_, cx| {
                // Copied: the item may be chosen again while its words stay with the menu.
                cx.write_to_clipboard(ClipboardItem::new_string(text.clone()))
            });
        // The window's own quote: the composer of this pane takes the words selected.
        let quote = MenuItem::new(s::menu_quote())
            .icon(IconName::TextQuote)
            .shortcut(crate::actions::QUOTE_KEYS)
            .on_select(|window, cx| window.dispatch_action(Box::new(QuoteSelection), cx));
        // The menu owns its two items.
        let entries: Vec<MenuEntry> = vec![copy.into(), quote.into()];
        self.cards.menu = Some(PointerMenu::open(
            entries,
            Some(at),
            window,
            cx,
            |this: &mut ThreadView, window, cx| {
                if let Some(menu) = this.cards.menu.take() {
                    menu.close(window, cx);
                }
                cx.notify();
            },
        ));
        cx.notify();
    }
}
