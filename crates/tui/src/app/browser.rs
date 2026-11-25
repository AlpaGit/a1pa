//! The shared browser's addresses, titles and control state, without images in a terminal.

use super::{App, overlay::Overlay};
use crate::port::Port;
use alpaa_engine::browser::interface::WireTab;
use crossterm::event::{KeyCode, KeyEvent};
use std::time::{Duration, Instant};

pub struct BrowserDialog {
    pub owner: String,
    pub tabs: Option<Vec<WireTab>>,
    pub top: usize,
    pub asked: Instant,
    pub waiting: bool,
    pub installing: Option<alpaa_engine::browser::download::Progress>,
    /// Which browser serves the shared tabs, as the PC says, in words: the user's browser
    /// asking them first.
    pub serving: Option<String>,
    pub profiles: Option<Vec<alpaa_engine::browser::profiles::Profile>>,
    pub profile_at: usize,
    pub import_waiting: bool,
    pub import_status: Option<String>,
}

impl<P: Port> App<P> {
    pub(super) fn open_browser(&mut self) {
        let Some(owner) = self.current.as_ref() else {
            return;
        };
        self.port.read_browser(owner);
        self.overlay = Some(Overlay::Browser(BrowserDialog {
            // Owned by the dialog, independently of the active conversation's next selection.
            owner: owner.clone(),
            tabs: None,
            top: 0,
            asked: self.now,
            waiting: true,
            installing: None,
            serving: None,
            profiles: None,
            profile_at: 0,
            import_waiting: false,
            import_status: None,
        }));
    }

    pub(super) fn browser_came(
        &mut self,
        owner: String,
        tabs: Option<Vec<WireTab>>,
        installing: Option<alpaa_engine::browser::download::Progress>,
        serving: alpaa_engine::browser::Serving,
    ) {
        if let Some(Overlay::Browser(dialog)) = &mut self.overlay
            && dialog.owner == owner
        {
            dialog.tabs = tabs;
            dialog.waiting = false;
            dialog.installing = installing;
            // Owned words, made once a state from the PC (each second), never at each draw.
            dialog.serving = match serving {
                alpaa_engine::browser::Serving::Asking(browser) => {
                    Some(alpaa_engine::browser::said::asking(browser))
                }
                serving => alpaa_engine::browser::said::serving(serving),
            };
        }
    }

    pub(super) fn tick_browser(&mut self, now: Instant) {
        if let Some(Overlay::Browser(dialog)) = &mut self.overlay
            && !dialog.waiting
            && now.duration_since(dialog.asked) >= Duration::from_secs(1)
        {
            dialog.waiting = true;
            dialog.asked = now;
            self.port.read_browser(&dialog.owner);
        }
    }

    pub(super) fn browser_key(&mut self, key: KeyEvent) {
        let Some(Overlay::Browser(dialog)) = &mut self.overlay else {
            return;
        };
        match key.code {
            KeyCode::Esc if dialog.profiles.is_some() => dialog.profiles = None,
            KeyCode::Esc => self.overlay = None,
            KeyCode::Char('i' | 'I') if !dialog.import_waiting => {
                dialog.import_waiting = true;
                // Owned status outlives this keyboard event until the metadata reply arrives.
                dialog.import_status =
                    Some(alpaa_engine::browser::said::browser_loading().to_owned());
                self.port.browser_profiles(&dialog.owner);
            }
            KeyCode::Up if dialog.profiles.is_some() => {
                dialog.profile_at = dialog.profile_at.saturating_sub(1)
            }
            KeyCode::Down if dialog.profiles.is_some() => {
                dialog.profile_at = dialog.profile_at.saturating_add(1).min(
                    dialog
                        .profiles
                        .as_ref()
                        .map_or(0, |profiles| profiles.len().saturating_sub(1)),
                )
            }
            KeyCode::Enter if !dialog.import_waiting => {
                if let Some(profile) = dialog
                    .profiles
                    .as_ref()
                    .and_then(|profiles| profiles.get(dialog.profile_at))
                {
                    dialog.import_waiting = true;
                    // Owned status replaces the source's result line while its import runs.
                    dialog.import_status =
                        Some(alpaa_engine::browser::said::browser_import_wait().to_owned());
                    self.port.browser_import_profile(&dialog.owner, &profile.id);
                }
            }
            KeyCode::Up => dialog.top = dialog.top.saturating_sub(1),
            KeyCode::Down => dialog.top = dialog.top.saturating_add(1),
            _ => {}
        }
    }

    pub(super) fn browser_profiles_came(
        &mut self,
        owner: String,
        profiles: Option<Vec<alpaa_engine::browser::profiles::Profile>>,
    ) {
        if let Some(Overlay::Browser(dialog)) = &mut self.overlay
            && dialog.owner == owner
        {
            dialog.import_waiting = false;
            dialog.profile_at = 0;
            // One owned result sentence, kept only while this dialog exists.
            dialog.import_status = match &profiles {
                None => Some(alpaa_engine::browser::said::browser_unavailable().to_owned()),
                Some(profiles) if profiles.is_empty() => {
                    Some(alpaa_engine::browser::said::browser_import_none().to_owned())
                }
                _ => None,
            };
            dialog.profiles = profiles;
        }
    }

    pub(super) fn browser_import_came(
        &mut self,
        owner: String,
        report: Option<
            Result<
                alpaa_engine::browser::profiles::ImportReport,
                alpaa_engine::browser::profiles::ImportError,
            >,
        >,
    ) {
        if let Some(Overlay::Browser(dialog)) = &mut self.overlay
            && dialog.owner == owner
        {
            dialog.import_waiting = false;
            // Report counts become a status line; no cookie values reach this interface.
            dialog.import_status = Some(match report {
                Some(Ok(report)) => report.message(),
                Some(Err(error)) => error.message().to_owned(),
                None => alpaa_engine::browser::said::browser_unavailable().to_owned(),
            });
        }
    }
}
