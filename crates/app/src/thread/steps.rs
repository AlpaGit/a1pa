//! A turn's calls, open by default except memory lookups, with details folded until requested.
//! The summary line folds the group; each call can open its own details.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use alpaa_engine::activity::Activity;
use alpaa_engine::activity::unfold::SOURCES_MOST;
use alpaa_engine::lang::{self, Lang};
use alpaa_ui::focus::focus_ring;
use alpaa_ui::{
    ActiveTheme, Icon, IconName, IconSize, OneLine, StyledExt, TextSize, Theme, radius, size, space,
};
use gpui::{
    AnyElement, Context, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, StyledImage, div, prelude::FluentBuilder,
};

use super::ThreadView;
use crate::model::Item;
use crate::strings as s;

/// The lines of the steps unfolded, by their first message, with the last message, the turn's
/// state and the language they were read in; inside the view (drawn from `&self`), on its thread
/// alone.
pub(super) type Lines = RefCell<HashMap<u64, (u64, bool, Lang, Rc<[Shown]>)>>;

/// One call unfolded, its texts made once for every frame that draws it: its line, the pages a
/// web search read (title, host, address) and the count of the others.
pub(super) struct Shown {
    line: SharedString,
    sources: Vec<(SharedString, SharedString, SharedString)>,
    /// The count of the pages past the first few (`SOURCES_MOST`).
    more: Option<SharedString>,
    pub(super) input: (u64, u64),
    pub(super) output: Option<(u64, u64)>,
}

impl ThreadView {
    /// The folded line of the steps `first..=last`, and their calls when unfolded.
    pub(super) fn render_steps(
        &self,
        first: u64,
        last: u64,
        activity: &Activity,
        ring: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // The theme's colors outlive the borrow of `cx` the listener takes.
        let theme = cx.theme().clone();
        // An explicit choice stays put when a memory-only group gains an ordinary tool.
        let open = self
            .step_open
            .get(&first)
            .copied()
            .unwrap_or(!activity.memory_calls_only());
        // Calls without their result run only in the turn at work, and only at its end; any
        // other was cut short (a stop, a failure, a crash).
        let live = self.steps_live(last, cx);
        // As wide as its words, in a row of its own: the keyboard's ring hugs them, not the
        // whole column.
        let line = div()
            .id(("steps", first))
            .relative()
            .min_w_0()
            .min_h(size::HIT_MIN)
            // Air between the words and the ring's right edge, as the chevron leaves on its left.
            .pr(space::S1)
            .flex()
            .items_center()
            .gap(space::S2)
            .cursor_pointer()
            .text_scale(TextSize::Sm)
            .text_color(theme.text_faint)
            .hover(|d| d.text_color(theme.text_muted))
            .child(
                Icon::new(if open {
                    IconName::ChevronDown
                } else {
                    IconName::ChevronRight
                })
                .size(IconSize::Sm)
                .color(theme.text_faint),
            )
            // It wraps in a narrow window rather than leaving its row.
            .child(div().min_w_0().child(s::activity_line(activity, live)))
            .when(ring, |d| d.child(focus_ring(radius::SM, cx)))
            .on_click(cx.listener(move |this, _, _, cx| this.toggle_steps(first, cx)));
        // The images its calls made or showed show whether the steps are folded or not, as the
        // agent's own.
        let made = self.render_made(first, &activity.made, cx);
        let shown = self.render_shown(first, &activity.shown, cx);
        if !open {
            return div()
                .flex()
                .flex_col()
                .gap(space::S2)
                .child(div().flex().w_full().child(line))
                .children(made)
                .children(shown)
                .into_any_element();
        }
        div()
            .flex()
            .flex_col()
            .gap(space::S1)
            .child(div().flex().w_full().child(line))
            .children(made)
            .children(shown)
            .child({
                let steps = self.step_lines(first, last, live, cx);
                // Each change under the call that made it, in the order they were made: a
                // command still at work stays below the changes made before it.
                let changes = self.shown_changes(first, last, cx);
                div()
                    .id(("steps-open", first))
                    .flex()
                    .flex_col()
                    .gap(space::S1)
                    .children(steps.iter().enumerate().map(|(n, step)| {
                        let changed = self.call_changes(&changes, n, cx);
                        self.render_step(first, n, step, changed, &theme, cx)
                    }))
            })
            .into_any_element()
    }

    /// One line per call of the steps, from their messages (loaded with them): read only while
    /// they are unfolded, again only when a message came or the turn ended (a frame of a reply
    /// being written reads nothing). A call whose result has not come says so.
    fn step_lines(&self, first: u64, last: u64, live: bool, cx: &Context<Self>) -> Rc<[Shown]> {
        let now = lang::current();
        if let Some((end, was, read_in, lines)) = self.step_lines.borrow().get(&first)
            && (*end, *was, *read_in) == (last, live, now)
        {
            // A share of what was read, not a copy.
            return Rc::clone(lines);
        }
        let Some(thread) = self.model.read(cx).thread_of(self.id.as_deref()) else {
            return Rc::new([]);
        };
        let lines: Rc<[Shown]> = alpaa_engine::activity::unfold::lines(
            thread.roots.range(first..=last).map(|(_, r)| r),
            live,
        )
        .into_iter()
        // Each text moves in, or is made once, for every frame that draws it.
        .map(|step| Shown {
            more: step.pages(false).1.map(SharedString::from),
            sources: step
                .sources
                .into_iter()
                .map(|s| {
                    let host = SharedString::from(s.host().to_string());
                    let title = s.title.map_or_else(|| host.clone(), SharedString::from);
                    (title, host, SharedString::from(s.url))
                })
                .collect(),
            line: SharedString::from(step.line),
            input: step.input,
            output: step.output,
        })
        .collect();
        self.step_lines
            .borrow_mut()
            .insert(first, (last, live, now, Rc::clone(&lines)));
        lines
    }

    /// Whether the steps ending at `last` are the turn at work: the conversation's last item,
    /// while its turn runs.
    fn steps_live(&self, last: u64, cx: &Context<Self>) -> bool {
        self.model
            .read(cx)
            .thread_of(self.id.as_deref())
            .is_some_and(|t| {
                alpaa_engine::activity::live(t.turn.as_ref())
                    && t.items.last().is_some_and(|i| match i {
                        Item::Steps { last: end, .. } => *end == last,
                        _ => false,
                    })
            })
    }

    /// Folds or unfolds the steps starting at `first`.
    pub(super) fn toggle_steps(&mut self, first: u64, cx: &mut Context<Self>) {
        // A selection hidden by folding its whole group (a call's details, a file's changed
        // lines) cannot remain Copy's target.
        let group = self
            .model
            .read(cx)
            .thread_of(self.id.as_deref())
            .and_then(|t| {
                let index = t.item_index(first)?;
                match t.items.get(index)? {
                    Item::Steps { last, activity, .. } => {
                        Some((*last, !activity.memory_calls_only()))
                    }
                    _ => None,
                }
            });
        if let Some((last, _)) = group
            && let Some(selected) = alpaa_ui::markdown::select::held(cx)
            && (self
                .tool_details
                .borrow()
                .iter()
                .any(|(id, (_, md))| (first..=last).contains(id) && *md == selected)
                || self.step_changes_hold(first, &selected))
        {
            alpaa_ui::markdown::clear_selection(cx);
        }
        if let Some((_, default_open)) = group {
            let open = self.step_open.get(&first).copied().unwrap_or(default_open);
            self.step_open.insert(first, !open);
        } else if !self.open_steps.remove(&first) {
            self.open_steps.insert(first);
        }
        self.steps_changed(cx);
    }

    /// A fold changed by the reader keeps the line they acted on in place.
    pub(super) fn steps_changed(&mut self, cx: &mut Context<Self>) {
        // What unfolds grows downward from where it is, and nothing moves under the pointer
        // (AGENTS.md §3.5): a list that held its end, which would push the rows above it up and
        // the line clicked off the top, holds its place from the top instead.
        // While a reply is being written the list keeps following its end: only the user's
        // gesture upward lets it go (AGENTS.md §3, "Streaming").
        if self
            .model
            .read(cx)
            .thread_of(self.id.as_deref())
            .is_some_and(|t| t.running())
        {
            cx.notify();
            return;
        }
        if self.following_end() {
            self.pin_top();
        }
        self.set_following(false, cx);
        cx.notify();
    }
}

impl ThreadView {
    /// One call unfolded: its quiet line, its details, what it changed (`changed`), then the
    /// pages its web search read, each a link (its title, then its host; a click opens it in the
    /// browser, its address in the tooltip), the first few, then the count of the others, which
    /// a click shows. `first` and `n` (the steps' first message and the call's place) name it.
    fn render_step(
        &self,
        first: u64,
        n: usize,
        step: &Shown,
        changed: Option<AnyElement>,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let quiet = |d: gpui::Stateful<gpui::Div>| {
            d.text_scale(TextSize::Sm)
                .text_color(theme.text_faint)
                .min_w_0()
        };
        let all = self.all_pages.contains(&(first, n));
        let shown = match all {
            true => step.sources.len(),
            false => step.sources.len().min(SOURCES_MOST),
        };
        let pages = step.sources[..shown]
            .iter()
            .enumerate()
            .map(|(k, (title, host, url))| {
                // Shared: the click opens the address after this frame.
                let open = url.clone();
                quiet(div().id(("source", k)))
                    .pl(space::S8)
                    .min_h(size::HIT_MIN)
                    .flex()
                    .items_center()
                    .gap(space::S2)
                    .cursor_pointer()
                    .hover(|d| d.text_color(theme.text_muted))
                    // Shared: the tooltip's text, the address once more.
                    .tooltip(alpaa_ui::Tooltip::text(url.clone()))
                    // Straight in the row: a line in a block of a row is measured at no width.
                    // Shared: a share of the title read once.
                    .child(OneLine::new(title.clone()))
                    // A title of its own says it, its host smaller beside it; else the host is the
                    // title. Shared: a share of the host read once.
                    .when(title != host, |d| {
                        d.child(
                            div()
                                .flex_none()
                                .text_scale(TextSize::Xs)
                                .child(host.clone()),
                        )
                    })
                    .on_click(move |_, _, cx| cx.open_url(&open))
            });
        // The others counted, until a click shows them all. Shared: a share of the count read once.
        let more = step.more.clone().filter(|_| !all).map(|more| {
            quiet(div().id("more-pages"))
                .pl(space::S8)
                .min_h(size::HIT_MIN)
                .flex()
                .items_center()
                .cursor_pointer()
                .hover(|d| d.text_color(theme.text_muted))
                .child(more)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.all_pages.insert((first, n));
                    cx.notify();
                }))
        });
        div()
            .id(("step", n))
            .flex()
            .flex_col()
            // A share of the line read once.
            .child(quiet(div().id("line").pl(space::S6)).child(step.line.clone()))
            .child(self.render_tool_details(step, cx))
            .children(changed)
            .children(pages)
            .children(more)
            .into_any_element()
    }
}

impl ThreadView {
    /// The images the steps starting at `first` made (`image_gen`), by their ids in the files'
    /// store: a square each, the same size whether decoded yet or not, opened whole on a click;
    /// None when they made none.
    fn render_made(
        &self,
        first: u64,
        made: &[alpaa_engine::image_gen::Image],
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if made.is_empty() {
            return None;
        }
        let theme = cx.theme().clone();
        let previewing = self.model.read(cx).previewing();
        // Shared: each click hands the preview the steps' images to go through.
        let ids: std::sync::Arc<[String]> = made.iter().map(|m| m.id.clone()).collect();
        let squares = made.iter().enumerate().map(|(k, image)| {
            let pic = self.model.update(cx, |m, cx| m.pic(&image.id, cx));
            // Shared: the click's handler reaches the model and the images.
            let (model, ids) = (self.model.clone(), std::sync::Arc::clone(&ids));
            let square = div()
                // Its step's first message in the high bits, its place in the low 16: never the id
                // of another step's image, however many a turn makes.
                .id(("made", (first as usize) << 16 | k))
                .size(size::PICTURE)
                .rounded(radius::MD)
                .overflow_hidden()
                .bg(theme.bg_surface)
                .cursor_pointer()
                .when(!previewing && !alpaa_ui::context_menu_open(), |d| {
                    d.tooltip(alpaa_ui::Tooltip::text(s::image_open()))
                })
                .on_click(move |_, _, cx| {
                    // Allocated: the preview owns the ids it goes through.
                    let ids = ids.to_vec();
                    model.update(cx, |m, cx| m.preview_among(ids, k, cx));
                });
            match pic {
                crate::model::Pic::Ready(pic) => square.child(
                    gpui::img(std::sync::Arc::clone(&pic))
                        .size(size::PICTURE)
                        .rounded(radius::MD)
                        .object_fit(gpui::ObjectFit::Cover),
                ),
                _ => square,
            }
        });
        Some(
            div()
                .flex()
                .flex_wrap()
                .gap(space::S2)
                .children(squares)
                .into_any_element(),
        )
    }
}
