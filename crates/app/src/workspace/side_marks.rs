//! What a conversation's row says of its state, at its end, the same states as the terminal's
//! and the phone's: waiting on the user (an approval, a question, a goal blocked; its icon, in
//! the warning's color: it comes first); at work (the waiting line's asterisk, small, turning a step at a time
//! while a window is shown, still under reduced motion); a turn that failed, or finished, while
//! the user looked elsewhere (an icon of the set, quiet, never red), until the conversation opens
//! (a click on its row). A folded project says the most important of its conversations'.
//! Never a dot (AGENTS.md §4).

use alpaa_ui::{ActiveTheme, Icon, IconName, IconSize, Tooltip, motion};
use gpui::{
    AnyElement, Context, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div,
};

use super::Workspace;
use super::sidebar::SideRow;
use crate::model::Unseen;
use crate::strings as s;

impl Workspace {
    /// The mark at the end of row `row` (its stop key): `waits`, with its words (an approval, a
    /// question, a blocked goal), `busy` (a turn at work), else the turn ended unseen. Each with
    /// its words in a tooltip (AGENTS.md §4: an icon without a label has one).
    pub(super) fn row_mark(
        &self,
        row: &str,
        waits: Option<&'static str>,
        busy: bool,
        unseen: Option<Unseen>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let theme = cx.theme();
        let (mark, label) = if let Some(label) = waits {
            let icon = Icon::new(IconName::AlertCircle)
                .size(IconSize::Sm)
                .color(theme.warning);
            (icon.into_any_element(), label)
        } else if busy {
            let moving = !theme.reduce_motion;
            // The list's state marks stay in the muted text (AGENTS.md §4: a state, never the
            // signature); only the waiting line is in it.
            let mark = crate::thread::work_mark(self.side_pulse, moving, theme.text_muted);
            (mark, s::mark_working())
        } else {
            let (icon, label) = match unseen? {
                Unseen::Failed => (IconName::TriangleAlert, s::unseen_failed()),
                Unseen::Finished => (IconName::Check, s::unseen_finished()),
            };
            let icon = Icon::new(icon).size(IconSize::Sm).color(theme.text_muted);
            (icon.into_any_element(), label)
        };
        Some(
            div()
                // A stable id per row marked, for its tooltip (a few bytes per row).
                .id(SharedString::from(format!("mark-{row}")))
                .flex_none()
                .child(mark)
                .tooltip(Tooltip::text(label))
                .into_any_element(),
        )
    }

    /// The mark of the folded project at row `ix`: the most important of the conversations it
    /// holds (`SideRow::Project::held`; its waiting ones say so in words, before this), a
    /// failure before a turn at work.
    pub(super) fn project_mark(&self, ix: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let Some(SideRow::Project { key, held, .. }) = self.side_rows.get(ix) else {
            return None;
        };
        // Allocated: the row's key for the mark's id, once per folded project drawn.
        let row = format!("project:{}", key.display());
        let model = self.model.read(cx);
        let unseen = model.seen.worst(held.iter()).map(|(_, u)| u);
        // A failure first: one that needs the user never hides behind a turn at work.
        let busy = unseen != Some(Unseen::Failed)
            && held
                .iter()
                .any(|id| model.threads.get(id).is_some_and(|t| t.at_work()));
        self.row_mark(&row, None, busy, unseen, cx)
    }

    /// While a conversation is at work, the list's mark moves on a step at a time: a frame a few
    /// times a beat, none while no window is shown (the waiting line's pace and clock).
    pub(super) fn follow_side_pulse(&mut self, cx: &mut Context<Self>) {
        let busy = self.model.read(cx).threads.values().any(|t| t.at_work());
        if !busy {
            self._side_pulse = None;
            return;
        }
        if self._side_pulse.is_some() {
            return;
        }
        self._side_pulse = Some(cx.spawn(async move |this, cx| {
            // Nothing to draw (no window shown, reduced motion, the list folded): it looks again
            // a second later, never at every step.
            let mut idle = false;
            loop {
                // On the app's one pulse clock: the waiting line moves in the same frame.
                let wait = match idle {
                    true => std::time::Duration::from_secs(1),
                    false => motion::until_pulse_step(),
                };
                cx.background_executor().timer(wait).await;
                let shown = cx.update(crate::screen::any_shown).unwrap_or(false);
                let moved = this.update(cx, |this, cx| {
                    idle = !shown || cx.theme().reduce_motion || !this.list_open();
                    if idle {
                        return;
                    }
                    this.side_pulse = motion::pulse_step();
                    cx.notify();
                });
                if moved.is_err() {
                    return;
                }
            }
        }));
    }

    /// Whether the user looks at the conversation shown: the window is theirs (a capture stands
    /// for one) and shows it, not another page.
    pub(super) fn follow_looking(&mut self, cx: &mut Context<Self>) {
        let looking =
            (self.window_active || crate::screen::capture()) && self.page == super::Page::Thread;
        self.model.update(cx, |m, _| m.set_looking(looking));
    }

    /// The next conversation of the list with a turn ended unseen, after the one shown, opened:
    /// folded or not, in the list's order (its section opens).
    pub(super) fn next_unseen(&mut self, window: &mut gpui::Window, cx: &mut Context<Self>) {
        use super::side_rows::{Layout, placed, projects_of, unfolded};
        let model = self.model.read(cx);
        let current = model.current.as_deref();
        let families = model.families();
        let projects = projects_of(&families, model);
        let placed = placed(&families, &projects, model);
        let config = model.engine.config();
        let layout = Layout {
            grouping: config.list_grouping(),
            days: config.put_away_days(),
            now: chrono::Utc::now().timestamp_millis(),
            open: &self.side_open,
        };
        // The list's conversations in order, every section open, borrowed from its families.
        let ids: Vec<&str> = unfolded(&placed, &model.projects, &layout)
            .into_iter()
            .flat_map(|(k, _)| families[k].members.iter().map(String::as_str))
            .collect();
        let at = current
            .and_then(|c| ids.iter().position(|i| *i == c))
            .map_or(0, |k| k + 1);
        let found = model
            .seen
            .first(ids[at..].iter().chain(&ids[..at]).copied())
            // Owned: the selection outlives the borrow of the list.
            .map(str::to_string);
        if let Some(id) = found {
            self.select(&id, window, cx);
        }
    }
}
