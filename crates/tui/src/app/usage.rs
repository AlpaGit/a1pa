//! The Usage and Analytics pages, as the terminal shows them: two dialogs from the palette.
//! Usage lists each account and key with what it has left; Enter on a ChatGPT account with
//! banked resets starts the 5 s countdown of "Use a reset" (Ctrl+Z takes it back, AGENTS.md
//! §3.7), then the engine spends one and the status line says what it came to. Analytics shows
//! the year's days, weeks or months as a row of block characters, the period chosen with the
//! arrows, its parts and models, its agents' time, and the conversations that used the most or
//! built and tested longest (Shift+Tab changes the order, Enter opens one).

use std::time::{Duration, Instant};

use alpaa_engine::tally::{self, Analytics, Cell, DayNo, Grouping};
use alpaa_engine::timing::Rank;
use crossterm::event::{KeyCode, KeyEvent};

use super::{App, Overlay, list::UNDO};
use crate::port::Port;

/// How long the line of a reset spent stays on the status line.
pub(super) const SAID: Duration = Duration::from_secs(6);

/// The Usage dialog: its highlighted row (an account or a key).
#[derive(Default)]
pub struct UsageDialog {
    pub sel: usize,
}

/// The Analytics dialog: how the cells are grouped, the cell chosen (None: the last 30 days),
/// the conversation highlighted in the ranking, and the engine's last answer.
#[derive(Default)]
pub struct AnalyticsDialog {
    pub grouping: Grouping,
    /// The order of the ranking: by tokens, or by time in build and tests (Shift+Tab changes it).
    pub rank: Rank,
    pub chosen: Option<usize>,
    pub sel: usize,
    pub data: Option<Analytics>,
}

impl AnalyticsDialog {
    /// The cells of the grouping, as the engine's answer has them.
    pub fn cells(&self) -> Vec<Cell> {
        self.data
            .as_ref()
            .map(|a| tally::cells(a, self.grouping))
            .unwrap_or_default()
    }

    /// The period shown in detail: the chosen cell's days, else the last 30 days.
    pub fn period(&self) -> (DayNo, DayNo) {
        let today = tally::today();
        match self.chosen.and_then(|k| self.cells().get(k).copied()) {
            Some(c) => (c.from, c.to),
            None => (today - 29, today),
        }
    }
}

impl<P: Port> App<P> {
    /// The accounts and keys the Usage dialog lists: every connector but the demo's, in the
    /// engine's order (`usage::order`), the same on every interface.
    pub fn usage_rows(&self) -> Vec<&alpaa_engine::ConnectorView> {
        let mut rows: Vec<_> = self
            .connectors
            .iter()
            // As in the window and on the phone: an agent shows only while at a limit its words
            // said (Antigravity's), with when it is back.
            .filter(|v| match v.config.kind {
                alpaa_engine::config::ConnectorKind::Demo => false,
                alpaa_engine::config::ConnectorKind::Agent => {
                    v.limited.is_some_and(|at| at > self.now_ms)
                }
                _ => true,
            })
            .collect();
        rows.sort_by_key(|v| v.usage_place);
        rows
    }

    /// Opens the Usage dialog: the accounts' windows are read now if they are not fresh.
    pub(super) fn open_usage(&mut self) {
        self.overlay = Some(Overlay::Usage(UsageDialog::default()));
        self.port.read_usage();
    }

    /// Opens the Analytics dialog: as it was when a conversation was opened from it, else on the
    /// last 30 days.
    pub(super) fn open_analytics(&mut self) {
        let dialog = self.analytics_kept.take().unwrap_or_default();
        self.overlay = Some(Overlay::Analytics(dialog));
        self.ask_analytics();
    }

    /// Asks the engine for the period the dialog shows.
    fn ask_analytics(&mut self) {
        if let Some(Overlay::Analytics(a)) = &self.overlay {
            let (from, to) = a.period();
            self.port.analytics(from, to, a.rank);
        }
    }

    /// The engine's answer, for the dialog still open and what it asks now (an answer to an
    /// earlier period or order, late, is dropped).
    pub(super) fn analytics_came(&mut self, a: Analytics) {
        if let Some(Overlay::Analytics(d)) = &mut self.overlay
            && a.rank == d.rank
            && (a.from, a.to) == d.period()
        {
            d.data = Some(a);
            d.sel = d
                .sel
                .min(d.data.as_ref().map_or(0, |a| a.top.len()).saturating_sub(1));
        }
    }

    /// A key in the Usage dialog.
    pub(super) fn usage_key(&mut self, k: KeyEvent, ctrl: bool) {
        let n = self.usage_rows().len();
        let Some(Overlay::Usage(u)) = &mut self.overlay else {
            return;
        };
        match k.code {
            KeyCode::Up => u.sel = u.sel.saturating_sub(1),
            KeyCode::Down | KeyCode::Tab => u.sel = (u.sel + 1).min(n.saturating_sub(1)),
            KeyCode::Enter => {
                let sel = u.sel;
                // Owned: the countdown keeps the connector it spends a reset of.
                let id = self.usage_rows().get(sel).map(|v| v.config.id.clone());
                if let Some(id) = id {
                    self.ask_reset(id);
                }
            }
            KeyCode::Esc => self.overlay = None,
            // A reset counting down is taken back from here too.
            KeyCode::Char('z') if ctrl => {
                self.undo();
            }
            KeyCode::Char(_) if !ctrl => self.type_in_composer(k),
            _ => {}
        }
    }

    /// A key in the Analytics dialog: Tab changes the grouping, Shift+Tab the ranking's order (by
    /// tokens, by time in build and tests), the arrows choose a cell (Left from the last 30 days
    /// takes the last cell), Up and Down walk the ranking, Enter opens the conversation
    /// highlighted, Backspace goes back to the last 30 days.
    pub(super) fn analytics_key(&mut self, k: KeyEvent, ctrl: bool) {
        let Some(Overlay::Analytics(a)) = &mut self.overlay else {
            return;
        };
        let n = a.cells().len();
        let mut ask = true;
        match k.code {
            KeyCode::Tab => {
                a.grouping = match a.grouping {
                    Grouping::Days => Grouping::Weeks,
                    Grouping::Weeks => Grouping::Months,
                    Grouping::Months => Grouping::Days,
                };
                a.chosen = None;
            }
            KeyCode::BackTab => {
                a.rank = match a.rank {
                    Rank::Tokens => Rank::Build,
                    Rank::Build => Rank::Tokens,
                };
                a.sel = 0;
            }
            KeyCode::Left if n > 0 => {
                a.chosen = Some(a.chosen.map_or(n - 1, |c| c.saturating_sub(1)));
            }
            KeyCode::Right if n > 0 => {
                a.chosen = a.chosen.map(|c| (c + 1).min(n - 1));
            }
            KeyCode::Backspace => a.chosen = None,
            KeyCode::Up => {
                a.sel = a.sel.saturating_sub(1);
                ask = false;
            }
            KeyCode::Down => {
                let top = a.data.as_ref().map_or(0, |d| d.top.len());
                a.sel = (a.sel + 1).min(top.saturating_sub(1));
                ask = false;
            }
            KeyCode::Enter => {
                let open = a
                    .data
                    .as_ref()
                    .and_then(|d| d.top.get(a.sel))
                    .filter(|c| !c.trashed && !c.title.is_empty())
                    // Owned: the dialog closes before the conversation is selected.
                    .map(|c| c.id.clone());
                if let Some(id) = open {
                    // Kept: opened again, the dialog comes back as it is.
                    if let Some(Overlay::Analytics(d)) = self.overlay.take() {
                        self.analytics_kept = Some(d);
                    }
                    self.select(&id);
                }
                return;
            }
            KeyCode::Esc => {
                self.overlay = None;
                return;
            }
            KeyCode::Char(_) if !ctrl => {
                self.type_in_composer(k);
                return;
            }
            _ => ask = false,
        }
        if ask {
            self.ask_analytics();
        }
    }

    /// "Use a reset" for `connector`: a ChatGPT account with banked resets. Never spent at once:
    /// the countdown of an undo first, then the engine spends one (`reset_when_due`).
    pub(super) fn ask_reset(&mut self, connector: String) {
        let has = self.connectors.iter().any(|v| {
            v.config.id == connector
                && v.config.kind == alpaa_engine::config::ConnectorKind::ChatgptAccount
                && v.usage.resets.is_some_and(|n| n > 0)
        });
        // One countdown at a time: asked again meanwhile, it goes on as it was.
        if has && self.reset_wait.is_none() {
            self.reset_wait = Some((connector, self.now));
        }
    }

    /// The countdown of a reset ran out with no Ctrl+Z: it is spent now.
    pub(super) fn reset_when_due(&mut self, now: Instant) {
        if self
            .reset_wait
            .as_ref()
            .is_some_and(|(_, at)| now.saturating_duration_since(*at) >= UNDO)
            && let Some((connector, _)) = self.reset_wait.take()
        {
            self.port.use_reset(&connector);
        }
    }

    /// The account whose reset counts down (its id and its name), and the seconds left
    /// (rounded up).
    pub fn reset_countdown(&self) -> Option<(&str, &str, u64)> {
        let (connector, at) = self.reset_wait.as_ref()?;
        let left = (*at + UNDO).saturating_duration_since(self.now);
        let name = self
            .connectors
            .iter()
            .find(|v| v.config.id == *connector)
            .map_or(connector.as_str(), |v| v.config.name.as_str());
        Some((connector, name, left.as_millis().div_ceil(1000) as u64))
    }

    /// When the countdown of a reset runs out, if one runs.
    pub(super) fn reset_due_at(&self) -> Option<Instant> {
        self.reset_wait.as_ref().map(|(_, at)| *at + UNDO)
    }

    /// What spending a reset came to, said on the status line a moment.
    pub(super) fn reset_said(&mut self, connector: &str, said: alpaa_engine::resets::ResetSaid) {
        let name = self
            .connectors
            .iter()
            .find(|v| v.config.id == connector)
            .map_or(connector, |v| v.config.name.as_str());
        let line = alpaa_engine::usage::said::reset_said(name, &said);
        self.reset_line = Some((line, self.now));
    }

    /// The line of a reset spent, while it shows.
    pub fn reset_line(&self) -> Option<&str> {
        self.reset_line
            .as_ref()
            .filter(|(_, at)| self.now.saturating_duration_since(*at) < SAID)
            .map(|(l, _)| l.as_str())
    }

    /// When the line of a reset spent goes, if one shows.
    pub(super) fn reset_line_ends(&self) -> Option<Instant> {
        self.reset_line.as_ref().map(|(_, at)| *at + SAID)
    }

    /// The ChatGPT account at its limit in the conversation shown that has banked resets: what
    /// the palette and the status line offer to spend one of.
    pub fn resettable(&self) -> Option<&alpaa_engine::ConnectorView> {
        let pick = self.pick()?;
        self.connectors.iter().find(|v| {
            v.config.id == pick.connector
                && v.config.kind == alpaa_engine::config::ConnectorKind::ChatgptAccount
                && v.usage.resets.is_some_and(|n| n > 0)
                && v.limited_for(&pick.model)
                    .is_some_and(|at| at > self.now_ms)
        })
    }
}
