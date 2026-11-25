//! A text field's context menu, in the order of the system's own fields: Undo, Redo; Cut, Copy,
//! Paste (and Paste as plain text where a paste takes more than text, the composer joining a
//! picture or a file), Delete, Unfold where the field holds a folded paste; Select all. At the
//! pointer on a right click, under the caret on Shift+F10 or the Menu key. Each item runs the
//! field's own action, as its key does, so what catches a key's action (the composer's paste)
//! catches the item's too. The clipboard is not read to open it (reading a picture's bytes on the
//! UI thread would stall a frame): only the forms it names are asked (`probe_clipboard`, which
//! opens nothing), so a paste that would take nothing is dimmed, as in the system's fields.

use std::rc::Rc;
use std::sync::OnceLock;

use gpui::{Action, Context, MouseDownEvent, Pixels, Point, Window, point};

use super::TextArea;
use super::keymap::{
    Copy, Cut, Delete, Paste, PastePlain, REDO_KEYS, Redo, SelectAll, ShowContextMenu, Undo,
    UnfoldPiece,
};
use crate::components::menu::{MenuEntry, MenuItem};
use crate::components::pointer_menu::PointerMenu;
use crate::focus::note_pointer;
use crate::strings::{Word, word};

/// An item of a text field's menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldAction {
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    PastePlain,
    /// Deletes the selection.
    Delete,
    /// Unfolds the folded paste beside the caret (or every one).
    Unfold,
    SelectAll,
}

/// What a field's menu offers, given the field.
#[derive(Clone, Copy, Debug, Default)]
pub struct FieldState {
    /// An edit can be undone, or redone.
    pub undo: bool,
    pub redo: bool,
    /// Some text is selected.
    pub selected: bool,
    /// The field holds no text.
    pub empty: bool,
    /// A paste in this field takes more than text (the composer joins a picture or a file).
    pub rich: bool,
    /// The field holds a folded paste (a piece).
    pub pieces: bool,
    /// What the clipboard names.
    pub clip: Pastable,
}

/// What the system's clipboard names, asked as a field's menu opens, without reading it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Pastable {
    /// Text.
    pub text: bool,
    /// Something a paste joins rather than writes (a file, an image, a page).
    pub more: bool,
}

static PROBE: OnceLock<fn() -> Pastable> = OnceLock::new();

/// Who tells what the clipboard names (the app, from the system's forms). Without it, a paste is
/// always offered. Set once; what is set after is left.
pub fn probe_clipboard(probe: fn() -> Pastable) {
    let _ = PROBE.set(probe);
}

/// The items of a field's menu, in their order, each with whether it can run now (an item that
/// cannot is shown dimmed, so the menu keeps its shape).
pub fn field_actions(s: FieldState) -> Vec<(FieldAction, bool)> {
    // Built once per opening: nine items at most.
    let mut items = Vec::with_capacity(9);
    items.extend([
        (FieldAction::Undo, s.undo),
        (FieldAction::Redo, s.redo),
        (FieldAction::Cut, s.selected),
        (FieldAction::Copy, s.selected),
        (FieldAction::Paste, s.clip.text || (s.rich && s.clip.more)),
    ]);
    if s.rich {
        items.push((FieldAction::PastePlain, s.clip.text));
    }
    items.push((FieldAction::Delete, s.selected));
    if s.pieces {
        items.push((FieldAction::Unfold, true));
    }
    items.push((FieldAction::SelectAll, !s.empty));
    items
}

impl FieldAction {
    fn label(self) -> &'static str {
        word(match self {
            FieldAction::Undo => Word::Undo,
            FieldAction::Redo => Word::Redo,
            FieldAction::Cut => Word::Cut,
            FieldAction::Copy => Word::Copy,
            FieldAction::Paste => Word::Paste,
            FieldAction::PastePlain => Word::PastePlain,
            FieldAction::Delete => Word::DeleteText,
            FieldAction::Unfold => Word::Unfold,
            FieldAction::SelectAll => Word::SelectAll,
        })
    }

    /// The items a line divides from the next ones, as the system's menus group them: what
    /// undoes, what edits, what selects.
    fn group(self) -> u8 {
        match self {
            FieldAction::Undo | FieldAction::Redo => 0,
            FieldAction::SelectAll => 2,
            _ => 1,
        }
    }

    /// The keys of the same action, as the keymap binds them.
    fn keys(self) -> Option<&'static str> {
        match self {
            FieldAction::Undo => Some("secondary-z"),
            FieldAction::Redo => Some(REDO_KEYS),
            FieldAction::Cut => Some("secondary-x"),
            FieldAction::Copy => Some("secondary-c"),
            FieldAction::Paste => Some("secondary-v"),
            // Bound to Cmd/Ctrl+Shift+V, but three keys do not fit beside its words in a menu.
            FieldAction::PastePlain => None,
            FieldAction::Delete => Some("delete"),
            FieldAction::Unfold => None,
            FieldAction::SelectAll => Some("secondary-a"),
        }
    }

    fn action(self) -> Box<dyn Action> {
        match self {
            FieldAction::Undo => Box::new(Undo),
            FieldAction::Redo => Box::new(Redo),
            FieldAction::Cut => Box::new(Cut),
            FieldAction::Copy => Box::new(Copy),
            FieldAction::Paste => Box::new(Paste),
            FieldAction::PastePlain => Box::new(PastePlain),
            FieldAction::Delete => Box::new(Delete),
            FieldAction::Unfold => Box::new(UnfoldPiece),
            FieldAction::SelectAll => Box::new(SelectAll),
        }
    }
}

impl TextArea {
    /// A paste here takes more than text (the composer joins a picture or a file): the menu then
    /// offers Paste as plain text too.
    pub fn rich_paste(mut self, rich: bool) -> Self {
        self.rich_paste = rich;
        self
    }

    /// A right press on the field: it takes the focus, the caret goes where the press was unless
    /// it fell in the selection, and the menu opens there.
    pub(super) fn right_press(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The pointer leads now: no focus ring for what the menu gives the focus back to.
        note_pointer(window, cx);
        window.focus(&self.focus_handle);
        // Shared: the layout drawn last, read while the buffer changes.
        let layout = self.last_layout.as_ref().map(Rc::clone);
        if let (Some(at), Some(layout)) = (self.content_point(event.position), layout) {
            // On a chip: the chip itself, so Copy, Cut and Unfold act on the paste pressed.
            if let Some(ix) = self.piece_at(at, &layout) {
                // Copied: a range, two offsets.
                let range = self.buffer.pieces()[ix].range.clone();
                self.buffer.set_selection(range.start, range.end);
                self.open_menu(Some(event.position), window, cx);
                return;
            }
            let offset = layout.offset_for_position(at, true);
            let selection = self.buffer.selection();
            if selection.is_empty() || !(selection.start..=selection.end).contains(&offset) {
                self.buffer.move_to(offset);
            }
        }
        self.open_menu(Some(event.position), window, cx);
    }

    pub(super) fn show_context_menu(
        &mut self,
        _: &ShowContextMenu,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let at = self.under_caret();
        self.open_menu(at, window, cx);
    }

    pub(super) fn paste_plain(&mut self, _: &PastePlain, _: &mut Window, cx: &mut Context<Self>) {
        let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else {
            return;
        };
        self.paste_text(&text, cx);
    }

    fn open_menu(
        &mut self,
        at: Option<Point<Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A menu open already goes first: the focus goes back to the field, not to it.
        if let Some(open) = self.menu.take() {
            open.close(window, cx);
        }
        let state = FieldState {
            undo: self.buffer.can_undo(),
            redo: self.buffer.can_redo(),
            selected: !self.buffer.selection().is_empty(),
            empty: self.buffer.is_empty(),
            rich: self.rich_paste,
            pieces: !self.buffer.pieces().is_empty(),
            clip: PROBE.get().map_or(
                Pastable {
                    text: true,
                    more: true,
                },
                |probe| probe(),
            ),
        };
        let items = field_actions(state);
        // The menu owns its entries: the items and a line between two groups.
        let mut entries: Vec<MenuEntry> = Vec::with_capacity(items.len() + 2);
        let mut group = None;
        for (action, can) in items {
            if group.is_some_and(|g| g != action.group()) {
                entries.push(MenuEntry::Separator);
            }
            group = Some(action.group());
            // Cloned: each item gives the focus back to the field before its action runs.
            let focus = self.focus_handle.clone();
            let item = MenuItem::new(action.label())
                .disabled(!can)
                .on_select(move |window, cx| {
                    window.focus(&focus);
                    window.dispatch_action(action.action(), cx);
                });
            entries.push(match action.keys() {
                Some(keys) => item.shortcut(keys).into(),
                None => item.into(),
            });
        }
        self.menu = Some(PointerMenu::open(
            entries,
            at,
            window,
            cx,
            |this, window, cx| {
                if let Some(menu) = this.menu.take() {
                    menu.close(window, cx);
                }
                cx.notify();
            },
        ));
        cx.notify();
    }

    /// The field's menu, while open: drawn by the field's render, outside its key context, so
    /// the field's keys do not act behind it.
    pub(super) fn render_menu(&self) -> Option<gpui::AnyElement> {
        self.menu.as_ref().map(PointerMenu::render)
    }

    /// Just under the caret, in window coordinates: where the keyboard's menu opens.
    fn under_caret(&self) -> Option<Point<Pixels>> {
        let layout = self.last_layout.as_ref()?;
        let bounds = self.last_bounds?;
        let caret = layout.caret_position(self.buffer.head());
        Some(point(
            bounds.left() + caret.x,
            bounds.top() + caret.y - self.scroll_y + layout.line_height,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use FieldAction as A;

    /// Undo and Redo need a step to take, Cut, Copy and Delete a selection, Select all some
    /// text, Paste something the field takes; Paste as plain text shows only where a paste would
    /// take more than text, and needs text.
    #[test]
    fn a_fields_menu_offers_what_can_run() {
        let empty = FieldState {
            empty: true,
            ..FieldState::default()
        };
        assert_eq!(
            field_actions(empty),
            vec![
                (A::Undo, false),
                (A::Redo, false),
                (A::Cut, false),
                (A::Copy, false),
                (A::Paste, false),
                (A::Delete, false),
                (A::SelectAll, false)
            ]
        );
        let text = Pastable {
            text: true,
            more: false,
        };
        let image = Pastable {
            text: false,
            more: true,
        };
        let typed = FieldState {
            undo: true,
            selected: true,
            clip: text,
            ..FieldState::default()
        };
        assert_eq!(
            field_actions(typed),
            vec![
                (A::Undo, true),
                (A::Redo, false),
                (A::Cut, true),
                (A::Copy, true),
                (A::Paste, true),
                (A::Delete, true),
                (A::SelectAll, true)
            ]
        );
        let undone = FieldState {
            undo: false,
            redo: true,
            ..typed
        };
        assert_eq!(
            field_actions(undone)[..2],
            [(A::Undo, false), (A::Redo, true)]
        );
        let composer = FieldState {
            rich: true,
            ..typed
        };
        assert_eq!(
            field_actions(composer)[2..],
            [
                (A::Cut, true),
                (A::Copy, true),
                (A::Paste, true),
                (A::PastePlain, true),
                (A::Delete, true),
                (A::SelectAll, true)
            ]
        );
        assert_eq!(
            field_actions(FieldState {
                clip: image,
                ..composer
            })[4..6],
            [(A::Paste, true), (A::PastePlain, false)],
            "the composer joins an image, which has no text"
        );
        assert_eq!(
            field_actions(FieldState {
                clip: image,
                ..typed
            })[4],
            (A::Paste, false),
            "a field of text alone takes no image"
        );
        let folded = FieldState {
            pieces: true,
            ..composer
        };
        assert_eq!(
            field_actions(folded)[7..],
            [(A::Unfold, true), (A::SelectAll, true)],
            "a folded paste unfolds from the menu, just before Select all"
        );
    }
}
