//! The user's MCP servers, in a dialog as in the window's settings (`alpaa_engine::user_mcp`):
//! each with where it was set up, its state and how it is reached; Enter or Space turns the one
//! highlighted off or on again. The list is read on the host when the dialog opens and after
//! each change (`Msg::Mcp`), each read numbered so an earlier answer never undoes a change just
//! made.

use alpaa_engine::user_mcp::State;
use crossterm::event::{KeyCode, KeyEvent};

use super::App;
use super::overlay::Overlay;
use crate::port::Port;

pub struct McpDialog {
    pub sel: usize,
}

impl<P: Port> App<P> {
    pub(super) fn open_mcp(&mut self) {
        self.mcp = None;
        self.read_mcp();
        self.overlay = Some(Overlay::Mcp(McpDialog { sel: 0 }));
    }

    /// Asks the host for the servers of the conversation shown, under a new number.
    fn read_mcp(&mut self) {
        self.mcp_asked += 1;
        self.port.read_mcp(self.current.as_deref(), self.mcp_asked);
    }

    pub(super) fn mcp_key(&mut self, k: KeyEvent, ctrl: bool) {
        let n = self.mcp.as_ref().map_or(0, |l| l.servers.len());
        let Some(Overlay::Mcp(d)) = &mut self.overlay else {
            return;
        };
        d.sel = d.sel.min(n.saturating_sub(1));
        let sel = d.sel;
        match k.code {
            KeyCode::Up => d.sel = sel.saturating_sub(1),
            KeyCode::Down | KeyCode::Tab => d.sel = (sel + 1).min(n.saturating_sub(1)),
            KeyCode::Esc => self.overlay = None,
            KeyCode::Enter | KeyCode::Char(' ') => {
                let Some(list) = self.mcp.as_mut() else {
                    return;
                };
                let Some(server) = list.servers.get_mut(sel) else {
                    return;
                };
                let off = server.state != State::Off;
                // Shown at once; the host's word on the state follows.
                server.state = match off {
                    true => State::Off,
                    false => State::Waiting,
                };
                // The conversation the list was read for, whose folders found it.
                self.port.set_mcp_off(list.of.as_deref(), &server.name, off);
                self.read_mcp();
            }
            KeyCode::Char(_) if !ctrl => self.type_in_composer(k),
            _ => {}
        }
    }
}
