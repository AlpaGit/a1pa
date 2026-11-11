//! A turn's tool calls, folded into one calm line that says what they did ("4 files read,
//! 2 files changed, 1 command"), unfolded by a click, or Enter on the keyboard's cursor: one
//! line per call, what it did and on what.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use alpaa_engine::activity::Activity;
use alpaa_engine::lang::{self, Lang};
use alpaa_ui::focus::focus_ring;
use alpaa_ui::{ActiveTheme, Icon, IconName, IconSize, StyledExt, TextSize, radius, size, space};
use gpui::{
    AnyElement, Context, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder,
};

use super::ThreadView;
use crate::model::Item;
use crate::strings as s;

/// The lines of the steps unfolded, by their first message, with the last message, the turn's
/// state and the language they were read in; inside the view (drawn from `&self`), on its thread
/// alone.
pub(super) type Lines = RefCell<HashMap<u64, (u64, bool, Lang, Rc<[SharedString]>)>>;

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
        let open = self.open_steps.contains(&first);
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
        if !open {
            return div().flex().w_full().child(line).into_any_element();
        }
        div()
            .flex()
            .flex_col()
            .gap(space::S1)
            .child(div().flex().w_full().child(line))
            .children(self.step_lines(first, last, live, cx).iter().map(|text| {
                div()
                    .pl(space::S6)
                    .text_scale(TextSize::Sm)
                    .text_color(theme.text_faint)
                    // A share of the line read once.
                    .child(text.clone())
            }))
            .children(self.render_changes(first, last, cx))
            .into_any_element()
    }

    /// One line per call of the steps, from their messages (loaded with them): read only while
    /// they are unfolded, again only when a message came or the turn ended (a frame of a reply
    /// being written reads nothing). A call whose result has not come says so.
    fn step_lines(
        &self,
        first: u64,
        last: u64,
        live: bool,
        cx: &Context<Self>,
    ) -> Rc<[SharedString]> {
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
        let lines: Rc<[SharedString]> = alpaa_engine::activity::unfold::lines(
            thread.roots.range(first..=last).map(|(_, r)| r),
            live,
        )
        .into_iter()
        // Each line moves in, read once for every frame that draws it.
        .map(SharedString::from)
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
        if !self.open_steps.remove(&first) {
            self.open_steps.insert(first);
        }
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
