//! The ready-made agents in the terminal (`alpaa_engine::ready`), as the window's settings show
//! them (docs/INTERFACE.md §4): the line "Ready-made agents" of the settings' Agents section, and
//! the palette, open a dialog that lists the four, one row each (its name, what it takes now: its
//! rule's model, the model fixed, hidden from the agents, or no connector that can run it), the
//! highlighted one's note under them. Enter opens one, its lines: its model, its effort, its mode,
//! its note, offered to the agents or not, and back to default once it changed (Ctrl+Z puts it
//! back). Enter on a line opens its choices (the models grouped by connector, found by the words
//! typed), writes its note (empty: a1pa's), or turns it the other way; Escape goes back a level.
//! Each agent has its palette entry, which opens it. The same engine path as the window: the
//! host's `set_ready_agent`.

mod rows;

use alpaa_engine::ready::{Agent, Changed, said};
use crossterm::event::{KeyCode, KeyEvent};

pub use rows::{Choice, Field, Value};

use super::App;
use super::dialog_keys::edit_field;
use super::list::Undo;
use super::overlay::{Action, Overlay};
use crate::composer::Composer;
use crate::port::Port;

/// The ready-made agents' dialog: the four listed, or one open with its lines.
pub struct ReadyDialog {
    /// The agent open; None: the four, one row each.
    pub agent: Option<Agent>,
    /// The row highlighted: an agent, or one of its lines.
    pub sel: usize,
    /// The row of the agent open, back to it with Escape.
    listed: usize,
    /// One of its lines opened: its choices, or its note being written.
    pub open: Option<Open>,
}

/// A line of an agent opened.
pub enum Open {
    /// The choices of its model, its effort or its mode: the one highlighted, and the words that
    /// find a model.
    Choices {
        field: Field,
        sel: usize,
        filter: Composer,
    },
    /// Its note, as the user writes it.
    Note(Composer),
}

impl ReadyDialog {
    /// The line the keys write in, where one does (the note, the words that find a model).
    pub fn field_mut(&mut self) -> Option<&mut Composer> {
        match &mut self.open {
            Some(Open::Note(note)) => Some(note),
            Some(Open::Choices {
                field: Field::Model,
                filter,
                ..
            }) => Some(filter),
            _ => None,
        }
    }
}

/// What the palette offers of them: their dialog, and each one by its name.
pub(super) fn actions() -> impl Iterator<Item = Action> {
    std::iter::once(Action::ReadyAgents).chain(Agent::ALL.map(Action::ReadyAgent))
}

impl<P: Port> App<P> {
    /// Opens the ready-made agents' dialog: the four listed, or `agent` open.
    pub(super) fn open_ready(&mut self, agent: Option<Agent>) {
        let listed = agent
            .and_then(|a| Agent::ALL.iter().position(|x| *x == a))
            .unwrap_or(0);
        self.overlay = Some(Overlay::Ready(ReadyDialog {
            agent,
            sel: if agent.is_some() { 0 } else { listed },
            listed,
            open: None,
        }));
    }

    /// Whether a line of the presets' or the ready-made agents' dialog takes the keys as the
    /// user's own words: Ctrl+C there neither stops nor quits.
    pub(super) fn writing_in_dialog(&self) -> bool {
        match &self.overlay {
            Some(Overlay::Presets(d)) => d.edit.is_some(),
            Some(Overlay::Ready(d)) => matches!(d.open, Some(Open::Note(_))),
            Some(Overlay::SubagentLimits(d)) => d.field.is_some(),
            Some(Overlay::Bench(d)) => d.field.is_some(),
            _ => false,
        }
    }

    /// Whether Ctrl+Z undoes from the dialog open: the presets' and the ready-made agents', while
    /// no line of theirs is written in or opened.
    pub(super) fn undo_in_dialog(&self) -> bool {
        match &self.overlay {
            Some(Overlay::Presets(d)) => d.edit.is_none(),
            Some(Overlay::Ready(d)) => d.open.is_none(),
            _ => false,
        }
    }

    /// A key in the ready-made agents' dialog.
    pub(super) fn ready_key(&mut self, k: KeyEvent, ctrl: bool) {
        // Taken out while the key works on it (its lines read the app); put back unless it closed
        // or another dialog took its place.
        let Some(Overlay::Ready(mut d)) = self.overlay.take() else {
            return;
        };
        if self.ready_key_on(&mut d, k, ctrl) && self.overlay.is_none() {
            self.overlay = Some(Overlay::Ready(d));
        }
    }

    /// A key on the dialog: whether it stays open.
    fn ready_key_on(&mut self, d: &mut ReadyDialog, k: KeyEvent, ctrl: bool) -> bool {
        let Some(agent) = d.agent else {
            let last = Agent::ALL.len() - 1;
            match k.code {
                KeyCode::Up | KeyCode::BackTab => d.sel = d.sel.saturating_sub(1),
                KeyCode::Down | KeyCode::Tab => d.sel = (d.sel + 1).min(last),
                KeyCode::Home => d.sel = 0,
                KeyCode::End => d.sel = last,
                KeyCode::Enter => {
                    d.listed = d.sel.min(last);
                    d.agent = Some(Agent::ALL[d.listed]);
                    d.sel = 0;
                }
                KeyCode::Esc => return false,
                KeyCode::Char(_) if !ctrl => {
                    self.type_in_composer(k);
                    return false;
                }
                _ => {}
            }
            return true;
        };
        match &mut d.open {
            Some(Open::Note(note)) => match k.code {
                // Back to its lines, the note as it was.
                KeyCode::Esc => d.open = None,
                KeyCode::Enter => {
                    // Moved out: the line closes here.
                    if let Some(Open::Note(note)) = d.open.take() {
                        self.ready_note(agent, &note.text);
                    }
                }
                _ => {
                    edit_field(note, k, ctrl);
                }
            },
            Some(Open::Choices { field, sel, filter }) => {
                let field = *field;
                // Allocated: the values chosen among, a few dozen at most, once per key.
                let values: Vec<Value> = self
                    .ready_choices(agent, field, &filter.text)
                    .into_iter()
                    .filter_map(|c| match c {
                        Choice::Value(v, _) => Some(v),
                        Choice::Heading(_) => None,
                    })
                    .collect();
                let last = values.len().saturating_sub(1);
                *sel = (*sel).min(last);
                match k.code {
                    KeyCode::Up | KeyCode::BackTab => *sel = sel.saturating_sub(1),
                    KeyCode::Down | KeyCode::Tab => *sel = (*sel + 1).min(last),
                    KeyCode::Esc => d.open = None,
                    KeyCode::Enter => {
                        if let Some(v) = values.into_iter().nth(*sel) {
                            d.open = None;
                            self.ready_set(agent, v);
                        }
                    }
                    // The models are found by the words typed.
                    _ if field == Field::Model => {
                        let typed = edit_field(filter, k, ctrl);
                        if typed {
                            *sel = 0;
                        }
                    }
                    KeyCode::Home => *sel = 0,
                    KeyCode::End => *sel = last,
                    KeyCode::Char(_) if !ctrl => {
                        self.type_in_composer(k);
                        return false;
                    }
                    _ => {}
                }
            }
            None => {
                let fields = self.ready_fields(agent);
                let last = fields.len() - 1;
                match k.code {
                    KeyCode::Up | KeyCode::BackTab => d.sel = d.sel.saturating_sub(1),
                    KeyCode::Down | KeyCode::Tab => d.sel = (d.sel + 1).min(last),
                    KeyCode::Home => d.sel = 0,
                    KeyCode::End => d.sel = last,
                    // Back to the four, on the one left.
                    KeyCode::Esc => {
                        d.agent = None;
                        d.sel = d.listed;
                    }
                    KeyCode::Enter => match fields[d.sel.min(last)] {
                        field @ (Field::Model | Field::Effort | Field::Mode) => {
                            // Opened on the value in force.
                            let sel = self
                                .ready_choices(agent, field, "")
                                .iter()
                                .filter(|c| matches!(c, Choice::Value(..)))
                                .position(|c| matches!(c, Choice::Value(_, true)))
                                .unwrap_or(0);
                            d.open = Some(Open::Choices {
                                field,
                                sel,
                                // Empty: it allocates once typed in.
                                filter: Composer::default(),
                            });
                        }
                        Field::When => {
                            // The user's note, else nothing (a1pa's shows while it is empty).
                            let mine = alpaa_engine::ready::changed(&self.order, agent)
                                .and_then(|c| c.when.as_deref());
                            // Owned: the line keeps its words while they are written.
                            let note = mine.map_or_else(Composer::default, Composer::with);
                            d.open = Some(Open::Note(note));
                        }
                        Field::Offered => {
                            let mut c = self.ready_base(agent);
                            c.hidden = !c.hidden;
                            self.ready_put(c);
                        }
                        // Inert while nothing changed.
                        Field::Back if !self.ready_back_offered(agent) => {}
                        Field::Back => {
                            self.ready_back(agent);
                            // Its effort's line comes or goes with the model it takes.
                            d.sel = d.sel.min(self.ready_fields(agent).len() - 1);
                        }
                    },
                    KeyCode::Char(_) if !ctrl => {
                        self.type_in_composer(k);
                        return false;
                    }
                    _ => {}
                }
            }
        }
        true
    }

    /// What the user changed of `agent` so far, to change further: a line of its own, else one
    /// that changes nothing yet. Owned: the change travels to the host.
    fn ready_base(&self, agent: Agent) -> Changed {
        alpaa_engine::ready::changed(&self.order, agent)
            .cloned()
            .unwrap_or_else(|| Changed {
                name: agent.name().to_string(),
                ..Changed::default()
            })
    }

    /// Its note written (empty: a1pa's again).
    fn ready_note(&mut self, agent: Agent, text: &str) {
        let mut c = self.ready_base(agent);
        let text = text.trim();
        // Owned: the settings keep the user's words.
        c.when = (!text.is_empty()).then(|| text.to_string());
        self.ready_put(c);
    }

    /// `agent` back to a1pa's defaults, offered to undo a moment: what a newer version wrote in
    /// its line stays, as every interface keeps it (`Changed::back`).
    fn ready_back(&mut self, agent: Agent) {
        // Copied: what it was, for the undo, outlives the settings' copy it replaces.
        let Some(was) = alpaa_engine::ready::changed(&self.order, agent).cloned() else {
            return;
        };
        let back = was.back();
        // The host says what it had: the undo puts back that, else what this terminal had.
        let was = self.ready_put(back).unwrap_or(was);
        // Allocated: the notice's words, once per gesture.
        let said = said::back_done().replace("{name}", said::name(agent));
        self.undo = Some((
            Undo::ReadyAgent {
                was: Box::new(was),
                said,
            },
            self.now,
        ));
    }
}
