//! The Agent Client Protocol's registry in the terminal (docs/CONNECTORS.md §1.4): the palette's
//! "Agents of the ACP registry" reads it (one request, on that gesture), then a dialog lists the
//! agents it has for this computer, filtered by what is typed; Enter adds the highlighted one, as
//! the window's settings do (`Engine::add_from_registry`).

use alpaa_engine::agents::registry::Listed;
use crossterm::event::{KeyCode, KeyEvent};

use super::App;
use super::dialog_keys::edit_field;
use super::overlay::Overlay;
use crate::composer::Composer;
use crate::port::Port;

/// The dialog: the list as read (None: being read), the filter, the highlighted row.
#[derive(Default)]
pub struct RegistryDialog {
    pub list: Option<Result<Vec<Listed>, String>>,
    pub filter: Composer,
    pub sel: usize,
}

impl RegistryDialog {
    /// The agents whose name or words hold every word typed, in the registry's order.
    pub fn shown(&self) -> Vec<&Listed> {
        let words: Vec<String> = self
            .filter
            .text
            .split_whitespace()
            .map(str::to_lowercase)
            .collect();
        match &self.list {
            Some(Ok(list)) => list
                .iter()
                .filter(|l| {
                    // Allocated: one line per agent to match, while the dialog filters.
                    let text = format!("{} {}", l.name, l.about.as_deref().unwrap_or_default())
                        .to_lowercase();
                    words.iter().all(|w| text.contains(w.as_str()))
                })
                .collect(),
            _ => Vec::new(),
        }
    }
}

impl<P: Port> App<P> {
    /// Opens the dialog and reads the registry (the user asked).
    pub(super) fn open_registry(&mut self) {
        self.overlay = Some(Overlay::Registry(Box::default()));
        self.port.registry();
    }

    /// The registry read, or why not.
    pub(super) fn registry_came(&mut self, read: Result<Vec<Listed>, String>) {
        if let Some(Overlay::Registry(d)) = &mut self.overlay {
            d.list = Some(read);
            d.sel = 0;
        }
    }

    /// A key in the dialog.
    pub(super) fn registry_key(&mut self, k: KeyEvent, ctrl: bool) {
        let Some(Overlay::Registry(d)) = &mut self.overlay else {
            return;
        };
        let n = d.shown().len();
        match k.code {
            KeyCode::Up => d.sel = d.sel.saturating_sub(1),
            KeyCode::Down | KeyCode::Tab => d.sel = (d.sel + 1).min(n.saturating_sub(1)),
            KeyCode::Esc => self.overlay = None,
            KeyCode::Enter => {
                // Copied: the engine keeps the agent it adds.
                let chosen = d.shown().get(d.sel).map(|l| (*l).clone());
                if let Some(l) = chosen {
                    self.port.add_from_registry(l);
                    // Its row says how its fetch goes, among the providers.
                    self.open_providers();
                }
            }
            _ => {
                if edit_field(&mut d.filter, k, ctrl) {
                    d.sel = 0;
                }
            }
        }
    }
}
