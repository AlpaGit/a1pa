//! Where the notice (`notice`) shows, and how it comes and goes.
//!
//! On the conversation it floats at the bottom right of the conversation's area (over the pane at
//! the bottom right, with panes side by side; left of the git panel when that one covers the
//! conversation, in a narrow window), above the composer and all
//! it holds (the queue, the file and folder chips) and above the band where "Jump to bottom"
//! shows. It keeps out of what is measured in its way (`crate::clear`): the thread's cards with
//! actions, the find bar, what floats over the composer (the model's panel and list, the `/`
//! commands, its menus), the side question. Without room above what floats, it stays where it
//! is, drawn under it; without room above a card, it waits unseen, its time paused (its Undo
//! still in Cmd/Ctrl+Z and the palette); in a conversation too short for its place, at its top.
//! It never moves onto the pointer, nor from under it. What it covers is the thread's text.
//!
//! Another page (the settings, the usage, the trash...) has its rows' actions at their right end,
//! where a floating notice would cover them: there it takes a band at the page's foot, which stays
//! until the page is left, so nothing moves when the notice goes.
//!
//! It comes by a fade and a slight slide, and goes the same way: the notice that went is drawn a
//! moment more (`Toast::leaving`), with nothing to click; under "reduce motion", at once.

use alpaa_ui::{ActiveTheme, IconName, Toast, motion, size, space};
use gpui::{
    AnyElement, App, Bounds, Context, IntoElement, ParentElement, Pixels, SharedString, Size,
    Styled, Task, Window, div, prelude::FluentBuilder,
};

use super::notice::Notice;
use super::{Page, Workspace};
use crate::clear::Spot;
use crate::strings as s;

/// What the notice shows: kept, once it went, to draw it leaving.
pub(super) struct Shown {
    /// A line that only tells, over the undos: its close button ends the line, not the notice.
    pub(super) info: bool,
    pub(super) text: SharedString,
    /// "Undo" is offered, with the icon of what it takes back.
    pub(super) undo: Option<IconName>,
    /// "Open" is offered, for the user's keys file.
    pub(super) opens_keys: bool,
}

/// What `notice` shows, kept to draw it leaving; none under "reduce motion", where it goes at
/// once.
pub(super) fn leaving_of(notice: &Notice, cx: &App) -> Option<Shown> {
    (!cx.theme().reduce_motion).then(|| notice.shown())
}

/// Where the notice shows on the pages, and the one that went, drawn leaving.
#[derive(Default)]
pub(super) struct NoticePlace {
    /// The page whose foot keeps the notice's band, from the notice's coming until the page is
    /// left (never the conversation, where it floats).
    foot: Option<Page>,
    /// The notice that went, drawn leaving until its motion ends.
    leaving: Option<(Shown, Task<()>)>,
    /// The notice up has no room to show (`rise`): its time waits.
    unseen: bool,
}

impl NoticePlace {
    /// A notice shows while `page` does: the one leaving gives way to it, and a page other than
    /// the conversation gives it a band at its foot.
    pub(super) fn came(&mut self, page: Page) {
        self.leaving = None;
        self.unseen = false;
        if page != Page::Thread {
            self.foot = Some(page);
        }
    }

    /// `page` shows now, a notice up or not: the band of the page left goes with it, and a page
    /// shown while a notice is up has its band from the start.
    pub(super) fn page_shown(&mut self, page: Page, up: bool) {
        self.leaving = None;
        // A page's band always shows it; the conversation tells again once drawn.
        self.unseen = false;
        self.foot = (up && page != Page::Thread).then_some(page);
    }

    /// Whether `page` has the notice's band at its foot.
    pub(super) fn has_foot(&self, page: Page) -> bool {
        page != Page::Thread && self.foot == Some(page)
    }

    /// Whether the notice up shows: its time runs only then.
    pub(super) fn seen(&self) -> bool {
        !self.unseen
    }
}

impl Workspace {
    /// Whether a notice that went is still drawn, leaving.
    pub(super) fn notice_leaving(&self) -> bool {
        self.notice_place.leaving.is_some()
    }
}

/// Whether the git panel, lying over a page or a conversation `width` wide (a narrow window),
/// leaves the notice room beside it: a line of the narrowest a toast takes and its edges. Else
/// it covers nearly all of it, and the notice lies under it, as the rest does.
pub(super) fn beside_git(width: Pixels) -> bool {
    width - size::SIDE_PANEL - space::S4 * 2. >= size::TOAST_LINE_MIN + space::S16
}

/// The least the notice rises over the conversation: above the band of "Jump to bottom" (the
/// thread draws it `S4` from its bottom, `CONTROL_SM` tall), a step of the grid apart.
fn over_jump() -> Pixels {
    space::S4 + size::CONTROL_SM + space::S2
}

/// Where the notice is drawn over the conversation's `area` (window coordinates), `right` in
/// from its right side, `own` its size, its bottom `rise` above the area's.
pub(super) fn rect(
    area: Bounds<Pixels>,
    right: Pixels,
    own: Size<Pixels>,
    rise: Pixels,
) -> Bounds<Pixels> {
    let x1 = area.right() - right;
    let x0 = (x1 - own.width).max(area.left() + space::S4);
    Bounds {
        origin: gpui::point(x0, area.bottom() - rise - own.height),
        size: Size {
            width: x1 - x0,
            height: own.height,
        },
    }
}

/// How far the notice's bottom rises from the bottom of the conversation's `area` (window
/// coordinates), `right` in from its right side, `own` its size: above the band of "Jump to
/// bottom" (`over_jump`), then above each spot in its way, a step of the grid apart. Spots drawn
/// over it are kept clear only while there is room; without room above a spot it would cover,
/// `None`, it waits unseen. An area too short for the band (a tall draft, a long queue in a low
/// window): at its top, if that is clear.
pub(super) fn rise(
    area: Bounds<Pixels>,
    right: Pixels,
    own: Size<Pixels>,
    spots: &[Spot],
) -> Option<Pixels> {
    let x1 = area.right() - right;
    let x0 = (x1 - own.width).max(area.left() + space::S4);
    let in_way = |b: &Bounds<Pixels>, bottom: Pixels| {
        b.left() < x1
            && b.right() > x0
            && b.top() < bottom + space::S2
            && b.bottom() > bottom - own.height - space::S2
    };
    let lift = |under_only: bool| {
        let mut bottom = area.bottom() - over_jump();
        loop {
            let top = bottom - own.height;
            if top < area.top() {
                return None;
            }
            // The highest spot in the way: the notice goes above it, and looks again.
            let hit = spots
                .iter()
                .filter(|s| !(under_only && s.over))
                .map(|s| s.bounds)
                .filter(|b| in_way(b, bottom))
                .map(|b| b.top())
                .fold(None, |high: Option<Pixels>, t| match high {
                    Some(h) if h <= t => Some(h),
                    _ => Some(t),
                });
            match hit {
                None => return Some(area.bottom() - bottom),
                Some(t) => bottom = t - space::S2,
            }
        }
    };
    lift(false).or_else(|| lift(true)).or_else(|| {
        // The top of the conversation, clear of what it would cover.
        let bottom = area.top() + own.height;
        let clear = !spots.iter().any(|s| !s.over && in_way(&s.bounds, bottom));
        (bottom <= area.bottom() && clear).then(|| area.bottom() - bottom)
    })
}

impl Workspace {
    /// The notice went (its time is up, it was closed, its last group taken back): drawn leaving
    /// a moment (`shown`, none under "reduce motion").
    pub(super) fn notice_went(&mut self, shown: Option<Shown>, cx: &mut Context<Self>) {
        let Some(shown) = shown else {
            return;
        };
        // Its end, once its motion is over; dropped with it when a new notice or page comes.
        let end = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(motion::FAST).await;
            this.update(cx, |this, cx| {
                this.notice_place.leaving = None;
                cx.notify();
            })
            .ok();
        });
        self.notice_place.leaving = Some((shown, end));
    }

    /// The notice over the conversation, at its bottom right, out of what is measured in its way
    /// (`rise`); `git_over`: the git panel covers the conversation's right side (a narrow window),
    /// the notice stays left of it while there is room there (`beside_git`). It never moves onto
    /// the pointer, nor from under it: where it was drawn holds while either has the pointer.
    pub(super) fn render_notice_over(
        &self,
        git_over: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if self.notice.is_none()
            && self.notice_place.leaving.is_none()
            && self.update_toast_hidden()
        {
            return None;
        }
        let pointer = window.mouse_position();
        let placed = match crate::clear::measured(cx).and_then(|m| m.area.map(|a| (m, a))) {
            // Not measured yet (the first frame): its place before anything is in its way.
            None => Some((over_jump(), space::S4)),
            Some((m, area)) => {
                let right = if git_over && beside_git(area.size.width) {
                    space::S4 + size::SIDE_PANEL
                } else {
                    space::S4
                };
                let own = m.notice.map(|b| b.size).unwrap_or(Size {
                    width: size::TOAST_WIDTH,
                    height: size::TOAST_HEIGHT,
                });
                let rise = rise(area, right, own, &m.spots);
                // Drawn in the last frame: it holds its place while the pointer is on it, or
                // would be on where it goes.
                let was = m.notice.map(|b| area.bottom() - b.bottom());
                let moves = was.is_some() && was != rise;
                let onto = rise.is_some_and(|r| rect(area, right, own, r).contains(&pointer));
                let from = m.notice.is_some_and(|b| b.contains(&pointer));
                match (moves && (onto || from), was) {
                    (true, Some(was)) => Some((was, right)),
                    _ => rise.map(|rise| (rise, right)),
                }
            }
        };
        // Its time runs only while it shows; told once the frame is drawn (`render` changes
        // nothing), and only when that changes.
        let unseen = self.notice.is_some() && placed.is_none();
        if unseen != self.notice_place.unseen {
            // A handle to this view, for the moment after the frame.
            let this = cx.entity().downgrade();
            window.on_next_frame(move |_, cx| {
                this.update(cx, |this, cx| this.notice_unseen(unseen, cx))
                    .ok();
            });
        }
        let (rise, right) = placed?;
        let toast = self.notice_toast(false, cx)?;
        Some(
            div()
                .absolute()
                .left(space::S4)
                .right(right)
                .bottom(rise)
                .flex()
                .justify_end()
                .child(toast)
                .into_any_element(),
        )
    }

    /// The notice up shows, or has no room to (`unseen`): its time runs only while it shows.
    fn notice_unseen(&mut self, unseen: bool, cx: &mut Context<Self>) {
        if self.notice_place.unseen == unseen {
            return;
        }
        self.notice_place.unseen = unseen;
        self.notice_seen(self.window_active, cx);
        cx.notify();
    }

    /// The band at the foot of a page that keeps one, and the notice in it, at its right (left of
    /// the git panel when that one covers the page, `git_over`, while there is room there:
    /// `beside_git`). It is as tall as a notice of one line and its margins, whether one shows or
    /// went; a longer notice makes it taller.
    pub(super) fn render_notice_foot(
        &self,
        git_over: bool,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.notice_place.has_foot(self.page) {
            return None;
        }
        Some(
            div()
                .flex_none()
                .min_h(size::TOAST_HEIGHT + space::S4 * 2.)
                .py(space::S4)
                .pl(space::S4)
                .pr(if git_over {
                    size::SIDE_PANEL + space::S4
                } else {
                    space::S4
                })
                .flex()
                .items_center()
                .justify_end()
                .children(self.notice_toast(true, cx))
                .into_any_element(),
        )
    }

    /// The notice's surface, or the one leaving, at most as wide as a toast goes; `docked`: in a
    /// page's band, else floating (its size measured for `rise`).
    fn notice_toast(&self, docked: bool, cx: &mut Context<Self>) -> Option<AnyElement> {
        let toast = match self.notice.as_ref() {
            Some(notice) => {
                let shown = notice.shown();
                if shown.info {
                    Toast::new("notice-info", shown.text)
                        .on_dismiss(cx.listener(|this, _, _, cx| this.end_info(cx)))
                } else {
                    let toast = Toast::new("notice", shown.text)
                        .on_dismiss(cx.listener(|this, _, _, cx| this.drop_notice(cx)));
                    match shown.undo {
                        Some(icon) => toast.icon(icon).action(
                            s::undo(),
                            cx.listener(|this, _, window, cx| this.undo(window, cx)),
                        ),
                        None if shown.opens_keys => toast.action(
                            s::keys_open(),
                            cx.listener(|this, _, _, cx| this.open_keys(cx)),
                        ),
                        None => toast,
                    }
                }
            }
            // No notice up, none leaving: the one that a newer version is in place, if any.
            None if self.notice_place.leaving.is_none() => self.update_toast(cx)?,
            None => {
                let (shown, _) = self.notice_place.leaving.as_ref()?;
                // Its words, a share of the ones it showed, and its Undo's label, as they were.
                let label = match (shown.undo, shown.opens_keys) {
                    (Some(_), _) => Some(s::undo().into()),
                    (None, true) => Some(s::keys_open().into()),
                    (None, false) => None,
                };
                let toast = Toast::new("notice-leaving", shown.text.clone()).leaving(label);
                match shown.undo {
                    Some(icon) => toast.icon(icon),
                    None => toast,
                }
            }
        };
        let toast = if docked { toast.docked() } else { toast };
        Some(
            div()
                .relative()
                .flex_shrink()
                .min_w_0()
                .max_w(size::TOAST_WIDTH)
                .child(toast)
                .when(!docked, |d| d.child(crate::clear::measure_notice()))
                .into_any_element(),
        )
    }
}
