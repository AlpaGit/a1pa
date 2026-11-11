//! The automatic switch, in its dialog as in the window's settings (docs/CONNECTORS.md §4): on
//! or off, its strategy, its thresholds (the five hours', the week's or the same), and each
//! connector of its list in or out of the rotation (a key let in as a last resort or not), an
//! account's own threshold (left and right on its row), moved in the user's order. Each change
//! goes to the engine and shows at once (`SwitchChange::apply` on this copy, the settings' own
//! word following).

use alpaa_engine::Strategy;
use alpaa_engine::config::{Config, SwitchConfig};
use alpaa_engine::rotation::{LONG_LINES, OWN_LINES, SHORT_LINES, STRATEGIES};
use alpaa_engine::setting_list::SwitchChange;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::App;
use super::overlay::Overlay;
use crate::port::Port;

/// A row of the dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SwitchRow {
    Enabled,
    Strategy,
    Short,
    Long,
    /// A connector of the switch's list, by its id.
    Connector(String),
}

pub struct SwitchDialog {
    pub sel: usize,
}

/// The rows, for settings `cfg`: on its own while the switch is off.
pub fn rows(cfg: &Config) -> Vec<SwitchRow> {
    if !cfg.switch.enabled {
        return vec![SwitchRow::Enabled];
    }
    // Allocated: a row per connector of the list, once per drawing or key.
    let mut out = vec![
        SwitchRow::Enabled,
        SwitchRow::Strategy,
        SwitchRow::Short,
        SwitchRow::Long,
    ];
    out.extend(
        alpaa_engine::switch_list(cfg)
            .into_iter()
            .map(|id| SwitchRow::Connector(id.to_string())),
    );
    out
}

/// The value after (`by` = 1) or before (`by` = -1) `now` among `among`, going round.
fn step<T: PartialEq + Copy>(among: &[T], now: T, by: isize) -> T {
    let at = among.iter().position(|x| *x == now).unwrap_or(0) as isize;
    let n = among.len() as isize;
    among[((at + by) % n + n) as usize % among.len()]
}

/// The line in percent a share of a window stands for.
pub fn pct(v: f32) -> u8 {
    alpaa_engine::rotation::pct(v)
}

/// The value after (`by` = 1) or before among None, then `among`, going round.
fn step_or_none(among: &[u8], now: Option<u8>, by: isize) -> Option<u8> {
    // Allocated: a few values, once per key.
    let all: Vec<Option<u8>> = std::iter::once(None)
        .chain(among.iter().copied().map(Some))
        .collect();
    step(&all, now, by)
}

impl<P: Port> App<P> {
    /// The settings the dialog shows: the switch as known here, with the connectors.
    pub fn switch_settings(&self) -> Config {
        Config {
            // Copied: the dialog's own view of the switch and of the connectors (a few each).
            switch: self.switch.clone(),
            connectors: self.connectors.iter().map(|v| v.config.clone()).collect(),
            ..Config::default()
        }
    }

    pub(super) fn open_switch(&mut self) {
        self.overlay = Some(Overlay::Switch(SwitchDialog { sel: 0 }));
    }

    /// A change of the switch: here at once, then in the engine.
    fn switch_apply(&mut self, change: SwitchChange) {
        let mut cfg = self.switch_settings();
        change.apply(&mut cfg);
        self.switch = cfg.switch;
        self.switch_asked = Some(std::time::Instant::now());
        self.port.switch_change(change);
    }

    /// The row at `k` changed: its next value (`by` = 1), or the one before.
    fn switch_turn(&mut self, row: &SwitchRow, by: isize) {
        let cfg = self.switch_settings();
        let s = &cfg.switch;
        let change = match row {
            SwitchRow::Enabled => {
                self.switch.enabled = !s.enabled;
                self.switch_asked = Some(std::time::Instant::now());
                self.port.set_switch(!s.enabled);
                return;
            }
            SwitchRow::Strategy => SwitchChange::Strategy(step(&STRATEGIES, s.strategy, by)),
            SwitchRow::Short => SwitchChange::Line {
                short: true,
                pct: step(&SHORT_LINES, pct(s.short_line), by),
            },
            SwitchRow::Long => match step_or_none(&LONG_LINES, s.week_line.map(pct), by) {
                Some(p) => SwitchChange::Line {
                    short: false,
                    pct: p,
                },
                None => SwitchChange::WeekFollows,
            },
            SwitchRow::Connector(id) => {
                let Some(c) = cfg.connector(id) else {
                    return;
                };
                // A key is let in as a last resort or not; an account is in or out.
                if c.kind.costs_money() {
                    SwitchChange::Paid {
                        // Owned: the change names the connector.
                        connector: id.clone(),
                        paid: !s.paid.contains(id),
                    }
                } else {
                    SwitchChange::Out {
                        // Owned: the change names the connector.
                        connector: id.clone(),
                        out: !s.out.contains(id),
                    }
                }
            }
        };
        self.switch_apply(change);
    }

    pub(super) fn switch_key(&mut self, k: KeyEvent, ctrl: bool) {
        let rows = rows(&self.switch_settings());
        let Some(Overlay::Switch(d)) = &mut self.overlay else {
            return;
        };
        d.sel = d.sel.min(rows.len().saturating_sub(1));
        let sel = d.sel;
        let shift = k.modifiers.contains(KeyModifiers::SHIFT);
        match k.code {
            // In the user's order, a connector moves up or down.
            KeyCode::Up | KeyCode::Down if shift => {
                if let (Some(SwitchRow::Connector(id)), Strategy::MyOrder) =
                    (rows.get(sel), self.switch.strategy)
                {
                    let by = if k.code == KeyCode::Up { -1 } else { 1 };
                    let to = (sel as isize + by).clamp(4, rows.len() as isize - 1) as usize;
                    self.switch_apply(SwitchChange::Move {
                        // Owned: the change names the connector.
                        connector: id.clone(),
                        by: by as i32,
                    });
                    if let Some(Overlay::Switch(d)) = &mut self.overlay {
                        d.sel = to;
                    }
                }
            }
            KeyCode::Up => d.sel = sel.saturating_sub(1),
            KeyCode::Down | KeyCode::Tab => d.sel = (sel + 1).min(rows.len() - 1),
            // On an account's row, left and right step its own threshold.
            KeyCode::Left | KeyCode::Right
                if matches!(rows.get(sel), Some(SwitchRow::Connector(id))
                    if self.connectors.iter().any(|v| v.config.id == *id && v.config.kind.is_account())) =>
            {
                if let Some(SwitchRow::Connector(id)) = rows.get(sel) {
                    let by = if k.code == KeyCode::Right { 1 } else { -1 };
                    let own = self.switch.window.get(id).copied().map(pct);
                    self.switch_apply(SwitchChange::Own {
                        // Owned: the change names the connector.
                        connector: id.clone(),
                        pct: step_or_none(&OWN_LINES, own, by),
                    });
                }
            }
            KeyCode::Enter | KeyCode::Right | KeyCode::Char(' ') => {
                if let Some(row) = rows.get(sel) {
                    self.switch_turn(row, 1);
                }
            }
            KeyCode::Left => {
                if let Some(row) = rows.get(sel) {
                    self.switch_turn(row, -1);
                }
            }
            KeyCode::Esc => self.overlay = None,
            KeyCode::Char(_) if !ctrl => self.type_in_composer(k),
            _ => {}
        }
    }

    /// A rotation's or a project's entry of the palette, run.
    pub(super) fn rotation(&mut self, gesture: alpaa_engine::rotation::Gesture) {
        match gesture {
            alpaa_engine::rotation::Gesture::Switch(change) => self.switch_apply(change),
            alpaa_engine::rotation::Gesture::Project { key, state } => self.set_project(key, state),
        }
    }

    /// The settings' switch, read now and then: a change made here holds until they say it
    /// too, a few seconds at most.
    pub(super) fn follow_switch(&mut self, read: SwitchConfig, now: std::time::Instant) {
        match self.switch_asked {
            Some(at) if now < at + super::LOOK_ASKED && read != self.switch => {}
            _ => {
                self.switch_asked = None;
                self.switch = read;
            }
        }
    }
}
