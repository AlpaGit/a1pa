//! The mouse and what the terminal pastes (AGENTS.md §3: keyboard first, mouse welcome): a click
//! on a row, a link, an answer, the wheel; a paste lands in the field that takes it.

use std::time::Instant;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

use super::keys::STEP;
use super::overlay::{Overlay, Palette};
use super::{App, Focus};
use crate::port::Port;

impl<P: Port> App<P> {
    pub(super) fn paste(&mut self, text: &str) {
        // A path pasted or dropped in the import's dialog: an export to add, or words to find.
        if let Some(Overlay::Import(p)) = &mut self.overlay {
            p.paste(text);
            return;
        }
        // A key or a variable pasted stays in the dialog's line, never in the draft: where no
        // line takes text (the protocol's, the services' list), it goes nowhere.
        let line = match &mut self.overlay {
            Some(Overlay::Bench(d)) => Some(d.field.as_mut().map(|(_, field)| field)),
            Some(Overlay::Instance(d)) => Some(Some(d.field_mut())),
            Some(Overlay::Presets(d)) => Some(d.edit.as_mut().map(|e| e.field_mut())),
            Some(Overlay::Ready(d)) => Some(d.field_mut()),
            Some(Overlay::SubagentLimits(d)) => Some(d.field.as_mut()),
            Some(Overlay::Server(d)) => Some(d.form.as_mut().and_then(|f| f.field_mut())),
            _ => None,
        };
        if let Some(line) = line {
            if let Some(field) = line {
                field.insert(&text.replace(['\r', '\n'], " "));
            }
            return;
        }
        // The work lists' dialog: in its field or the item's text edited (a list's rules keep
        // their lines), else nowhere: never in the draft behind it.
        if let Some(Overlay::Worklists(d)) = &mut self.overlay {
            let rules = matches!(&d.field, Some((super::Writes::Rules, _)));
            let field = match (&mut d.field, &mut d.form) {
                (Some((_, field)), _) => Some(field),
                (None, Some(form)) => form.fields.get_mut(form.at),
                (None, None) => None,
            };
            if let Some(field) = field {
                match rules {
                    true => field.insert(&text.replace("\r\n", "\n").replace('\r', "\n")),
                    false => field.insert(&text.replace(['\r', '\n'], " ")),
                }
            }
            return;
        }
        // An edit of a message sent keeps its lines.
        if let Some(Overlay::EditSent(d)) = &mut self.overlay {
            d.input
                .insert(&text.replace("\r\n", "\n").replace('\r', "\n"));
            return;
        }
        // A brief keeps its lines, and what is pasted in it is the user's.
        if let Some(Overlay::Fresh(d)) = &mut self.overlay {
            if d.starting.is_none() {
                d.input
                    .insert(&text.replace("\r\n", "\n").replace('\r', "\n"));
                self.typed_in_brief();
            }
            return;
        }
        let field = match &mut self.overlay {
            Some(Overlay::Palette(s)) => {
                s.typed(Instant::now());
                Some(&mut s.input)
            }
            Some(Overlay::Side(d)) => Some(&mut d.input),
            Some(Overlay::Picker(p)) => {
                p.typed(&self.connectors);
                Some(&mut p.filter)
            }
            Some(Overlay::Recall(d)) => {
                d.typed(Instant::now());
                Some(&mut d.filter)
            }
            Some(Overlay::Goto(d)) => {
                d.typed(Instant::now());
                Some(&mut d.filter)
            }
            _ => None,
        };
        if let Some(field) = field {
            // One line: a dialog's field has no other.
            field.insert(&text.replace(['\r', '\n'], " "));
            return;
        }
        let Some(id) = self.current.clone() else {
            return;
        };
        self.overlay = None;
        self.focus = Focus::Composer;
        // Paths of files (a drop), or no text (an image the terminal could not paste): joined.
        if self.paste_files(text) {
            return;
        }
        self.drafts.entry(id.clone()).or_default().insert(text);
        self.typed(&id);
    }

    pub(super) fn mouse(&mut self, m: MouseEvent) {
        let inside = |r: ratatui::layout::Rect| {
            m.column >= r.x && m.column < r.x + r.width && m.row >= r.y && m.row < r.y + r.height
        };
        // A selection in the thread (Ctrl and a click opens a link instead): a drag, a release,
        // a right click that copies it again end here; a release ends it under a dialog too.
        if (self.overlay.is_none() || self.selection.is_some_and(|s| s.held))
            && self.select_mouse(&m)
        {
            return;
        }
        // A dialog takes the mouse while it is there: its rows, the wheel; a click beside it
        // closes it (what is under it is out of reach).
        if self.overlay.is_some() {
            let up = KeyEvent::new(KeyCode::Up, KeyModifiers::NONE);
            let down = KeyEvent::new(KeyCode::Down, KeyModifiers::NONE);
            match m.kind {
                MouseEventKind::ScrollUp => self.overlay_key(up, false),
                MouseEventKind::ScrollDown => self.overlay_key(down, false),
                // Ctrl and a click on one of its links (a side answer's) opens it, as in the
                // thread.
                MouseEventKind::Down(MouseButton::Left)
                    if m.modifiers.contains(KeyModifiers::CONTROL)
                        && let Some((_, url)) =
                            self.areas.links.iter().find(|(r, _)| inside(*r)) =>
                {
                    self.port.open_link(url);
                }
                MouseEventKind::Down(MouseButton::Left) if !inside(self.areas.dialog) => {
                    self.close_dialog();
                }
                MouseEventKind::Down(MouseButton::Left) => {
                    // A place of its own first (the panel's), else its row.
                    let spot = self.areas.dialog_spots.iter().find(|(r, _)| inside(*r));
                    let row = self.areas.dialog_rows.iter().find(|(y, _)| *y == m.row);
                    if let Some(k) = spot.map(|s| s.1).or(row.map(|r| r.1)) {
                        self.dialog_choose(k);
                    }
                }
                _ => {}
            }
            return;
        }
        let in_list = inside(self.areas.list);
        match m.kind {
            MouseEventKind::ScrollUp if in_list => self.list_sel = self.list_sel.saturating_sub(1),
            MouseEventKind::ScrollDown if in_list => {
                let n = self.families().len();
                self.list_sel = (self.list_sel + 1).min(n.saturating_sub(1));
            }
            MouseEventKind::ScrollUp => self.scroll(-STEP),
            MouseEventKind::ScrollDown => self.scroll(STEP),
            // The right button on a row: its conversation, and the palette with what can be done
            // to it (pin, side question, model), the row's menu here.
            MouseEventKind::Down(MouseButton::Right) if in_list => {
                let row = self
                    .areas
                    .rows
                    .iter()
                    .find(|(y, _)| *y == m.row)
                    .map(|(_, id)| id.clone());
                if let Some(id) = row {
                    self.select(&id);
                    self.overlay = Some(Overlay::Palette(Palette::new()));
                }
            }
            // Ctrl and a click on a link opens it, in any terminal (one that opens links itself
            // may take the click first).
            MouseEventKind::Down(MouseButton::Left)
                if m.modifiers.contains(KeyModifiers::CONTROL)
                    && let Some((_, url)) = self.areas.links.iter().find(|(r, _)| inside(*r)) =>
            {
                self.port.open_link(url);
            }
            MouseEventKind::Down(MouseButton::Left) => {
                let row = self
                    .areas
                    .rows
                    .iter()
                    .find(|(y, _)| *y == m.row && in_list)
                    .map(|(_, id)| id.clone());
                if let Some(id) = row {
                    self.overlay = None;
                    self.select(&id);
                }
                // The card's model: its panel.
                if inside(self.areas.model_at) {
                    self.open_panel();
                }
                // A click on one of the card's answers gives it.
                let answer = self
                    .areas
                    .answers
                    .iter()
                    .position(|r| inside(*r) && self.approval().is_some());
                if let Some(k) = answer {
                    self.choice = k;
                    self.answer();
                }
                self.focus = Focus::Composer;
            }
            _ => {}
        }
    }
}
