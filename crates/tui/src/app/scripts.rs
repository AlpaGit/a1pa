//! The project's scripts and services (`alpaa_engine::scripts`), in a dialog as in the window's
//! git panel: what the conversation shown declares, read on the host when the dialog or the
//! palette opens (`Msg::Scripts`, each read numbered so an earlier answer never lands on a later
//! one); each script with where it stands, Enter running it or stopping it; under the list, the
//! end of the highlighted one's output, read again each second while it shows (only what changed
//! crosses from the host). The palette has the same gestures, found by their words.

use std::time::{Duration, Instant};

use alpaa_engine::scripts::{Listed, Unoffered, said};
use crossterm::event::{KeyCode, KeyEvent};

use super::App;
use super::overlay::{Entry, Overlay};
use crate::port::Port;

/// How often an output that shows is read again.
const READ_EVERY: Duration = Duration::from_secs(1);

pub struct ScriptsDialog {
    pub sel: usize,
}

/// What a palette entry does with a script, by its name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScriptAct {
    Start(String),
    Stop(String),
    /// Opens the dialog on it, its output under the list.
    Output(String),
}

/// What the conversation shown declares, and the output of the script highlighted.
#[derive(Default)]
pub struct ScriptsState {
    /// The conversation it was read for, and what its project declares (or why none).
    pub listed: Option<(String, Result<Listed, Unoffered>)>,
    /// The number of the last read asked: an earlier answer is dropped.
    asked: u64,
    /// The script whose output was read (conversation, name), and its output's end as read:
    /// None, not read yet; Some(None), it never ran there; and the number of its last change.
    pub out_of: Option<(String, String)>,
    pub out: Option<Option<String>>,
    seq: u64,
    /// A read is on its way since then; the last read came then.
    out_asked: Option<Instant>,
    read_at: Option<Instant>,
}

impl<P: Port> App<P> {
    /// What the conversation shown declares, when it was read for it.
    pub fn scripts_shown(&self) -> Option<&Result<Listed, Unoffered>> {
        let (of, listed) = self.scripts.listed.as_ref()?;
        (self.current.as_deref() == Some(of.as_str())).then_some(listed)
    }

    /// Asks the host what the conversation shown declares, under a new number.
    pub(super) fn look_for_scripts(&mut self) {
        // Copied: the id outlives the borrow of `self` the port's call takes.
        let Some(id) = self.current.clone() else {
            return;
        };
        self.scripts.asked += 1;
        self.port.read_scripts(&id, self.scripts.asked);
    }

    /// An answer to the read of number `n`, for conversation `id`.
    pub(super) fn scripts_came(
        &mut self,
        n: u64,
        id: String,
        listed: Option<Result<Listed, Unoffered>>,
    ) {
        if n != self.scripts.asked {
            return;
        }
        // No answer from the host: what was read before stays.
        if let Some(listed) = listed {
            self.scripts.listed = Some((id, listed));
        }
    }

    /// Opens the dialog, on script `on` when it names one.
    pub(super) fn open_scripts(&mut self, on: Option<&str>) {
        self.look_for_scripts();
        let sel = on
            .and_then(|name| self.declared().iter().position(|s| s.name == name))
            .unwrap_or(0);
        self.overlay = Some(Overlay::Scripts(ScriptsDialog { sel }));
    }

    /// The scripts the conversation shown declares (none while not read, or none offered).
    pub fn declared(&self) -> &[alpaa_engine::scripts::Script] {
        match self.scripts_shown() {
            Some(Ok(listed)) => &listed.scripts,
            _ => &[],
        }
    }

    /// Script `name`'s last run in the conversation shown's project, as the host told it.
    pub fn script_run(&self, name: &str) -> Option<&alpaa_engine::scripts::Run> {
        let Some(Ok(listed)) = self.scripts_shown() else {
            return None;
        };
        self.script_runs
            .iter()
            .find(|r| r.name == name && r.root == listed.root)
    }

    /// Runs script `name` of the conversation shown, or stops it when it runs.
    fn run_or_stop(&mut self, name: &str) {
        // Copied: as above.
        let Some(id) = self.current.clone() else {
            return;
        };
        match self.script_run(name).is_some_and(|r| r.state.running()) {
            true => self.port.stop_script(&id, name),
            false => self.port.start_script(&id, name),
        }
    }

    pub(super) fn scripts_key(&mut self, k: KeyEvent, ctrl: bool) {
        let n = self.declared().len();
        let Some(Overlay::Scripts(d)) = &mut self.overlay else {
            return;
        };
        d.sel = d.sel.min(n.saturating_sub(1));
        let sel = d.sel;
        match k.code {
            KeyCode::Up => d.sel = sel.saturating_sub(1),
            KeyCode::Down | KeyCode::Tab => d.sel = (sel + 1).min(n.saturating_sub(1)),
            KeyCode::Esc => self.overlay = None,
            KeyCode::Enter => {
                // Copied: the name outlives the list's borrow.
                if let Some(name) = self.declared().get(sel).map(|s| s.name.clone()) {
                    self.run_or_stop(&name);
                }
            }
            KeyCode::Char(_) if !ctrl => self.type_in_composer(k),
            _ => {}
        }
    }

    /// The palette's entries for the scripts: each run or stopped, and its output.
    pub(crate) fn script_entries(&self, out: &mut Vec<Entry>) {
        for s in self.declared() {
            let running = self.script_run(&s.name).is_some_and(|r| r.state.running());
            // Owned: each entry keeps the script it acts on and its words.
            let (act, words) = match running {
                true => (ScriptAct::Stop(s.name.clone()), said::stop_named()),
                false => (ScriptAct::Start(s.name.clone()), said::start_named()),
            };
            out.push(Entry::Script(act, words.replace("{name}", &s.name)));
            out.push(Entry::Script(
                ScriptAct::Output(s.name.clone()),
                said::output_named().replace("{name}", &s.name),
            ));
        }
    }

    pub(crate) fn script_act(&mut self, act: ScriptAct) {
        // Copied: as above.
        let Some(id) = self.current.clone() else {
            return;
        };
        match act {
            ScriptAct::Start(name) => self.port.start_script(&id, &name),
            ScriptAct::Stop(name) => self.port.stop_script(&id, &name),
            ScriptAct::Output(name) => self.open_scripts(Some(&name)),
        }
    }

    /// The script whose output shows: the highlighted one of the dialog, when it ran.
    fn script_out_shown(&self) -> Option<(String, String)> {
        let Some(Overlay::Scripts(d)) = &self.overlay else {
            return None;
        };
        // Copied: the state keeps whose output it read, compared with it each tick.
        let id = self.current.clone()?;
        let name = self.declared().get(d.sel)?.name.as_str();
        self.script_run(name)?;
        // Owned: the state keeps whose output it read.
        Some((id, name.to_string()))
    }

    /// Each tick: the output that shows is read again when due; another one starts afresh.
    pub(crate) fn tick_scripts(&mut self, now: Instant) {
        let shown = self.script_out_shown();
        if shown != self.scripts.out_of {
            self.scripts.out_of = shown;
            self.scripts.out = None;
            self.scripts.seq = 0;
            self.scripts.out_asked = None;
            self.scripts.read_at = None;
        }
        let Some((id, name)) = &self.scripts.out_of else {
            return;
        };
        let due = self.scripts.read_at.is_none_or(|at| now - at >= READ_EVERY);
        if due && self.scripts.out_asked.is_none() {
            self.port.script_output(id, name, self.scripts.seq);
            self.scripts.out_asked = Some(now);
        }
    }

    /// A read of script `name`'s output came: its text when it changed (None: it never ran
    /// there, or no answer).
    pub(super) fn script_output_came(
        &mut self,
        id: String,
        name: String,
        out: Option<alpaa_engine::scripts::Output>,
    ) {
        if self.scripts.out_of.as_ref() != Some(&(id, name)) {
            return;
        }
        match out {
            Some(out) => {
                self.scripts.seq = out.seq;
                if let Some(text) = out.text {
                    self.scripts.out = Some(Some(text));
                } else if self.scripts.out.is_none() {
                    // An empty text, not a buffer: nothing written yet.
                    self.scripts.out = Some(Some(String::new()));
                }
            }
            None => self.scripts.out = Some(None),
        }
        self.scripts.out_asked = None;
        self.scripts.read_at = Some(self.now);
    }
}
