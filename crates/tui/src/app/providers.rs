//! The providers, one row each, as the window's settings list them (docs/CONNECTORS.md §1.6):
//! the ones set up first, then the others in their groups, each row's one action run by Enter
//! (connect, sign in, sign in again, update, add a server of this machine or an agent, a
//! service's key in the server dialog).

use alpaa_engine::providers::{self, Action, Machine, ProviderId, Row};
use crossterm::event::{KeyCode, KeyEvent};

use super::{App, Overlay};
use crate::port::Port;

/// The dialog of the providers: its highlighted row, and the providers set up while it is
/// open, which keep their place until it opens again (the cursor stays on what it was on).
#[derive(Default)]
pub struct Providers {
    pub sel: usize,
    pub stayed: Vec<ProviderId>,
    /// The connectors whose program was looked at since the dialog opened: once each.
    pub asked: Vec<String>,
    /// The programs' diagnostic asked (Ctrl+D): it shows at the dialog's foot for the row
    /// highlighted, read as it comes. A program not found shows it anyway.
    pub diagnostic: bool,
    /// The most lines the foot took since the dialog opened: it keeps them, so the rows above
    /// it do not move as the highlight goes from one row to another.
    pub foot: std::cell::Cell<usize>,
}

/// Whether `row` is an already set-up account provider with no repair action pending, so Enter
/// adds another account of its kind.
pub fn addable_account(row: &Row) -> Option<alpaa_engine::config::ConnectorKind> {
    if row.action.is_some() || !row.set_up() {
        return None;
    }
    providers::entry(&row.id).and_then(|e| e.account)
}

/// Whether Enter runs row `row`'s action here: installing a CLI and pasting a key are the
/// window's, and an agent from nothing or an account's details have no dialog here; a set-up
/// account provider with no pending repair adds another account.
pub fn provider_runs(row: &Row) -> bool {
    match &row.action {
        Some(Action::Install(_) | Action::NewKey(_)) => false,
        None => addable_account(row).is_some(),
        Some(Action::Open) => matches!(row.id, ProviderId::Server(_) | ProviderId::OwnServer(None)),
        Some(_) => true,
    }
}

impl<P: Port> App<P> {
    /// Opens the providers' dialog, a program not found looked at at once.
    pub(super) fn open_providers(&mut self) {
        self.overlay = Some(Overlay::Providers(Providers::default()));
        self.follow_seen();
    }

    /// The rows, in the settings' order.
    pub fn provider_rows(&self) -> Vec<Row> {
        let machine = Machine {
            found: self.found.as_deref(),
            ..Machine::default()
        };
        let stayed = match &self.overlay {
            Some(Overlay::Providers(p)) => p.stayed.as_slice(),
            _ => &[],
        };
        providers::placed(providers::list(&self.connectors, &machine), stayed)
    }

    /// A key in the providers' dialog.
    pub(super) fn providers_key(&mut self, k: KeyEvent, ctrl: bool) {
        let n = self.provider_rows().len();
        let Some(Overlay::Providers(p)) = &mut self.overlay else {
            return;
        };
        match k.code {
            KeyCode::Up => p.sel = p.sel.saturating_sub(1),
            KeyCode::Down | KeyCode::Tab => p.sel = (p.sel + 1).min(n.saturating_sub(1)),
            KeyCode::Home => p.sel = 0,
            KeyCode::End => p.sel = n.saturating_sub(1),
            KeyCode::Enter => {
                let sel = p.sel;
                self.provider_enter(sel);
            }
            KeyCode::Esc => self.overlay = None,
            KeyCode::Char('d') if ctrl => p.diagnostic = !p.diagnostic,
            KeyCode::Char(_) if !ctrl => self.type_in_composer(k),
            _ => {}
        }
        self.follow_seen();
    }

    /// The highlighted provider's programs (an account's CLI, an agent's command) looked at once
    /// since the dialog opened, while their diagnostic is asked (Ctrl+D) or one was not found
    /// (nothing is started to read it): it shows at the dialog's foot.
    pub(super) fn follow_seen(&mut self) {
        let rows = self.provider_rows();
        let Some(Overlay::Providers(p)) = &self.overlay else {
            return;
        };
        let Some(row) = rows.get(p.sel) else {
            return;
        };
        // Owned: the ids asked, kept by the dialog past the rows' borrow.
        let ask: Vec<String> = row
            .connectors
            .iter()
            .filter_map(|&i| self.connectors.get(i))
            .filter(|v| alpaa_engine::providers::seen::has_program(&v.config))
            .filter(|v| p.diagnostic || alpaa_engine::providers::seen::missing(v))
            .map(|v| v.config.id.clone())
            .filter(|id| !p.asked.contains(id))
            .collect();
        for id in &ask {
            self.port.program_seen(id);
        }
        if let Some(Overlay::Providers(p)) = &mut self.overlay {
            p.asked.extend(ask);
        }
    }

    /// Runs row `sel`'s action; a row whose action is none stays as it is.
    fn provider_enter(&mut self, sel: usize) {
        let rows = self.provider_rows();
        let Some(row) = rows.get(sel) else {
            return;
        };
        let Some(action) = &row.action else {
            if let Some(kind) = addable_account(row) {
                self.overlay = None;
                self.port.add_account(kind);
            }
            return;
        };
        // A provider about to be set up keeps its place while the dialog is open.
        let set_up = row.set_up();
        if !set_up
            && matches!(action, Action::AddLocal(_) | Action::AddAgent(_))
            && let Some(Overlay::Providers(p)) = &mut self.overlay
            && !p.stayed.contains(&row.id)
        {
            // Copied: the dialog remembers which provider keeps its place.
            p.stayed.push(row.id.clone());
        }
        match action {
            Action::Connect(kind) | Action::SignIn(kind) => {
                self.overlay = None;
                self.port.add_account(*kind);
            }
            Action::Reconnect(id) => {
                // Copied: the login owns the connector it signs in.
                let cfg = self
                    .connectors
                    .iter()
                    .find(|v| &v.config.id == id)
                    .map(|v| v.config.clone());
                if let Some(cfg) = cfg {
                    self.port.login(cfg);
                }
            }
            Action::Apart(id) => self.port.sign_in_apart(id),
            Action::Update(id) => self.port.update_cli(id),
            Action::InstallAgent(id) => self.port.install_agent(id),
            Action::AddLocal(id) => {
                if let Some(p) = alpaa_engine::servers::preset(id) {
                    self.add_server(Some(p), p.protocol, p.base_url.to_string(), String::new());
                }
            }
            Action::AddAgent(id) => {
                let k = alpaa_engine::agents::PRESETS
                    .iter()
                    .position(|p| p.id == *id);
                if let Some(k) = k {
                    self.add_agent(k);
                }
            }
            // A service's key and address, or a server from nothing: the server dialog.
            Action::Open => match &row.id {
                ProviderId::Server(id) => {
                    let preset = alpaa_engine::servers::preset(id);
                    self.overlay = Some(Overlay::Server(super::server::ServerDialog::with(preset)));
                }
                ProviderId::OwnServer(None) => {
                    self.overlay = Some(Overlay::Server(super::server::ServerDialog::with(None)));
                }
                _ => {}
            },
            // Installing a CLI and pasting an API key are the window's: the row says how.
            Action::Install(_) | Action::NewKey(_) => {}
        }
    }
}
