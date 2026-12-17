//! A newer version of a1pa in place (`alpaa_engine::update`): a calm notice with "Restart", where
//! the notice "Undo" shows and only when none is up (what the user can take back comes first),
//! never taking the focus nor Enter, one line from its first image to its last. It stays 15 s
//! counted while the window is the user's, or until closed; then a discreet "Update ready" in
//! the title bar keeps the restart at hand without covering anything. Not on the settings, whose
//! About offers the restart itself.

use std::time::Duration;

use alpaa_engine::update::said;
use alpaa_ui::{ActiveTheme, Toast};
use gpui::{Context, SharedString};

use super::notice_view::Shown;
use super::{Page, Workspace};

/// How long the notice shows, counted while the window is the user's.
const NOTICE_FOR: Duration = Duration::from_secs(15);

/// Where the window says a newer version is in place. Copy: a tag.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum UpdateShown {
    /// None is.
    #[default]
    Not,
    /// The notice.
    Notice,
    /// The title bar's button, once the notice went.
    Button,
}

impl Workspace {
    /// Follows the updater: a newer version in place shows the notice, once.
    pub(super) fn follow_update(&mut self, cx: &mut Context<Self>) {
        if self.update_shown != UpdateShown::Not || !self.model.read(cx).engine.update().ready() {
            return;
        }
        self.update_shown = UpdateShown::Notice;
        // A page other than the conversation gives it a band at its foot, as to any notice.
        if self.notice.is_none() && !matches!(self.page, Page::Thread | Page::Settings) {
            self.notice_place.page_shown(self.page, true);
        }
        self.update_seen(self.window_active, cx);
        cx.notify();
    }

    /// The window became the user's, or stopped being it: the notice's time runs only while it
    /// is (started again whole when it comes back).
    pub(super) fn update_seen(&mut self, seen: bool, cx: &mut Context<Self>) {
        if self.update_shown != UpdateShown::Notice || !seen {
            self._update_end = None;
            return;
        }
        if self._update_end.is_none() {
            self._update_end = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(NOTICE_FOR).await;
                this.update(cx, |this, cx| this.update_notice_went(cx)).ok();
            }));
        }
    }

    /// The notice goes (its time is up, or it was closed): the title bar keeps the restart.
    pub(super) fn update_notice_went(&mut self, cx: &mut Context<Self>) {
        if self.update_shown != UpdateShown::Notice {
            return;
        }
        self.update_shown = UpdateShown::Button;
        self._update_end = None;
        // Drawn leaving a moment, as any notice; at once under "reduce motion".
        if self.notice.is_none() && self.page != Page::Settings {
            let leaving = (!cx.theme().reduce_motion).then(|| Shown {
                info: true,
                text: SharedString::new_static(said::ready()),
                undo: None,
                opens_keys: false,
            });
            self.notice_went(leaving, cx);
        }
        cx.notify();
    }

    /// Restarts on the version in place: each pane's place in its conversation written first, so
    /// the window opens them there again (the drafts, the queues and the turns at work are kept
    /// by the quit itself).
    pub(super) fn restart_to_update(&mut self, cx: &mut Context<Self>) {
        if !self.model.read(cx).engine.update().ready() {
            return;
        }
        for pane in &self.panes {
            pane.thread.update(cx, |t, cx| t.keep_place(cx));
        }
        crate::restart::restart(cx);
    }

    /// Whether the notice that a newer version is in place does not show on the page shown.
    pub(super) fn update_toast_hidden(&self) -> bool {
        self.update_shown != UpdateShown::Notice || self.page == Page::Settings
    }

    /// The notice's surface, when it shows.
    pub(super) fn update_toast(&self, cx: &mut Context<Self>) -> Option<Toast> {
        if self.update_toast_hidden() {
            return None;
        }
        Some(
            Toast::new("notice-update", said::ready())
                .action(
                    said::restart(),
                    cx.listener(|this, _, _, cx| this.restart_to_update(cx)),
                )
                .on_dismiss(cx.listener(|this, _, _, cx| this.update_notice_went(cx))),
        )
    }
}
