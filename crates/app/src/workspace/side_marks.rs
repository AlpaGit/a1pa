//! What a conversation's row says of its state, at its end, the same states as the terminal's
//! and the phone's: calling the user (an approval, a question its agent waits on, a goal
//! blocked, a failure only the user repairs; a disc in the warning's color with how many, as the
//! taskbar's badge draws it: it comes first, the only state in color); a failure a1pa repairs
//! or retries on its own (a quiet triangle); at work (the waiting line's asterisk, small, turning a step at a time while a window
//! is shown, still under reduced motion); a turn that failed, or finished, while the user looked
//! elsewhere (an icon of the set, quiet, never red), until the conversation opens (a click on
//! its row). A folded project says the most pressing of what it holds, small, on its icon's
//! corner. Never a dot (AGENTS.md §4).

use alpaa_engine::sections::Urgent;
use alpaa_ui::{
    ActiveTheme, Icon, IconName, IconSize, StyledExt, TextSize, Theme, Tooltip, motion, radius,
    size, space,
};
use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div,
};

use super::Workspace;
use crate::model::Unseen;
use crate::strings as s;

/// What waits on the user in a row, with its words (an approval, a question, a blocked goal, a
/// failure, its track).
// Copy: two small values, read once per row drawn.
#[derive(Clone, Copy)]
pub(super) enum Waits {
    /// So many things call the user there (`attention`): the warning disc.
    Calls(usize, &'static str),
    /// Nothing calls the user: a failure a1pa repairs or retries on its own, quiet.
    Quiet(&'static str),
}

/// The disc's figures, from 1 to 9, then "9+": as the taskbar's badge writes them.
const FIGURES: [&str; 10] = ["1", "2", "3", "4", "5", "6", "7", "8", "9", "9+"];

impl Workspace {
    /// The mark at the end of row `row` (its stop key): `waits`, with its words, `busy` (a turn
    /// at work), else the turn ended unseen. Each with its words in a tooltip (AGENTS.md §4: a
    /// mark without a label has one).
    pub(super) fn row_mark(
        &self,
        row: &str,
        waits: Option<Waits>,
        busy: bool,
        unseen: Option<Unseen>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let theme = cx.theme();
        let (mark, label) = match waits {
            Some(Waits::Calls(n, label)) => (calls_disc(n, theme).into_any_element(), label),
            Some(Waits::Quiet(label)) => {
                let icon = Icon::new(IconName::TriangleAlert)
                    .size(IconSize::Sm)
                    .color(theme.text_muted);
                (icon.into_any_element(), label)
            }
            None if busy => {
                let moving = !theme.reduce_motion;
                // The list's state marks stay in the muted text (AGENTS.md §4: a state, never
                // the signature); only the waiting line is in it.
                let mark = crate::thread::work_mark(self.side_pulse, moving, theme.text_muted);
                (mark, s::mark_working())
            }
            None => {
                let (icon, label) = match unseen? {
                    Unseen::Failed => (IconName::TriangleAlert, s::unseen_failed()),
                    Unseen::Finished => (IconName::Check, s::unseen_finished()),
                };
                let icon = Icon::new(icon).size(IconSize::Sm).color(theme.text_muted);
                (icon.into_any_element(), label)
            }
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

    /// The badge on a folded project's icon: the most pressing of what it holds, as the rows
    /// say it (a warning triangle in its color, an asterisk at rest, a quiet triangle or check),
    /// on the list's own background so it reads over the icon; its words in a tooltip.
    pub(super) fn urgent_badge(
        &self,
        row: &str,
        urgent: Urgent,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let (icon, color) = match urgent {
            Urgent::Waiting => (IconName::TriangleAlert, theme.warning),
            Urgent::Failed => (IconName::TriangleAlert, theme.text_muted),
            Urgent::Working => (IconName::Asterisk, theme.text_muted),
            Urgent::Unseen => (IconName::Check, theme.text_muted),
        };
        div()
            // A stable id per project, for its tooltip (a few bytes per folded project drawn).
            .id(SharedString::from(format!("badge-{row}")))
            .absolute()
            .right(-space::S1)
            .bottom(-space::S1)
            .p(size::RING_GAP)
            .rounded(radius::FULL)
            .bg(theme.bg_sidebar)
            .child(Icon::new(icon).size(IconSize::Xs).color(color))
            .tooltip(Tooltip::text(s::urgent_label(urgent)))
            .into_any_element()
    }

    /// While a conversation shown as a row in the sidebar or in an open pane (tabs draw the same
    /// working mark) is at work, the mark moves on a step at a time: none while no window is shown
    /// or when busy conversations are folded away and off-pane (folded projects show a static mark).
    pub(super) fn follow_side_pulse(&mut self, cx: &mut Context<Self>) {
        let model = self.model.read(cx);
        let busy = model
            .panes
            .convs()
            .any(|id| model.threads.get(id).is_some_and(|t| t.at_work()))
            || self.side_rows.iter().any(|row| {
                let super::sidebar::SideRow::Conversation(f) = row else {
                    return false;
                };
                f.members
                    .iter()
                    .any(|m| model.threads.get(m).is_some_and(|t| t.at_work()))
            });
        if !busy {
            self._side_pulse = None;
            return;
        }
        if self._side_pulse.is_some() {
            return;
        }
        self._side_pulse = Some(cx.spawn(async move |this, cx| {
            // Nothing to draw (no window shown, reduced motion, neither list nor tabs shown): it
            // looks again a second later, never at every step.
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
                    idle = !shown || cx.theme().reduce_motion || (!this.list_open() && !this.tabs);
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
        self.model.update(cx, |m, cx| {
            // A mark went as the user looked: the list's rows and the badge follow.
            if m.set_looking(looking) {
                cx.emit(crate::model::Change::List);
            }
        });
    }

    /// The next conversation of the list with a turn ended unseen, after the one shown, opened:
    /// folded or not, in the list's order (its section opens).
    pub(super) fn next_unseen(&mut self, window: &mut gpui::Window, cx: &mut Context<Self>) {
        use super::side_rows::{Layout, placed, projects_of, unfolded};
        let model = self.model.read(cx);
        if model.seen.iter().next().is_none() {
            return;
        }
        let current = model.current.as_deref();
        // Borrowed track index and family views, built once on demand when the shortcut runs.
        let tracks = alpaa_engine::subchats::track::Tracks::new(&model.list);
        let (families, _) =
            crate::family::split_with_tracks(&model.list, &tracks, |id| model.meta(id));
        let projects = projects_of(&families, model);
        let placed = placed(&families, &projects, model, &tracks);
        let config = model.engine.config();
        let layout = Layout {
            grouping: config.list_grouping(),
            days: config.put_away_days(),
            now: chrono::Utc::now().timestamp_millis(),
            open: &self.side_open,
            more: &self.side_more,
        };
        // The list's conversations in order, every section open, one active branch per family
        // (borrowed from the families so a sibling branch never hijacks NextUnseen).
        let ids: Vec<&str> = unfolded(&placed, &model.projects, &layout)
            .into_iter()
            .map(|(k, _)| model.family_member_ref(&families[k]))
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

/// The disc of what calls the user: `n` (from 1, "9+" past 9) on the warning's color, written in
/// the window's background, which the theme keeps readable on it (the warning reads on every
/// surface, at 4.5:1 at least, and so does that surface on it).
fn calls_disc(n: usize, theme: &Theme) -> gpui::Div {
    let figure = FIGURES[n.clamp(1, FIGURES.len()) - 1];
    div()
        .flex_none()
        .min_w(size::ICON_MD)
        .h(size::ICON_MD)
        .px(space::S1)
        .flex()
        .items_center()
        .justify_center()
        .rounded(radius::FULL)
        .bg(theme.warning)
        .text_color(theme.bg_app)
        .text_scale(TextSize::Xs)
        .font_weight(FontWeight::SEMIBOLD)
        .child(figure)
}
