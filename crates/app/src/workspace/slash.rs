//! What each of a1pa's `/` commands does in the window (`alpaa_engine::slash`): what its key or
//! its palette entry does, the words typed after it taken where they say something (`/rename
//! Plan`, `/theme clair`, `/mode auto`). Without words, a command opens the matching choice.
//! Nothing is sent and nothing is logged.

use std::path::PathBuf;

use alpaa_engine::lang::LanguageChoice;
use alpaa_engine::search::fold;
use alpaa_engine::slash::Cmd;
use alpaa_ui::ThemeMode;
use gpui::{Action, AppContext, Context, Window};

use super::{Page, Workspace};
use crate::actions::*;

impl Workspace {
    /// Runs `cmd` with `words`, the words typed after it (trimmed; empty: none).
    pub(super) fn run_slash(
        &mut self,
        cmd: Cmd,
        words: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let act = |a: Box<dyn Action>, window: &mut Window, cx: &mut Context<Self>| {
            window.dispatch_action(a, cx)
        };
        let has = !words.is_empty();
        match cmd {
            Cmd::Model => self
                .composer
                .update(cx, |c, cx| c.slash_model(&words, window, cx)),
            Cmd::Effort => self
                .composer
                .update(cx, |c, cx| c.slash_effort(&words, window, cx)),
            Cmd::Fast | Cmd::Ultrafast | Cmd::Normal => {
                let speed = match cmd {
                    Cmd::Fast => Some(alpaa_core::FAST),
                    Cmd::Ultrafast => Some(alpaa_core::ULTRAFAST),
                    _ => None,
                };
                // Owned: the composer's pick takes it.
                let speed = speed.map(str::to_string);
                self.composer.update(cx, |c, cx| c.set_speed(speed, cx));
            }
            Cmd::Mode => match mode_action(&words) {
                Some(a) => act(a, window, cx),
                None => self.composer.update(cx, |c, cx| c.slash_modes(window, cx)),
            },
            Cmd::Side => {
                if self.side.is_none() {
                    self.open_side(window, cx);
                }
                // Copied: the id leaves the model's borrow before the engine is asked.
                if has && let Some(id) = self.model.read(cx).current.clone() {
                    self.model.read(cx).engine.side_ask(&id, words);
                }
            }
            Cmd::New => act(Box::new(NewConversation), window, cx),
            Cmd::Folder if has => self.slash_folder(words, cx),
            Cmd::Folder => self.model.update(cx, |m, cx| {
                m.pick_folders(crate::model::FolderPick::Add, cx)
            }),
            Cmd::Attach if has => {
                // Allocated: the one path the composer joins, its words moved into it.
                let paths = vec![PathBuf::from(words)];
                self.composer.update(cx, |c, cx| c.join_paths(paths, cx));
            }
            Cmd::Attach => act(Box::new(AttachFiles), window, cx),
            Cmd::Quote => self.composer.update(cx, |c, cx| c.slash_quote(window, cx)),
            Cmd::Rename if has => {
                // Copied: the id leaves the model's borrow before the engine is asked.
                if let Some(id) = self.model.read(cx).current.clone() {
                    self.model.read(cx).engine.rename(&id, words);
                }
            }
            Cmd::Rename => act(Box::new(RenameConversation), window, cx),
            Cmd::Snooze => {
                let m = self.model.read(cx);
                // Copied: the menu names the conversation it snoozes and its family's row.
                let at = m.current.clone().and_then(|id| {
                    let root = m.family_of(&id)?.root.clone();
                    Some((root, id))
                });
                if let Some((root, id)) = at {
                    self.open_snooze_menu(root, id, None, window, cx);
                }
            }
            Cmd::Settle => {
                // Copied: the notice keeps the conversation it settles.
                if let Some(id) = self.model.read(cx).current.clone() {
                    self.settle(id, true, cx);
                }
            }
            Cmd::Usage => act(Box::new(OpenUsage), window, cx),
            Cmd::Settings if has => self.palette_with(&words, window, cx),
            Cmd::Settings => act(Box::new(OpenSettings), window, cx),
            Cmd::Theme => match theme_named(&words) {
                Some(mode) => crate::set_theme(mode, &self.model, cx),
                None => self.palette_with(cmd.name(), window, cx),
            },
            Cmd::Lang => match language_named(&words) {
                Some(choice) => crate::set_language(choice, &self.model, cx),
                None => self.palette_with(cmd.name(), window, cx),
            },
            Cmd::Phone => self.show(Page::Phone, window, cx),
            Cmd::Import => self.open_import(window, cx),
            Cmd::Stop => act(Box::new(StopReply), window, cx),
            Cmd::Goal => self
                .composer
                .update(cx, |c, cx| c.slash_goal(&words, window, cx)),
            Cmd::Wake => self.slash_wake(&words, window, cx),
            Cmd::Schedule => self.slash_schedule(&words, window, cx),
            Cmd::Copy => self.model.update(cx, |m, cx| {
                match alpaa_engine::copies::said::from_words(&words) {
                    Some(from) => m.work_in_copy(from, cx),
                    None => {
                        if let Some(id) = m.current.clone() {
                            // Owned: the line says how to name what to copy.
                            m.copy_said
                                .insert(id, alpaa_engine::copies::said::which().to_string());
                            cx.notify();
                        }
                    }
                }
            }),
            Cmd::Issue => match alpaa_engine::forge::said::number_in(&words) {
                Some(n) => self.model.update(cx, |m, cx| m.join_forge_item(n, cx)),
                None => self.model.update(cx, |m, cx| {
                    if let Some(id) = m.current.clone() {
                        // Owned: the line says how to give the number.
                        m.forge_said =
                            Some((id, alpaa_engine::forge::said::forge_which().to_string()));
                        cx.notify();
                    }
                }),
            },
            // The list of the commands is their help: an empty field shows it whole (the
            // command's own line was taken out), else the palette lists them.
            Cmd::Help if self.composer.read(cx).field().read(cx).is_empty() => self
                .composer
                .update(cx, |c, cx| c.type_text("/", window, cx)),
            Cmd::Help => self.palette_with("/", window, cx),
        }
    }

    /// The palette's goal entries: `/goal <words>` for the conversation shown; `fresh`: a new
    /// goal is typed in the field (`/goal `) even when one exists.
    pub(super) fn goal_words(
        &mut self,
        words: &str,
        fresh: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.composer.update(cx, |c, cx| {
            if fresh {
                c.type_text("/goal ", window, cx);
            } else {
                c.slash_goal(words, window, cx);
            }
        });
    }

    /// `/folder <path>`: the folder tied to the conversation once it is found to be one (off the
    /// UI thread: a look at the disk); a path that is none opens the folder picker instead.
    fn slash_folder(&mut self, words: String, cx: &mut Context<Self>) {
        let Some(id) = self.model.read(cx).current.clone() else {
            return;
        };
        // Shared: the engine's handle, for the task.
        let engine = std::sync::Arc::clone(&self.model.read(cx).engine);
        // Moved: the words become the path, looked at off the UI thread.
        let path = PathBuf::from(words);
        let is_dir = cx.background_spawn({
            // Copied: the look at the disk runs on another thread.
            let path = path.clone();
            async move { path.is_dir() }
        });
        cx.spawn(async move |this, cx| {
            if is_dir.await {
                engine.git(path.clone(), Some(alpaa_engine::git::Op::Fetch));
                engine.add_folder(&id, path);
            } else {
                this.update(cx, |this, cx| {
                    this.model.update(cx, |m, cx| {
                        m.pick_folders(crate::model::FolderPick::Add, cx)
                    })
                })
                .ok();
            }
        })
        .detach();
    }

    /// `/wake 10m <instruction>`: a wake-up of the conversation shown. Set nothing (alone, or
    /// with words that do not read), the command waits in the field with its words, and why says
    /// so in a line.
    fn slash_wake(&mut self, words: &str, window: &mut Window, cx: &mut Context<Self>) {
        let model = self.model.read(cx);
        // Copied: the id, past the model's borrow.
        let Some(id) = model.current.clone() else {
            return;
        };
        if let Err(why) = model.engine.set_wake(&id, words) {
            // Allocated: the command and its words, back in the field to be fixed.
            let back = format!("/{} {words}", Cmd::Wake.name());
            self.composer
                .update(cx, |c, cx| c.type_text(back.trim_end(), window, cx));
            self.notify(&why, None, cx);
        }
    }

    /// The palette, opened on `words`: where the choices of a command the window holds there
    /// are found (a theme, a language, a setting).
    fn palette_with(&mut self, words: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.palette.is_none() {
            self.open_palette(window, cx);
        }
        if let Some(p) = &self.palette {
            p.update(cx, |p, cx| p.search_for(words, cx));
        }
    }
}

/// The action of the mode named by `words`, in either language.
fn mode_action(words: &str) -> Option<Box<dyn Action>> {
    Some(match fold(words).as_str() {
        "plan" => Box::new(ModePlan),
        "supervised" | "supervise" => Box::new(ModeSupervised),
        "edits" | "modifications" => Box::new(ModeEdits),
        "auto" => Box::new(ModeAuto),
        "full" | "complet" | "acces complet" => Box::new(ModeFull),
        _ => return None,
    })
}

/// The theme named by `words`, in either language.
fn theme_named(words: &str) -> Option<ThemeMode> {
    match fold(words).as_str() {
        "sombre" | "dark" => Some(ThemeMode::Dark),
        "clair" | "light" => Some(ThemeMode::Light),
        "systeme" | "system" => Some(ThemeMode::System),
        _ => None,
    }
}

/// The language named by `words`, in either language.
fn language_named(words: &str) -> Option<LanguageChoice> {
    match fold(words).as_str() {
        "fr" | "francais" | "french" => Some(LanguageChoice::French),
        "en" | "anglais" | "english" => Some(LanguageChoice::English),
        "systeme" | "system" => Some(LanguageChoice::System),
        _ => None,
    }
}
