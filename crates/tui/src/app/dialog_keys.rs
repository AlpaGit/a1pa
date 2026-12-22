//! The keys in what floats: the model picker's filter, the palette's field, the modes, the
//! signature colors, the keys' dialog. A letter typed where no field takes it goes to the composer
//! (AGENTS.md §3).

use std::time::Instant;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::overlay::{Entry, Overlay};
use super::{App, Focus};
use crate::composer::Composer;
use crate::port::Port;

/// The digit a key of the digit row stands for, 1 to 9: the digit itself, or what a French
/// (AZERTY) keyboard types there unshifted.
fn digit_row(c: char) -> Option<usize> {
    match c {
        '1'..='9' => c.to_digit(10).map(|d| d as usize),
        _ => "&é\"'(-è_ç".chars().position(|x| x == c).map(|k| k + 1),
    }
}

impl<P: Port> App<P> {
    /// A dialog's row `k` clicked: highlighted, then chosen as Enter would.
    pub(super) fn dialog_choose(&mut self, k: usize) {
        match &mut self.overlay {
            Some(Overlay::Panel) => return self.panel_click(k),
            Some(Overlay::Picker(p)) => p.sel = k,
            Some(Overlay::Palette(s)) => s.sel = k,
            Some(Overlay::Modes(m)) => m.sel = k,
            Some(Overlay::Signatures(s)) => s.sel = k,
            Some(Overlay::Shells(s)) => s.sel = k,
            Some(Overlay::Providers(p)) => p.sel = k,
            Some(Overlay::Usage(u)) => u.sel = k,
            Some(Overlay::Switch(d)) => d.sel = k,
            Some(Overlay::Redirects(d)) => match &mut d.step {
                super::RedirectStep::List => d.sel = k,
                super::RedirectStep::PickFrom { sel } | super::RedirectStep::PickTo { sel, .. } => {
                    *sel = k;
                }
            },
            Some(Overlay::Skills(d)) => d.sel = k,
            Some(Overlay::Mcp(d)) => d.sel = k,
            Some(Overlay::Scripts(d)) => d.sel = k,
            Some(Overlay::Goal(d)) => d.sel = k,
            Some(Overlay::Decisions(d)) => {
                d.sel = k;
                d.choice = 0;
            }
            Some(Overlay::Context(p)) => p.sel = k,
            Some(Overlay::Registry(d)) => d.sel = k,
            Some(Overlay::Folders(d)) => d.sel = k,
            Some(Overlay::Track(d)) => d.sel = k,
            Some(Overlay::Tasks(d)) => d.sel = k,
            Some(Overlay::Presets(d)) if d.edit.is_none() => d.sel = k,
            Some(Overlay::Settings(d)) => d.sel = k,
            Some(Overlay::SubagentLimits(d)) if d.field.is_none() => d.sel = k,
            Some(Overlay::SubagentLimits(_)) => return,
            Some(Overlay::Ready(d)) => match &mut d.open {
                None => d.sel = k,
                Some(super::ReadyOpen::Choices { sel, .. }) => *sel = k,
                // Its note's line takes no click.
                Some(super::ReadyOpen::Note(_)) => return,
            },
            // While one is changed, its lines take no click.
            Some(Overlay::Presets(_)) => return,
            Some(Overlay::Worklists(d)) => {
                d.sel = k;
                d.item = None;
            }
            Some(Overlay::Links(d)) => d.sel = k,
            Some(Overlay::Unfinished(d)) => d.sel = k,
            Some(Overlay::Recall(d)) => d.sel = k,
            // A row clicked: the thread opens on it, whatever look is due.
            Some(Overlay::Goto(_)) => return self.goto_click(k),
            Some(Overlay::Export(d)) => d.sel = k,
            // A row clicked: its box ticked, nothing imported yet.
            Some(Overlay::Import(_)) => return self.import_tick(Some(k)),
            // The services' list is the one with rows; the fields take no click.
            Some(Overlay::Server(d)) if d.form.is_none() => d.sel = k,
            Some(Overlay::Server(_))
            | Some(Overlay::Instance(_))
            | Some(Overlay::Help(_))
            | Some(Overlay::Agent(_))
            | Some(Overlay::Side(_))
            | Some(Overlay::Fresh(_))
            | Some(Overlay::EditSent(_))
            | Some(Overlay::Phone(_))
            | Some(Overlay::Analytics(_))
            | Some(Overlay::Spread(..))
            | Some(Overlay::Machine(_))
            | Some(Overlay::Browser(_))
            | Some(Overlay::Bench(_))
            | None => {
                return;
            }
        }
        self.overlay_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE), false);
    }

    pub(super) fn overlay_key(&mut self, k: KeyEvent, ctrl: bool) {
        self.overlay_key_of(k, ctrl);
        // A dialog the settings opened, closed: Escape comes back to the settings, any
        // other way out leaves them.
        if self.overlay.is_none()
            && let Some(back) = self.settings_back.take()
            && k.code == KeyCode::Esc
        {
            self.overlay = Some(Overlay::Settings(back));
        }
    }

    /// Whether the dialog open is one of fields (a server's key, a connector's variables, an
    /// agent's note): the clipboard's image or files never go into it.
    pub(super) fn fields_dialog(&self) -> bool {
        matches!(
            self.overlay,
            Some(
                Overlay::Server(_)
                    | Overlay::Instance(_)
                    | Overlay::Worklists(_)
                    | Overlay::Goto(_)
                    | Overlay::EditSent(_)
                    | Overlay::Presets(_)
                    | Overlay::Ready(_)
                    | Overlay::Bench(_)
            )
        )
    }

    /// After any input: the settings wait aside only while the dialog they opened shows (a
    /// click, a paste or a key elsewhere may have closed it).
    pub(super) fn settings_forget(&mut self) {
        if self.overlay.is_none() {
            self.settings_back = None;
        }
    }

    fn overlay_key_of(&mut self, k: KeyEvent, ctrl: bool) {
        // The phone's card judges Enter by the pause before it: taken before Enter counts.
        if matches!(self.overlay, Some(Overlay::Phone(_))) {
            return self.phone_key(k);
        }
        let now = Instant::now();
        // A key in a dialog is typing too: a card that comes meanwhile takes no message until
        // the user pauses (AGENTS.md §3, "Focus").
        self.keystroke(now);
        let actions = self.actions();
        let models = self.model_entries();
        // The palette's rows, only while it is open: no other dialog reads them.
        let rows = match self.overlay {
            Some(Overlay::Palette(_)) => self.family_rows(),
            _ => Vec::new(),
        };
        if k.code == KeyCode::Enter {
            // What Enter does here, it does not do to a card that comes up meanwhile.
            self.pressed();
        }
        // The dialogs of what the window's "+" menu adds (`adds`).
        match self.overlay {
            Some(Overlay::Browser(_)) => return self.browser_key(k),
            Some(Overlay::Bench(_)) => return self.bench_key(k),
            Some(Overlay::Context(_)) => return self.context_key(k, ctrl),
            Some(Overlay::Folders(_)) => return self.folders_key(k, ctrl),
            Some(Overlay::Import(_)) => return self.import_key(k, ctrl),
            Some(Overlay::Recall(_)) => return self.recall_key(k, ctrl),
            Some(Overlay::Goto(_)) => return self.goto_key(k, ctrl),
            Some(Overlay::EditSent(_)) => return self.edit_sent_key(k, ctrl),
            Some(Overlay::Export(_)) => return self.export_key(k, ctrl),
            _ => {}
        }
        match &mut self.overlay {
            Some(Overlay::Browser(_)) => {}
            Some(Overlay::Bench(_)) => {}
            Some(Overlay::Picker(p)) => match k.code {
                KeyCode::Up => p.step(-1, &self.connectors),
                KeyCode::Down | KeyCode::Tab => p.step(1, &self.connectors),
                // Alt+1 to 9: the conversation's connector's N-th model (the digit row of a
                // French keyboard types its own characters unshifted: they count as the digits).
                KeyCode::Char(d)
                    if k.modifiers.contains(KeyModifiers::ALT) && digit_row(d).is_some() =>
                {
                    let pick = digit_row(d).and_then(|n| p.nth(&self.connectors, n));
                    if let Some(pick) = pick {
                        self.overlay = None;
                        self.choose_keeping(pick);
                    }
                }
                KeyCode::Enter => {
                    let line = p.lines(&self.connectors).into_iter().nth(p.sel);
                    self.overlay = None;
                    match line {
                        Some(crate::app::picker::Line::Model(pick)) => self.choose_keeping(pick),
                        Some(crate::app::picker::Line::Preset(name)) => self.apply_preset(&name),
                        None => {}
                    }
                }
                // Back to the panel it was opened from, else closed.
                KeyCode::Esc => self.overlay = p.back.then_some(Overlay::Panel),
                _ => {
                    if edit_field(&mut p.filter, k, ctrl) {
                        p.typed(&self.connectors);
                    }
                }
            },
            Some(Overlay::Panel) => self.panel_key(k),
            Some(Overlay::Palette(s)) => match k.code {
                KeyCode::Esc => self.overlay = None,
                KeyCode::Up => {
                    let n = s.entries(&rows, &actions, &models).len();
                    s.step(-1, n);
                }
                KeyCode::Down | KeyCode::Tab => {
                    let n = s.entries(&rows, &actions, &models).len();
                    s.step(1, n);
                }
                KeyCode::Enter => {
                    let entry = s.entries(&rows, &actions, &models).get(s.sel).cloned();
                    self.overlay = None;
                    self.focus = Focus::Composer;
                    match entry {
                        Some(Entry::Action(a)) => self.run(a),
                        Some(Entry::Pick(pick, _)) => self.choose_keeping(pick),
                        Some(Entry::Speed(speed, _)) => {
                            if let Some(mut pick) = self.pick() {
                                pick.speed = speed;
                                self.choose(pick);
                            }
                        }
                        Some(Entry::Profile(profile, _)) => {
                            if let Some(id) = &self.current {
                                self.port.set_profile(id, Some(profile));
                            }
                        }
                        Some(Entry::Preset(Some(name), _)) => self.apply_preset(&name),
                        Some(Entry::Wake(name, _)) => self.stop_wake(&name),
                        Some(Entry::PauseWake(name, paused, _)) => self.pause_wake(&name, paused),
                        Some(Entry::Job(act, _)) => self.job_act(act),
                        Some(Entry::Script(act, _)) => self.script_act(act),
                        Some(Entry::Room(g, _)) => self.room_gesture(g),
                        Some(Entry::Preset(None, _)) => {
                            self.port.save_preset(self.current.as_deref());
                            self.said_line =
                                Some(alpaa_engine::presets::preset_saved_here().into());
                        }
                        Some(Entry::Instance(id, _)) => self.open_instance(&id),
                        Some(Entry::Rotation(gesture, _)) => self.rotation(gesture),
                        Some(Entry::ImageOrder(order, _)) => self.port.set_image_order(order),
                        Some(Entry::CommitModel(pick, _)) => self.port.set_commit_model(pick),
                        Some(Entry::Conversation(m)) => self.select(&m.id),
                        Some(Entry::Message(hit)) => self.reveal(&hit.conversation, hit.index),
                        Some(Entry::Slash(cmd, words)) => self.slash_run(cmd, &words),
                        Some(Entry::Optimize(pick, _)) => self.optimize(Some(pick)),
                        Some(Entry::Rules(rules, ..)) => self.port.add_tool_rules(rules),
                        None => {}
                    }
                }
                _ => {
                    if edit_field(&mut s.input, k, ctrl) {
                        s.typed(now);
                    }
                }
            },
            Some(Overlay::Modes(m)) => match k.code {
                KeyCode::Up => m.step(-1),
                KeyCode::Down | KeyCode::Tab => m.step(1),
                KeyCode::Home => m.sel = 0,
                KeyCode::End => m.sel = m.rows().saturating_sub(1),
                KeyCode::Enter => {
                    let mode = m.list.get(m.sel).copied();
                    let review = m.agent && m.review.is_some() && m.sel == 0;
                    let review_on = m.review;
                    let after_review = usize::from(m.review.is_some());
                    let auto = m.agent && m.auto.is_some() && m.sel == after_review;
                    let auto_on = m.auto;
                    let after_auto = after_review + usize::from(m.auto.is_some());
                    let limits = m.agent && !m.python_only && m.sel == after_auto;
                    let python = m.agent && m.sel == after_auto + usize::from(!m.python_only);
                    self.overlay = None;
                    if review {
                        self.run(if review_on == Some(true) {
                            super::Action::ReviewOffHere
                        } else {
                            super::Action::ReviewOnHere
                        });
                    } else if auto {
                        self.run(if auto_on == Some(true) {
                            super::Action::AutoAnswersOff
                        } else {
                            super::Action::AutoAnswersOn
                        });
                    } else if limits {
                        self.open_subagent_limits(false);
                    } else if python {
                        self.continue_with_python(!self.python_only());
                    } else if let Some(mode) = mode {
                        self.set_mode(mode);
                    }
                }
                KeyCode::Esc => self.overlay = None,
                KeyCode::Char(_) if !ctrl => self.type_in_composer(k),
                _ => {}
            },
            Some(Overlay::Signatures(s)) => match k.code {
                KeyCode::Up => s.step(-1),
                KeyCode::Down | KeyCode::Tab => s.step(1),
                KeyCode::Enter => {
                    let chosen = s.list.get(s.sel).cloned();
                    self.overlay = None;
                    if let Some(chosen) = chosen {
                        self.set_signature(chosen);
                    }
                }
                KeyCode::Esc => self.overlay = None,
                KeyCode::Char(_) if !ctrl => self.type_in_composer(k),
                _ => {}
            },
            Some(Overlay::Links(d)) => match k.code {
                KeyCode::Up => d.step(-1),
                KeyCode::Down | KeyCode::Tab => d.step(1),
                KeyCode::Enter => {
                    // Shared: the target the dialog listed.
                    let chosen = d.urls.get(d.sel).map(std::sync::Arc::clone);
                    self.overlay = None;
                    if let Some(url) = chosen {
                        self.port.open_link(&url);
                    }
                }
                KeyCode::Esc => self.overlay = None,
                KeyCode::Char(_) if !ctrl => self.type_in_composer(k),
                _ => {}
            },
            // A conversation picked, its processes stopped (gone from the dialog at once).
            Some(Overlay::Machine(d)) => match k.code {
                KeyCode::Up => d.step(-1),
                KeyCode::Down | KeyCode::Tab => d.step(1),
                KeyCode::Enter => self.end_machine_picked(),
                KeyCode::Esc => self.overlay = None,
                KeyCode::Char(_) if !ctrl => self.type_in_composer(k),
                _ => {}
            },
            // A marker opened (it stays listed: another may follow), its place copied.
            Some(Overlay::Unfinished(d)) => match k.code {
                KeyCode::Up => d.step(-1),
                KeyCode::Down | KeyCode::Tab => d.step(1),
                KeyCode::Enter => {
                    // Copied: the row outlives the borrow of the dialog the opening takes.
                    if let Some((folder, mark)) = d.rows.get(d.sel).cloned() {
                        self.open_unfinished_row(folder, &mark);
                    }
                }
                KeyCode::Char('c' | 'C') if !ctrl => self.copied = d.place(),
                KeyCode::Esc => self.overlay = None,
                KeyCode::Char(_) if !ctrl => self.type_in_composer(k),
                _ => {}
            },
            Some(Overlay::Shells(s)) => match k.code {
                KeyCode::Up => s.step(-1),
                KeyCode::Down | KeyCode::Tab => s.step(1),
                KeyCode::Enter => {
                    let chosen = s.chosen();
                    self.overlay = None;
                    self.port.set_agent_shell(chosen);
                }
                KeyCode::Esc => self.overlay = None,
                KeyCode::Char(_) if !ctrl => self.type_in_composer(k),
                _ => {}
            },
            Some(Overlay::Server(_)) => self.server_key(k, ctrl),
            Some(Overlay::Instance(_)) => self.instance_key(k, ctrl),
            Some(Overlay::Registry(_)) => self.registry_key(k, ctrl),
            Some(Overlay::Providers(_)) => self.providers_key(k, ctrl),
            Some(Overlay::Usage(_)) => self.usage_key(k, ctrl),
            Some(Overlay::Switch(_)) => self.switch_key(k, ctrl),
            Some(Overlay::Redirects(_)) => self.redirects_key(k, ctrl),
            Some(Overlay::Skills(_)) => self.skills_key(k, ctrl),
            Some(Overlay::Mcp(_)) => self.mcp_key(k, ctrl),
            Some(Overlay::Scripts(_)) => self.scripts_key(k, ctrl),
            Some(Overlay::Goal(_)) => self.goal_key(k, ctrl),
            Some(Overlay::Decisions(_)) => self.decisions_key(k, ctrl),
            Some(Overlay::Track(_)) => self.track_key(k, ctrl),
            Some(Overlay::Agent(_)) => self.agent_key(k),
            Some(Overlay::Tasks(_)) => self.tasks_key(k, ctrl),
            Some(Overlay::Presets(_)) => self.presets_key(k, ctrl),
            Some(Overlay::Settings(_)) => self.settings_key(k, ctrl),
            Some(Overlay::Ready(_)) => self.ready_key(k, ctrl),
            Some(Overlay::SubagentLimits(_)) => self.subagent_limits_key(k, ctrl),
            Some(Overlay::Worklists(_)) => self.worklists_key(k, ctrl),
            // Its rows scroll where they do not all fit (the drawing keeps them in range).
            Some(Overlay::Spread(top, call)) => match k.code {
                KeyCode::Esc | KeyCode::Enter => self.overlay = None,
                // The next kind of call told, or the one before.
                KeyCode::Tab | KeyCode::Right | KeyCode::BackTab | KeyCode::Left => {
                    let kinds = self
                        .current
                        .as_deref()
                        .and_then(|id| self.threads.get(id))
                        .map(|t| t.spreads.kinds())
                        .unwrap_or_default();
                    let back = matches!(k.code, KeyCode::BackTab | KeyCode::Left);
                    if let Some(next) = alpaa_engine::context::next_kind(&kinds, *call, back) {
                        *call = next;
                        *top = 0;
                    }
                }
                KeyCode::Down => *top += 1,
                KeyCode::Up => *top = top.saturating_sub(1),
                KeyCode::PageDown | KeyCode::End => *top += 10,
                KeyCode::PageUp | KeyCode::Home => *top = top.saturating_sub(10),
                KeyCode::Char(_) if !ctrl => self.type_in_composer(k),
                _ => {}
            },
            Some(Overlay::Analytics(_)) => self.analytics_key(k, ctrl),
            Some(Overlay::Side(_)) => self.side_key(k, ctrl),
            Some(Overlay::Fresh(_)) => self.fresh_key(k, ctrl),
            // Taken before this match.
            Some(Overlay::Phone(_)) => {}
            // Taken before this match.
            Some(
                Overlay::Context(_)
                | Overlay::Folders(_)
                | Overlay::Import(_)
                | Overlay::Recall(_)
                | Overlay::Goto(_)
                | Overlay::EditSent(_)
                | Overlay::Export(_),
            ) => {}
            // The keys scroll where they do not all fit (the drawing keeps them in range).
            Some(Overlay::Help(top)) => match k.code {
                KeyCode::Esc | KeyCode::Enter => self.overlay = None,
                KeyCode::Down => *top += 1,
                KeyCode::Up => *top = top.saturating_sub(1),
                KeyCode::PageDown | KeyCode::End => *top += 10,
                KeyCode::PageUp | KeyCode::Home => *top = top.saturating_sub(10),
                KeyCode::Char(_) if !ctrl => self.type_in_composer(k),
                _ => {}
            },
            None => {}
        }
    }
}

/// A key in a dialog's one-line field; true if the text changed.
pub(super) fn edit_field(c: &mut Composer, k: KeyEvent, ctrl: bool) -> bool {
    match k.code {
        KeyCode::Char('w' | 'h') if ctrl => c.delete_word(),
        KeyCode::Backspace if ctrl => c.delete_word(),
        KeyCode::Backspace => c.backspace(),
        KeyCode::Delete => c.delete(),
        KeyCode::Left => {
            c.left();
            return false;
        }
        KeyCode::Right => {
            c.right();
            return false;
        }
        KeyCode::Home => {
            c.home();
            return false;
        }
        KeyCode::End => {
            c.end();
            return false;
        }
        KeyCode::Char(ch) if !ctrl => {
            let mut buf = [0u8; 4];
            c.insert(ch.encode_utf8(&mut buf));
        }
        _ => return false,
    }
    true
}
