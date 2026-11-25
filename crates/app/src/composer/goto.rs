//! Going to a message (Cmd/Ctrl+G, the palette): the messages the user sent in the conversation
//! shown (`alpaa_engine::goto`), found by the words typed in the list's own filter. The filter
//! sits at the list's foot, against the composer, the newest message just above it and the older
//! ones up, as the thread has them: the field being typed in never moves as the list grows or
//! shrinks. Enter or a click opens the thread on the one highlighted (a window around a message
//! far up, the words found marked a moment); Cmd/Ctrl+C copies it as it was logged, Cmd/Ctrl+E
//! edits it in the field (a branch once sent; not in a room, which never branches). Escape closes
//! the list, and so does the focus leaving its filter or the pane showing another conversation.

use alpaa_ui::Autoscroll;
use std::time::Duration;

use alpaa_engine::goto::{LIMIT, Sents, looks_for, said};
use alpaa_ui::{
    ActiveTheme, IconButton, IconName, OneLine, Popover, StyledExt, TextArea, TextAreaEvent,
    TextSize, radius, size, space,
};
use gpui::{
    AnyElement, App, AppContext, ClipboardItem, Context, Entity, Focusable, FontWeight,
    HighlightStyle, InteractiveElement, IntoElement, MouseButton, ParentElement, ScrollHandle,
    SharedString, StatefulInteractiveElement, Styled, Subscription, Task, Window, div,
    prelude::FluentBuilder,
};

use super::Composer;
use crate::actions::{ConfirmItem, CopyItem, EditItem, SelectNextItem, SelectPreviousItem};
use crate::strings as s;

/// How long typing in the filter pauses before the messages are read again: a word typed reads
/// them once, not at each letter.
const PAUSE: Duration = Duration::from_millis(120);
/// While the index catches up, the messages are read again this often.
const AGAIN: Duration = Duration::from_secs(1);

/// The keys that copy and edit the message highlighted, as their buttons show them.
pub const GOTO_COPY_KEYS: &str = "secondary-c";
pub const GOTO_EDIT_KEYS: &str = "secondary-e";

/// Tells the window a message was gone to (its conversation, its first id, the words typed), so
/// the pane's thread marks them there.
pub type GotoHook = Option<Box<dyn Fn(String, u64, String, &mut App)>>;

/// The list, while it is open.
pub(super) struct GotoMenu {
    /// The conversation it lists: the one shown when it opened.
    conversation: String,
    filter: Entity<TextArea>,
    /// The latest look's answer, and the words it was for; None until the first comes.
    found: Option<(Sents, String)>,
    /// The message highlighted, by its place in the answer (0: the newest, at the foot).
    sel: usize,
    scroll: ScrollHandle,
    /// A look waits for its pause or its answer: what is shown is for older words.
    due: bool,
    /// Enter came while a look was due: its first message is gone to once it comes.
    take_first: bool,
    /// The message just copied (its first id): its button says so a moment.
    copied: Option<u64>,
    _copied_reset: Option<Task<()>>,
    /// The text of a message read to copy or edit it.
    _text: Option<Task<()>>,
    _look: Option<Task<()>>,
    _subs: [Subscription; 2],
}

/// What is done with a message's text once it is read.
#[derive(Clone, Copy)]
enum WithText {
    Copy,
    Edit,
}

impl Composer {
    /// Opens the list over the field, its filter taking the keys; open, it closes. Nothing to go
    /// to without a conversation.
    pub fn open_goto(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.goto.is_some() {
            self.close_goto(window, cx);
            return;
        }
        // Copied: the list names the conversation it reads.
        let Some(conversation) = self.draft_of.clone() else {
            return;
        };
        // One menu at a time above the field.
        self.close_other_menus(window, cx);
        let filter = cx.new(|cx| {
            TextArea::new(window, cx)
                .placeholder_fn(said::goto_filter)
                .max_lines(1)
                .submit_on_enter(true)
                .text_size(TextSize::Sm)
        });
        let typed = cx.subscribe_in(
            &filter,
            window,
            |this: &mut Composer, _, ev: &TextAreaEvent, window, cx| match ev {
                TextAreaEvent::Cancel => this.close_goto(window, cx),
                TextAreaEvent::Submit => this.goto_chosen(window, cx),
                TextAreaEvent::Changed => this.look_goto(Some(PAUSE), window, cx),
                _ => {}
            },
        );
        // The focus gone elsewhere (Tab, F6, a click beside): the list goes, the focus stays
        // where it went.
        let handle = filter.read(cx).focus_handle(cx);
        let left = cx.on_blur(&handle, window, |this: &mut Composer, _, cx| {
            if this.goto.take().is_some() {
                cx.notify();
            }
        });
        filter.read(cx).focus(window);
        self.goto = Some(GotoMenu {
            conversation,
            filter,
            found: None,
            sel: 0,
            scroll: ScrollHandle::new(),
            due: false,
            take_first: false,
            copied: None,
            _copied_reset: None,
            _text: None,
            _look: None,
            _subs: [typed, left],
        });
        self.look_goto(None, window, cx);
        cx.notify();
    }

    /// Closes the list; the field gets the keys back when its filter had them.
    pub(super) fn close_goto(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = self.goto.take() else {
            return;
        };
        if menu.filter.read(cx).focus_handle(cx).is_focused(window) {
            self.focus(window, cx);
        }
        cx.notify();
    }

    /// Reads the messages for the words in the filter, after `wait` (a pause while they are
    /// typed, or a moment while the index catches up). The last answer stays shown meanwhile:
    /// nothing jumps as a letter is typed.
    fn look_goto(&mut self, wait: Option<Duration>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = self.goto.as_mut() else {
            return;
        };
        // Owned: the words and the conversation go to the engine's runtime.
        let typed = menu.filter.read(cx).text().to_string();
        let id = menu.conversation.clone();
        // A share of the engine's handle for the look, which outlives this call.
        let engine = std::sync::Arc::clone(&self.model.read(cx).engine);
        menu.due = true;
        menu._look = Some(cx.spawn_in(window, async move |this, cx| {
            if let Some(wait) = wait {
                cx.background_executor().timer(wait).await;
            }
            let found = engine.sent_in(&id, &typed, LIMIT).await;
            this.update_in(cx, |this, window, cx| {
                let Some(menu) = this.goto.as_mut() else {
                    return;
                };
                let first = std::mem::take(&mut menu.take_first);
                let partial = found.partial;
                // The same words read again (the index caught up a little): the highlight stays.
                let again = menu.found.as_ref().is_some_and(|(_, w)| *w == typed);
                if !again {
                    menu.sel = 0;
                }
                let n = found.items.len();
                menu.found = Some((found, typed));
                menu.due = false;
                menu.sel = menu.sel.min(n.saturating_sub(1));
                // The newest at the bottom, in this very frame (an item asked for waits for the
                // list's first bounds, which a fast answer comes before).
                match menu.sel {
                    0 => menu.scroll.scroll_to_bottom(),
                    sel => menu.scroll.scroll_to_item(n.saturating_sub(1 + sel)),
                }
                cx.notify();
                if first {
                    this.goto_now(window, cx);
                } else if partial {
                    // More will come as the index catches up: read again in a moment.
                    this.look_goto(Some(AGAIN), window, cx);
                }
            })
            .ok();
        }));
    }

    /// Enter, or a click: the thread opens on the message highlighted. Words typed whose look is
    /// still due: the first message it finds, once it comes (never one found for older words).
    fn goto_chosen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = self.goto.as_mut() else {
            return;
        };
        let typed = menu.filter.read(cx).text();
        if menu.found.as_ref().is_none_or(|(_, w)| w != typed) {
            menu.take_first = true;
            // Asked at once, the pause cut short.
            self.look_goto(None, window, cx);
            return;
        }
        self.goto_now(window, cx);
    }

    /// The message highlighted, and the words it was found for, while the list still lists the
    /// conversation the pane shows.
    fn goto_highlighted(&self) -> Option<(&str, u64, &str)> {
        let menu = self.goto.as_ref()?;
        if self.draft_of.as_deref() != Some(menu.conversation.as_str()) {
            return None;
        }
        let (found, words) = menu.found.as_ref()?;
        let m = found.items.get(menu.sel)?;
        Some((menu.conversation.as_str(), m.first, words.as_str()))
    }

    /// The thread opens on the message highlighted, the words found marked there a moment; the
    /// list closes, the field has the focus.
    fn goto_now(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((id, first, words)) = self.goto_highlighted() else {
            return;
        };
        // Owned: the list closes, and the hook and the model name the conversation and words.
        let (id, words) = (id.to_string(), words.trim().to_string());
        self.close_goto(window, cx);
        self.reveal_message(id, first, words, cx);
    }

    /// The thread shows message `first` of `id` (loaded around it when it is far up), the words
    /// `words` marked there a moment.
    fn reveal_message(&mut self, id: String, first: u64, words: String, cx: &mut Context<Self>) {
        if looks_for(&words)
            && let Some(f) = &self.on_goto
        {
            // Copied: the hook keeps the conversation's id with the words.
            f(id.clone(), first, words, cx);
        }
        self.model.update(cx, |m, cx| m.reveal(&id, first, cx));
    }

    /// Whether the conversation listed takes an edit: a room never branches.
    fn goto_edits(&self, cx: &App) -> bool {
        let Some(menu) = self.goto.as_ref() else {
            return false;
        };
        self.model
            .read(cx)
            .meta(&menu.conversation)
            .is_some_and(|m| m.room.is_none())
    }

    /// Cmd/Ctrl+C (its filter holding no selection) or Cmd/Ctrl+E on the list: the text of the
    /// message highlighted is read, then copied as it was logged (its button says so a moment,
    /// the list stays), or edited in the field.
    fn goto_with_text(&mut self, with: WithText, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(with, WithText::Edit) && !self.goto_edits(cx) {
            return;
        }
        let Some((id, first, _)) = self.goto_highlighted() else {
            return;
        };
        // Owned: the read runs on the engine's runtime and names the conversation.
        let id = id.to_string();
        // A share of the engine's handle for the read, which outlives this call.
        let engine = std::sync::Arc::clone(&self.model.read(cx).engine);
        let Some(menu) = self.goto.as_mut() else {
            return;
        };
        menu._text = Some(cx.spawn_in(window, async move |this, cx| {
            let Some(text) = engine.sent_text(&id, first).await else {
                return;
            };
            this.update_in(cx, |this, window, cx| match with {
                WithText::Copy => this.goto_copied(first, text, cx),
                WithText::Edit => this.goto_edit(id, first, text, window, cx),
            })
            .ok();
        }));
    }

    /// The message's text read: copied, its button saying so a moment.
    fn goto_copied(&mut self, first: u64, text: String, cx: &mut Context<Self>) {
        let Some(menu) = self.goto.as_mut() else {
            return;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        menu.copied = Some(first);
        menu._copied_reset = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(crate::clock::COPIED_FOR)
                .await;
            this.update(cx, |this, cx| {
                if let Some(menu) = this.goto.as_mut() {
                    menu.copied = None;
                }
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    /// The message's text read: it is edited in the field (a branch once sent), the thread on
    /// it, if the pane still shows its conversation.
    fn goto_edit(
        &mut self,
        id: String,
        first: u64,
        text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.goto.is_none() || self.draft_of.as_deref() != Some(id.as_str()) {
            return;
        }
        self.goto = None;
        self.edit(first, text, window, cx);
        self.reveal_message(id, first, String::new(), cx);
    }

    /// While the list is open, its filter's arrows, Enter and keys drive it (the filter alone:
    /// the field keeps its own keys).
    fn goto_keys(&self, d: gpui::Div, cx: &mut Context<Self>) -> gpui::Div {
        d.key_context("GoingTo")
            // The newest at the foot: down toward it, up toward the older.
            .on_action(cx.listener(|this, _: &SelectNextItem, _, cx| this.goto_step(-1, cx)))
            .on_action(cx.listener(|this, _: &SelectPreviousItem, _, cx| this.goto_step(1, cx)))
            .on_action(
                cx.listener(|this, _: &ConfirmItem, window, cx| this.goto_chosen(window, cx)),
            )
            .on_action(cx.listener(|this, _: &CopyItem, window, cx| {
                this.goto_with_text(WithText::Copy, window, cx)
            }))
            .on_action(cx.listener(|this, _: &EditItem, window, cx| {
                this.goto_with_text(WithText::Edit, window, cx)
            }))
    }

    fn goto_step(&mut self, by: isize, cx: &mut Context<Self>) {
        let Some(menu) = self.goto.as_mut() else {
            return;
        };
        let n = menu.found.as_ref().map_or(0, |(f, _)| f.items.len());
        let last = n.saturating_sub(1) as isize;
        menu.sel = (menu.sel as isize + by).clamp(0, last) as usize;
        match menu.sel {
            0 => menu.scroll.scroll_to_bottom(),
            sel => menu.scroll.scroll_to_item(n.saturating_sub(1 + sel)),
        }
        cx.notify();
    }

    /// The list: a quiet line (reading, catching up, older ones), each message on two lines (its
    /// excerpt with the words found emphasized, when it was sent), the oldest up and the newest
    /// at the foot, its copy and edit at hand on the one highlighted; then its filter.
    pub(super) fn render_goto(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let menu = self.goto.as_ref()?;
        // Cloned: the theme's colors, read while the rows are built.
        let theme = cx.theme().clone();
        let now = chrono::Utc::now().timestamp_millis();
        let edits = self.goto_edits(cx);
        let half = window.viewport_size().height * 0.5;
        let mut list = div()
            .id("goto-list")
            .flex()
            .flex_col()
            .flex_shrink()
            .min_h_0()
            .max_h(half.min(size::PALETTE_HEIGHT))
            .overflow_y_scroll()
            .track_scroll(&menu.scroll)
            .autoscroll(&menu.scroll);
        let line = match &menu.found {
            None => Some(said::goto_reading()),
            Some((f, words)) => {
                for (k, m) in f.items.iter().enumerate().rev() {
                    list = list.child(self.goto_row(k, m, k == menu.sel, edits, now, cx));
                }
                match (f.partial, f.items.is_empty(), f.older, looks_for(words)) {
                    // Nothing found while the index catches up: honest, more may come.
                    (true, _, _, _) => Some(said::goto_partial()),
                    (false, true, _, true) => Some(said::goto_nothing()),
                    (false, true, _, false) => Some(said::goto_none()),
                    (false, false, true, false) => Some(said::goto_older()),
                    (false, false, true, true) => Some(said::goto_more()),
                    (false, false, false, _) => None,
                }
            }
        };
        let mut popover = Popover::new().width(size::PICKER_WIDTH);
        if let Some(room) = self.room_over(window) {
            popover = popover.max_height(room);
        }
        let col = popover
            .child(div().flex_none().h(space::S1))
            .children(line.map(|l| {
                div()
                    .flex_none()
                    .px(space::S3)
                    .py(space::S2)
                    .text_scale(TextSize::Sm)
                    .text_color(theme.text_faint)
                    .child(l)
            }))
            .child(list)
            .child(
                self.goto_keys(
                    div()
                        .flex_none()
                        .px(space::S3)
                        .py(space::S2)
                        .child(menu.filter.clone()),
                    cx,
                ),
            );
        Some(col.into_any_element())
    }

    /// Message `m`'s row (its place `k` in the answer): its excerpt or files, when it was sent,
    /// and its copy and edit (not in a room) at hand when it is highlighted or hovered.
    fn goto_row(
        &self,
        k: usize,
        m: &alpaa_engine::goto::Sent,
        highlighted: bool,
        edits: bool,
        now: i64,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let emphasis = HighlightStyle {
            color: Some(theme.text),
            font_weight: Some(FontWeight::SEMIBOLD),
            ..HighlightStyle::default()
        };
        let (text, muted, faint, active, hover) = (
            theme.text,
            theme.text_muted,
            theme.text_faint,
            theme.bg_active,
            theme.bg_hover,
        );
        let first = m.first;
        let copied = self.goto.as_ref().and_then(|g| g.copied) == Some(first);
        // Allocated: the row's group and buttons' ids, a few bytes once per drawing.
        let group = SharedString::from(format!("goto-{first}"));
        // Owned: the line outlives this borrow of the answer.
        let excerpt = OneLine::new(SharedString::from(said::row(m).into_owned()))
            .highlights(m.found.iter().map(|f| (f.clone(), emphasis)));
        // Allocated: a few words a row, once per drawing.
        let when = said::when(now, m.date, s::duration);
        let (copy_icon, copy_label) = match copied {
            true => (IconName::Check, said::goto_copied()),
            false => (IconName::Copy, said::goto_copy()),
        };
        let copy = IconButton::new(
            SharedString::from(format!("goto-copy-{first}")),
            copy_icon,
            copy_label,
        )
        .shortcut(GOTO_COPY_KEYS)
        .reveal_on_hover(group.clone())
        .revealed(highlighted || copied)
        .tab_stop(false)
        .on_click(cx.listener(move |this, _, window, cx| {
            cx.stop_propagation();
            if let Some(menu) = this.goto.as_mut() {
                menu.sel = k;
            }
            this.goto_with_text(WithText::Copy, window, cx);
        }));
        let edit = edits.then(|| {
            IconButton::new(
                SharedString::from(format!("goto-edit-{first}")),
                IconName::Pencil,
                said::goto_edit(),
            )
            .shortcut(GOTO_EDIT_KEYS)
            .reveal_on_hover(group.clone())
            .revealed(highlighted)
            .tab_stop(false)
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                if let Some(menu) = this.goto.as_mut() {
                    menu.sel = k;
                }
                this.goto_with_text(WithText::Edit, window, cx);
            }))
        });
        div()
            .id(("goto-row", first as usize))
            .group(group)
            .flex()
            .items_center()
            .gap(space::S2)
            .flex_none()
            .pl(space::S3)
            .pr(space::S1)
            .py(space::S1)
            .rounded(radius::SM)
            .cursor_pointer()
            .when(highlighted, |d| d.bg(active))
            .hover(|d| d.bg(hover))
            // The filter keeps the focus (the list stays open) until the click.
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_scale(TextSize::Md)
                            .text_color(match highlighted {
                                true => text,
                                false => muted,
                            })
                            .child(excerpt),
                    )
                    .child(
                        div()
                            .text_scale(TextSize::Xs)
                            .text_color(faint)
                            .child(OneLine::new(SharedString::from(when))),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .child(copy)
                    .children(edit),
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                if let Some(menu) = this.goto.as_mut() {
                    menu.sel = k;
                }
                this.goto_now(window, cx);
            }))
            .into_any_element()
    }
}
