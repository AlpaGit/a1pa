//! The terminal lists private app windows and sends explicit, targeted input without pixels.
use super::{App, overlay::Overlay};
use crate::{composer::Composer, port::Port};
use alpaa_engine::bench::{Command, Snapshot, Window, said};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

#[derive(Default)]
pub struct BenchState {
    pub owner: Option<String>,
    pub windows: Vec<Window>,
    pub available: bool,
    pub error: Option<String>,
    pub pending: bool,
    pub asked: Option<Instant>,
    queue: VecDeque<(Command, Option<(Writes, String)>)>,
    sent: Option<(Writes, String)>,
    writing_pending: bool,
    action_pending: bool,
    error_action: bool,
}
#[derive(Clone, Copy, PartialEq, Eq)] // A field's role is a small value, not an owned editor.
pub enum Writes {
    Text,
    Key,
    Click,
}
pub struct BenchDialog {
    pub selected: Option<u64>,
    pub field: Option<(Writes, Composer)>,
}
impl<P: Port> App<P> {
    pub(super) fn open_bench(&mut self) {
        self.overlay = Some(Overlay::Bench(BenchDialog {
            selected: self
                .bench
                .windows
                .iter()
                .max_by_key(|w| {
                    (
                        !w.title.is_empty(),
                        u64::from(w.width) * u64::from(w.height),
                    )
                })
                .map(|w| w.id),
            field: None,
        }));
        self.bench.asked = None;
        self.tick_bench(self.now);
    }
    pub(super) fn tick_bench(&mut self, now: Instant) {
        if self.bench.owner != self.current {
            // The watch owns this id until the next selection, independently of its metadata.
            self.bench.owner = self.current.clone();
            self.bench.windows.clear();
            self.bench.queue.clear();
            self.bench.sent = None;
            self.bench.writing_pending = false;
            self.bench.action_pending = false;
            self.bench.error = None;
            self.bench.error_action = false;
            self.bench.asked = None;
        }
        if self.bench.pending || !self.term_focused {
            return;
        }
        if let Some(owner) = self.bench.owner.as_deref() {
            if let Some((command, submitted)) = self.bench.queue.pop_front() {
                self.bench.sent = submitted;
                self.bench.action_pending = true;
                self.port.bench(owner, command);
                self.bench.pending = true;
                self.bench.asked = Some(now);
            } else if self
                .bench
                .asked
                .is_none_or(|at| now.duration_since(at) >= Duration::from_secs(2))
            {
                self.port.bench(owner, Command::List);
                self.bench.action_pending = false;
                self.bench.pending = true;
                self.bench.asked = Some(now);
            }
        }
    }
    pub(super) fn bench_came(&mut self, owner: String, answer: Result<Snapshot, String>) {
        self.bench.pending = false;
        if self.bench.owner.as_ref() != Some(&owner) {
            self.tick_bench(self.now);
            return;
        }
        let action = std::mem::take(&mut self.bench.action_pending);
        let submitted = self.bench.sent.take();
        if submitted.is_some() {
            self.bench.writing_pending = false;
        }
        match answer {
            Ok(snapshot) => {
                self.bench.windows = snapshot.windows;
                self.bench.available = snapshot.available;
                if action || !self.bench.error_action {
                    self.bench.error = None;
                    self.bench.error_action = false;
                }
                if let Some((writes, text)) = submitted
                    && let Some(Overlay::Bench(dialog)) = &mut self.overlay
                    && dialog
                        .field
                        .as_ref()
                        .is_some_and(|(role, field)| *role == writes && field.text == text)
                {
                    dialog.field = None;
                }
            }
            Err(error) => {
                if action || !self.bench.error_action {
                    self.bench.error = Some(error);
                    self.bench.error_action = action;
                }
            }
        }
        if let Some(Overlay::Bench(dialog)) = &mut self.overlay
            && !self
                .bench
                .windows
                .iter()
                .any(|w| Some(w.id) == dialog.selected)
        {
            dialog.selected = self
                .bench
                .windows
                .iter()
                .filter(|w| w.waiting)
                .min_by_key(|w| u64::from(w.width) * u64::from(w.height))
                .or_else(|| {
                    self.bench.windows.iter().max_by_key(|w| {
                        (
                            !w.title.is_empty(),
                            u64::from(w.width) * u64::from(w.height),
                        )
                    })
                })
                .map(|w| w.id);
        }
        if !self.bench.queue.is_empty() {
            self.tick_bench(self.now);
        }
    }
    pub(super) fn bench_key(&mut self, key: KeyEvent) {
        let Some(Overlay::Bench(dialog)) = &mut self.overlay else {
            return;
        };
        if let Some((writes, field)) = &mut dialog.field {
            match key.code {
                KeyCode::Esc => dialog.field = None,
                KeyCode::Enter => {
                    if self.bench.writing_pending {
                        return;
                    }
                    let Some(window) = dialog.selected else {
                        return;
                    };
                    let command = match writes {
                        // A submitted command owns its text while the editable field survives
                        // failure. Its acknowledgement owns one snapshot to compare late replies.
                        Writes::Text => Command::Text {
                            window,
                            text: field.text.clone(),
                        },
                        Writes::Key => Command::Key {
                            window,
                            key: field.text.clone(),
                        },
                        Writes::Click => {
                            let point = field.text.split_once(',').and_then(|(x, y)| {
                                Some((x.trim().parse::<u32>().ok()?, y.trim().parse::<u32>().ok()?))
                            });
                            let Some((x, y)) = point else {
                                // The dialog keeps the invalid input so it can be corrected on place.
                                self.bench.error = Some(said::coordinates_invalid().to_owned());
                                self.bench.error_action = true;
                                return;
                            };
                            Command::Click { window, x, y }
                        }
                    };
                    self.bench.writing_pending = true;
                    self.bench
                        .queue
                        .push_back((command, Some((*writes, field.text.clone()))));
                    self.tick_bench(self.now);
                }
                KeyCode::Char(c)
                    if !key
                        .modifiers
                        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
                {
                    // Composer owns the grapheme inserted by this keyboard event.
                    field.insert(&c.to_string());
                }
                KeyCode::Backspace => field.backspace(),
                KeyCode::Delete => field.delete(),
                KeyCode::Left => field.left(),
                KeyCode::Right => field.right(),
                KeyCode::Home => field.home(),
                KeyCode::End => field.end(),
                _ => {}
            }
            return;
        }
        match key.code {
            KeyCode::Esc => self.overlay = None,
            KeyCode::Up | KeyCode::Down => {
                let at = self
                    .bench
                    .windows
                    .iter()
                    .position(|w| Some(w.id) == dialog.selected)
                    .unwrap_or(0);
                let at = if key.code == KeyCode::Up {
                    at.saturating_sub(1)
                } else {
                    (at + 1).min(self.bench.windows.len().saturating_sub(1))
                };
                dialog.selected = self.bench.windows.get(at).map(|w| w.id);
            }
            KeyCode::Char('t' | 'T') | KeyCode::Enter if dialog.selected.is_some() => {
                dialog.field = Some((Writes::Text, Composer::default()))
            }
            KeyCode::Char('k' | 'K') if dialog.selected.is_some() => {
                dialog.field = Some((Writes::Key, Composer::default()))
            }
            KeyCode::Char('c' | 'C') if dialog.selected.is_some() => {
                dialog.field = Some((Writes::Click, Composer::default()))
            }
            KeyCode::Delete => {
                if let Some(window) = dialog.selected {
                    self.bench
                        .queue
                        .push_back((Command::Close { window }, None));
                    self.tick_bench(self.now);
                }
            }
            KeyCode::Char('r' | 'R') => {
                self.bench.asked = None;
                self.tick_bench(self.now);
            }
            _ => {}
        }
    }
}
