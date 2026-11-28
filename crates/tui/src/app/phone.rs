//! "Connect a phone" in the palette (docs/MOBILE.md §4): a dialog with the pairing's QR code,
//! drawn in blocks. The pairing is open while the dialog shows (`follow_pairing`), on the engine
//! this terminal hosts or the one it is a client of. A phone that spent the code waits for the
//! user's answer: Accept (the main action) or Refuse, with ← → and Enter, and Enter answers
//! only once the card has been there a moment and the user paused (AGENTS.md §3).

use std::time::Instant;

use alpaa_engine::phone::PairingView;
use crossterm::event::{KeyCode, KeyEvent};

use super::overlay::Overlay;
use super::{App, TYPING};
use crate::port::Port;

/// The dialog: the pairing as the engine last said it, and the card's state.
#[derive(Default)]
pub struct PhoneDialog {
    pub view: PairingView,
    /// When the phone waiting came up (its card answers Enter a moment after).
    pub asking_since: Option<Instant>,
    /// The card's highlighted answer: Accept, else Refuse.
    pub accept: bool,
    /// The code's modules, encoded once per address (never while drawing).
    pub qr: Option<alpaa_engine::phone::Qr>,
}

impl PhoneDialog {
    /// The engine's word on the pairing.
    pub fn see(&mut self, view: PairingView, now: Instant) {
        let was = self.view.asking.as_ref().map(|a| a.key.as_str());
        let new = view.asking.as_ref().map(|a| a.key.as_str());
        if was != new {
            self.asking_since = new.map(|_| now);
            // The main action comes highlighted.
            self.accept = true;
        }
        if view.code != self.view.code {
            self.qr = view
                .code
                .as_deref()
                .and_then(alpaa_engine::phone::Qr::encode);
        }
        self.view = view;
    }
}

impl<P: Port> App<P> {
    /// The next conversation of the list, after the one shown, whose turn ended unseen: in the
    /// list's order as it shows (pinned first, its sections and projects), every section and
    /// project open, as the window walks it.
    pub fn next_unseen(&mut self) {
        let families = self.families();
        let keys = crate::items::projects_of(&families, &self.projects);
        // What the sections know of each family, for this search.
        let risen = self.risen();
        let placed: Vec<alpaa_engine::sections::Placed> = families
            .iter()
            .zip(&keys)
            .map(|(f, key)| alpaa_engine::sections::Placed {
                project: key.as_deref(),
                ..self.placed_of(f, &risen)
            })
            .collect();
        // The projects pinned: a few, gathered for this search.
        let pinned: Vec<(&std::path::Path, i64)> = self
            .projects
            .states
            .iter()
            .filter_map(|(key, s)| Some((key.as_path(), s.pinned?)))
            .collect();
        let choices = alpaa_engine::sections::Choices {
            section: &|_| Some(true),
            project: &|_| true,
            pinned: &pinned,
            more: &|_| true,
        };
        let rows = alpaa_engine::sections::rows(
            &placed,
            self.grouping,
            self.put_away_days,
            self.now_ms,
            &choices,
        );
        // The list's conversations in its order (one active branch per family), owned past the
        // borrow of the families, for this search.
        let ids: Vec<String> =
            rows.into_iter()
                .filter_map(|row| match row {
                    alpaa_engine::sections::Row::Family(k)
                    | alpaa_engine::sections::Row::InCopy(k) => families.get(k),
                    _ => None,
                })
                .map(|f| self.family_member(f).clone())
                .collect();
        let at = self
            .current
            .as_ref()
            .and_then(|c| ids.iter().position(|i| i == c))
            .map_or(0, |k| k + 1);
        let found = self
            .seen
            .first(ids[at..].iter().chain(&ids[..at]).map(String::as_str))
            // Owned: the selection outlives the borrow of the list.
            .map(str::to_string);
        if let Some(id) = found {
            self.select(&id);
        }
    }

    pub fn open_phone(&mut self) {
        self.overlay = Some(Overlay::Phone(PhoneDialog::default()));
        self.follow_pairing();
    }

    /// The pairing is held open exactly while the dialog shows: whatever closed it (Escape,
    /// another dialog, a conversation chosen), the code goes with it.
    pub(super) fn follow_pairing(&mut self) {
        let open = matches!(self.overlay, Some(Overlay::Phone(_)));
        if open == self.pairing_held {
            return;
        }
        self.pairing_held = open;
        if open {
            self.port.open_pairing();
        } else {
            self.port.close_pairing();
        }
    }

    /// The engine's word on the pairing, for the dialog if it shows.
    pub(super) fn see_pairing(&mut self, view: PairingView) {
        let now = Instant::now();
        if let Some(Overlay::Phone(d)) = &mut self.overlay {
            d.see(view, now);
        }
    }

    /// Whether Enter answers the phone waiting at `now`: its card has been there a moment, and
    /// the user paused.
    pub fn phone_ready(&self, now: Instant) -> bool {
        let Some(Overlay::Phone(d)) = &self.overlay else {
            return false;
        };
        d.asking_since
            .is_some_and(|at| now.saturating_duration_since(at) >= TYPING)
            && !self.typing(now)
    }

    /// When Enter will answer the phone waiting, if it waits (the card says so then).
    pub(super) fn phone_ready_at(&self) -> Option<Instant> {
        let Some(Overlay::Phone(d)) = &self.overlay else {
            return None;
        };
        let since = d.asking_since? + TYPING;
        Some(self.typed_at.map_or(since, |t| since.max(t + TYPING)))
    }

    pub(super) fn phone_key(&mut self, k: KeyEvent) {
        let now = Instant::now();
        let ready = self.phone_ready(now);
        let Some(Overlay::Phone(d)) = &mut self.overlay else {
            return;
        };
        match k.code {
            KeyCode::Esc => self.overlay = None,
            KeyCode::Left | KeyCode::Right | KeyCode::Tab if d.view.asking.is_some() => {
                d.accept = !d.accept;
            }
            KeyCode::Enter if ready => {
                if let Some(asking) = d.view.asking.take() {
                    let accept = d.accept;
                    d.asking_since = None;
                    self.port.answer_phone(&asking.key, accept);
                }
            }
            _ => {}
        }
        self.pressed();
    }
}
