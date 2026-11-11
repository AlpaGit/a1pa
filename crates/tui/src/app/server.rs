//! A server of the user's own, added from the terminal (docs/CONNECTORS.md §1.3): a service
//! chosen among the presets (or none), then its address, key and protocol; Enter adds it, and
//! its models are read from it at once, as in the window.

use alpaa_engine::config::Protocol;
use alpaa_engine::servers::{PRESETS, Preset, new_server};
use crossterm::event::{KeyCode, KeyEvent};

use super::App;
use super::dialog_keys::edit_field;
use super::overlay::Overlay;
use crate::composer::Composer;
use crate::port::Port;

/// The dialog: the services, then the server being set up.
#[derive(Default)]
pub struct ServerDialog {
    pub sel: usize,
    pub form: Option<ServerForm>,
}

/// A line of the server being set up, the one with the keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServerField {
    Url,
    Key,
    Protocol,
}

/// The server being set up: its address (filled from the preset), its key and its protocol.
pub struct ServerForm {
    pub preset: Option<&'static Preset>,
    pub url: Composer,
    pub key: Composer,
    pub protocol: Protocol,
    pub at: ServerField,
}

/// The protocols, in the order the arrows go round them.
const PROTOCOLS: [Protocol; 3] = [Protocol::Chat, Protocol::Responses, Protocol::Messages];

/// The dialog's rows: each preset, then a server from nothing.
pub fn rows() -> impl Iterator<Item = Option<&'static Preset>> {
    PRESETS.iter().map(Some).chain([None])
}

impl ServerDialog {
    /// The dialog opened on a preset's fields (None: a server from nothing), as if its row were
    /// chosen: the providers' dialog leads there.
    pub fn with(preset: Option<&'static Preset>) -> ServerDialog {
        let sel = rows().position(|p| p.map(|p| p.id) == preset.map(|p| p.id));
        let mut d = ServerDialog {
            sel: sel.unwrap_or(0),
            form: None,
        };
        d.choose();
        d
    }

    pub fn step(&mut self, by: isize) {
        let n = rows().count() as isize;
        self.sel = (self.sel as isize + by).clamp(0, n - 1) as usize;
    }

    /// The row chosen: its fields, the key's first for a service that takes one.
    fn choose(&mut self) {
        let Some(preset) = rows().nth(self.sel) else {
            return;
        };
        self.form = Some(ServerForm {
            preset,
            url: Composer::with(preset.map_or("", |p| p.base_url)),
            key: Composer::default(),
            protocol: preset.map(|p| p.protocol).unwrap_or_default(),
            at: if preset.is_some_and(|p| !p.local) {
                ServerField::Key
            } else {
                ServerField::Url
            },
        });
    }
}

impl ServerForm {
    /// The line with the keys, where it takes text (the protocol's does not).
    pub(super) fn field_mut(&mut self) -> Option<&mut Composer> {
        match self.at {
            ServerField::Url => Some(&mut self.url),
            ServerField::Key => Some(&mut self.key),
            ServerField::Protocol => None,
        }
    }

    /// The next line (or the one before), round.
    fn step(&mut self, by: isize) {
        let all = [ServerField::Url, ServerField::Key, ServerField::Protocol];
        let at = all.iter().position(|f| *f == self.at).unwrap_or(0) as isize;
        self.at = all[(at + by).rem_euclid(all.len() as isize) as usize];
    }

    /// The next protocol (or the one before), round.
    fn turn(&mut self, by: isize) {
        let at = PROTOCOLS
            .iter()
            .position(|p| *p == self.protocol)
            .unwrap_or(0) as isize;
        self.protocol = PROTOCOLS[(at + by).rem_euclid(PROTOCOLS.len() as isize) as usize];
    }
}

impl<P: Port> App<P> {
    /// A key in the server dialog.
    pub(super) fn server_key(&mut self, k: KeyEvent, ctrl: bool) {
        let Some(Overlay::Server(d)) = &mut self.overlay else {
            return;
        };
        let Some(form) = &mut d.form else {
            match k.code {
                KeyCode::Up => d.step(-1),
                KeyCode::Down | KeyCode::Tab => d.step(1),
                KeyCode::Enter => d.choose(),
                KeyCode::Esc => self.overlay = None,
                _ => {}
            }
            return;
        };
        match k.code {
            KeyCode::Tab | KeyCode::Down => form.step(1),
            KeyCode::BackTab | KeyCode::Up => form.step(-1),
            KeyCode::Esc => d.form = None,
            KeyCode::Enter => {
                if form.url.is_empty() {
                    return;
                }
                let (preset, protocol) = (form.preset, form.protocol);
                let (url, key) = (form.url.take(), form.key.take());
                self.overlay = None;
                self.add_server(preset, protocol, url, key);
            }
            KeyCode::Left | KeyCode::Right | KeyCode::Char(' ')
                if form.at == ServerField::Protocol =>
            {
                form.turn(if k.code == KeyCode::Left { -1 } else { 1 });
            }
            _ => {
                let field = match form.at {
                    ServerField::Url => &mut form.url,
                    ServerField::Key => &mut form.key,
                    ServerField::Protocol => return,
                };
                edit_field(field, k, ctrl);
            }
        }
    }

    /// Adds the agent of preset `k`: the engine opens it at once, to read what it offers (the
    /// picker says so on its row, as for a server).
    pub(super) fn add_agent(&mut self, k: usize) {
        let Some(preset) = alpaa_engine::agents::PRESETS.get(k) else {
            return;
        };
        let taken = |id: &str| self.connectors.iter().any(|v| v.config.id == id);
        if let Some(c) = alpaa_engine::agents::new_agent(Some(preset), taken, None) {
            self.port.add_connector(c);
        }
    }

    /// Adds the server: the engine reads its models at once (the picker says so on its row).
    pub(super) fn add_server(
        &mut self,
        preset: Option<&'static Preset>,
        protocol: Protocol,
        url: String,
        key: String,
    ) {
        let taken = |id: &str| self.connectors.iter().any(|v| v.config.id == id);
        let mut c = new_server(preset, taken, Some(key), Some(url.trim().to_string()));
        if let Some(s) = c.server.as_mut() {
            s.protocol = protocol;
        }
        self.port.add_connector(c);
    }
}
