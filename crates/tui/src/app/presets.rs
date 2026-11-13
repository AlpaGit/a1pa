//! The presets in the terminal (`alpaa_engine::presets`), as the window's settings show them: the
//! palette's "Presets" opens a dialog that lists each one, its name, what it runs and its note;
//! Enter applies the highlighted one, E renames it and changes its note (two lines, Tab between,
//! Enter keeps, Escape leaves them as they were), Delete removes it (Ctrl+Z puts it back), N saves
//! the conversation's choice as a new one. The same engine path as the window: the host's
//! `edit_preset`, `remove_preset`, `put_preset` and `save_preset`.

use crossterm::event::{KeyCode, KeyEvent};

use super::App;
use super::dialog_keys::edit_field;
use super::list::Undo;
use super::overlay::Overlay;
use crate::composer::Composer;
use crate::port::Port;

/// The presets' dialog: the highlighted row, and while one is changed, its two lines.
pub struct PresetsDialog {
    pub sel: usize,
    pub edit: Option<PresetEdit>,
}

/// A preset being changed: the name it had (what the host finds it by), its two lines and the
/// one the keys write in.
pub struct PresetEdit {
    pub was: String,
    pub name: Composer,
    pub when: Composer,
    /// The note's line has the keys (else the name's).
    pub at_when: bool,
}

impl PresetEdit {
    /// The line the keys write in.
    pub fn field_mut(&mut self) -> &mut Composer {
        match self.at_when {
            true => &mut self.when,
            false => &mut self.name,
        }
    }
}

impl<P: Port> App<P> {
    /// Opens the presets' dialog.
    pub(super) fn open_presets(&mut self) {
        self.overlay = Some(Overlay::Presets(PresetsDialog { sel: 0, edit: None }));
    }

    /// A key in the presets' dialog.
    pub(super) fn presets_key(&mut self, k: KeyEvent, ctrl: bool) {
        let n = self.order.presets.len();
        let Some(Overlay::Presets(d)) = &mut self.overlay else {
            return;
        };
        if let Some(e) = &mut d.edit {
            match k.code {
                // Back to the list, the preset as it was.
                KeyCode::Esc => d.edit = None,
                KeyCode::Tab | KeyCode::BackTab => e.at_when = !e.at_when,
                // The wheel sends them too: each goes to its line, never back and forth.
                KeyCode::Up => e.at_when = false,
                KeyCode::Down => e.at_when = true,
                KeyCode::Enter => {
                    // Moved out: the edit ends here.
                    let Some(PresetEdit {
                        was, name, when, ..
                    }) = d.edit.take()
                    else {
                        return;
                    };
                    // Shown at once, by the rule the host follows.
                    alpaa_engine::presets::rename(
                        &mut self.order.presets,
                        &was,
                        &name.text,
                        &when.text,
                    );
                    self.port.edit_preset(&was, name.text, when.text);
                }
                _ => {
                    edit_field(e.field_mut(), k, ctrl);
                }
            }
            return;
        }
        match k.code {
            KeyCode::Esc => self.overlay = None,
            KeyCode::Char('n' | 'N') if !ctrl => {
                self.port.save_preset(self.current.as_deref());
                self.said_line = Some(alpaa_engine::presets::preset_saved_here().into());
            }
            KeyCode::Enter if n == 0 => self.overlay = None,
            _ if n == 0 => {}
            KeyCode::Up => d.sel = d.sel.min(n - 1).saturating_sub(1),
            KeyCode::Down | KeyCode::Tab => d.sel = (d.sel + 1).min(n - 1),
            KeyCode::Enter => {
                let p = &self.order.presets[d.sel.min(n - 1)];
                // One whose connector is gone is shown, never applied.
                if self.connectors.iter().any(|v| v.config.id == p.connector) {
                    // Owned: the name outlives the borrow of the list.
                    let name = p.name.clone();
                    self.overlay = None;
                    self.apply_preset(&name);
                }
            }
            KeyCode::Char('e' | 'E') if !ctrl => {
                let p = &self.order.presets[d.sel.min(n - 1)];
                d.edit = Some(PresetEdit {
                    // Owned: what the host finds it by, while its name is changed.
                    was: p.name.clone(),
                    // Owned: the lines edited, a copy of each (two short texts).
                    name: Composer::with(&p.name),
                    when: Composer::with(&p.when),
                    at_when: false,
                });
            }
            KeyCode::Delete | KeyCode::Backspace => {
                let at = d.sel.min(n - 1);
                // Owned: the name travels to the host.
                let name = self.order.presets[at].name.clone();
                // The host says what it removed and where: the undo puts back that, never a copy
                // a second old (renamed in the window meanwhile).
                let Some(gone) = self.port.remove_preset(&name) else {
                    return;
                };
                self.order.presets.retain(|p| p.name != name);
                if let Some(Overlay::Presets(d)) = &mut self.overlay {
                    d.sel = at.min(self.order.presets.len().saturating_sub(1));
                }
                // Removals in a row are undone together, while the first is still offered.
                let mut kept = match self.undo.take() {
                    Some((Undo::Preset(kept), at)) if self.now.duration_since(at) < super::UNDO => {
                        kept
                    }
                    other => {
                        self.undo = other;
                        Vec::new()
                    }
                };
                kept.push(gone);
                self.undo = Some((Undo::Preset(kept), self.now));
            }
            _ => {}
        }
    }
}
