//! The lines picked on the page of a file's lines: a click, Shift and a click, the arrows and
//! Shift with them; what they read, copied.

use alpaa_ui::TextSize;
use gpui::{ClipboardItem, Context, ScrollStrategy};

use super::Slot;
use crate::git_panel::diff::draw::Row;
use crate::git_panel::diff::{Body, DiffView};

impl DiffView {
    /// The lines picked, first to last (rows of the lines read).
    pub(in crate::git_panel::diff) fn picked(&self) -> Option<(usize, usize)> {
        self.pick.map(|(a, h)| (a.min(h), a.max(h)))
    }

    /// A click on line row `k`: it is picked, or with Shift the lines from the one picked to it.
    pub(in crate::git_panel::diff) fn click_line(
        &mut self,
        k: usize,
        shift: bool,
        cx: &mut Context<Self>,
    ) {
        self.pick = match (shift, self.pick) {
            (true, Some((anchor, _))) => Some((anchor, k)),
            _ => Some((k, k)),
        };
        cx.notify();
    }

    /// Escape: the lines picked are let go; whether there were any (else Escape closes the page).
    pub fn drop_pick(&mut self, cx: &mut Context<Self>) -> bool {
        let had = self.pick.take().is_some();
        if had {
            cx.notify();
        }
        had
    }

    /// The lines picked, as they read in the diff (their sign and their text), to copy.
    pub fn picked_text(&self) -> Option<String> {
        let (first, last) = self.picked()?;
        let Body::Rows(drawn) = &self.body else {
            return None;
        };
        // Allocated: the text copied, once per copy.
        let mut out = String::new();
        for r in drawn.rows.get(first..=last)? {
            if let Row::Line { text, .. } = r {
                out.push_str(text);
                out.push('\n');
            }
        }
        Some(out)
    }

    /// Up and Down move the line cursor (from the first line in view, the first time), Shift with
    /// them the far end of the lines picked; the list follows it.
    pub fn step_line(&mut self, up: bool, extend: bool, cx: &mut Context<Self>) {
        let Body::Rows(drawn) = &self.body else {
            return;
        };
        // Allocated: the line rows' places, once per key.
        let lines: Vec<usize> = (0..drawn.rows.len()).filter(|k| self.is_line(*k)).collect();
        if lines.is_empty() {
            return self.line(up, cx);
        }
        let next = match self.pick {
            None => {
                // The first line in view: the slot at the list's top, and the first line from it.
                let row = TextSize::Sm.line_height();
                let top = (-self.offset_y() / row).floor().max(0.) as usize;
                let from = self
                    .slots
                    .get(top..)
                    .unwrap_or(&[])
                    .iter()
                    .find_map(|s| match s {
                        Slot::Row(k) if self.is_line(*k) => Some(*k),
                        _ => None,
                    });
                from.unwrap_or(lines[0])
            }
            Some((_, head)) => {
                let at = lines.iter().position(|k| *k == head).unwrap_or(0);
                let to = if up {
                    at.saturating_sub(1)
                } else {
                    (at + 1).min(lines.len() - 1)
                };
                lines[to]
            }
        };
        self.pick = match (extend, self.pick) {
            (true, Some((anchor, _))) => Some((anchor, next)),
            _ => Some((next, next)),
        };
        self.pick_seen = true;
        if let Some(slot) = self.slot_of(next) {
            self.scroll.scroll_to_item(slot, ScrollStrategy::Center);
        }
        cx.notify();
    }

    /// Ctrl+C: the lines picked copied, as they read in the diff; whether there were any.
    pub fn copy_picked(&self, cx: &mut Context<Self>) -> bool {
        match self.picked_text() {
            Some(text) if !text.is_empty() => {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
                true
            }
            _ => false,
        }
    }
}
