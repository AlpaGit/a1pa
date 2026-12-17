//! The colors: the terminal's own or a1pa's, the signature color, as the settings say and as
//! chosen here; and what the settings say beside them, looked at once a second.

use alpaa_engine::config::{ThemeChoice, TuiTheme};
use alpaa_engine::lang::LanguageChoice;
use alpaa_engine::palette::Signature;

use super::App;
use crate::port::Port;

impl<P: Port> App<P> {
    /// The signature color: kept in the settings (the window's too), drawn at once.
    pub(super) fn set_signature(&mut self, signature: Signature) {
        self.signature = signature.clone();
        self.signature_asked = Some((signature.clone(), std::time::Instant::now()));
        self.port.set_signature(signature);
    }

    /// The terminal's colors: a1pa's, or its own; kept in the settings (the window ignores
    /// them), drawn at once.
    pub(super) fn set_colors(&mut self, theme: TuiTheme) {
        self.look.1 = theme;
        self.look_asked = Some((theme, std::time::Instant::now()));
        self.port.set_tui_theme(theme);
        self.looked();
    }

    /// The interfaces' theme, chosen here: kept in the settings (the window follows it), drawn
    /// at once; held until the settings say it, a few seconds at most.
    pub(super) fn ask_theme(&mut self, theme: ThemeChoice) {
        self.look.0 = theme;
        self.theme_asked = Some((theme, std::time::Instant::now()));
        self.looked();
    }

    /// The interfaces' language, chosen here or in the settings: spoken at once (the window
    /// follows the settings), unless a capture fixed one.
    pub(super) fn speak(&mut self, language: LanguageChoice) {
        self.language = language;
        if std::env::var_os("A1PA_LANG").is_none() {
            alpaa_engine::lang::set(alpaa_engine::lang::resolve(language));
        }
    }

    /// The colors' settings changed: what now decides them and is not known yet is asked.
    pub(super) fn looked(&mut self) {
        let wants = crate::look::wants(self.look, &self.setup);
        self.asks.colors |= wants.colors && self.setup.colors.is_none();
        self.asks.system |= wants.system && self.setup.system_dark.is_none();
    }

    /// The terminal back in focus: its colors, or the system's appearance, may have changed
    /// meanwhile (a terminal that follows the system's dark and light): what decides is asked
    /// again.
    pub(super) fn focused(&mut self) {
        let wants = crate::look::wants(self.look, &self.setup);
        self.asks.colors |= wants.colors;
        self.asks.system |= wants.system;
        self.look_for_clis(std::time::Instant::now());
    }

    /// The settings' colors, looked at now and then (the window may change dark and light). A
    /// choice made here holds until the settings say it too, a few seconds at most.
    pub(super) fn follow_look(&mut self, now: std::time::Instant) {
        if now < self.next_look {
            return;
        }
        self.next_look = now + super::LOOK;
        // Read with the colors, once a second: the list asks it at each drawing, the picker
        // and the model keys the order.
        self.put_away_days = self.port.put_away_days();
        self.grouping = self.port.list_grouping();
        // A choice made here holds until the settings say it, five seconds at most.
        let said = self.port.thread_view();
        if self.thread_view_asked.is_none_or(|(want, at)| {
            said == want || at.elapsed() > std::time::Duration::from_secs(5)
        }) {
            self.thread_view = said;
            self.thread_view_asked = None;
        }
        self.order = self.port.model_order();
        // The settings' word on links, over what the terminal announced (a real terminal only).
        if let Some(detected) = self.setup.terminal_links {
            self.setup.links = self.port.tui_links().unwrap_or(detected);
        }
        let switch = self.port.switch();
        self.follow_switch(switch, now);
        let redirects = self.port.redirects();
        self.follow_redirects(redirects, now);
        let (mut app, mut tui, own) = self.port.look();
        match self.look_asked {
            Some((asked, at)) if asked != tui && now < at + super::LOOK_ASKED => tui = asked,
            _ => self.look_asked = None,
        }
        match self.theme_asked {
            Some((asked, at)) if asked != app && now < at + super::LOOK_ASKED => app = asked,
            _ => self.theme_asked = None,
        }
        // The language another interface chose (the window, another terminal); one chosen
        // here holds until the settings say it.
        let mut language = self.port.language();
        match self.language_asked {
            Some((asked, at)) if asked != language && now < at + super::LOOK_ASKED => {
                language = asked
            }
            _ => self.language_asked = None,
        }
        if language != self.language {
            self.speak(language);
        }
        if self.look != (app, tui, own) {
            self.look = (app, tui, own);
            self.looked();
        }
        let mut signature = self.port.signature();
        if let Some((asked, at)) = self.signature_asked.take()
            && asked != signature
            && now < at + super::LOOK_ASKED
        {
            signature = asked.clone();
            self.signature_asked = Some((asked, at));
        }
        self.signature = signature;
    }
}
