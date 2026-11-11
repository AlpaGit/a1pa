//! The agent's questions in the terminal (`alpaa_engine::questions`), the window's cards in a
//! dialog: each question waiting with its choices (the recommended first), the user's own words
//! ("Other…"), the questions already answered ("Change"), "Accept all", what the agent does next,
//! and the Auto mode. Opened by Tab from the composer (an approval first), the palette, and the
//! thread's card; it closes once nothing is left to show.

use std::collections::HashMap;

use alpaa_core::Answer;
use alpaa_engine::questions::Set;
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind};

use super::App;
use super::dialog_keys::edit_field;
use super::overlay::Overlay;
use crate::composer::Composer;
use crate::port::Port;

/// A question by its set and its place there.
pub type Key = (u32, usize);

pub struct DecisionsDialog {
    /// The conversation whose questions it shows: another one shown, it closes.
    pub id: String,
    /// The row highlighted (`decision_rows`).
    pub sel: usize,
    /// The choice highlighted on a question's row: its choices, then "Other…".
    pub choice: usize,
    /// The choices picked on questions that take several, before "Answer".
    pub picks: HashMap<Key, Vec<usize>>,
    /// The user's own words for the question highlighted, while they write them.
    pub own: Option<Composer>,
}

/// A row of the dialog. Copied: a tag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecisionRow {
    /// A question waiting for its answer.
    Waiting(Key),
    /// A question answered: Enter changes it, or, with "Always" highlighted (the right arrow),
    /// writes it as a rule in the folder's instructions file.
    Taken(Key),
    /// The agent's next step: Enter has it go on.
    GoOn,
    AcceptAll,
    Auto,
}

impl<P: Port> App<P> {
    /// The questions of the conversation shown.
    pub fn questions_shown(&self) -> &[Set] {
        self.current
            .as_deref()
            .and_then(|id| self.meta(id))
            .map_or(&[], |m| m.questions.as_slice())
    }

    /// The numbers of the sets shown: "Accept all" takes those only, never one asked since.
    pub fn sets_shown(&self) -> Vec<u32> {
        // Allocated: a few numbers, for the command.
        self.questions_shown().iter().map(|s| s.n).collect()
    }

    /// Whether the questions of the conversation shown take their recommended choice on their
    /// own: its choice, else the settings'.
    pub fn auto_answers_shown(&self) -> bool {
        let chosen = self
            .current
            .as_deref()
            .and_then(|id| self.meta(id))
            .and_then(|m| m.auto_answers);
        chosen.unwrap_or_else(|| self.port.auto_answers())
    }

    /// The agent's next step in the conversation shown, if it said one.
    pub fn next_step(&self) -> Option<&str> {
        self.questions_shown()
            .iter()
            .rev()
            .find_map(|s| s.next.as_deref())
    }

    /// The dialog's rows, in their order.
    pub fn decision_rows(&self) -> Vec<DecisionRow> {
        let sets = self.questions_shown();
        // Allocated: the rows, a few, once per key or drawing.
        let mut rows: Vec<DecisionRow> = Vec::new();
        for s in sets {
            for (k, q) in s.questions.iter().enumerate() {
                rows.push(match &q.answer {
                    Some(_) => DecisionRow::Taken((s.n, k)),
                    None => DecisionRow::Waiting((s.n, k)),
                });
            }
        }
        if self.next_step().is_some() {
            rows.push(DecisionRow::GoOn);
        }
        let recommends = sets
            .iter()
            .flat_map(|s| &s.questions)
            .any(|q| q.answer.is_none() && !q.question.recommended().is_empty());
        if recommends {
            rows.push(DecisionRow::AcceptAll);
        }
        rows.push(DecisionRow::Auto);
        rows
    }

    /// The dialog, on the first question waiting.
    pub(super) fn open_decisions(&mut self) {
        let Some(id) = self.current.clone() else {
            return;
        };
        if self.questions_shown().is_empty() {
            return;
        }
        let choice = self.starts().first().copied().unwrap_or(0);
        self.overlay = Some(Overlay::Decisions(DecisionsDialog {
            id,
            sel: 0,
            choice,
            picks: HashMap::new(),
            own: None,
        }));
    }

    /// Where each row's highlight starts: on a question, its recommended choice (Enter takes
    /// it), else its first.
    fn starts(&self) -> Vec<usize> {
        // Allocated: one number per row, once per key.
        self.decision_rows()
            .iter()
            .map(|r| match r {
                DecisionRow::Waiting(key) => self
                    .question(*key)
                    .and_then(|q| q.recommended().first().copied())
                    .unwrap_or(0),
                _ => 0,
            })
            .collect()
    }

    /// The dialog closes once the conversation it shows is another, or has no questions; the
    /// own words being written go to that conversation's composer, never lost.
    pub(super) fn decisions_follow(&mut self) {
        let gone = match &self.overlay {
            Some(Overlay::Decisions(d)) => {
                self.current.as_deref() != Some(d.id.as_str()) || self.questions_shown().is_empty()
            }
            _ => false,
        };
        if !gone {
            return;
        }
        // A secret's words never go into a draft, which every composer shows.
        let secret = match &self.overlay {
            Some(Overlay::Decisions(d)) => {
                let rows = self.decision_rows();
                match rows.get(d.sel) {
                    Some(DecisionRow::Waiting(key)) => {
                        self.question(*key).is_some_and(|q| q.secret)
                    }
                    _ => false,
                }
            }
            _ => false,
        };
        if let Some(Overlay::Decisions(mut d)) = self.overlay.take()
            && let Some(mut own) = d.own.take()
            && !own.is_empty()
            && !secret
        {
            let text = own.take();
            self.drafts.entry(d.id).or_default().insert(text.trim());
        }
    }

    pub(super) fn decisions_key(&mut self, k: KeyEvent, ctrl: bool) {
        if k.kind == KeyEventKind::Release {
            return;
        }
        let rows = self.decision_rows();
        let starts = self.starts();
        let auto = self.auto_answers_shown();
        // The question highlighted, with what its choices are (copied: a few numbers).
        let row = {
            let Some(Overlay::Decisions(d)) = &mut self.overlay else {
                return;
            };
            d.sel = d.sel.min(rows.len().saturating_sub(1));
            rows.get(d.sel).copied()
        };
        let question = match row {
            Some(DecisionRow::Waiting(key)) => self.question(key).map(|q| {
                let rec = q.recommended();
                (key, q.choices.len(), q.multi, rec)
            }),
            _ => None,
        };
        let always = match row {
            Some(DecisionRow::Taken(key)) => self.always_offered(key),
            _ => false,
        };
        let id = match &self.overlay {
            Some(Overlay::Decisions(d)) => d.id.clone(),
            _ => return,
        };
        let Some(Overlay::Decisions(d)) = &mut self.overlay else {
            return;
        };
        // Writing the user's own words: the field has the keys.
        if let Some(own) = &mut d.own {
            match k.code {
                KeyCode::Esc => d.own = None,
                KeyCode::Enter => {
                    let text = own.take();
                    d.own = None;
                    d.choice = 0;
                    if let (Some((key, ..)), false) = (question, text.trim().is_empty()) {
                        let answer = Answer::Own(text.trim().to_string());
                        self.port.answer_question(&id, key.0, key.1, answer);
                    }
                }
                _ => {
                    if edit_field(own, k, ctrl) {
                        self.typed_at = Some(std::time::Instant::now());
                    }
                }
            }
            return;
        }
        match k.code {
            KeyCode::Esc => self.overlay = None,
            KeyCode::Up | KeyCode::BackTab => {
                d.sel = d.sel.saturating_sub(1);
                d.choice = starts.get(d.sel).copied().unwrap_or(0);
            }
            KeyCode::Down | KeyCode::Tab => {
                d.sel = (d.sel + 1).min(rows.len().saturating_sub(1));
                d.choice = starts.get(d.sel).copied().unwrap_or(0);
            }
            KeyCode::Left => d.choice = d.choice.saturating_sub(1),
            // Its choices, then "Other…".
            KeyCode::Right => {
                if let Some((_, n, ..)) = question {
                    d.choice = (d.choice + 1).min(n);
                } else if always {
                    d.choice = 1;
                }
            }
            KeyCode::Char(' ') if !ctrl => {
                if let Some((key, n, true, rec)) = question
                    && d.choice < n
                {
                    let picks = d.picks.entry(key).or_insert(rec);
                    match picks.iter().position(|&p| p == d.choice) {
                        Some(at) => {
                            picks.remove(at);
                        }
                        None => picks.push(d.choice),
                    }
                }
            }
            KeyCode::Enter => match row {
                Some(DecisionRow::Waiting(_)) => {
                    let Some((key, n, multi, rec)) = question else {
                        return;
                    };
                    if d.choice >= n {
                        d.own = Some(Composer::default());
                        return;
                    }
                    let answer = match multi {
                        true => {
                            let mut picked = d.picks.remove(&key).unwrap_or(rec);
                            picked.sort_unstable();
                            if picked.is_empty() {
                                return;
                            }
                            Answer::Picked(picked)
                        }
                        false => Answer::Picked(vec![d.choice]),
                    };
                    d.choice = 0;
                    self.port.answer_question(&id, key.0, key.1, answer);
                }
                Some(DecisionRow::Taken(key)) if always && d.choice == 1 => {
                    self.port.always(&id, key.0, key.1)
                }
                Some(DecisionRow::Taken(key)) => self.port.change_question(&id, key.0, key.1),
                Some(DecisionRow::GoOn) => {
                    if let Some(next) = self.next_step() {
                        let text = alpaa_engine::questions::prompt::go_on(next);
                        self.overlay = None;
                        self.port.send(&id, text, Vec::new());
                    }
                }
                Some(DecisionRow::AcceptAll) => self.port.accept_questions(&id, &self.sets_shown()),
                Some(DecisionRow::Auto) => self.port.set_auto_answers(&id, Some(!auto)),
                None => {}
            },
            KeyCode::Char(_) if !ctrl => self.type_in_composer(k),
            _ => {}
        }
    }

    /// Whether "Always" is offered on answered question `key` of the conversation shown.
    pub fn always_offered(&self, key: Key) -> bool {
        let Some(m) = self.current.as_deref().and_then(|id| self.meta(id)) else {
            return false;
        };
        m.questions
            .iter()
            .find(|s| s.n == key.0)
            .and_then(|s| s.questions.get(key.1))
            .is_some_and(|q| alpaa_engine::questions::always_offered(m, q))
    }

    /// What came of "Always": offered back a moment, or said in the status line.
    pub(super) fn always_written(
        &mut self,
        written: Result<
            alpaa_engine::questions::always::Rule,
            alpaa_engine::questions::always::Refused,
        >,
    ) {
        let Some(said) = alpaa_engine::questions::said::always_said(&written) else {
            return;
        };
        match written {
            Ok(rule) => {
                let undo = super::list::Undo::Always {
                    rule: Box::new(rule),
                    said,
                };
                self.undo = Some((undo, self.now));
            }
            Err(_) => self.said_line = Some(said.into()),
        }
    }

    /// Question `key` of the conversation shown.
    pub fn question(&self, key: Key) -> Option<&alpaa_core::Question> {
        self.questions_shown()
            .iter()
            .find(|s| s.n == key.0)
            .and_then(|s| s.questions.get(key.1))
            .map(|q| &q.question)
    }
}
