//! Keyboard actions and pointer gestures of the `TextArea`.

use gpui::{
    ClipboardItem, Context, Div, InteractiveElement, MouseDownEvent, Pixels, Point,
    ScrollWheelEvent, Window, px,
};

use std::time::Instant;

use super::buffer::EditKind;
use super::keymap::*;
use super::layout::row_for_offset;
use super::{LastEdit, Selecting, TextArea, TextAreaEvent};
use crate::focus::note_pointer;

/// Wires every action of the keymap to its handler.
pub(super) fn bind_actions(div: Div, cx: &mut Context<TextArea>) -> Div {
    div.on_action(cx.listener(TextArea::backspace))
        .on_action(cx.listener(TextArea::delete))
        .on_action(cx.listener(TextArea::delete_word_left))
        .on_action(cx.listener(TextArea::delete_word_right))
        .on_action(cx.listener(TextArea::left))
        .on_action(cx.listener(TextArea::right))
        .on_action(cx.listener(TextArea::up))
        .on_action(cx.listener(TextArea::down))
        .on_action(cx.listener(TextArea::word_left))
        .on_action(cx.listener(TextArea::word_right))
        .on_action(cx.listener(TextArea::home))
        .on_action(cx.listener(TextArea::end))
        .on_action(cx.listener(TextArea::doc_start))
        .on_action(cx.listener(TextArea::doc_end))
        .on_action(cx.listener(TextArea::select_left))
        .on_action(cx.listener(TextArea::select_right))
        .on_action(cx.listener(TextArea::select_up))
        .on_action(cx.listener(TextArea::select_down))
        .on_action(cx.listener(TextArea::select_word_left))
        .on_action(cx.listener(TextArea::select_word_right))
        .on_action(cx.listener(TextArea::select_home))
        .on_action(cx.listener(TextArea::select_end))
        .on_action(cx.listener(TextArea::select_doc_start))
        .on_action(cx.listener(TextArea::select_doc_end))
        .on_action(cx.listener(TextArea::select_all))
        .on_action(cx.listener(TextArea::copy))
        .on_action(cx.listener(TextArea::cut))
        .on_action(cx.listener(TextArea::paste))
        .on_action(cx.listener(TextArea::undo))
        .on_action(cx.listener(TextArea::redo))
        .on_action(cx.listener(TextArea::enter))
        .on_action(cx.listener(TextArea::shift_enter))
        .on_action(cx.listener(TextArea::secondary_enter))
        .on_action(cx.listener(TextArea::escape))
        .on_action(cx.listener(TextArea::show_character_palette))
        .on_action(cx.listener(TextArea::paste_plain))
        .on_action(cx.listener(TextArea::show_context_menu))
        .on_action(cx.listener(TextArea::unfold_action))
}

impl TextArea {
    /// After a change of the text by the user.
    pub(super) fn edited(&mut self, cx: &mut Context<Self>) {
        self.goal_x = None;
        self.autoscroll = true;
        self.pause_blink(cx);
        cx.default_global::<LastEdit>().0 = Some(Instant::now());
        cx.emit(TextAreaEvent::Changed);
        cx.notify();
    }

    /// After a caret or selection move.
    fn moved(&mut self, cx: &mut Context<Self>) {
        self.autoscroll = true;
        self.pause_blink(cx);
        cx.notify();
    }

    /// Moves the caret, or extends the selection, to `offset`. Horizontal moves forget the goal
    /// column; vertical ones set it themselves afterwards.
    fn go(&mut self, offset: usize, select: bool, cx: &mut Context<Self>) {
        if select {
            self.buffer.select_to(offset);
        } else {
            self.buffer.move_to(offset);
        }
        self.goal_x = None;
        self.moved(cx);
    }

    fn backspace(&mut self, _: &Backspace, _: &mut Window, cx: &mut Context<Self>) {
        self.buffer.backspace();
        self.edited(cx);
    }

    fn delete(&mut self, _: &Delete, _: &mut Window, cx: &mut Context<Self>) {
        self.buffer.delete();
        self.edited(cx);
    }

    fn delete_word_left(&mut self, _: &DeleteWordLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.buffer.delete_word_left();
        self.edited(cx);
    }

    fn delete_word_right(&mut self, _: &DeleteWordRight, _: &mut Window, cx: &mut Context<Self>) {
        self.buffer.delete_word_right();
        self.edited(cx);
    }

    fn left(&mut self, _: &Left, _: &mut Window, cx: &mut Context<Self>) {
        let selection = self.buffer.selection();
        let target = if selection.is_empty() {
            self.buffer.prev_grapheme(selection.start)
        } else {
            selection.start
        };
        self.go(target, false, cx);
    }

    fn right(&mut self, _: &Right, _: &mut Window, cx: &mut Context<Self>) {
        let selection = self.buffer.selection();
        let target = if selection.is_empty() {
            self.buffer.next_grapheme(selection.end)
        } else {
            selection.end
        };
        self.go(target, false, cx);
    }

    fn select_left(&mut self, _: &SelectLeft, _: &mut Window, cx: &mut Context<Self>) {
        let target = self.buffer.prev_grapheme(self.buffer.head());
        self.go(target, true, cx);
    }

    fn select_right(&mut self, _: &SelectRight, _: &mut Window, cx: &mut Context<Self>) {
        let target = self.buffer.next_grapheme(self.buffer.head());
        self.go(target, true, cx);
    }

    fn word_left(&mut self, _: &WordLeft, _: &mut Window, cx: &mut Context<Self>) {
        let target = self.buffer.prev_word(self.buffer.head());
        self.go(target, false, cx);
    }

    fn word_right(&mut self, _: &WordRight, _: &mut Window, cx: &mut Context<Self>) {
        let target = self.buffer.next_word(self.buffer.head());
        self.go(target, false, cx);
    }

    fn select_word_left(&mut self, _: &SelectWordLeft, _: &mut Window, cx: &mut Context<Self>) {
        let target = self.buffer.prev_word(self.buffer.head());
        self.go(target, true, cx);
    }

    fn select_word_right(&mut self, _: &SelectWordRight, _: &mut Window, cx: &mut Context<Self>) {
        let target = self.buffer.next_word(self.buffer.head());
        self.go(target, true, cx);
    }

    fn doc_start(&mut self, _: &DocStart, _: &mut Window, cx: &mut Context<Self>) {
        self.go(0, false, cx);
    }

    fn doc_end(&mut self, _: &DocEnd, _: &mut Window, cx: &mut Context<Self>) {
        self.go(self.buffer.len(), false, cx);
    }

    fn select_doc_start(&mut self, _: &SelectDocStart, _: &mut Window, cx: &mut Context<Self>) {
        self.go(0, true, cx);
    }

    fn select_doc_end(&mut self, _: &SelectDocEnd, _: &mut Window, cx: &mut Context<Self>) {
        self.go(self.buffer.len(), true, cx);
    }

    fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        self.buffer.select_all();
        self.goal_x = None;
        self.moved(cx);
    }

    /// Start (`end == false`) or end of the visual row holding the caret.
    fn row_edge(&self, end: bool) -> usize {
        let head = self.buffer.head();
        match self
            .last_layout
            .as_ref()
            .filter(|layout| !layout.placeholder)
        {
            Some(layout) if !layout.rows.is_empty() => {
                let ix = row_for_offset(&layout.rows, head);
                let x = if end { Pixels::MAX } else { px(0.) };
                layout.offset_in_row(ix, x, true)
            }
            _ => {
                let line = self.buffer.line_range_at(head);
                if end { line.end } else { line.start }
            }
        }
    }

    fn home(&mut self, _: &Home, _: &mut Window, cx: &mut Context<Self>) {
        let target = self.row_edge(false);
        self.go(target, false, cx);
    }

    fn end(&mut self, _: &End, _: &mut Window, cx: &mut Context<Self>) {
        let target = self.row_edge(true);
        self.go(target, false, cx);
    }

    fn select_home(&mut self, _: &SelectHome, _: &mut Window, cx: &mut Context<Self>) {
        let target = self.row_edge(false);
        self.go(target, true, cx);
    }

    fn select_end(&mut self, _: &SelectEnd, _: &mut Window, cx: &mut Context<Self>) {
        let target = self.row_edge(true);
        self.go(target, true, cx);
    }

    /// Moves `rows` visual rows up (negative) or down, keeping the goal column. Past the first or
    /// last row, goes to the start or end of the text.
    fn vertical(&mut self, rows: isize, select: bool, cx: &mut Context<Self>) {
        let head = self.buffer.head();
        let Some(layout) = self
            .last_layout
            .clone()
            .filter(|layout| !layout.placeholder && !layout.rows.is_empty())
        else {
            let target = if rows < 0 { 0 } else { self.buffer.len() };
            self.go(target, select, cx);
            return;
        };
        let x = self.goal_x.unwrap_or_else(|| layout.caret_position(head).x);
        let row = row_for_offset(&layout.rows, head) as isize + rows;
        let target = if row < 0 {
            0
        } else if row as usize >= layout.rows.len() {
            self.buffer.len()
        } else {
            layout.offset_in_row(row as usize, x, true)
        };
        if select {
            self.buffer.select_to(target);
        } else {
            self.buffer.move_to(target);
        }
        self.goal_x = Some(x);
        self.moved(cx);
    }

    fn up(&mut self, _: &Up, _: &mut Window, cx: &mut Context<Self>) {
        if self.buffer.is_empty() {
            cx.emit(TextAreaEvent::EditLast);
            return;
        }
        let selection = self.buffer.selection();
        if !selection.is_empty() {
            self.buffer.move_to(selection.start);
        }
        self.vertical(-1, false, cx);
    }

    fn down(&mut self, _: &Down, _: &mut Window, cx: &mut Context<Self>) {
        let selection = self.buffer.selection();
        if !selection.is_empty() {
            self.buffer.move_to(selection.end);
        }
        self.vertical(1, false, cx);
    }

    fn select_up(&mut self, _: &SelectUp, _: &mut Window, cx: &mut Context<Self>) {
        self.vertical(-1, true, cx);
    }

    fn select_down(&mut self, _: &SelectDown, _: &mut Window, cx: &mut Context<Self>) {
        self.vertical(1, true, cx);
    }

    /// The selection to the clipboard, each piece as the text it stands for.
    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if self.buffer.selection().is_empty() {
            // Nothing selected here: the key goes on (text selected in a reply is copied).
            cx.propagate();
        } else {
            // Owned: the clipboard keeps it.
            let selected = self.buffer.selected_full().into_owned();
            cx.write_to_clipboard(ClipboardItem::new_string(selected));
        }
    }

    fn cut(&mut self, _: &Cut, _: &mut Window, cx: &mut Context<Self>) {
        if self.buffer.selection().is_empty() {
            return;
        }
        // Owned: the clipboard keeps it, pieces as the text they stand for.
        let selected = self.buffer.selected_full().into_owned();
        cx.write_to_clipboard(ClipboardItem::new_string(selected));
        self.buffer.insert("", EditKind::Other);
        self.edited(cx);
    }

    fn paste(&mut self, _: &Paste, _: &mut Window, cx: &mut Context<Self>) {
        let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else {
            return;
        };
        let text = normalize_newlines(&text);
        if text.is_empty() {
            return;
        }
        self.buffer.insert(&text, EditKind::Other);
        self.edited(cx);
    }

    fn undo(&mut self, _: &Undo, _: &mut Window, cx: &mut Context<Self>) {
        if self.buffer.undo() {
            self.edited(cx);
        }
    }

    fn redo(&mut self, _: &Redo, _: &mut Window, cx: &mut Context<Self>) {
        if self.buffer.redo() {
            self.edited(cx);
        }
    }

    fn insert_newline(&mut self, cx: &mut Context<Self>) {
        self.buffer.insert("\n", EditKind::Other);
        self.edited(cx);
    }

    fn enter(&mut self, _: &Enter, _: &mut Window, cx: &mut Context<Self>) {
        // Enter during an IME composition commits it; it must not send a half-typed word.
        if self.buffer.marked().is_some() {
            self.buffer.unmark();
            cx.notify();
            return;
        }
        // A chip selected opens with Enter.
        if self.unfold_selected(cx) {
            return;
        }
        if self.submit_on_enter {
            cx.emit(TextAreaEvent::Submit);
        } else {
            self.insert_newline(cx);
        }
    }

    fn shift_enter(&mut self, _: &ShiftEnter, _: &mut Window, cx: &mut Context<Self>) {
        self.insert_newline(cx);
    }

    fn secondary_enter(&mut self, _: &SecondaryEnter, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(TextAreaEvent::Submit);
    }

    fn escape(&mut self, _: &Escape, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(TextAreaEvent::Cancel);
    }

    fn show_character_palette(
        &mut self,
        _: &ShowCharacterPalette,
        window: &mut Window,
        _: &mut Context<Self>,
    ) {
        window.show_character_palette();
    }

    // Pointer ----------------------------------------------------------------------------------

    /// Window position to content position (scroll included).
    pub(super) fn content_point(&self, position: Point<Pixels>) -> Option<Point<Pixels>> {
        let bounds = self.last_bounds?;
        Some(Point::new(
            position.x - bounds.left(),
            position.y - bounds.top() + self.scroll_y,
        ))
    }

    pub(super) fn mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus_handle);
        note_pointer(window, cx);
        let (Some(point), Some(layout)) =
            (self.content_point(event.position), self.last_layout.clone())
        else {
            return;
        };
        match event.click_count {
            // A plain click on a chip unfolds it.
            0 | 1 if !event.modifiers.shift && self.unfold_clicked(point, &layout, cx) => {
                self.selecting = None;
            }
            0 | 1 => {
                let offset = layout.offset_for_position(point, true);
                if event.modifiers.shift {
                    self.buffer.select_to(offset);
                } else {
                    self.buffer.move_to(offset);
                }
                self.selecting = Some(Selecting::Chars);
            }
            2 => {
                let offset = layout.offset_for_position(point, false);
                let word = self.buffer.word_range_at(offset);
                self.buffer.set_selection(word.start, word.end);
                self.selecting = Some(Selecting::Words(word));
            }
            _ => {
                let offset = layout.offset_for_position(point, false);
                let line = self.buffer.line_range_at(offset);
                self.buffer.set_selection(line.start, line.end);
                self.selecting = Some(Selecting::Lines(line));
            }
        }
        self.goal_x = None;
        self.pause_blink(cx);
        cx.notify();
    }

    pub(super) fn mouse_drag(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let (Some(point), Some(layout), Some(mode)) = (
            self.content_point(position),
            self.last_layout.clone(),
            self.selecting.clone(),
        ) else {
            return;
        };
        match mode {
            Selecting::Chars => {
                let offset = layout.offset_for_position(point, true);
                self.buffer.select_to(offset);
            }
            Selecting::Words(origin) | Selecting::Lines(origin) => {
                let offset = layout.offset_for_position(point, false);
                let unit = match self.selecting {
                    Some(Selecting::Lines(_)) => self.buffer.line_range_at(offset),
                    _ => self.buffer.word_range_at(offset),
                };
                // Extend by whole words or lines, always keeping the one first clicked.
                if unit.start < origin.start {
                    self.buffer.set_selection(origin.end, unit.start);
                } else {
                    self.buffer
                        .set_selection(origin.start, unit.end.max(origin.end));
                }
            }
        }
        self.autoscroll = true;
        self.pause_blink(cx);
        cx.notify();
    }

    pub(super) fn mouse_up(&mut self) {
        self.selecting = None;
    }

    /// Scrolls the content; returns false when it cannot move, so the parent scrolls instead.
    pub(super) fn scroll_by(&mut self, event: &ScrollWheelEvent, cx: &mut Context<Self>) -> bool {
        let (Some(layout), Some(bounds)) = (self.last_layout.as_ref(), self.last_bounds) else {
            return false;
        };
        let max = (layout.content_height() - bounds.size.height).max(px(0.));
        if max <= px(0.) {
            return false;
        }
        let delta = event.delta.pixel_delta(layout.line_height).y;
        let scroll = (self.scroll_y - delta).clamp(px(0.), max);
        if scroll == self.scroll_y {
            return false;
        }
        self.scroll_y = scroll;
        cx.notify();
        true
    }
}

/// Clipboard text from Windows uses CRLF; the buffer only knows `\n`.
pub(super) fn normalize_newlines(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

#[cfg(test)]
mod tests {
    use super::normalize_newlines;

    #[test]
    fn pasted_line_breaks_are_normalized() {
        assert_eq!(normalize_newlines("a\r\nb\rc\n"), "a\nb\nc\n");
    }
}
