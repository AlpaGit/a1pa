//! A connector's own settings (docs/CONNECTORS.md §1.5): a label and a line for each setting, the
//! keys that move between them under. On a screen too short for it all, the line with the keys
//! alone.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::overlay::{Shown, dialog as frame, field};
use crate::app::{InstanceDialog, InstanceField};
use crate::{texts, theme, wrap};

/// A line's label, and what it says while it is empty.
fn label(d: &InstanceDialog, f: InstanceField) -> (&'static str, &'static str) {
    match f {
        InstanceField::Program if d.account => {
            (texts::instance_program(), texts::instance_program_empty())
        }
        InstanceField::Program if d.address => {
            (texts::instance_address(), texts::instance_address_empty())
        }
        InstanceField::Program => (texts::instance_command(), texts::instance_command_empty()),
        InstanceField::Folder => (texts::instance_folder(), texts::instance_folder_empty()),
        InstanceField::Args => (texts::instance_args(), texts::instance_args_empty()),
        InstanceField::Env => (texts::instance_env(), texts::instance_env_empty()),
        InstanceField::Models => (texts::instance_models(), texts::instance_models_empty()),
    }
}

pub fn dialog(f: &mut Frame, area: Rect, d: &InstanceDialog) -> Shown {
    let fields = d.fields();
    let rows = fields.len() * 2 + 1;
    // Allocated: the title with the connector's name, once a drawing.
    let title = texts::instance_entry().replace("{name}", &d.name);
    let room = frame(f, area, 64, rows, &title);
    let a = room.area;
    if (a.height as usize) < rows {
        // Too short for it all: the line with the keys, so what is typed shows.
        let at = Rect::new(a.x, a.y, a.width, 1);
        field(f, at, d.field(d.at), label(d, d.at).1);
        return (room.rect, Vec::new());
    }
    for (k, which) in fields.iter().enumerate() {
        let y = a.y + 2 * k as u16;
        let text = Line::from(Span::styled(
            wrap::truncate(label(d, *which).0, a.width as usize),
            theme::faint(),
        ));
        f.buffer_mut().set_line(a.x, y, &text, a.width);
    }
    let hint = Line::from(Span::styled(
        wrap::truncate(texts::instance_hint(), a.width as usize),
        theme::faint(),
    ));
    f.buffer_mut()
        .set_line(a.x, a.y + 2 * fields.len() as u16, &hint, a.width);
    // The line with the keys is drawn last: it holds the cursor.
    // Allocated: five lines at most, once a drawing.
    let mut order: Vec<(usize, InstanceField)> = fields.iter().copied().enumerate().collect();
    order.sort_by_key(|(_, which)| *which == d.at);
    for (k, which) in order {
        let at = Rect::new(a.x, a.y + 2 * k as u16 + 1, a.width, 1);
        field(f, at, d.field(which), label(d, which).1);
    }
    (room.rect, Vec::new())
}
