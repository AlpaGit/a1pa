//! Exporting the conversation shown in the terminal (`alpaa_engine::export`), from the palette: a
//! dialog of a few rows, the format (Markdown, JSON), the tool steps or not, then copy (the
//! system's clipboard and the terminal's) or save in the folder the terminal runs in, never over
//! a file already there. The export is made on the host; a line under the composer says it is on
//! its way, then what came of it.

use std::path::PathBuf;

use alpaa_engine::export::{Format, file_name, said};
use crossterm::event::{KeyCode, KeyEvent};

use super::App;
use super::overlay::Overlay;
use crate::port::Port;

/// The dialog's rows, in their order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportRow {
    Format(Format),
    Steps,
    Copy,
    Save,
}

pub const ROWS: [ExportRow; 5] = [
    ExportRow::Format(Format::Markdown),
    ExportRow::Format(Format::Json),
    ExportRow::Steps,
    ExportRow::Copy,
    ExportRow::Save,
];

/// The export's dialog.
pub struct ExportDialog {
    pub format: Format,
    pub steps: bool,
    pub sel: usize,
    /// Where a saved export goes: the folder the terminal runs in, read when the dialog opens
    /// (None: it is gone from under it; the name alone, which the write then refuses).
    pub folder: Option<PathBuf>,
}

impl ExportDialog {
    /// The file a save writes, as the conversation titled `title` names it (before a free name
    /// is found beside a file already there).
    pub fn file(&self, title: &str) -> PathBuf {
        let name = file_name(title, self.format);
        match &self.folder {
            Some(dir) => dir.join(name),
            // Owned: a path from the name alone.
            None => PathBuf::from(name),
        }
    }
}

impl<P: Port> App<P> {
    pub(super) fn open_export(&mut self) {
        if self.current.is_some() {
            self.overlay = Some(Overlay::Export(ExportDialog {
                format: Format::Markdown,
                steps: false,
                // Save, the main action, highlighted at once.
                sel: ROWS.len() - 1,
                folder: std::env::current_dir().ok(),
            }));
        }
    }

    pub(super) fn export_key(&mut self, k: KeyEvent, ctrl: bool) {
        let Some(Overlay::Export(d)) = &mut self.overlay else {
            return;
        };
        match k.code {
            KeyCode::Up => d.sel = d.sel.saturating_sub(1),
            KeyCode::Down | KeyCode::Tab => d.sel = (d.sel + 1).min(ROWS.len() - 1),
            KeyCode::Esc => self.overlay = None,
            KeyCode::Enter | KeyCode::Char(' ') => match ROWS[d.sel.min(ROWS.len() - 1)] {
                ExportRow::Format(f) => d.format = f,
                ExportRow::Steps => d.steps = !d.steps,
                ExportRow::Copy => self.export_now(false),
                ExportRow::Save => self.export_now(true),
            },
            KeyCode::Char(_) if !ctrl => self.type_in_composer(k),
            _ => {}
        }
    }

    /// The title a conversation's export goes under.
    fn export_title(&self, id: &str) -> String {
        self.meta(id)
            .map(|m| alpaa_engine::words::plain(m.title.trim()))
            .filter(|t| !t.is_empty())
            // Owned: one shape with a title read.
            .unwrap_or_else(|| said::export_untitled().to_string())
    }

    /// Asks the host for the export of the conversation shown; the dialog closes, a line says
    /// it is on its way. One at a time: asked again meanwhile, nothing more is asked.
    fn export_now(&mut self, save: bool) {
        let (Some(Overlay::Export(d)), Some(id)) = (&self.overlay, self.current.as_deref()) else {
            return;
        };
        if !self.exporting {
            self.port.export(id, d.format, d.steps, save);
            self.exporting = true;
            // Where it goes, fixed now: the file the dialog showed.
            self.export_file = save.then(|| d.file(&self.export_title(id)));
        }
        self.overlay = None;
    }

    /// The export made on the host: copied, or saved where the dialog said (`save`). None: the
    /// a1pa that is open did not answer; Some(None): the conversation did not open.
    pub(super) fn exported_read(
        &mut self,
        _id: &str,
        _format: Format,
        save: bool,
        text: Option<Option<String>>,
    ) {
        let file = self.export_file.take();
        let text = match text {
            Some(Some(text)) => text,
            Some(None) => return self.export_said(said::export_unread()),
            None => return self.export_said(said::export_no_answer()),
        };
        match (save, file) {
            (true, Some(file)) => self.port.save_conversation(file, text),
            _ => {
                self.exporting = false;
                self.copied = Some(text);
            }
        }
    }

    /// The export written: where, or why not.
    pub(super) fn conversation_saved(&mut self, file: &std::path::Path, error: Option<String>) {
        // Allocated: the line said, once per save.
        let line = match error {
            None => said::export_saved().replace("{file}", &file.display().to_string()),
            Some(why) => said::export_failed().replace("{why}", &why),
        };
        self.export_said(&line);
    }

    /// The export is over: `line` under the composer a moment.
    fn export_said(&mut self, line: &str) {
        self.exporting = false;
        // Owned: the line kept a moment.
        self.worklist_line = Some((line.to_string(), self.now));
    }
}
