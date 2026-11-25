//! Find in the conversation (Cmd/Ctrl+F): a small bar floating over the thread's top, so nothing
//! in the thread moves when it opens; once it shows a message found, the list keeps room under
//! it, so a message brought to the top is never beneath the bar. It looks in the whole
//! conversation, loaded or not (the engine's index, `Engine::search_in`), and goes from message
//! to message: Enter, Up or F3 to the one before (older), Shift+Enter, Down or Shift+F3 to the
//! next; F3 from anywhere while the bar is open. The message reached comes into view, the words
//! marked on it while the bar is open. Escape closes it and gives the focus back.
//!
//! Folded tool steps are not looked in (their calls are not indexed: they are the model's, not
//! the conversation's words).

use std::time::Duration;

use alpaa_ui::{
    ActiveTheme, IconButton, IconName, StyledExt, TextArea, TextAreaEvent, TextSize, radius, size,
    space,
};
use gpui::{
    AnyElement, AppContext, Context, FocusHandle, InteractiveElement, IntoElement, ParentElement,
    Styled, Subscription, Task, Window, div,
};

use super::ThreadView;
use crate::actions::{FindNewer, FindOlder};
use crate::strings as s;

/// Typing pauses this long before the conversation is searched.
const PAUSE: Duration = Duration::from_millis(150);
/// While the index catches up, the conversation is searched again this often.
const AGAIN: Duration = Duration::from_secs(1);

pub(super) struct Find {
    field: gpui::Entity<TextArea>,
    /// The messages found, by first page, in the conversation's order, and the one shown.
    found: Vec<u64>,
    at: Option<usize>,
    /// An answer came for the text as it is.
    answered: bool,
    /// A message found was shown: the list keeps room under the bar for the messages it brings
    /// to the top, until the bar closes.
    roomy: bool,
    /// The focus before the bar opened: Escape gives it back.
    back: Option<FocusHandle>,
    _search: Option<Task<()>>,
    _sub: Subscription,
}

/// The message reached from `at` one step older (or newer), among `n`, wrapping around.
fn step(at: Option<usize>, n: usize, older: bool) -> Option<usize> {
    if n == 0 {
        return None;
    }
    Some(match (at, older) {
        (None, _) => n - 1,
        (Some(0), true) => n - 1,
        (Some(k), true) => k - 1,
        (Some(k), false) => (k + 1) % n,
    })
}

impl ThreadView {
    /// Opens the bar (or brings the focus back to it), its text selected. `back`: where the
    /// focus goes when it closes.
    pub fn open_find(
        &mut self,
        back: Option<FocusHandle>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Nothing shown yet (an empty conversation, one loading): no bar to type into, the focus
        // stays where it is.
        if self.rows.is_empty() {
            return;
        }
        if self.find.is_none() {
            let field = cx.new(|cx| {
                TextArea::new(window, cx)
                    .placeholder_fn(s::find_placeholder)
                    .max_lines(1)
                    .submit_on_enter(true)
            });
            let sub =
                cx.subscribe_in(
                    &field,
                    window,
                    |this, _, ev: &TextAreaEvent, window, cx| match ev {
                        TextAreaEvent::Changed => this.find_typed(cx),
                        TextAreaEvent::Submit => this.find_step(true, cx),
                        TextAreaEvent::Cancel => this.close_find(window, cx),
                        _ => {}
                    },
                );
            self.find = Some(Find {
                field,
                found: Vec::new(),
                at: None,
                answered: false,
                roomy: false,
                back,
                _search: None,
                _sub: sub,
            });
        }
        if let Some(f) = &self.find {
            f.field.update(cx, |t, cx| t.select_text(cx));
            f.field.read(cx).focus(window);
        }
        cx.notify();
    }

    /// Closes the bar: the words are unmarked, the focus goes back where it was.
    pub fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(f) = self.find.take() else {
            return;
        };
        self.end_flash(cx);
        // The room under the bar goes: what is read stays where it is.
        if f.roomy && !self.following {
            self.list.scroll_by(-(space::S16 - space::S6));
        }
        if let Some(back) = f.back {
            window.focus(&back);
        }
        cx.notify();
    }

    /// The room above the list's first row: the usual margin, or room under the bar for the
    /// message found brought to the top (`Find::roomy`).
    pub(super) fn list_top(&self) -> gpui::Pixels {
        if self.find.as_ref().is_some_and(|f| f.roomy) {
            space::S16
        } else {
            space::S6
        }
    }

    pub fn finding(&self) -> bool {
        self.find.is_some()
    }

    /// F3 (older, as Enter) or Shift+F3 where the bar's field has no focus: the next message
    /// found, the focus left where it is. Whether the bar was open to step.
    pub fn find_again(&mut self, older: bool, cx: &mut Context<Self>) -> bool {
        if self.find.is_none() {
            return false;
        }
        self.find_step(older, cx);
        true
    }

    /// Another conversation shows: the bar stays, and looks in it.
    pub(super) fn find_elsewhere(&mut self, cx: &mut Context<Self>) {
        if let Some(f) = self.find.as_mut() {
            f.found.clear();
            f.at = None;
            self.find_typed(cx);
        }
    }

    /// The text changed: searched once the user pauses, the answer shown until the next one.
    fn find_typed(&mut self, cx: &mut Context<Self>) {
        let (Some(f), Some(id)) = (self.find.as_mut(), self.id.clone()) else {
            return;
        };
        let text = f.field.read(cx).text().trim().to_string();
        f.answered = false;
        let engine = self.model.read(cx).engine.clone();
        f._search = Some(cx.spawn(async move |this, cx| {
            let mut wait = PAUSE;
            loop {
                cx.background_executor().timer(wait).await;
                let within = engine.search_in(&id, &text).await;
                let partial = within.partial;
                let shown = this.update(cx, |this, cx| this.find_answered(within.messages, cx));
                if shown.is_err() || !partial || text.is_empty() {
                    return;
                }
                wait = AGAIN;
            }
        }));
        cx.notify();
    }

    /// An answer: the message shown stays if it is still found, else the newest is shown.
    fn find_answered(&mut self, found: Vec<u64>, cx: &mut Context<Self>) {
        let Some(f) = self.find.as_mut() else {
            return;
        };
        let shown = f.at.and_then(|k| f.found.get(k).copied());
        f.found = found;
        f.answered = true;
        let keep = shown.and_then(|i| f.found.iter().position(|&m| m == i));
        let newest = step(None, f.found.len(), true);
        f.at = keep;
        match (keep, newest) {
            // Still found: it stays, its words marked as they are typed now.
            (Some(k), _) => self.find_mark(k, cx),
            (None, Some(k)) => self.find_go(k, cx),
            (None, None) => self.end_flash(cx),
        }
        cx.notify();
    }

    /// One message older (Enter, Up) or newer (Shift+Enter, Down).
    fn find_step(&mut self, older: bool, cx: &mut Context<Self>) {
        let Some(f) = &self.find else {
            return;
        };
        if let Some(k) = step(f.at, f.found.len(), older) {
            self.find_go(k, cx);
        }
    }

    /// Marks the words typed on the `k`-th message found, where it is.
    fn find_mark(&mut self, k: usize, cx: &mut Context<Self>) {
        let (Some(f), Some(id)) = (self.find.as_ref(), self.id.clone()) else {
            return;
        };
        let (index, words) = (f.found[k], f.field.read(cx).text().to_string());
        self.end_flash(cx);
        self.hold_flash(id, index, words, cx);
    }

    /// Shows the `k`-th message found, its words marked while the bar is open.
    fn find_go(&mut self, k: usize, cx: &mut Context<Self>) {
        let (Some(f), Some(id)) = (self.find.as_mut(), self.id.clone()) else {
            return;
        };
        f.at = Some(k);
        f.roomy = true;
        let index = f.found[k];
        let words = f.field.read(cx).text().to_string();
        self.end_flash(cx);
        self.hold_flash(id.clone(), index, words, cx);
        self.model.update(cx, |m, cx| m.reveal(&id, index, cx));
        cx.notify();
    }

    /// The bar, over the thread's top right corner.
    pub(super) fn render_find(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let f = self.find.as_ref()?;
        let theme = cx.theme().clone();
        let count = match (f.at, f.found.len()) {
            (Some(k), n) => s::find_count()
                .replace("{k}", &(k + 1).to_string())
                .replace("{n}", &n.to_string()),
            (None, _) if searchable(f.field.read(cx).text()) && f.answered => {
                s::find_none().to_string()
            }
            _ => String::new(),
        };
        let none = f.found.is_empty();
        Some(
            div()
                .absolute()
                .top(space::S2)
                .right(space::S4)
                .w(size::PICKER_WIDTH)
                .max_w(gpui::relative(1.))
                // Kept clear of the notice, which can rise this high (`crate::clear`).
                .child(crate::clear::keep_clear(false))
                .key_context("ThreadFind")
                .on_action(cx.listener(|this, _: &FindOlder, _, cx| this.find_step(true, cx)))
                .on_action(cx.listener(|this, _: &FindNewer, _, cx| this.find_step(false, cx)))
                .flex()
                .items_center()
                .gap(space::S1)
                .pl(space::S3)
                .pr(space::S1)
                .py(space::S1)
                .h(size::CONTROL_MD + space::S2)
                .rounded(radius::MD)
                .bg(theme.bg_raised)
                .shadow(theme.floating_shadow())
                .child(div().flex_1().min_w_0().child(f.field.clone()))
                .child(
                    div()
                        .flex_none()
                        .text_scale(TextSize::Xs)
                        .text_color(theme.text_faint)
                        .child(count),
                )
                .child(
                    IconButton::new("find-older", IconName::ChevronUp, s::find_older())
                        .shortcut("enter")
                        .disabled(none)
                        .on_click(cx.listener(|this, _, _, cx| this.find_step(true, cx))),
                )
                .child(
                    IconButton::new("find-newer", IconName::ChevronDown, s::find_newer())
                        .shortcut("shift-enter")
                        .disabled(none)
                        .on_click(cx.listener(|this, _, _, cx| this.find_step(false, cx))),
                )
                .child(
                    IconButton::new("find-close", IconName::X, s::find_close())
                        .shortcut("escape")
                        .on_click(cx.listener(|this, _, window, cx| this.close_find(window, cx))),
                )
                .into_any_element(),
        )
    }
}

/// Whether there is enough to look for (two letters or digits, as the index needs).
fn searchable(text: &str) -> bool {
    text.chars().filter(|c| c.is_alphanumeric()).count() >= 2
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The newest first; older goes up and wraps to the newest, newer goes down and wraps to the
    /// oldest; nothing found, nowhere to go.
    #[test]
    fn steps_go_round_the_messages_found() {
        assert_eq!(step(None, 3, true), Some(2));
        assert_eq!(step(Some(2), 3, true), Some(1));
        assert_eq!(step(Some(0), 3, true), Some(2));
        assert_eq!(step(Some(2), 3, false), Some(0));
        assert_eq!(step(Some(0), 3, false), Some(1));
        assert_eq!(step(None, 0, true), None);
    }
}
