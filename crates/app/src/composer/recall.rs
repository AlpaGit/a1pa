//! The history (Cmd/Ctrl+R, the palette): the messages the user sent, from any conversation, and
//! the texts cleared from the field (`alpaa_engine::history`), found by the words typed in its own
//! filter, the newest at the foot next to it (the field never moves as the list changes height,
//! and the up arrow climbs to older ones). Enter or a click puts one back in the field after what
//! it holds, never over it, as an edit Cmd/Ctrl+Z takes back (a long one folded as a paste is);
//! Escape
//! closes it, and so does the focus leaving its filter. A text the user empties the field of goes
//! there too (`kept_if_cleared`): what was typed is never lost (AGENTS.md §3).

use alpaa_ui::Autoscroll;
use std::hash::{Hash, Hasher};
use std::time::Duration;

use alpaa_engine::history::{LIMIT, Recall, said};
use alpaa_ui::{
    ActiveTheme, OneLine, Popover, StyledExt, TextArea, TextAreaEvent, TextSize, radius, size,
    space,
};
use gpui::{
    AnyElement, AppContext, Context, Entity, Focusable, FontWeight, HighlightStyle,
    InteractiveElement, IntoElement, MouseButton, ParentElement, ScrollHandle, SharedString,
    StatefulInteractiveElement, Styled, Subscription, Task, Window, div, prelude::FluentBuilder,
};

use super::Composer;
use crate::actions::{ConfirmItem, SelectNextItem, SelectPreviousItem};
use crate::strings as s;

/// How long typing in the filter pauses before the history is read again: a word typed reads it
/// once, not at each letter.
const PAUSE: Duration = Duration::from_millis(120);

/// The history's list, while it is open.
pub(super) struct RecallMenu {
    filter: Entity<TextArea>,
    /// The latest look's answer; None until the first comes.
    found: Option<Recall>,
    sel: usize,
    scroll: ScrollHandle,
    /// A look waits for its pause or its answer: what is shown is for older words.
    due: bool,
    /// Enter came while a look was due: its first text goes back once it comes.
    take_first: bool,
    _look: Option<Task<()>>,
    _subs: [Subscription; 2],
}

impl Composer {
    /// Opens the history over the field, its filter taking the keys; open, it closes.
    pub fn open_recall(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.recall.is_some() {
            self.close_recall(window, cx);
            return;
        }
        // One menu at a time above the field.
        self.close_other_menus(window, cx);
        let filter = cx.new(|cx| {
            TextArea::new(window, cx)
                .placeholder_fn(said::recall_filter)
                .max_lines(1)
                .submit_on_enter(true)
                .text_size(TextSize::Sm)
        });
        let typed = cx.subscribe_in(
            &filter,
            window,
            |this: &mut Composer, _, ev: &TextAreaEvent, window, cx| match ev {
                TextAreaEvent::Cancel => this.close_recall(window, cx),
                TextAreaEvent::Submit => this.recall_chosen(window, cx),
                TextAreaEvent::Changed => this.look_back(true, window, cx),
                _ => {}
            },
        );
        // The focus gone elsewhere (Tab, F6, a click beside): the list goes, the focus stays
        // where it went.
        let handle = filter.read(cx).focus_handle(cx);
        let left = cx.on_blur(&handle, window, |this: &mut Composer, _, cx| {
            if this.recall.take().is_some() {
                cx.notify();
            }
        });
        filter.read(cx).focus(window);
        self.recall = Some(RecallMenu {
            filter,
            found: None,
            sel: 0,
            scroll: ScrollHandle::new(),
            due: false,
            take_first: false,
            _look: None,
            _subs: [typed, left],
        });
        self.look_back(false, window, cx);
        cx.notify();
    }

    /// Closes the history; the field gets the keys back when its filter had them.
    pub(super) fn close_recall(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = self.recall.take() else {
            return;
        };
        if menu.filter.read(cx).focus_handle(cx).is_focused(window) {
            self.focus(window, cx);
        }
        cx.notify();
    }

    /// Reads the history for the words in the filter, after a pause while they are typed (the
    /// engine is asked once the pause is over). The last answer stays shown meanwhile: nothing
    /// jumps as a letter is typed.
    fn look_back(&mut self, pause: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = self.recall.as_mut() else {
            return;
        };
        // Owned: the words go to the engine's runtime.
        let typed = menu.filter.read(cx).text().to_string();
        // A share of the engine's handle for the look, which outlives this call.
        let engine = self.model.read(cx).engine.clone();
        menu.due = true;
        menu._look = Some(cx.spawn_in(window, async move |this, cx| {
            if pause {
                cx.background_executor().timer(PAUSE).await;
            }
            let found = engine.recall(&typed, LIMIT).await;
            this.update_in(cx, |this, window, cx| {
                let Some(menu) = this.recall.as_mut() else {
                    return;
                };
                let first = std::mem::take(&mut menu.take_first);
                menu.found = Some(found);
                menu.due = false;
                menu.sel = 0;
                // The newest, drawn last, by the filter: in this very frame (an item asked for
                // waits for the list's first bounds, which a fast answer comes before).
                menu.scroll.scroll_to_bottom();
                cx.notify();
                if first {
                    this.recall_now(window, cx);
                }
            })
            .ok();
        }));
    }

    /// Enter, or a click: the text highlighted back in the field. Words typed whose look is still
    /// due: the first text it finds, once it comes (never one found for older words).
    fn recall_chosen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = self.recall.as_mut() else {
            return;
        };
        if menu.due {
            menu.take_first = true;
            // Asked at once, the pause cut short.
            self.look_back(false, window, cx);
            return;
        }
        self.recall_now(window, cx);
    }

    /// The text highlighted, back in the field after what it holds, as an edit (one undo step; a
    /// text long enough to fold as a paste goes in as its piece); the list closes, the field has
    /// the focus.
    fn recall_now(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = self.recall.as_ref() else {
            return;
        };
        let back = menu.found.as_ref().and_then(|f| f.items.get(menu.sel));
        // Owned: the text leaves the list, which closes.
        let Some(back) = back.map(|r| r.text.clone()) else {
            return;
        };
        self.recall = None;
        self.held_back = None;
        self._held_until_pause = None;
        // As the field shows its text: a piece's label is never blank.
        let end = self.input.read(cx).text().len();
        let between = alpaa_engine::history::joiner(self.input.read(cx).text());
        match super::folds::folds_up(&back) {
            // Saved and looked at by the field's own change (draft or edit, `/` and `@`).
            false => self.input.update(cx, |i, cx| {
                // Allocated: what goes in, once per recall.
                i.insert_at(end, &format!("{between}{back}"), cx)
            }),
            true => {
                self.input.update(cx, |i, cx| i.insert_at(end, between, cx));
                self.paste_words(back, cx);
            }
        }
        self.focus(window, cx);
        cx.notify();
    }

    /// The field just changed: emptied by the user's deletions, what it held goes to the history
    /// (the engine keeps it when it is long enough to be worth recalling).
    pub(super) fn kept_if_cleared(&self, cx: &mut Context<Self>) {
        // What the field shows first: a piece's label is never blank, so nothing is unfolded
        // while the field holds something.
        if !self.input.read(cx).text().trim().is_empty() {
            return;
        }
        if let Some(before) = self.input.update(cx, |i, _| i.take_emptied()) {
            self.model.read(cx).engine.keep_cleared(before);
        }
    }

    /// While the list is open, its filter's arrows and Enter drive it (the filter alone: the
    /// field keeps its own keys). The newest is at the foot: the up arrow climbs to older ones.
    fn recall_keys(&self, d: gpui::Div, cx: &mut Context<Self>) -> gpui::Div {
        d.key_context("Recalling")
            .on_action(cx.listener(|this, _: &SelectNextItem, _, cx| this.recall_step(-1, cx)))
            .on_action(cx.listener(|this, _: &SelectPreviousItem, _, cx| this.recall_step(1, cx)))
            .on_action(
                cx.listener(|this, _: &ConfirmItem, window, cx| this.recall_chosen(window, cx)),
            )
    }

    fn recall_step(&mut self, by: isize, cx: &mut Context<Self>) {
        let Some(menu) = self.recall.as_mut() else {
            return;
        };
        let n = menu.found.as_ref().map_or(0, |f| f.items.len());
        let last = n.saturating_sub(1) as isize;
        menu.sel = (menu.sel as isize + by).clamp(0, last) as usize;
        // Drawn from the oldest down: the k-th text is the (n - 1 - k)-th row; the newest, the
        // bottom.
        match menu.sel {
            0 => menu.scroll.scroll_to_bottom(),
            sel => menu.scroll.scroll_to_item(n.saturating_sub(1 + sel)),
        }
        cx.notify();
    }

    /// The list: a quiet line (reading, catching up, nothing found), each text found on two
    /// lines (its excerpt, the words found emphasized; where it was sent, or cleared, and when),
    /// the oldest up and the newest at the foot; then its filter.
    pub(super) fn render_recall(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let menu = self.recall.as_ref()?;
        // Cloned: the theme's colors, read while the rows are built.
        let theme = cx.theme().clone();
        let now = chrono::Utc::now().timestamp_millis();
        let emphasis = HighlightStyle {
            color: Some(theme.text),
            font_weight: Some(FontWeight::SEMIBOLD),
            ..HighlightStyle::default()
        };
        let half = window.viewport_size().height * 0.5;
        let mut list = div()
            .id("recall-list")
            .flex()
            .flex_col()
            .flex_shrink()
            .min_h_0()
            .max_h(half.min(size::PALETTE_HEIGHT))
            .overflow_y_scroll()
            .track_scroll(&menu.scroll)
            .autoscroll(&menu.scroll);
        // Where each text was sent, or cleared, and when: read before the rows' listeners borrow
        // the context. Allocated: a few words a row, once per drawing.
        let model = self.model.read(cx);
        let under: Vec<String> = menu
            .found
            .iter()
            .flat_map(|f| &f.items)
            .map(|r| {
                let when = match now - r.date {
                    ms if ms < 60_000 => s::just_now().to_string(),
                    ms => s::ago().replace("{d}", &s::duration(ms)),
                };
                let where_from = match &r.from {
                    // A conversation gone since: when alone.
                    Some(id) => model
                        .meta(id)
                        .map(|m| alpaa_engine::words::plain(m.title.trim()))
                        .filter(|t| !t.is_empty()),
                    // Owned: one shape for every row.
                    None => Some(said::recall_cleared().to_string()),
                };
                match where_from {
                    Some(from) => format!("{from}, {when}"),
                    None => when,
                }
            })
            .collect();
        let typed = !menu.filter.read(cx).text().trim().is_empty();
        let mut line = None;
        match &menu.found {
            None => line = Some(said::recall_reading()),
            // Nothing found while the index catches up: honest, more may come.
            Some(f) if f.items.is_empty() && f.partial => line = Some(said::recall_partial()),
            Some(f) if f.items.is_empty() => {
                line = Some(match typed {
                    true => said::recall_nothing(),
                    false => said::recall_none(),
                });
            }
            Some(f) => {
                for ((k, r), under) in f.items.iter().enumerate().zip(under).rev() {
                    let highlighted = k == menu.sel;
                    // The excerpt is the answer's: copied for the line, which outlives this
                    // borrow.
                    let excerpt = OneLine::new(SharedString::from(r.snippet.clone()))
                        .highlights(r.found.iter().map(|f| (f.clone(), emphasis)));
                    // A key of its own, whatever its place in this answer: its text.
                    let mut key = std::hash::DefaultHasher::new();
                    r.text.hash(&mut key);
                    list = list.child(
                        div()
                            .id(("recall-row", key.finish() as usize))
                            .flex()
                            .flex_col()
                            .flex_none()
                            .px(space::S3)
                            .py(space::S1)
                            .rounded(radius::SM)
                            .cursor_pointer()
                            .when(highlighted, |d| d.bg(theme.bg_active))
                            .hover(|d| d.bg(theme.bg_hover))
                            // The filter keeps the focus (the list stays open) until the click.
                            .on_mouse_down(MouseButton::Left, |_, window, _| {
                                window.prevent_default()
                            })
                            .child(
                                div()
                                    .text_scale(TextSize::Md)
                                    .text_color(match highlighted {
                                        true => theme.text,
                                        false => theme.text_muted,
                                    })
                                    .child(excerpt),
                            )
                            .child(
                                div()
                                    .text_scale(TextSize::Xs)
                                    .text_color(theme.text_faint)
                                    .child(OneLine::new(SharedString::from(under))),
                            )
                            .on_click(cx.listener(move |this, _, window, cx| {
                                if let Some(menu) = this.recall.as_mut() {
                                    menu.sel = k;
                                }
                                this.recall_now(window, cx);
                            })),
                    );
                }
                if f.partial {
                    line = Some(said::recall_partial());
                }
            }
        }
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
                self.recall_keys(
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
}
