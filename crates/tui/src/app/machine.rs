//! The agents' processes (`alpaa_engine::machine`), for the user only: a dialog from the palette
//! (each conversation with a process its agents started, as a tree, read again every 2 s while it
//! shows; the arrows pick a conversation, Enter stops its processes), and the machine's memory
//! in use, read every few seconds while the terminal is in front, said on the status line only
//! from `PRESSED` up.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use alpaa_engine::machine::Machine;

use super::{App, Overlay};
use crate::port::Port;

/// How often the dialog reads the processes again while it shows.
const READ_EVERY: Duration = Duration::from_secs(2);
/// How often the machine's memory in use is read.
const LOAD_EVERY: Duration = Duration::from_secs(5);

/// The dialog: the last read (None: none yet), the conversation picked (by its id, whatever
/// order a read comes in), those whose processes the user stopped (faded, Enter does nothing on
/// them, until a read no longer has them or a second one still does), the read asked.
#[derive(Default)]
pub struct MachineDialog {
    pub read: Option<Machine>,
    pub picked: Option<String>,
    pub ending: HashMap<String, u8>,
    asked: Option<Instant>,
    read_at: Option<Instant>,
}

impl MachineDialog {
    /// The place of the conversation picked in the last read (the first when none is).
    pub fn sel(&self) -> usize {
        let Some(m) = &self.read else {
            return 0;
        };
        self.picked
            .as_deref()
            .and_then(|id| m.conversations.iter().position(|r| r.id == id))
            .unwrap_or(0)
    }

    pub fn step(&mut self, by: isize) {
        let Some(m) = &self.read else {
            return;
        };
        let last = m.conversations.len().saturating_sub(1) as isize;
        let at = (self.sel() as isize + by).clamp(0, last) as usize;
        // Owned: the pick outlives the read it was made in.
        self.picked = m.conversations.get(at).map(|r| r.id.clone());
    }
}

/// The machine's memory in use as last read, and when it is read next.
#[derive(Default)]
pub struct LoadState {
    pub load: Option<u8>,
    asked: Option<Instant>,
    read_at: Option<Instant>,
}

impl<P: Port> App<P> {
    /// The palette's "Agents' processes": the dialog, read at once.
    pub(super) fn open_machine(&mut self) {
        self.overlay = Some(Overlay::Machine(MachineDialog::default()));
        self.tick_machine(self.now);
    }

    /// Each tick: the dialog's read asked again when due, and the machine's memory while the
    /// terminal is in front.
    pub(crate) fn tick_machine(&mut self, now: Instant) {
        if let Some(Overlay::Machine(d)) = &mut self.overlay {
            let due = d.read_at.is_none_or(|at| now - at >= READ_EVERY);
            if due && d.asked.is_none() {
                d.asked = Some(now);
                self.port.machine();
            }
        }
        let l = &mut self.load;
        let due = l.read_at.is_none_or(|at| now - at >= LOAD_EVERY);
        if due && l.asked.is_none() && self.term_focused {
            l.asked = Some(now);
            self.port.read_load();
        }
    }

    /// A read of the processes came (None: no answer from the host).
    pub(crate) fn machine_came(&mut self, read: Option<Machine>) {
        let Some(Overlay::Machine(d)) = &mut self.overlay else {
            return;
        };
        d.asked = None;
        d.read_at = Some(self.now);
        if let Some(read) = read {
            if let Some(load) = read.load {
                self.load.load = Some(load);
            }
            alpaa_engine::machine::still_ending(&mut d.ending, &read);
            d.read = Some(read);
            // The pick kept by its id; one gone falls back to the first.
            d.step(0);
        }
    }

    /// A read of the machine's memory in use came.
    pub(crate) fn load_came(&mut self, load: Option<u8>) {
        self.load = LoadState {
            load,
            asked: None,
            read_at: Some(self.now),
        };
    }

    /// The dialog's conversation picked: its processes stopped (its turn first, as a Stop), its
    /// rows faded until a read no longer shows them; Enter again on it does nothing.
    pub(super) fn end_machine_picked(&mut self) {
        let Some(Overlay::Machine(d)) = &mut self.overlay else {
            return;
        };
        let Some(id) = d.read.as_ref().and_then(|m| m.conversations.get(d.sel())) else {
            return;
        };
        // Owned: kept until a read no longer has it.
        if !d.ending.contains_key(&id.id) {
            d.ending.insert(id.id.clone(), 0);
            self.port.end_processes(&id.id);
        }
    }

    /// The palette's "Stop this conversation's processes", on the conversation shown.
    pub(super) fn end_processes_shown(&mut self) {
        if let Some(id) = self.current.as_deref() {
            self.port.end_processes(id);
        }
    }
}
