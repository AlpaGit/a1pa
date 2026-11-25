//! A short notice with "Undo" (AGENTS.md §3: undo rather than confirm): a deletion, a removal or
//! a git action runs at once, and the notice can take it back for 5 s, Cmd/Ctrl+Z too, even
//! from a field, until the user types in one.
//!
//! Actions of one kind in a row make one group ("3 conversations deleted"): Undo takes the whole
//! group back, then the notice offers the group before it, until the time is up. A key held down
//! undoes once.
//!
//! Its 5 s count only while the window is the user's (active and shown): a notice left behind
//! in a window minimized or gone to the background is still there, whole, on coming back.
//!
//! It shows at the bottom right of the conversation, over its text alone, or at the foot of
//! another page, and comes and goes by a short motion (`notice_view`).

use std::path::Path;
use std::time::{Duration, Instant};

use alpaa_engine::git::Op;
use gpui::{Context, SharedString, Task, Window};

use super::Workspace;
use super::notice_view::Shown;
pub(super) use super::press::{GitStarts, OncePerPress};
pub use super::undoable::Undoable;
use crate::clock::Countdown;

/// How long an action stays undoable from its notice (AGENTS.md §3).
const UNDO_FOR: Duration = Duration::from_secs(5);
/// How long a line that only tells shows over the undos still offered.
const INFO_FOR: Duration = Duration::from_secs(3);

pub(super) struct Notice {
    text: SharedString,
    /// What Undo can take back, the oldest first, each with its own line; empty: a notice that
    /// only tells.
    undos: Vec<(SharedString, Undoable)>,
    left: Countdown,
    /// Ends the notice when its time is up; none while it is paused.
    _expire: Option<Task<()>>,
    /// A line that only tells (a diagnostic copied), shown over the undos still offered for a
    /// moment: they stay, Cmd/Ctrl+Z too, and come back once it goes.
    info: Option<SharedString>,
    _info_end: Option<Task<()>>,
    /// Offers "Open" for the user's keys file (a line that only tells, none offered to undo).
    opens_keys: bool,
}

impl Notice {
    /// Whether an undo is offered now (the palette lists it).
    pub(super) fn offers_undo(&self) -> bool {
        !self.undos.is_empty()
    }

    /// Whether a reset of `connector`'s counts down here already (a second click spends none).
    pub(super) fn holds_reset(&self, connector: &str) -> bool {
        self.undos
            .iter()
            .any(|(_, u)| matches!(u, Undoable::Reset { connector: c } if c == connector))
    }

    /// A notice offering these undos, its whole time ahead.
    pub(super) fn offering(text: SharedString, undos: Vec<(SharedString, Undoable)>) -> Notice {
        Notice {
            text,
            undos,
            left: Countdown::new(UNDO_FOR),
            _expire: None,
            info: None,
            _info_end: None,
            opens_keys: false,
        }
    }

    /// A line that only tells goes over the undos: their time stops meanwhile.
    pub(super) fn tell(&mut self, text: SharedString, now: Instant) {
        self.info = Some(text);
        self.left.pause(now);
        self._expire = None;
    }

    /// The line that told goes: the undos show again, their time where it stopped.
    pub(super) fn told(&mut self) {
        self.info = None;
        self._info_end = None;
    }

    /// The undos' time left at `now`, and the line over them.
    #[cfg(test)]
    pub(super) fn state(&self, now: Instant) -> (Duration, Option<&SharedString>) {
        (self.left.left(now), self.info.as_ref())
    }
}

impl Workspace {
    pub(super) fn notify(&mut self, text: &str, undo: Option<Undoable>, cx: &mut Context<Self>) {
        let text = SharedString::from(text.to_string());
        // A line that only tells, while undos are offered: over them for a moment, never in
        // their place (what the user could take back stays so).
        if undo.is_none()
            && let Some(notice) = self.notice.as_mut().filter(|n| !n.undos.is_empty())
        {
            notice.tell(text, Instant::now());
            notice._info_end = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(INFO_FOR).await;
                this.update(cx, |this, cx| this.end_info(cx)).ok();
            }));
            cx.notify();
            return;
        }
        self.undo_armed = undo.is_some();
        // A new action: what Undo took back before it is no longer done again by Redo (one done
        // again, or said as one is taken back, is no new action).
        if undo.is_some() && !self.gestures.quiet {
            self.gestures.redos.clear();
        }
        // An undoable action joins those still offered; each new one gives the notice its whole
        // time again. A notice that only tells, with none offered, takes the place.
        let mut undos = match (&undo, self.notice.take()) {
            (Some(_), Some(old)) => old.undos,
            _ => Vec::new(),
        };
        if let Some(undo) = undo {
            undos.push((text.clone(), undo));
        }
        self.notice = Some(Notice::offering(text, undos));
        self.notice_place.came(self.page);
        self.notice_seen(self.window_active, cx);
        cx.notify();
    }

    /// The user's keys file changed and left lines out: a line that says which, with "Open" (the
    /// file as a text). Said once each time what is left out changes (never again for a change
    /// of the Shortcuts section that leaves the same out); over undos still offered, the line
    /// alone.
    pub(super) fn follow_keys(&mut self, cx: &mut Context<Self>) {
        let Some((said, line)) = crate::user_keys::left_out(cx) else {
            return;
        };
        if said == self.keys_told {
            return;
        }
        self.keys_told = said;
        match line {
            Some(text) => {
                self.notify(&text, None, cx);
                if let Some(notice) = self.notice.as_mut().filter(|n| n.undos.is_empty()) {
                    notice.opens_keys = true;
                }
            }
            // The file was put right: what said it was not is gone.
            None if self.notice.as_ref().is_some_and(|n| n.opens_keys) => self.drop_notice(cx),
            None => {}
        }
    }

    /// The keys file, opened from the notice that said lines of it were left out.
    pub(super) fn open_keys(&mut self, cx: &mut Context<Self>) {
        crate::user_keys::edit(cx);
        self.drop_notice(cx);
    }

    /// The line that only told goes: the undos under it show again.
    pub(super) fn end_info(&mut self, cx: &mut Context<Self>) {
        if let Some(notice) = self.notice.as_mut() {
            notice.told();
            // The undos' time goes on from where the line paused it.
            self.notice_seen(self.window_active, cx);
            cx.notify();
        }
    }

    /// Cmd/Ctrl+Z: the latest group, once per press (a key held down repeats it).
    pub(super) fn undo_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.undo_key.press() {
            return;
        }
        self.undo(window, cx);
    }

    /// The window became the user's, or stopped being it: the notice's time runs only while it
    /// is (AGENTS.md §3: "Undo" stays offered 5 s, seen).
    pub(super) fn notice_seen(&mut self, seen: bool, cx: &mut Context<Self>) {
        // Nor while it has no room to show (`notice_view`).
        let seen = seen && self.notice_place.seen();
        let Some(notice) = self.notice.as_mut() else {
            return;
        };
        let now = Instant::now();
        if !seen {
            notice.left.pause(now);
            notice._expire = None;
            return;
        }
        if notice.left.running() && notice._expire.is_some() {
            return;
        }
        notice.left.resume(now);
        let left = notice.left.left(now);
        notice._expire = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(left).await;
            this.update(cx, |this, cx| this.drop_notice(cx)).ok();
        }));
    }

    /// A notice that comes once a git action the user started has ended: Cmd/Ctrl+Z undoes it,
    /// unless they typed after the action began (AGENTS.md §3.7), in a field that keeps its own
    /// Cmd/Ctrl+Z then; the notice's own "Undo" is there for them either way.
    pub(super) fn notify_after_git(
        &mut self,
        text: &str,
        undo: Option<Undoable>,
        folder: &Path,
        cx: &mut Context<Self>,
    ) {
        self.notify(text, undo, cx);
        // What the user typed to start it (a branch's name) came before: only what they typed
        // since the action began takes Cmd/Ctrl+Z from it (AGENTS.md §3.7).
        let typed_at = self.model.read(cx).typed_at;
        let typed_since = match self.git_starts.began(folder) {
            Some(began) => typed_at.is_some_and(|t| t > began),
            None => self.model.read(cx).typing(),
        };
        if typed_since {
            self.undo_armed = false;
        }
    }

    /// A folder's repository changed: an action of the user's that starts there is noted (a
    /// resolution of its conflicts too).
    pub(super) fn follow_git(&mut self, folder: &Path, cx: &mut Context<Self>) {
        let by_user = self.model.read(cx).repos.get(folder).is_some_and(|r| {
            r.busy.as_ref().is_some_and(|op| *op != Op::Fetch)
                || r.resolve.as_ref().is_some_and(crate::model::resolving)
        });
        self.git_starts.follow(folder, by_user, Instant::now());
    }

    /// The notice goes (its time is up, or the user closed it): Cmd/Ctrl+Z is the field's again,
    /// and a banked reset it still offered to keep is spent.
    pub(super) fn drop_notice(&mut self, cx: &mut Context<Self>) {
        let shown = self
            .notice
            .as_ref()
            .and_then(|n| super::notice_view::leaving_of(n, cx));
        if let Some(notice) = self.notice.take() {
            self.spend_resets(notice.undos, cx);
        }
        self.notice_went(shown, cx);
        self.undo_armed = false;
        cx.notify();
    }

    /// The user typed in a field: Cmd/Ctrl+Z is the field's again, the notice's "Undo" stays.
    pub(super) fn disarm_undo(&mut self, cx: &mut Context<Self>) {
        if self.undo_armed {
            self.undo_armed = false;
            cx.notify();
        }
    }

    /// Takes back the latest group of actions; the notice then offers the group before it, if
    /// there is one, for the time it had left.
    pub(super) fn undo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mut notice) = self.notice.take() else {
            self.undo_armed = false;
            return;
        };
        // What it showed, kept to draw it leaving when this takes its last group back.
        let was = (group_len(&notice.undos) == notice.undos.len())
            .then(|| super::notice_view::leaving_of(&notice, cx))
            .flatten();
        notice.info = None;
        notice._info_end = None;
        // The group's line as the notice shows it, for Redo's entry in the palette.
        let line = notice.shown().text;
        let group = notice
            .undos
            .split_off(notice.undos.len() - group_len(&notice.undos));
        // What does each again, read before it is taken back (the state it left), in the order
        // the actions were done. Allocated: a few per group.
        let redos: Option<Vec<_>> = group
            .iter()
            .map(|(text, u)| self.redo_of(u, text, cx))
            .collect();
        if let Some((text, _)) = notice.undos.last() {
            notice.text = text.clone();
            self.notice = Some(notice);
        } else {
            self.undo_armed = false;
            self.notice_went(was, cx);
        }
        // The latest first; a group of deletions comes back on the conversation that was shown
        // when the first of them went.
        let shown = group.iter().find_map(|(_, u)| match u {
            Undoable::Trash { shown, .. } => shown.clone(),
            _ => None,
        });
        let first = group.first().and_then(|(_, u)| match u {
            Undoable::Trash { ids, .. } => ids.first().cloned(),
            _ => None,
        });
        let trash = group
            .iter()
            .any(|(_, u)| matches!(u, Undoable::Trash { .. }));
        // Rules added in a row are taken back in one go, the last first, so each finds the file as
        // it left it (undone apart, they would race). Allocated: their writes, in their order.
        let mut rules: Vec<alpaa_engine::tool_rules::add::Added> = Vec::new();
        // Keys changed in a row: the file as it was before the first, written once.
        let mut keys_before = None;
        // What taking back says in the notice (an import's conversations to the trash) is no
        // new action: it leaves what Redo offers.
        self.gestures.quiet = true;
        for (_, undo) in group.into_iter().rev() {
            match undo {
                Undoable::Rules(added) => {
                    rules.splice(0..0, added);
                }
                Undoable::Keys { action, before } => keys_before = Some((action, before)),
                undo => self.undo_one(undo, cx),
            }
        }
        self.gestures.quiet = false;
        self.gestures.redos.undone(line, redos);
        if !rules.is_empty() {
            self.model.update(cx, |m, cx| m.tool_rules_undo(rules, cx));
        }
        if let Some((action, before)) = keys_before {
            self.restore_keys(action, before, cx);
        }
        if trash && let Some(id) = shown.or(first) {
            self.select(&id, window, cx);
        }
        cx.notify();
    }

    /// A git action taken back from elsewhere (the git panel's own Undo): the notice no longer
    /// offers it, and goes when it offered nothing else.
    pub(super) fn withdraw_git_undo(&mut self, op: &Op, cx: &mut Context<Self>) {
        let Some(notice) = self.notice.as_mut() else {
            return;
        };
        notice
            .undos
            .retain(|(_, u)| !matches!(u, Undoable::Git { op: o, .. } if o == op));
        // A share of the line now offered.
        match notice.undos.last().map(|(text, _)| text.clone()) {
            Some(text) => notice.text = text,
            None if notice.info.is_none() => self.drop_notice(cx),
            None => self.undo_armed = false,
        }
        cx.notify();
    }
}

impl Notice {
    /// What it shows now: the line that only tells, over the undos; else the latest group's line
    /// (how many, for a group) and its Undo.
    pub(super) fn shown(&self) -> Shown {
        if let Some(info) = &self.info {
            // A share of the line, for the surface.
            return Shown {
                info: true,
                text: info.clone(),
                undo: None,
                opens_keys: false,
            };
        }
        let n = group_len(&self.undos);
        // Deletions and imports count conversations (an undone import puts back many at once,
        // an import makes many).
        let count = match self.undos.last() {
            Some((_, Undoable::Trash { .. } | Undoable::Import { .. })) => self.undos
                [self.undos.len() - n..]
                .iter()
                .map(|(_, u)| match u {
                    Undoable::Trash { ids, .. } | Undoable::Import { ids } => ids.len().max(1),
                    _ => 1,
                })
                .sum(),
            _ => n,
        };
        let text = match self.undos.last() {
            // Said anew for the group (a short line); a share of the action's own line else.
            Some((_, undo)) if n > 1 => SharedString::from(undo.group_line(count)),
            _ => self.text.clone(),
        };
        Shown {
            info: false,
            text,
            undo: self.undos.last().map(|(_, undo)| undo.icon()),
            opens_keys: self.opens_keys && self.undos.is_empty(),
        }
    }
}

/// How many actions at the end are of the latest one's kind: the group Undo takes back.
pub(super) fn group_len(undos: &[(SharedString, Undoable)]) -> usize {
    let Some((_, last)) = undos.last() else {
        return 0;
    };
    undos
        .iter()
        .rev()
        .take_while(|(_, u)| u.same_kind(last))
        .count()
}
