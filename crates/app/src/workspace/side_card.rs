//! What a conversation's row says beyond its title: its info line, under the title, only when
//! there is something to say (a working copy's branch, its pull request and checks, the services
//! running there; quiet, 12 px); the time of its last activity at its end ("5 min"), drawn again
//! only when its words change; and its card, after half a second over the row or on the
//! keyboard's cursor: right of the list, over the thread, with the shadow of what floats, never
//! taking the focus (AGENTS.md §3), closed when the pointer or the cursor leaves the row, by
//! Escape, or a scroll of the list.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use alpaa_engine::forge::{CheckState, PrLook};
use alpaa_engine::scripts::State;
use alpaa_engine::sections::said as words;
use alpaa_ui::{
    ActiveTheme, Icon, IconName, IconSize, OneLine, StyledExt, TextSize, radius, size, space,
};
use gpui::{
    AnyElement, App, Bounds, Context, IntoElement, ParentElement, Pixels, Styled, canvas, div,
    prelude::FluentBuilder,
};

use super::Workspace;
use crate::family::Family;
use crate::model::Model;

/// How long the pointer or the cursor stays on a row before its card shows.
const CARD_AFTER: Duration = Duration::from_millis(500);

/// The card of a row: the row's root, whether it shows yet, where the row was drawn (noted by a
/// probe on the row as the frame lays it out), and what shows it after the wait.
pub(super) struct SideCard {
    pub root: String,
    pub shown: bool,
    /// Asked for by the keyboard's cursor: it shows only while the list has the focus.
    pub keyed: bool,
    /// Shared by the row's probe, which notes, and the card, which reads, on the UI thread.
    pub at: Rc<Cell<Option<Bounds<Pixels>>>>,
    _wait: gpui::Task<()>,
}

/// What a working copy's conversation says: its branch, its pull request (its number, and as
/// the forge last said it), the services running there.
struct CopyFacts<'a> {
    branch: &'a str,
    pr: Option<u64>,
    look: Option<&'a alpaa_engine::forge::Pr>,
    services: Vec<&'a str>,
}

/// The facts of `family`'s working copy, none outside one.
fn copy_facts<'a>(family: &'a Family, model: &'a Model) -> Option<CopyFacts<'a>> {
    let copy = model.family_meta(family).in_copy()?;
    let look = model.repos.get(&copy.path).and_then(|r| match &r.pr {
        Some(PrLook::Pr(_, pr)) => Some(pr),
        _ => None,
    });
    Some(CopyFacts {
        branch: &copy.branch,
        pr: look.map(|p| p.number).or(copy.pr),
        look,
        // Borrowed names, a few per copy.
        services: model
            .script_runs
            .iter()
            .filter(|r| r.root == copy.path && r.service)
            .filter(|r| matches!(r.state, State::Running | State::Healthy | State::Unhealthy))
            .map(|r| r.name.as_str())
            .collect(),
    })
}

/// A pull request's checks at a glance: the icon of the one that needs the user first (a cross
/// for a failure, a clock while one runs, a check when they passed) and, failing, its word.
fn checks_mark(pr: &alpaa_engine::forge::Pr) -> Option<(IconName, Option<&'static str>)> {
    match pr.checks.iter().map(|c| c.state).min()? {
        CheckState::Failed => Some((
            IconName::X,
            Some(alpaa_engine::forge::said::pr_check_failed()),
        )),
        CheckState::Running => Some((IconName::Clock, None)),
        CheckState::Passed | CheckState::Skipped => Some((IconName::Check, None)),
    }
}

/// An icon and its words, quiet, for the info line and the card.
fn fact(icon: IconName, text: impl Into<gpui::SharedString>, cx: &App) -> gpui::Div {
    let theme = cx.theme();
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(space::S1)
        .min_w_0()
        .child(Icon::new(icon).size(IconSize::Sm).color(theme.text_faint))
        .child(OneLine::new(text.into()))
}

impl Workspace {
    /// The info line under a conversation's title: in a working copy, its branch (unless the
    /// copy's own line above says it, `under_copy`), its pull request and checks, its services
    /// running; nothing elsewhere, nor when there is nothing left to say.
    pub(super) fn info_line(
        &self,
        family: &Family,
        under_copy: bool,
        cx: &App,
    ) -> Option<AnyElement> {
        let model = self.model.read(cx);
        let facts = copy_facts(family, model)?;
        // Under its copy's line, which says the branch: no line at all, so a pull request or a
        // service that comes or goes never changes the row's height (the card says them).
        if under_copy {
            return None;
        }
        let theme = cx.theme();
        // Allocated below: the facts' words, once per row drawn (a branch, a number, a name).
        Some(
            div()
                .flex()
                .items_center()
                .gap(space::S2)
                .overflow_hidden()
                .text_scale(TextSize::Xs)
                .text_color(theme.text_faint)
                .child(fact(IconName::GitBranch, facts.branch.to_string(), cx).flex_shrink())
                .when_some(facts.pr, |d, n| {
                    let mark = facts.look.and_then(checks_mark);
                    d.child(
                        fact(IconName::GitPullRequest, format!("#{n}"), cx).when_some(
                            mark,
                            |d, (icon, word)| {
                                d.child(Icon::new(icon).size(IconSize::Sm).color(theme.text_faint))
                                    .children(word)
                            },
                        ),
                    )
                })
                .children(
                    facts
                        .services
                        .first()
                        .map(|name| fact(IconName::Server, name.to_string(), cx)),
                )
                .into_any_element(),
        )
    }

    /// The pointer came over row `root`, or left it (`over`), or the keyboard's cursor did:
    /// its card shows after a moment, and goes at once.
    pub(super) fn hover_row(&mut self, root: &str, over: bool, cx: &mut Context<Self>) {
        match over {
            true if self.side_card.as_ref().is_some_and(|c| c.root == root) => {}
            true => {
                let wait = cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(CARD_AFTER).await;
                    this.update(cx, |this, cx| {
                        if let Some(card) = this.side_card.as_mut() {
                            card.shown = true;
                            cx.notify();
                        }
                    })
                    .ok();
                });
                self.side_card = Some(SideCard {
                    // Owned: the card outlives the row's borrow.
                    root: root.to_string(),
                    shown: false,
                    keyed: false,
                    at: Rc::default(),
                    _wait: wait,
                });
            }
            false if self.side_card.as_ref().is_some_and(|c| c.root == root) => self.close_card(cx),
            false => {}
        }
    }

    /// Whether the card is drawn now: shown, and asked for by the pointer or by the cursor of a
    /// list that has the focus.
    pub(super) fn card_drawn(&self, window: &gpui::Window) -> bool {
        self.side_card
            .as_ref()
            .is_some_and(|c| c.shown && (!c.keyed || self.side_focused(window)))
    }

    /// The card goes (the pointer left, Escape, a scroll, a menu, the rows moved).
    pub(super) fn close_card(&mut self, cx: &mut Context<Self>) {
        if self.side_card.take().is_some_and(|c| c.shown) {
            cx.notify();
        }
    }

    /// The probe on row `root` while its card is asked for: it notes where the row is drawn.
    pub(super) fn card_probe(&self, root: &str) -> Option<AnyElement> {
        let card = self.side_card.as_ref().filter(|c| c.root == root)?;
        // Shared with the probe, which writes where the row is laid out.
        let at = Rc::clone(&card.at);
        Some(
            canvas(move |bounds, _, _| at.set(Some(bounds)), |_, _, _, _| {})
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .into_any_element(),
        )
    }

    /// The card, where its row was drawn: right of the list, over the thread.
    pub(super) fn render_card(&self, window: &gpui::Window, cx: &App) -> Option<AnyElement> {
        if !self.card_drawn(window) {
            return None;
        }
        let card = self.side_card.as_ref()?;
        let at = card.at.get()?;
        let model = self.model.read(cx);
        // The row's own family, as the list holds it (borrowed, nothing copied).
        let family = self.side_rows.iter().find_map(|r| match r {
            super::sidebar::SideRow::Conversation(f) if f.root == card.root => Some(f.as_ref()),
            _ => None,
        })?;
        let meta = model.family_meta(family);
        let theme = cx.theme();
        let now = chrono::Utc::now().timestamp_millis();
        // Copied: the card's own words, once per frame while it shows (a title).
        let title = match meta.title.is_empty() {
            true => crate::strings::untitled().to_string(),
            false => meta.title.clone(),
        };
        let folder = meta.folders.first();
        let project = folder.map(|f| model.projects.name(model.projects.of(f)));
        let facts = copy_facts(family, model);
        // What else runs for it: its background work, its sub-conversations at work.
        let jobs: usize = family
            .members
            .iter()
            .filter_map(|m| model.threads.get(m))
            // A subagent of the CLI's at work in the background counts too: no track here.
            .map(|t| t.jobs.len())
            .sum();
        let kids = model
            .list
            .iter()
            .filter(|m| {
                m.launched_by
                    .as_ref()
                    .is_some_and(|p| family.members.contains(p))
                    && model.threads.get(&m.id).is_some_and(|t| t.at_work())
            })
            .count();
        // The repository's look, as the git panel last read it: what it changed.
        let changed = folder
            .and_then(|f| model.repos.get(f))
            .and_then(|r| match &r.probe {
                Some(alpaa_engine::git::Probe::Repo(status)) => Some(status),
                _ => None,
            })
            .filter(|s| !s.changes.is_empty())
            .map(|s| {
                let (add, del) = s.changes.iter().fold((0, 0), |(a, d), c| {
                    (a + c.added.unwrap_or(0), d + c.removed.unwrap_or(0))
                });
                (s.changes.len(), add, del)
            });
        let busy = family
            .members
            .iter()
            .any(|m| model.threads.get(m).is_some_and(|t| t.at_work()));
        let pick = meta.pick.as_ref().and_then(|p| {
            let c = model
                .connectors
                .iter()
                .find(|c| c.config.id == p.connector)?;
            Some(alpaa_engine::connect::Offering::of(c).label(&p.model, crate::strings::demo()))
        });
        let line = |text: String| {
            div()
                .text_scale(TextSize::Xs)
                .text_color(theme.text_muted)
                .child(OneLine::new(text))
        };
        // Right of the list, level with its row, kept inside the window (a row low in the list
        // has its card rise above the window's foot).
        // The row is set in from the list's edge by the list's margin.
        let place = gpui::point(at.left() - space::S2 + self.list_width(), at.top());
        let card_box = div()
            .w(size::SIDE_CARD)
            .p(space::S3)
            .flex()
            .flex_col()
            .gap(space::S1)
            .rounded(radius::LG)
            .bg(theme.bg_raised)
            .shadow_lg()
            .child(
                div()
                    .text_scale(TextSize::Md)
                    .text_color(theme.text)
                    .child(OneLine::new(title)),
            )
            .children(project.map(line))
            .children(folder.map(|f| {
                div()
                    .text_scale(TextSize::Xs)
                    .text_color(theme.text_faint)
                    .child(OneLine::new(f.display().to_string()).keep_end())
            }))
            .when_some(facts, |d, facts| {
                d.child(
                    div()
                        .pt(space::S1)
                        .text_scale(TextSize::Xs)
                        .text_color(theme.text_muted)
                        .flex()
                        .flex_col()
                        .gap(space::S1)
                        .child(fact(IconName::GitBranch, facts.branch.to_string(), cx))
                        .children(match (facts.look, facts.pr) {
                            (Some(pr), _) => Some(fact(
                                IconName::GitPullRequest,
                                format!(
                                    "#{}, {}",
                                    pr.number,
                                    alpaa_engine::forge::said::summary(pr)
                                ),
                                cx,
                            )),
                            (None, Some(n)) => {
                                Some(fact(IconName::GitPullRequest, format!("#{n}"), cx))
                            }
                            (None, None) => None,
                        })
                        .children(
                            facts
                                .services
                                .iter()
                                .map(|name| fact(IconName::Server, name.to_string(), cx)),
                        ),
                )
            })
            .children(changed.map(|(n, add, del)| line(words::card_files(n, add, del))))
            // Allocated: each line's words, once per frame while the card shows.
            .children(busy.then(|| line(crate::strings::mark_working().to_string())))
            .children((jobs > 0).then(|| line(words::card_count(words::card_jobs(), jobs))))
            .children((kids > 0).then(|| line(words::card_count(words::card_kids(), kids))))
            .children(pick.map(line))
            .child(
                div()
                    .text_scale(TextSize::Xs)
                    .text_color(theme.text_faint)
                    .child(words::row_time_sentence(meta.updated, now)),
            );
        Some(
            gpui::anchored()
                .position(place)
                .snap_to_window_with_margin(space::S2)
                .child(div().pl(space::S2).child(card_box))
                .into_any_element(),
        )
    }

    /// The rows' times change words at a minute, an hour, a day: the list is drawn again then,
    /// and only then (one timer, to the nearest change of any row shown).
    pub(super) fn follow_row_times(&mut self, cx: &mut Context<Self>) {
        let now = chrono::Utc::now().timestamp_millis();
        let next = {
            let model = self.model.read(cx);
            self.side_rows
                .iter()
                .filter_map(|r| match r {
                    super::sidebar::SideRow::Conversation(f) => {
                        next_change(model.family_meta(f).updated, now)
                    }
                    _ => None,
                })
                .min()
        };
        self._row_times = next.map(|wait| {
            cx.spawn(async move |this, cx| {
                // Just past it, so the words read the new minute.
                cx.background_executor()
                    .timer(Duration::from_millis(wait as u64 + 50))
                    .await;
                let shown = cx.update(crate::screen::any_shown).unwrap_or(false);
                this.update(cx, |this, cx| {
                    // Nobody sees the list (no window shown, the list folded): nothing drawn.
                    if shown && this.list_open() {
                        cx.notify();
                    }
                    this.follow_row_times(cx);
                })
                .ok();
            })
        });
    }
}

/// How long until a time of `updated` reads otherwise at its row's end (ms), none once it is a
/// date, which never changes.
fn next_change(updated: i64, now: i64) -> Option<i64> {
    let age = (now - updated).max(0);
    let step = match age {
        0..3_600_000 => 60_000,
        3_600_000..86_400_000 => 3_600_000,
        86_400_000..604_800_000 => 86_400_000,
        _ => return None,
    };
    Some(step - age % step)
}

#[cfg(test)]
mod tests {
    /// A row's time is drawn again at its next minute, hour or day, never once a date.
    #[test]
    fn a_rows_time_changes_at_its_next_step() {
        let min = 60_000;
        assert_eq!(super::next_change(0, 90_000), Some(30_000));
        assert_eq!(super::next_change(0, 61 * min), Some(59 * min));
        assert_eq!(super::next_change(0, 8 * 86_400_000), None);
    }
}
