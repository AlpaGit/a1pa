//! Context menus in a side question's answers: code and links use the conversation's same
//! actions. A selection instead offers copy, quote in the question, and search. Shift+F10 and
//! the Menu key open that selection's menu unless the question's field has its own selection.

use alpaa_ui::markdown::{LinkWay, clear_selection};
use alpaa_ui::{IconName, Markdown, MenuEntry, MenuItem, Pointed, PointerMenu};
use gpui::{App, ClipboardItem, Context, Entity, Focusable, Pixels, Point, WeakEntity, Window};

use super::{SideChatEvent, SideChatView};
use crate::strings as s;
use crate::thread::element_menu;

/// Both a click and the link's menu use the window's existing browser choice (the other one for
/// a middle click or Cmd/Ctrl held), after this entity's update has ended: opening the browser
/// can close this dialog in turn.
pub(super) fn reply_link(
    view: WeakEntity<SideChatView>,
) -> impl Fn(&str, LinkWay, &mut Window, &mut App) + 'static {
    move |url, way, window, cx| {
        // Owned by the deferred event; neither the click's URL nor the view is borrowed by it.
        let url = url.to_owned();
        // Weak handle: a closed dialog must not be kept alive by a link.
        let view = view.clone();
        window.defer(cx, move |_, cx| {
            view.update(cx, |_, cx| cx.emit(SideChatEvent::OpenLink(url, way)))
                .ok();
        });
    }
}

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

    /// What the rendered answer noted: the selection wins, otherwise code or link actions.
    pub(super) fn right_press(
        &mut self,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(pointed) = alpaa_ui::pointed(at) else {
            return;
        };
        alpaa_ui::focus::note_pointer(window, cx);
        match pointed {
            Pointed::Selection(text) => {
                // Owned: the selection's items outlive the rendered answer's borrow.
                self.open_selection_menu(Some(at), text.to_string(), window, cx);
            }
            pointed @ (Pointed::Code(_) | Pointed::Link(_)) => {
                self.open_elements_menu(Some(at), std::slice::from_ref(&pointed), window, cx);
            }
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
            _ if self
                .input
                .read(cx)
                .focus_handle(cx)
                .contains_focused(window, cx) =>
            {
                cx.propagate()
            }
            _ => {
                let focused = self.answer_focus.iter().find_map(|(at, focus)| {
                    if !focus.contains_focused(window, cx) {
                        return None;
                    }
                    // Shared only while extracting targets; positioning keeps the stable row id.
                    self.answers
                        .get(at)
                        .cloned()
                        .or_else(|| {
                            self.chat(cx)
                                .filter(|chat| chat.live_of(*at).is_some())
                                .map(|_| self.live.clone())
                        })
                        .map(|answer| (*at, answer))
                });
                let Some((at, answer)) = focused else {
                    cx.propagate();
                    return;
                };
                let targets = element_menu::targets(answer.read(cx).source());
                if targets.is_empty() {
                    cx.propagate();
                    return;
                }
                cx.stop_propagation();
                self.menu_answer = Some(at);
                self.open_elements_menu(None, &targets, window, cx);
            }
        }
    }

    fn open_elements_menu(
        &mut self,
        at: Option<Point<Pixels>>,
        targets: &[Pointed],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(open) = self.menu.take() {
            open.close(window, cx);
        }
        // Owned by the opened menu; text remains shared with the pointed target or parsed answer.
        let mut entries = Vec::new();
        for target in targets {
            let text = match target {
                Pointed::Code(text) | Pointed::Link(text) => text,
                Pointed::Selection(_) => continue,
            };
            if !entries.is_empty() {
                entries.push(MenuEntry::Separator);
            }
            for action in element_menu::actions(target) {
                // Shared until selected, without copying the full code block for each action.
                let text = text.clone();
                let open = reply_link(cx.entity().downgrade());
                entries.push(element_menu::entry(
                    *action,
                    text,
                    at.is_none(),
                    // The menu's "Open link" goes the usual way.
                    move |url, window, cx| open(url, LinkWay::Usual, window, cx),
                ));
            }
        }
        self.menu_selection = false;
        self.menu = Some(PointerMenu::open(entries, at, window, cx, |this, w, cx| {
            if let Some(menu) = this.menu.take() {
                menu.close(w, cx);
            }
            this.menu_answer = None;
            cx.notify();
        }));
        cx.notify();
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
        self.menu_selection = true;
        // A row id survives the live Markdown being replaced by its finished answer.
        self.menu_answer = self.held_answer(cx).and_then(|(answer, _)| {
            self.answers
                .iter()
                .find_map(|(at, md)| (*md == answer).then_some(*at))
                .or_else(|| {
                    (answer == self.live)
                        .then(|| self.questions.last().map(|(at, _)| *at))
                        .flatten()
                })
        });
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
                this.menu_answer = None;
                cx.notify();
            },
        ));
        cx.notify();
    }
}
