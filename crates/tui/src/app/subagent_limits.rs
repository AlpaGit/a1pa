//! Arbitrary positive simultaneous counts, edited without leaving the conversation.

use alpaa_engine::setting_list::Change;
use alpaa_engine::subchats::limits::{Limits, Status, said};
use crossterm::event::{KeyCode, KeyEvent};

use super::dialog_keys::edit_field;
use super::{App, Overlay};
use crate::composer::Composer;
use crate::port::Port;

pub struct Dialog {
    pub global: bool,
    pub status: Option<Status>,
    pub sel: usize,
    pub field: Option<Composer>,
    pub error: Option<&'static str>,
}

impl<P: Port> App<P> {
    pub(super) fn open_subagent_limits(&mut self, global: bool) {
        let status = if global {
            let limits = self.port.model_order().subagents;
            Some(Status {
                own: Some(limits),
                limits,
                ..Status::default()
            })
        } else {
            self.subagent_limits
                .as_ref()
                .filter(|(id, _)| Some(id) == self.current.as_ref())
                .map(|(_, s)| *s)
        };
        self.overlay = Some(Overlay::SubagentLimits(Dialog {
            global,
            status,
            sel: 0,
            field: None,
            error: None,
        }));
        if !global {
            self.ask_subagent_limits();
        }
    }

    pub(super) fn ask_subagent_limits(&mut self) {
        let Some(id) = self.current.as_deref() else {
            return;
        };
        self.subagent_limits_asked += 1;
        self.subagent_limits_at = Some(self.now);
        self.port
            .read_subagent_limits(self.subagent_limits_asked, id);
    }

    pub(super) fn follow_subagent_limits(&mut self) {
        let bounded = self.subagent_limits.as_ref().is_some_and(|(id, s)| {
            Some(id) == self.current.as_ref()
                && (s.limits.total.is_some() || s.limits.each.is_some())
        });
        let open = matches!(self.overlay, Some(Overlay::SubagentLimits(ref d)) if !d.global);
        let changed = self
            .subagent_limits
            .as_ref()
            .is_none_or(|(id, _)| Some(id) != self.current.as_ref());
        if (changed || bounded || open)
            && self.subagent_limits_at.is_none_or(|at| {
                self.now.saturating_duration_since(at) >= std::time::Duration::from_secs(2)
            })
        {
            self.ask_subagent_limits();
        }
    }

    pub(super) fn subagent_limits_came(&mut self, n: u64, id: String, status: Option<Status>) {
        if n != self.subagent_limits_asked || self.current.as_deref() != Some(&id) {
            return;
        }
        if let Some(s) = status {
            self.subagent_limits = Some((id, s));
            if let Some(Overlay::SubagentLimits(d)) = &mut self.overlay
                && !d.global
            {
                d.status = Some(s);
            }
        }
    }

    pub(super) fn subagent_limits_key(&mut self, key: KeyEvent, ctrl: bool) {
        let Some(Overlay::SubagentLimits(d)) = &mut self.overlay else {
            return;
        };
        if let Some(field) = &mut d.field {
            match key.code {
                KeyCode::Esc => {
                    d.field = None;
                    d.error = None;
                }
                KeyCode::Enter => match said::parse(&field.text) {
                    Err(e) => d.error = Some(e),
                    Ok(count) => {
                        let Some(s) = d.status else { return };
                        let mut limits = s.own.unwrap_or(s.limits);
                        if d.sel == 0 {
                            limits.total = count;
                        } else {
                            limits.each = count;
                        }
                        d.field = None;
                        d.error = None;
                        self.keep_subagent_limits(Some(limits));
                    }
                },
                _ => {
                    edit_field(field, key, ctrl);
                }
            }
            return;
        }
        match key.code {
            KeyCode::Esc => self.overlay = None,
            KeyCode::Up | KeyCode::BackTab => d.sel = (d.sel + 3) % 4,
            KeyCode::Down | KeyCode::Tab => d.sel = (d.sel + 1) % 4,
            KeyCode::Enter => {
                let Some(s) = d.status else { return };
                let mut limits = s.own.unwrap_or(s.limits);
                match d.sel {
                    0 | 1 => {
                        let n = if d.sel == 0 {
                            limits.total
                        } else {
                            limits.each
                        };
                        // Owned: the number is edited independently until Enter validates it.
                        d.field = Some(Composer::with(
                            &n.map(|n| n.to_string()).unwrap_or_default(),
                        ));
                    }
                    2 => {
                        limits.a1pa_only = !limits.a1pa_only;
                        self.keep_subagent_limits(Some(limits));
                    }
                    _ => self.keep_subagent_limits(None),
                }
            }
            _ => {}
        }
    }

    fn keep_subagent_limits(&mut self, limits: Option<Limits>) {
        let Some(Overlay::SubagentLimits(d)) = &mut self.overlay else {
            return;
        };
        if d.global {
            let limits = limits.unwrap_or_default();
            self.port.apply_setting(Change::Subagents(limits));
            d.status = Some(Status {
                own: Some(limits),
                limits,
                ..Status::default()
            });
        } else if let Some(id) = self.current.as_deref() {
            self.port.set_subagent_limits(id, limits);
            if let Some(s) = &mut d.status {
                s.own = limits;
            }
            self.ask_subagent_limits();
        }
    }
}
