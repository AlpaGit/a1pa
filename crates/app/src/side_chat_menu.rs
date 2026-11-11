//! The menu of text selected in a side question's answers (AGENTS.md §3: keyboard first): a right
//! click on the selection opens it at the pointer; Shift+F10 and the Menu key open it under the
//! answer that holds it, unless the question's field holds a selection of its own (then the
//! field's menu opens, as anywhere). It copies, quotes in the question being written, or searches
//! the conversations for the words.

use alpaa_ui::markdown::clear_selection;
use alpaa_ui::{IconName, Markdown, MenuEntry, MenuItem, Pointed, PointerMenu};
use gpui::{ClipboardItem, Context, Entity, Pixels, Point, Window};

use super::{SideChatEvent, SideChatView};
use crate::strings as s;

/// What the selection's menu does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SelectionAction {
    Copy,
    Quote,
    Search,
}

/// The selection's items, in their order: what can be done with words selected beside the
/// conversation (asking aside is where they already are).
pub(super) const SELECTION_ACTIONS: [SelectionAction; 3] = [
    SelectionAction::Copy,
    SelectionAction::Quote,
    SelectionAction::Search,
];

impl SideChatView {
    /// The answer of this dialog that holds the window's selection, with the words selected.
    pub(super) fn held_answer(&self, cx: &gpui::App) -> Option<(Entity<Markdown>, String)> {
        let held = alpaa_ui::markdown::held_selection(cx)?;
        let mine = self.live == held || self.answers.values().any(|md| *md == held);
        if !mine {
            return None;
        }
        let text = held.read(cx).selected_text()?;
        Some((held, text))
    }

    /// A right press in the answers: on the selection (as the answer noted it), its menu.
    pub(super) fn right_press(
        &mut self,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(Pointed::Selection(text)) = alpaa_ui::pointed(at) {
            alpaa_ui::focus::note_pointer(window, cx);
            // Owned: the menu's items act on the words after the selection may have moved on.
            self.open_selection_menu(Some(at), text.to_string(), window, cx);
        }
    }

    /// Shift+F10 or the Menu key: the menu of the selection held here, under its end, unless the
    /// field has its own selection (its menu, then: the key goes on to it).
    pub(super) fn key_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let field = self.input.read(cx).selection();
        match self.held_answer(cx) {
            Some((held, text)) if field.is_empty() => {
                cx.stop_propagation();
                let at = held.read(cx).selection_end();
                self.open_selection_menu(at, text, window, cx);
            }
            _ => cx.propagate(),
        }
    }

    fn open_selection_menu(
        &mut self,
        at: Option<Point<Pixels>>,
        text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(open) = self.menu.take() {
            open.close(window, cx);
        }
        let weak = cx.entity().downgrade();
        // The menu owns its items, each the words it acts on and a handle back (three per
        // opening).
        let entries: Vec<MenuEntry> = SELECTION_ACTIONS
            .into_iter()
            .map(|action| {
                let (text, weak) = (text.clone(), weak.clone());
                let (label, icon, keys) = match action {
                    SelectionAction::Copy => (s::copy(), IconName::Copy, Some("secondary-c")),
                    SelectionAction::Quote => (
                        s::menu_quote(),
                        IconName::TextQuote,
                        Some(crate::actions::QUOTE_KEYS),
                    ),
                    SelectionAction::Search => {
                        (s::menu_search_conversations(), IconName::Search, None)
                    }
                };
                let item = MenuItem::new(label).icon(icon);
                let item = match keys {
                    Some(keys) => item.shortcut(keys),
                    None => item,
                };
                item.on_select(move |window, cx| match action {
                    SelectionAction::Copy => {
                        cx.write_to_clipboard(ClipboardItem::new_string(text.clone()))
                    }
                    SelectionAction::Quote => {
                        weak.update(cx, |this, cx| this.quote(&text, window, cx))
                            .ok();
                        clear_selection(cx);
                    }
                    SelectionAction::Search => {
                        // Owned by the event: the palette's field takes the words.
                        weak.update(cx, |_, cx| cx.emit(SideChatEvent::Search(text.clone())))
                            .ok();
                    }
                })
                .into()
            })
            .collect();
        self.menu = Some(PointerMenu::open(
            entries,
            at,
            window,
            cx,
            |this: &mut SideChatView, window, cx| {
                if let Some(menu) = this.menu.take() {
                    menu.close(window, cx);
                }
                cx.notify();
            },
        ));
        cx.notify();
    }
}
