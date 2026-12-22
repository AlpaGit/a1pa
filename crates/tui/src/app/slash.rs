//! The commands typed at `/` at the start of the field (`alpaa_engine::slash`): the list that
//! filters above the field while the word is typed (the arrows up and down move in it, Tab
//! completes, Enter runs the line chosen, Escape puts it away), and what each of a1pa's own
//! commands does here. A template goes as the user's message, expanded; anything else goes as
//! typed.

use alpaa_core::Mode;
use alpaa_engine::slash::{self, Cmd, Offered, Template, Typed};
use crossterm::event::{KeyCode, KeyEvent};

use super::*;

/// The list's state for the field shown.
#[derive(Default)]
pub struct Slash {
    /// The line chosen.
    pub sel: usize,
    /// The field's words when Escape put the list away: it stays away while they do.
    hidden: Option<String>,
    /// The user's templates, read beside the screen's loop when the list opens (`Msg::Templates`).
    pub templates: Vec<Template>,
    /// The field held a command's first word at the last key: the list was open.
    open: bool,
}

impl<P: Port> App<P> {
    /// The list for the field shown, if one is typed: a1pa's commands, then the templates.
    pub fn slash_list(&self) -> Option<Vec<Offered>> {
        let field = self.composer()?.text.as_str();
        if self.slash.hidden.as_deref() == Some(field) {
            return None;
        }
        slash::offered(field, &self.slash.templates, self.slash_cli()).filter(|l| !l.is_empty())
    }

    /// The commands of the conversation's CLI, as the list offers them.
    pub(super) fn slash_cli(&self) -> slash::Cli<'_> {
        let Some(meta) = self.current.as_deref().and_then(|id| self.meta(id)) else {
            return slash::Cli::NONE;
        };
        let pick = self.pick();
        let view = pick.and_then(|p| self.connector_view(&p.connector));
        // The folders it works in: its CLI announces the user's and the folders' commands there.
        slash::Cli::of(view, &meta.folders)
    }

    /// A key while the list shows: true when it was the list's.
    pub(super) fn slash_key(&mut self, k: &KeyEvent) -> bool {
        let Some(list) = self.slash_list() else {
            return false;
        };
        let Some(id) = self.current.clone() else {
            return false;
        };
        let n = list.len();
        match k.code {
            KeyCode::Up => self.slash.sel = (self.slash.sel + n - 1) % n,
            KeyCode::Down => self.slash.sel = (self.slash.sel + 1) % n,
            KeyCode::Esc => {
                // Copied: the words the list stays away for.
                self.slash.hidden = self.composer().map(|c| c.text.clone());
            }
            KeyCode::Tab | KeyCode::Enter => {
                let chosen = &list[self.slash.sel.min(n - 1)];
                let line = slash::completed(chosen);
                let c = self.drafts.entry(id.clone()).or_default();
                c.take();
                c.insert(&line);
                self.slash.sel = 0;
                self.typed(&id);
                if k.code == KeyCode::Enter && line.ends_with(|c: char| !c.is_whitespace()) {
                    self.send();
                }
            }
            _ => return false,
        }
        true
    }

    /// The field typed: the list starts at its top; opened now, the templates are read.
    pub(super) fn slash_typed(&mut self) {
        self.slash.sel = 0;
        // Opened now, typed or pasted: the templates are read.
        let open = self
            .composer()
            .is_some_and(|c| c.text.starts_with('/') && !c.text.contains(char::is_whitespace));
        let opens = open && !self.slash.open;
        self.slash.open = open;
        if opens {
            // Copied: the folders go to the thread that reads them.
            let folders = self
                .current
                .as_deref()
                .and_then(|id| self.meta(id))
                .map(|m| m.folders.clone())
                .unwrap_or_default();
            self.port.read_templates(folders);
        }
    }

    /// The field about to go: one of a1pa's commands runs instead (true: nothing is sent), a
    /// template is put in its place, expanded, a `//` loses one `/`.
    pub(super) fn slash_take(&mut self, id: &str) -> bool {
        let Some(field) = self.drafts.get(id).map(|c| c.text.trim_end().to_string()) else {
            return false;
        };
        let replace = match slash::typed(&field, &self.slash.templates) {
            Typed::Run(cmd, words) => {
                // Copied: the words outlive the field, taken now.
                let words = words.to_string();
                if let Some(c) = self.drafts.get_mut(id) {
                    c.take();
                }
                self.typed(id);
                self.slash_run(cmd, &words);
                return true;
            }
            Typed::Template { text, model } => {
                // The model it asks for, picked first when a connector offers it.
                let pick = model.and_then(|model| {
                    slash::templates::pick_for(&model, self.pick().as_ref(), &self.connectors)
                });
                if let Some(pick) = pick {
                    self.choose(pick);
                }
                text
            }
            Typed::Send(std::borrow::Cow::Owned(text)) => text,
            Typed::Send(std::borrow::Cow::Borrowed(line)) => {
                // A command of the CLI's own goes to it as typed.
                if self.slash_cli().runs(line) {
                    self.port.command_next(id, line);
                }
                return false;
            }
        };
        if let Some(c) = self.drafts.get_mut(id) {
            c.take();
            c.insert(&replace);
        }
        false
    }

    /// What one of a1pa's commands does in the terminal, with the words typed after it.
    pub(super) fn slash_run(&mut self, cmd: Cmd, words: &str) {
        match cmd {
            Cmd::Model => self.run(Action::Model),
            Cmd::Effort => self.open_panel(),
            Cmd::Fast => self.set_speed(Some(alpaa_core::FAST)),
            Cmd::Ultrafast => self.set_speed(Some(alpaa_core::ULTRAFAST)),
            Cmd::Normal => self.set_speed(None),
            Cmd::Mode => match mode_named(words) {
                Some(mode) => self.set_mode(Some(mode)),
                None => self.run(Action::Mode),
            },
            Cmd::Side => {
                self.open_side();
                if let Some(Overlay::Side(d)) = &mut self.overlay {
                    d.input.insert(words);
                }
            }
            Cmd::New => self.run(Action::New),
            Cmd::Attach if !words.is_empty() => {
                self.paste_files(words);
            }
            Cmd::Attach => self.clipboard_files(),
            Cmd::Quote => self.quote_reply(),
            Cmd::Rename => self.rename_shown(words),
            Cmd::Settle => self.run(Action::Settle),
            Cmd::Usage => self.run(Action::Providers),
            Cmd::Stop => self.stop(),
            Cmd::Goal => self.goal_command(words),
            Cmd::Wake => self.wake_command(words),
            Cmd::Schedule => self.schedule_command(words),
            Cmd::Issue => self.issue_command(words),
            Cmd::Copy => match alpaa_engine::copies::said::from_words(words) {
                Some(from) => self.work_in_copy(from),
                None => {
                    if let Some(id) = self.current.clone() {
                        // Owned: the status line's words.
                        self.copy_line =
                            Some((id, alpaa_engine::copies::said::which().to_string()));
                    }
                }
            },
            Cmd::Help => self.run(Action::Help),
            Cmd::Phone => self.open_phone(),
            Cmd::Import => self.open_import(),
            // Without words, the settings' sections, as the window opens its page.
            Cmd::Settings if words.is_empty() => self.open_settings(),
            // The palette holds the choices for these here: opened on the command's own words.
            Cmd::Snooze | Cmd::Settings | Cmd::Theme | Cmd::Lang | Cmd::Folder => {
                let mut p = Palette::new();
                p.input
                    .insert(if words.is_empty() { cmd.name() } else { words });
                self.overlay = Some(Overlay::Palette(p));
            }
        }
    }

    /// The speed of the model shown, if it runs at it (None: normal).
    fn set_speed(&mut self, speed: Option<&str>) {
        let Some(mut pick) = self.pick() else {
            return;
        };
        let offered = self.connector_view(&pick.connector).is_some_and(|c| {
            speed.is_none_or(|s| {
                alpaa_engine::connect::Offering::of(c)
                    .speeds(&pick.model)
                    .contains(&s)
            })
        });
        if offered {
            pick.speed = speed.map(str::to_string);
            self.choose(pick);
        }
    }

    /// The goal of the conversation shown, if it has one.
    pub(crate) fn goal_shown(&self) -> Option<&alpaa_engine::goal::Goal> {
        self.meta(self.current.as_deref()?)?.goal.as_ref()
    }

    /// `/goal <words>`: alone, the goal's dialog; `edit`, the objective back in the field to edit
    /// it, else the engine's command; what a clear or a replace takes away is offered back (Ctrl+Z).
    pub(crate) fn goal_command(&mut self, words: &str) {
        use alpaa_engine::goal::{Asked, GoalState, asked, said};
        let Some(id) = self.current.clone() else {
            return;
        };
        // Cloned: the goal as it was, for the Undo.
        let before = self.meta(&id).and_then(|m| m.goal.clone());
        let (cleared, replaced) = match asked(words) {
            // Alone, with a goal: its dialog (with none, the field offers to set one).
            Asked::Panel if before.is_some() => {
                self.open_goal();
                return;
            }
            Asked::Panel | Asked::Edit => {
                // Allocated: the command and the objective, to be edited.
                let now = before.map(|g| format!(" {}", g.text)).unwrap_or_default();
                let c = self.drafts.entry(id.clone()).or_default();
                c.insert(&format!("/{}{now}", Cmd::Goal.name()));
                self.typed(&id);
                return;
            }
            Asked::Clear => (true, false),
            Asked::Set(_) => (false, true),
            _ => (false, false),
        };
        // Allocated: the words travel to the engine.
        self.port.goal(&id, words.to_string());
        // Its goal set or resumed from here: its turns may call the user back.
        self.sent_from_here(&id);
        if let Some(goal) = before.filter(|g| g.state != GoalState::Done && (cleared || replaced)) {
            let said = if cleared {
                said::goal_cleared()
            } else {
                said::goal_replaced()
            };
            self.undo = Some((
                super::list::Undo::Goal {
                    id,
                    goal: Box::new(goal),
                    said,
                },
                self.now,
            ));
        }
    }

    /// `/wake 10m <instruction>`: a wake-up of the conversation shown. Without a cadence that
    /// reads, the command waits in the field with its words, and the line says why.
    pub(crate) fn wake_command(&mut self, words: &str) {
        let Some(id) = self.current.clone() else {
            return;
        };
        self.said_line = None;
        // Said here at once: the host answers nothing to a command that goes.
        match alpaa_engine::wake::refusal(words) {
            None => self.port.set_wake(&id, words),
            Some(why) => {
                let c = self.drafts.entry(id.clone()).or_default();
                // Allocated: the command and its words, to be fixed.
                c.insert(&format!("/{} {words}", Cmd::Wake.name()));
                self.typed(&id);
                self.said_line = Some(why.into());
            }
        }
    }

    /// Stops wake-up `name` of the conversation shown; Ctrl+Z brings it back.
    pub(crate) fn stop_wake(&mut self, name: &str) {
        if let Some(id) = self.current.clone() {
            self.stop_wake_of(id, name);
        }
    }

    /// Pauses or resumes wake-up `name` of the conversation shown.
    pub(crate) fn pause_wake(&mut self, name: &str, paused: bool) {
        if let Some(id) = self.current.as_deref() {
            self.port.pause_wake(id, name, paused);
        }
    }

    /// Stops wake-up `name` of conversation `id`; Ctrl+Z brings it back.
    pub(crate) fn stop_wake_of(&mut self, id: String, name: &str) {
        let found = self.meta(&id).and_then(|m| {
            let at = m.wakes.iter().position(|w| w.name == name)?;
            // Cloned: kept for the Undo, the list's copy stays as it is.
            Some((at, m.wakes[at].clone()))
        });
        let Some((at, wake)) = found else {
            return;
        };
        self.port.remove_wake(&id, name);
        self.undo = Some((
            super::list::Undo::Wake {
                id,
                at,
                wake: Box::new(wake),
            },
            self.now,
        ));
    }

    /// The conversation shown renamed to `title`; without one, the command waits in the field
    /// with its title, to be changed.
    fn rename_shown(&mut self, title: &str) {
        let Some(id) = self.current.clone() else {
            return;
        };
        if title.is_empty() {
            // Copied: the title goes into the field.
            let now = self.meta(&id).map(|m| m.title.clone()).unwrap_or_default();
            let c = self.drafts.entry(id.clone()).or_default();
            // Allocated: the command and the title now, to be edited.
            c.insert(&format!("/{} {now}", Cmd::Rename.name()));
            self.typed(&id);
            return;
        }
        self.port.rename(&id, title.to_string());
    }

    /// The conversation's last reply, quoted at the start of the field.
    pub(super) fn quote_reply(&mut self) {
        // Under a window, the conversation's last reply is past it: quoted once the end is back.
        if self.after_the_end(super::window::AfterEnd::Quote) {
            return;
        }
        let Some(id) = self.current.clone() else {
            return;
        };
        let reply = self.thread().and_then(|t| {
            t.items.iter().rev().find_map(|i| match i {
                crate::items::Item::Agent { text, .. } => Some(text.as_str()),
                _ => None,
            })
        });
        let Some(reply) = reply else { return };
        // Allocated: the quote, each line marked.
        let quoted: String = reply.trim().lines().map(|l| format!("> {l}\n")).collect();
        let c = self.drafts.entry(id.clone()).or_default();
        let after = c.take();
        c.insert(&format!("{quoted}\n{after}"));
        self.typed(&id);
    }
}

/// A mode by the words typed after `/mode`, in either language.
fn mode_named(words: &str) -> Option<Mode> {
    match alpaa_engine::search::fold(words.trim()).as_str() {
        "plan" => Some(Mode::Plan),
        "supervised" | "supervise" => Some(Mode::Supervised),
        "edits" | "modifications" => Some(Mode::Edits),
        "auto" => Some(Mode::Auto),
        "full" | "complet" | "acces complet" => Some(Mode::Full),
        _ => None,
    }
}
