//! The terminal's settings (docs/INTERFACE.md §4, Réglages), in the window page's form: the
//! palette's "Settings" opens the list of the sections (`setting_list::SECTIONS`, those the
//! terminal has a line in), Enter opens one, its settings one per line (its title, its value);
//! Enter changes the line chosen, or opens its dialog, and Escape there comes back to the
//! section; Escape goes back to the list, then closes. The automatic switch is a line of
//! Connectors, the background tasks' models a line each, as on the page; the theme and the
//! language change here too, and the window follows them.

use std::borrow::Cow;

use alpaa_core::Mode;
use alpaa_engine::config::ThemeChoice;
use alpaa_engine::lang::LanguageChoice;
use alpaa_engine::sections::Grouping;
use alpaa_engine::setting_list::{Change, SECTIONS, Section, words};
use crossterm::event::{KeyCode, KeyEvent};

use super::App;
use super::overlay::{Action, Overlay, Palette};
use crate::port::Port;
use crate::texts;

/// The days after which a conversation is put away, the last never (as on the page).
const PUT_AWAY: [u32; 4] = [3, 7, 30, 0];
/// The days after which a settled conversation goes to the trash, the last never.
const TRASH_SETTLED: [u32; 4] = [7, 30, 90, 0];

/// The settings' dialog: the list of the sections, or one section's lines.
// Copied: the dialog is kept aside while a dialog it opened shows, then put back.
#[derive(Clone, Debug, PartialEq)]
pub struct SettingsDialog {
    /// The section open; None: the list of the sections.
    pub section: Option<Section>,
    pub sel: usize,
    /// The row of the section open in the list, back to it with Escape.
    listed: usize,
}

/// What Enter does on a line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    /// The palette's own action: a dialog opened, or a value turned the other way.
    Action(Action),
    /// A value set at once, as the window's page sets it.
    Change(Change),
    /// The palette, opened on these words: the choices that live there.
    Palette(&'static str),
}

/// A setting's line: its title, its value, what Enter does (None: a value only, nothing to
/// choose).
pub struct Line {
    pub title: &'static str,
    pub value: Cow<'static, str>,
    pub act: Option<Act>,
}

fn on_off(on: bool) -> Cow<'static, str> {
    Cow::Borrowed(match on {
        true => words::setting_on(),
        false => words::setting_off(),
    })
}

impl<P: Port> App<P> {
    /// The palette's "Settings": the list of the sections.
    pub(super) fn open_settings(&mut self) {
        self.overlay = Some(Overlay::Settings(SettingsDialog {
            section: None,
            sel: 0,
            listed: 0,
        }));
    }

    /// The sections that hold a line here, in the page's order.
    pub fn settings_sections(&self) -> Vec<Section> {
        SECTIONS
            .into_iter()
            .filter(|s| !self.settings_lines(*s).is_empty())
            // Allocated: a dozen sections, once per drawing or key.
            .collect()
    }

    /// Section `section`'s lines, in the page's order: what the terminal shows and changes.
    pub fn settings_lines(&self, section: Section) -> Vec<Line> {
        let line = |title: &'static str, value: Cow<'static, str>, act: Option<Act>| Line {
            title,
            value,
            act,
        };
        // Allocated: the count's words, once per drawing (a number agrees with every title).
        let count = |n: usize| -> Cow<'static, str> { Cow::Owned(n.to_string()) };
        // Allocated: a few lines, once per drawing or key.
        let mut out = Vec::new();
        match section {
            Section::Connectors => {
                out.push(line(
                    texts::action_providers(),
                    count(self.connectors.len()),
                    Some(Act::Action(Action::Providers)),
                ));
                if !self.connectors.is_empty() {
                    out.push(line(
                        alpaa_engine::rotation::said::auto_switch(),
                        on_off(self.switch.enabled),
                        Some(Act::Action(Action::Switch)),
                    ));
                    out.push(line(
                        alpaa_engine::redirect::said::title(),
                        // Owned: formatted count summary for this drawing.
                        Cow::Owned(alpaa_engine::redirect::count_summary(&self.redirects)),
                        Some(Act::Action(Action::Redirects)),
                    ));
                }
            }
            Section::Models => {
                out.push(line(
                    alpaa_engine::presets::presets_title(),
                    count(self.order.presets.len()),
                    Some(Act::Action(Action::Presets)),
                ));
                if !self.connectors.is_empty() {
                    out.push(line(
                        words::commit_model(),
                        self.commit_model_value(),
                        Some(Act::Palette(words::commit_model())),
                    ));
                }
                if let Some(image) = self.image_line() {
                    out.push(image);
                }
            }
            Section::Appearance => {
                // Dark, light, the system's, then one's own once its colors are given (the
                // window gives them), as the window's own key goes round them.
                let (theme, own) = (self.look.0, self.look.2);
                let next = match (theme, own) {
                    (ThemeChoice::Dark, _) => ThemeChoice::Light,
                    (ThemeChoice::Light, _) => ThemeChoice::System,
                    (ThemeChoice::System, Some(_)) => ThemeChoice::Custom,
                    (ThemeChoice::System | ThemeChoice::Custom, _) => ThemeChoice::Dark,
                };
                out.push(line(
                    words::theme(),
                    Cow::Borrowed(words::theme_name(theme)),
                    Some(Act::Change(Change::Theme(next))),
                ));
                out.push(line(
                    alpaa_engine::palette::signature::names::title(),
                    // Owned: the color's name as the settings say it (a free value's own hex).
                    Cow::Owned(self.port.signature().label()),
                    Some(Act::Action(Action::Signature)),
                ));
                let view = self.thread_view;
                out.push(line(
                    alpaa_engine::fold::thread_setting(),
                    Cow::Borrowed(match view {
                        alpaa_engine::fold::ThreadView::Full => alpaa_engine::fold::thread_full(),
                        alpaa_engine::fold::ThreadView::Turns => alpaa_engine::fold::thread_turns(),
                    }),
                    Some(Act::Action(match view {
                        alpaa_engine::fold::ThreadView::Full => Action::ThreadTurns,
                        alpaa_engine::fold::ThreadView::Turns => Action::ThreadFull,
                    })),
                ));
                // The colors' other choice, where the terminal shows 24-bit colors.
                if self.setup.truecolor {
                    let own = self.look.1 == alpaa_engine::config::TuiTheme::A1pa;
                    out.push(line(
                        texts::settings_colors(),
                        Cow::Borrowed(match own {
                            true => texts::settings_colors_own(),
                            false => texts::settings_colors_terminal(),
                        }),
                        Some(Act::Action(match own {
                            true => Action::TerminalColors,
                            false => Action::OwnColors,
                        })),
                    ));
                }
                let inline = self.layout.inline();
                out.push(line(
                    texts::settings_layout(),
                    Cow::Borrowed(match inline {
                        true => texts::settings_layout_inline(),
                        false => texts::settings_layout_full(),
                    }),
                    Some(Act::Action(match inline {
                        true => Action::FullScreen,
                        false => Action::Inline,
                    })),
                ));
                let language = self.language;
                out.push(line(
                    words::language(),
                    Cow::Borrowed(words::language_name(language)),
                    Some(Act::Change(Change::Language(match language {
                        LanguageChoice::System => LanguageChoice::French,
                        LanguageChoice::French => LanguageChoice::English,
                        LanguageChoice::English => LanguageChoice::System,
                    }))),
                ));
            }
            Section::Conversations => {
                let grouping = self.port.list_grouping();
                out.push(line(
                    words::list_grouping(),
                    Cow::Borrowed(match grouping {
                        Grouping::Projects => words::list_by_project(),
                        Grouping::Status => words::list_by_status(),
                    }),
                    Some(Act::Change(Change::ListGrouping(match grouping {
                        Grouping::Projects => Grouping::Status,
                        Grouping::Status => Grouping::Projects,
                    }))),
                ));
                let days = self.put_away_days;
                let next = PUT_AWAY
                    .iter()
                    .position(|d| *d == days)
                    .map_or(PUT_AWAY[0], |k| PUT_AWAY[(k + 1) % PUT_AWAY.len()]);
                out.push(line(
                    words::inactive_setting(),
                    match days {
                        0 => Cow::Borrowed(words::inactive_never()),
                        // Allocated: the value's words, once per drawing.
                        n => Cow::Owned(words::inactive_after().replace("{n}", &n.to_string())),
                    },
                    Some(Act::Change(Change::PutAway(next))),
                ));
                let days = self.port.trash_settled_days();
                let next = TRASH_SETTLED
                    .iter()
                    .position(|d| *d == days)
                    .map_or(TRASH_SETTLED[0], |k| {
                        TRASH_SETTLED[(k + 1) % TRASH_SETTLED.len()]
                    });
                out.push(line(
                    words::trash_settled_setting(),
                    match days {
                        0 => Cow::Borrowed(words::inactive_never()),
                        // Allocated: the value's words, once per drawing.
                        n => Cow::Owned(words::inactive_after().replace("{n}", &n.to_string())),
                    },
                    Some(Act::Change(Change::TrashSettled(next))),
                ));
                let on = self.port.notifications();
                out.push(line(
                    words::notifications(),
                    Cow::Borrowed(match on {
                        true => words::notifications_on(),
                        false => words::notifications_off(),
                    }),
                    Some(Act::Change(Change::Notifications(!on))),
                ));
            }
            Section::Schedules => out.push(line(
                alpaa_engine::schedules::said::schedules_title(),
                // The tasks and every conversation's wake-ups, which its dialog lists together.
                count(
                    self.schedules.len()
                        + self
                            .list
                            .iter()
                            .filter(|m| m.trashed.is_none())
                            .map(|m| m.wakes.len())
                            .sum::<usize>(),
                ),
                Some(Act::Action(Action::Tasks)),
            )),
            Section::Agents => {
                out.push(line(
                    alpaa_engine::bench::said::apps(),
                    Cow::Borrowed(if alpaa_engine::bench::available() {
                        if self.port.apps_on_desktop() {
                            alpaa_engine::bench::said::on_desktop()
                        } else {
                            alpaa_engine::bench::said::in_bench()
                        }
                    } else {
                        alpaa_engine::bench::said::unavailable()
                    }),
                    alpaa_engine::bench::available()
                        .then_some(Act::Change(Change::AgentApps(!self.port.apps_on_desktop()))),
                ));
                out.push(line(
                    alpaa_engine::subchats::limits::said::settings(),
                    Cow::Borrowed(""),
                    Some(Act::Action(Action::GlobalSubagentLimits)),
                ));
                let mode = Mode::Full;
                out.push(line(
                    words::coding_agents(),
                    Cow::Borrowed(super::overlay::mode_label(mode)),
                    None,
                ));
                // Elsewhere, the agents keep their CLI's own shell.
                if cfg!(windows) {
                    out.push(line(
                        alpaa_engine::shell::said::agent_shell(),
                        Cow::Borrowed(match self.port.agent_shell() {
                            alpaa_engine::config::AgentShell::Bash => "Bash",
                            alpaa_engine::config::AgentShell::PowerShell => "PowerShell",
                        }),
                        Some(Act::Action(Action::AgentShell)),
                    ));
                }
                let review = self.port.review();
                out.push(line(
                    alpaa_engine::skills::said::review_title(),
                    on_off(review),
                    Some(Act::Action(match review {
                        true => Action::ReviewOffEverywhere,
                        false => Action::ReviewOnEverywhere,
                    })),
                ));
                let answers = self.port.auto_answers();
                out.push(line(
                    alpaa_engine::questions::said::decisions_setting(),
                    on_off(answers),
                    Some(Act::Action(match answers {
                        true => Action::AutoAnswersOff,
                        false => Action::AutoAnswersOn,
                    })),
                ));
                let tidy = self.port.tidy_copies();
                out.push(line(
                    alpaa_engine::copies::said::tidy(),
                    on_off(tidy),
                    Some(Act::Action(match tidy {
                        true => Action::TidyCopiesOff,
                        false => Action::TidyCopiesOn,
                    })),
                ));
                out.push(line(
                    alpaa_engine::ready::said::ready_title(),
                    Cow::Borrowed(""),
                    Some(Act::Action(Action::ReadyAgents)),
                ));
                out.push(line(
                    alpaa_engine::user_mcp::said::mcp_title(),
                    Cow::Borrowed(""),
                    Some(Act::Action(Action::McpServers)),
                ));
            }
            Section::Skills => out.push(line(
                alpaa_engine::skills::said::title(),
                Cow::Borrowed(""),
                Some(Act::Action(Action::Skills)),
            )),
            Section::Memory => {
                let long = self.port.long_cache();
                out.push(line(
                    alpaa_engine::setting_list::said::long_cache(),
                    on_off(long),
                    Some(Act::Action(match long {
                        true => Action::LongCacheOff,
                        false => Action::LongCacheOn,
                    })),
                ));
            }
            Section::Phone => out.push(line(
                alpaa_engine::phone::said::connect_phone(),
                Cow::Borrowed(""),
                Some(Act::Action(Action::Phone)),
            )),
            Section::Import => out.push(line(
                alpaa_engine::import::said::pick_title(),
                Cow::Borrowed(""),
                Some(Act::Action(Action::Import)),
            )),
            // Window only: dictation needs the window's microphone, "About" its page, the
            // shortcuts are the window's keys (the terminal keeps its own).
            Section::Dictation | Section::Keys | Section::About => {}
        }
        out
    }

    /// The commit messages' model: automatic, or the one chosen and its account.
    fn commit_model_value(&self) -> Cow<'static, str> {
        let Some(pick) = &self.order.commit_model else {
            return Cow::Borrowed(words::commit_model_auto());
        };
        match self.connector_view(&pick.connector) {
            // Allocated: the value's words, once per drawing.
            Some(v) => Cow::Owned(format!(
                "{}, {}",
                alpaa_engine::connect::Offering::of(v).label(&pick.model, texts::demo()),
                alpaa_engine::providers::titled(&v.config)
            )),
            // A connector gone since: the task runs automatic.
            None => Cow::Borrowed(words::commit_model_auto()),
        }
    }

    /// Who makes the images: the one connector that does, or automatic and the user's order,
    /// chosen in the palette's entries; none while no connector makes them.
    fn image_line(&self) -> Option<Line> {
        use alpaa_engine::image_gen::{self, said};
        // Borrowed: the views the host sent, in the connectors' order.
        let mut makers: Vec<_> = self.connectors.iter().filter(|v| v.images).collect();
        image_gen::sort(&self.order.image_order, &mut makers, |v| &v.config.id);
        let first = makers.first()?;
        let mine = image_gen::mine(
            &self.order.image_order,
            makers.iter().map(|v| v.config.id.as_str()),
        );
        let named = || {
            // Owned: the connector's words outlive the views' borrow.
            Cow::Owned(alpaa_engine::providers::titled(&first.config).into_owned())
        };
        Some(match makers.len() {
            1 => Line {
                title: said::image_model(),
                value: named(),
                act: None,
            },
            _ => Line {
                title: said::image_model(),
                value: match mine {
                    true => named(),
                    false => Cow::Borrowed(said::image_model_auto()),
                },
                act: Some(Act::Palette(said::image_model())),
            },
        })
    }

    /// A key in the settings' dialog.
    pub(super) fn settings_key(&mut self, k: KeyEvent, ctrl: bool) {
        let Some(Overlay::Settings(d)) = &self.overlay else {
            return;
        };
        // Copied: the dialog's state, a few numbers, while the lines borrow the app.
        let mut d = d.clone();
        let n = match d.section {
            Some(s) => self.settings_lines(s).len(),
            None => self.settings_sections().len(),
        };
        match k.code {
            KeyCode::Up | KeyCode::BackTab => d.sel = d.sel.saturating_sub(1),
            KeyCode::Down | KeyCode::Tab => d.sel = (d.sel + 1).min(n.saturating_sub(1)),
            KeyCode::Home => d.sel = 0,
            KeyCode::End => d.sel = n.saturating_sub(1),
            KeyCode::Esc => match d.section {
                Some(_) => {
                    d.section = None;
                    d.sel = d.listed;
                }
                None => {
                    self.overlay = None;
                    return;
                }
            },
            KeyCode::Enter => match d.section {
                None => {
                    if let Some(s) = self.settings_sections().get(d.sel) {
                        d.listed = d.sel;
                        d.section = Some(*s);
                        d.sel = 0;
                    }
                }
                Some(s) => {
                    let act = self.settings_lines(s).get(d.sel).and_then(|l| l.act);
                    if let Some(act) = act {
                        return self.settings_act(act, d);
                    }
                }
            },
            KeyCode::Char(_) if !ctrl => return self.type_in_composer(k),
            _ => {}
        }
        self.overlay = Some(Overlay::Settings(d));
    }

    /// What Enter does on a line: a value changed in place, the dialog still open; or a dialog
    /// (or the palette) opened, its Escape coming back here.
    fn settings_act(&mut self, act: Act, d: SettingsDialog) {
        // Closed first: what shows after the act is a dialog it opened, if any.
        self.overlay = None;
        match act {
            Act::Change(change) => {
                self.port.apply_setting(change);
                // Shown at once: the engine's word on it, the same, follows.
                match change {
                    Change::PutAway(days) => self.put_away_days = days,
                    Change::DefaultMode(mode) => self.default_mode = mode,
                    Change::Theme(theme) => self.ask_theme(theme),
                    Change::Language(language) => {
                        self.language_asked = Some((language, std::time::Instant::now()));
                        self.speak(language);
                    }
                    _ => {}
                }
            }
            Act::Action(action) => self.run(action),
            Act::Palette(words) => {
                let mut p = Palette::new();
                p.input.insert(words);
                self.overlay = Some(Overlay::Palette(p));
            }
        }
        match self.overlay {
            // A dialog opened: the settings wait aside for its Escape.
            Some(_) => self.settings_back = Some(d),
            None => self.overlay = Some(Overlay::Settings(d)),
        }
    }
}
