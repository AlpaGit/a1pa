//! A tool-set change waits for the host's branch before opening it.

use alpaa_engine::conversations::Meta;

use super::App;
use crate::port::Port;

impl<P: Port> App<P> {
    pub fn python_only(&self) -> bool {
        self.current
            .as_deref()
            .and_then(|id| self.meta(id))
            .is_some_and(|m| m.python_only)
    }

    pub(super) fn continue_with_python(&mut self, python_only: bool) {
        if self.python_only() == python_only {
            return;
        }
        if let Some(id) = self.current.as_deref() {
            if self.python_switches.contains(id) || self.meta(id).is_none_or(|m| m.room.is_some()) {
                return;
            }
            // Owned while the port's asynchronous reply is outstanding.
            self.python_switches.insert(id.to_owned());
            self.port.continue_with_python(id, python_only);
        }
    }

    pub(super) fn python_continued(&mut self, from: String, made: Option<Box<Meta>>) {
        self.python_switches.remove(&from);
        let Some(meta) = made else {
            self.said_line = Some(alpaa_engine::python::said::failed().into());
            return;
        };
        let meta = *meta;
        // The id is needed after the metadata moves into the terminal's list.
        let id = meta.id.clone();
        if let Some(old) = self.list.iter_mut().find(|old| old.id == id) {
            *old = meta;
        } else {
            self.list.insert(0, meta);
        }
        if self.current.as_deref() == Some(&from) {
            self.select(&id);
        }
    }

    pub fn python_codex(&self) -> bool {
        self.pick().is_some_and(|pick| {
            self.connectors.iter().any(|connector| {
                connector.config.id == pick.connector
                    && connector.config.kind == alpaa_engine::config::ConnectorKind::ChatgptAccount
            })
        })
    }
}
