//! Permanent model redirections dialog in the terminal (`alpaa_engine::redirect`): list rules,
//! toggle active/paused, cycle target effort, add a rule (input model, then exact account and
//! model) or remove one. Each change applies locally at once and goes through `Port::redirect_change`.

use alpaa_engine::config::Config;
use alpaa_engine::connect::Offering;
use alpaa_engine::redirect::{self, ModelRedirect, RedirectChange};
use crossterm::event::{KeyCode, KeyEvent};

use super::App;
use super::overlay::Overlay;
use crate::port::Port;
use crate::texts;

/// Which screen of the redirects dialog is open.
pub enum RedirectStep {
    /// Existing rules list.
    List,
    /// Choosing an account-agnostic input model (`redirect::sources`).
    PickFrom { sel: usize },
    /// Choosing an exact target connector and model for `from`.
    PickTo { from: String, sel: usize },
}

pub struct RedirectsDialog {
    pub sel: usize,
    pub step: RedirectStep,
}

/// One selectable target `(connector_id, model_id, display_label)` in `PickTo`.
pub struct TargetChoice {
    pub connector: String,
    pub model: String,
    pub label: String,
}

/// All `(connector, model)` targets offered by `app.connectors`, in the user's configured order.
pub fn targets<P: Port>(app: &App<P>) -> Vec<TargetChoice> {
    // Allocated: one entry per offered model across connectors, once per key or draw.
    let mut out = Vec::new();
    for v in &app.connectors {
        let o = Offering::of(v);
        let account = alpaa_engine::providers::titled(&v.config);
        let models = o.models();
        for m in alpaa_engine::picks::ordered(&v.config.id, &models, &app.order) {
            let model_label = o.label(m, texts::demo());
            out.push(TargetChoice {
                // Owned: the dialog keeps ids when the user selects one.
                connector: v.config.id.clone(),
                model: m.to_string(),
                label: format!("{account}, {model_label}"),
            });
        }
    }
    out
}

impl<P: Port> App<P> {
    pub(super) fn open_redirects(&mut self) {
        self.overlay = Some(Overlay::Redirects(RedirectsDialog {
            sel: 0,
            step: RedirectStep::List,
        }));
    }

    fn redirect_apply(&mut self, change: RedirectChange) {
        let mut cfg = Config {
            // Cloned: applies the same pure transition locally before the host confirms.
            redirects: self.redirects.clone(),
            ..Config::default()
        };
        change.apply(&mut cfg);
        self.redirects = cfg.redirects;
        self.redirects_asked = Some(std::time::Instant::now());
        self.port.redirect_change(change);
    }

    pub(super) fn follow_redirects(&mut self, read: Vec<ModelRedirect>, now: std::time::Instant) {
        match self.redirects_asked {
            Some(at) if now < at + super::LOOK_ASKED && read != self.redirects => {}
            _ => {
                self.redirects_asked = None;
                self.redirects = read;
            }
        }
    }

    pub(super) fn redirects_key(&mut self, k: KeyEvent, ctrl: bool) {
        let step_kind = match &self.overlay {
            Some(Overlay::Redirects(d)) => match &d.step {
                RedirectStep::List => 0,
                RedirectStep::PickFrom { .. } => 1,
                RedirectStep::PickTo { .. } => 2,
            },
            _ => return,
        };
        match step_kind {
            0 => self.redirects_list_key(k, ctrl),
            1 => self.redirects_from_key(k),
            _ => self.redirects_to_key(k),
        }
    }

    fn redirects_list_key(&mut self, k: KeyEvent, ctrl: bool) {
        let len = self.redirects.len();
        let sel = match &mut self.overlay {
            Some(Overlay::Redirects(d)) => {
                d.sel = d.sel.min(len.saturating_sub(1));
                d.sel
            }
            _ => return,
        };
        match k.code {
            KeyCode::Up | KeyCode::BackTab => {
                if let Some(Overlay::Redirects(d)) = &mut self.overlay {
                    d.sel = sel.saturating_sub(1);
                }
            }
            KeyCode::Down | KeyCode::Tab => {
                if let Some(Overlay::Redirects(d)) = &mut self.overlay {
                    d.sel = (sel + 1).min(len.saturating_sub(1));
                }
            }
            KeyCode::Enter | KeyCode::Char(' ') if len > 0 => {
                // Cloned: key sent to the engine past the borrow of `self.redirects`.
                let from = self.redirects[sel].from.clone();
                let enabled = !self.redirects[sel].enabled;
                self.redirect_apply(RedirectChange::SetEnabled { from, enabled });
            }
            KeyCode::Char('a' | 'A' | 'n' | 'N') if !ctrl => {
                if !self.connectors.is_empty()
                    && let Some(Overlay::Redirects(d)) = &mut self.overlay
                {
                    d.step = RedirectStep::PickFrom { sel: 0 };
                }
            }
            KeyCode::Char('d' | 'D') | KeyCode::Delete if !ctrl && len > 0 => {
                // Cloned: key sent to the engine past the borrow of `self.redirects`.
                let from = self.redirects[sel].from.clone();
                self.redirect_apply(RedirectChange::Remove { from });
                if let Some(Overlay::Redirects(d)) = &mut self.overlay {
                    d.sel = sel.min(self.redirects.len().saturating_sub(1));
                }
            }
            KeyCode::Char('e' | 'E') if !ctrl && len > 0 => {
                let rule = &self.redirects[sel];
                // Allocated: supported effort names for this target model, once on keypress.
                let levels: Vec<String> = self
                    .connectors
                    .iter()
                    .find(|v| v.config.id == rule.connector)
                    .map(|v| {
                        Offering::of(v)
                            .efforts(&rule.model)
                            .into_iter()
                            .map(str::to_string)
                            .collect()
                    })
                    .unwrap_or_default();
                if !levels.is_empty() {
                    let next = match rule.effort.as_deref() {
                        // Cloned: owned effort string sent inside `RedirectChange::Update`.
                        None => levels.first().cloned(),
                        Some(cur) => match levels.iter().position(|l| l == cur) {
                            Some(i) if i + 1 < levels.len() => Some(levels[i + 1].clone()),
                            _ => None,
                        },
                    };
                    // Cloned: key sent to the engine past the borrow of `self.redirects`.
                    let key = rule.from.clone();
                    self.redirect_apply(RedirectChange::Update {
                        key,
                        from: None,
                        target: None,
                        effort: Some(next),
                    });
                }
            }
            KeyCode::Esc => self.overlay = None,
            _ => {}
        }
    }

    fn redirects_from_key(&mut self, k: KeyEvent) {
        let opts = redirect::sources(&self.connectors, texts::demo());
        let len = opts.len();
        let sel = match &mut self.overlay {
            Some(Overlay::Redirects(d)) => match &mut d.step {
                RedirectStep::PickFrom { sel } => {
                    *sel = (*sel).min(len.saturating_sub(1));
                    *sel
                }
                _ => return,
            },
            _ => return,
        };
        match k.code {
            KeyCode::Up | KeyCode::BackTab => {
                if let Some(Overlay::Redirects(RedirectsDialog {
                    step: RedirectStep::PickFrom { sel: s },
                    ..
                })) = &mut self.overlay
                {
                    *s = sel.saturating_sub(1);
                }
            }
            KeyCode::Down | KeyCode::Tab => {
                if let Some(Overlay::Redirects(RedirectsDialog {
                    step: RedirectStep::PickFrom { sel: s },
                    ..
                })) = &mut self.overlay
                {
                    *s = (sel + 1).min(len.saturating_sub(1));
                }
            }
            KeyCode::Enter if len > 0 => {
                // Cloned: stored in `PickTo` until the target is chosen.
                let from = opts[sel].id.clone();
                if let Some(Overlay::Redirects(d)) = &mut self.overlay {
                    d.step = RedirectStep::PickTo { from, sel: 0 };
                }
            }
            KeyCode::Esc => {
                if let Some(Overlay::Redirects(d)) = &mut self.overlay {
                    d.step = RedirectStep::List;
                }
            }
            _ => {}
        }
    }

    fn redirects_to_key(&mut self, k: KeyEvent) {
        let choices = targets(self);
        let len = choices.len();
        let (from, sel) = match &mut self.overlay {
            Some(Overlay::Redirects(d)) => match &mut d.step {
                RedirectStep::PickTo { from, sel } => {
                    *sel = (*sel).min(len.saturating_sub(1));
                    // Cloned: outlives the mutable borrow of `self.overlay`.
                    (from.clone(), *sel)
                }
                _ => return,
            },
            _ => return,
        };
        match k.code {
            KeyCode::Up | KeyCode::BackTab => {
                if let Some(Overlay::Redirects(RedirectsDialog {
                    step: RedirectStep::PickTo { sel: s, .. },
                    ..
                })) = &mut self.overlay
                {
                    *s = sel.saturating_sub(1);
                }
            }
            KeyCode::Down | KeyCode::Tab => {
                if let Some(Overlay::Redirects(RedirectsDialog {
                    step: RedirectStep::PickTo { sel: s, .. },
                    ..
                })) = &mut self.overlay
                {
                    *s = (sel + 1).min(len.saturating_sub(1));
                }
            }
            KeyCode::Enter if len > 0 => {
                let choice = &choices[sel];
                // Cloned: kept to locate the updated or appended row after `Add`.
                let added_from = from.clone();
                self.redirect_apply(RedirectChange::Add(ModelRedirect::new(
                    from,
                    // Cloned: owned connector and model ids for the new rule.
                    choice.connector.clone(),
                    choice.model.clone(),
                    None,
                )));
                let at = self
                    .redirects
                    .iter()
                    .position(|r| r.from.eq_ignore_ascii_case(&added_from))
                    .unwrap_or_else(|| self.redirects.len().saturating_sub(1));
                if let Some(Overlay::Redirects(d)) = &mut self.overlay {
                    d.step = RedirectStep::List;
                    d.sel = at;
                }
            }
            KeyCode::Esc => {
                if let Some(Overlay::Redirects(d)) = &mut self.overlay {
                    d.step = RedirectStep::PickFrom { sel: 0 };
                }
            }
            _ => {}
        }
    }
}
