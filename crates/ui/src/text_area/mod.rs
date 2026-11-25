//! A multi-line text input: the composer's field.
//!
//! Soft-wraps at its width and grows from `min_lines` to `max_lines`, then scrolls. Mouse and
//! keyboard selection, clipboard (plain text), undo/redo, IME composition, a blinking caret and a
//! placeholder. Enter emits [`TextAreaEvent::Submit`] (Shift+Enter inserts a line break), Escape
//! emits `Cancel`, Up in an empty field emits `EditLast`. Built from GPUI's `input.rs` example.

mod buffer;
mod caret;
mod element;
mod fold;
mod handlers;
mod ime;
pub mod keymap;
mod layout;
mod menu;
mod pan;
mod pointer;
mod styles;

pub use buffer::{Fold, Piece};
pub use caret::{CaretFollower, follow_caret};
pub use menu::{FieldAction, FieldState, Pastable, field_actions, probe_clipboard};

use std::{
    ops::Range,
    rc::Rc,
    time::{Duration, Instant},
};

use gpui::{
    App, Bounds, Context, EventEmitter, FocusHandle, Focusable, Global, InteractiveElement,
    IntoElement, ParentElement, Pixels, Render, SharedString, Styled, Subscription, Task, TextRun,
    UnderlineStyle, Window, div, px,
};

use crate::theme::{ActiveTheme, TextSize, Theme, size};
use buffer::{EditBuffer, EditKind};
use element::{Shaping, TextAreaElement};
use layout::TextLayout;
use pointer::Selecting;

pub(crate) fn init(cx: &mut App) {
    keymap::init(cx);
}

/// When the user last changed the text of a field, any field: the app tells someone typing from
/// someone idle by it (AGENTS.md §3: nothing that appears on its own takes their focus or their
/// Enter key, and Cmd/Ctrl+Z undoes an action until they type). Observe it with
/// `observe_global::<LastEdit>`; it changes only through the user (typing, deleting, pasting,
/// undoing), never through `set_text`.
#[derive(Default)]
pub struct LastEdit(pub Option<Instant>);

impl Global for LastEdit {}

/// When the user last changed the text of a field (None: not yet).
pub fn last_edit(cx: &App) -> Option<Instant> {
    cx.try_global::<LastEdit>().and_then(|e| e.0)
}

/// What a `TextArea` tells its owner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextAreaEvent {
    /// The text changed through user input.
    Changed,
    /// Enter (or Ctrl/Cmd+Enter): send the message.
    Submit,
    /// Escape: stop the generation.
    Cancel,
    /// Up in an empty field: edit the last message.
    EditLast,
    Focused,
    Blurred,
}

const BLINK_DELAY: Duration = Duration::from_millis(500);
const BLINK_INTERVAL: Duration = Duration::from_millis(530);

pub struct TextArea {
    pub(crate) focus_handle: FocusHandle,
    pub(crate) buffer: EditBuffer,
    placeholder: SharedString,
    /// The placeholder, asked for at each frame: it follows the interface's language.
    placeholder_fn: Option<fn() -> &'static str>,
    text_size: TextSize,
    min_lines: usize,
    max_lines: usize,
    submit_on_enter: bool,
    pub(crate) scroll_y: Pixels,
    /// Scroll the caret into view at the next layout.
    autoscroll: bool,
    /// The view was at the end of the text at the last layout: text carried on follows it.
    at_end: bool,
    /// Horizontal position kept while moving up and down through short lines.
    goal_x: Option<Pixels>,
    selecting: Option<Selecting>,
    /// When the view last scrolled by itself under a drag past its edge (None: it does not).
    edge_at: Option<Instant>,
    pub(crate) last_layout: Option<Rc<TextLayout>>,
    pub(crate) last_bounds: Option<Bounds<Pixels>>,
    focused: bool,
    /// The window has the system's focus: a caret only blinks in a window the user is in, and
    /// nothing animates in one that is minimized.
    window_active: bool,
    pub(crate) caret_visible: bool,
    /// It told the system where its caret is when last drawn (`caret`).
    pub(crate) caret_told: bool,
    blink_epoch: usize,
    _blink: Option<Task<()>>,
    /// Its context menu, while open.
    menu: Option<crate::components::pointer_menu::PointerMenu>,
    /// Pasting takes more than text here (`rich_paste`).
    rich_paste: bool,
    /// Its Markdown drawn as it is typed (`markdown`, the composer's).
    markdown: bool,
    /// The text's Markdown as last read, and as drawn for the caret last seen: read again only
    /// when the text changes, drawn again only when the caret moves.
    md: std::cell::RefCell<styles::Cache>,
    /// Measured at the width it was painted at in a pass that offers more (`element`).
    pub(crate) fit_painted: bool,
    /// The pastes the user unfolded, until the owner reads them (`fold::take_unfolded`).
    unfolded: Vec<Rc<str>>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<TextAreaEvent> for TextArea {}

impl Focusable for TextArea {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl TextArea {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle().tab_stop(true);
        let id = cx.entity_id();
        let subscriptions = vec![
            // The field's own focus, not the window's: GPUI reports a window going inactive as
            // a blur, and reports no focus move at all while it is inactive.
            cx.on_focus(&focus_handle, window, |this, window, cx| {
                let focused = this.focus_handle.is_focused(window);
                this.sync_focus(focused, cx);
            }),
            cx.on_blur(&focus_handle, window, move |this, window, cx| {
                // Its caret goes too: the field may not be drawn again to say so (taken out of
                // the window while it had the focus).
                if std::mem::take(&mut this.caret_told) {
                    caret::gone(id);
                }
                let focused = this.focus_handle.is_focused(window);
                this.sync_focus(focused, cx);
            }),
            cx.observe_window_activation(window, |this, window, cx| {
                this.window_active = window.is_window_active();
                if !this.window_active {
                    this.let_go();
                }
                this.pause_blink(cx);
            }),
            cx.on_release(move |this, _| {
                if this.caret_told {
                    caret::gone(id);
                }
            }),
        ];
        Self {
            focus_handle,
            buffer: EditBuffer::default(),
            placeholder: SharedString::default(),
            placeholder_fn: None,
            text_size: TextSize::Lg,
            min_lines: 1,
            max_lines: 12,
            submit_on_enter: true,
            scroll_y: px(0.),
            autoscroll: false,
            at_end: true,
            goal_x: None,
            selecting: None,
            edge_at: None,
            last_layout: None,
            last_bounds: None,
            focused: false,
            window_active: window.is_window_active(),
            caret_visible: true,
            caret_told: false,
            blink_epoch: 0,
            _blink: None,
            menu: None,
            rich_paste: false,
            markdown: false,
            md: std::cell::RefCell::default(),
            fit_painted: false,
            unfolded: Vec::new(),
            _subscriptions: subscriptions,
        }
    }

    pub fn placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    /// A placeholder given as the text's function, asked again at each frame: it changes with
    /// the interface's language.
    pub fn placeholder_fn(mut self, text: fn() -> &'static str) -> Self {
        self.placeholder_fn = Some(text);
        self
    }

    /// The placeholder's function, changed on a live field (asked again at each frame).
    pub fn set_placeholder_fn(&mut self, text: fn() -> &'static str, cx: &mut Context<Self>) {
        self.placeholder_fn = Some(text);
        cx.notify();
    }

    pub fn set_placeholder(
        &mut self,
        placeholder: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) {
        self.placeholder = placeholder.into();
        cx.notify();
    }

    /// Body text by default (15 px).
    pub fn text_size(mut self, size: TextSize) -> Self {
        self.text_size = size;
        self
    }

    pub fn min_lines(mut self, lines: usize) -> Self {
        self.min_lines = lines.max(1);
        self
    }

    /// Height limit before the content scrolls (12 by default).
    pub fn max_lines(mut self, lines: usize) -> Self {
        self.max_lines = lines.max(1);
        self
    }

    /// Its height in lines from now on, `lines` exactly: a field that fills the room its dialog
    /// gives it, which follows the window's height.
    pub fn set_lines(&mut self, lines: usize, cx: &mut Context<Self>) {
        let lines = lines.max(1);
        if (self.min_lines, self.max_lines) != (lines, lines) {
            self.min_lines = lines;
            self.max_lines = lines;
            cx.notify();
        }
    }

    /// Measured, in a layout pass that offers more room than it gets (a flex column's item whose
    /// width is capped, as the composer's card), at the width it was painted at: its height then
    /// counts the rows it shows.
    pub fn fit_painted_width(mut self) -> Self {
        self.fit_painted = true;
        self
    }

    /// Its Markdown drawn as it is typed (`styles`): bold, italic, code, headings, quotes, lists
    /// read as they will once sent, their marks faint but where the caret is.
    pub fn markdown(mut self, on: bool) -> Self {
        self.markdown = on;
        self
    }

    /// When false, Enter inserts a line break and only Ctrl/Cmd+Enter submits.
    pub fn submit_on_enter(mut self, submit: bool) -> Self {
        self.submit_on_enter = submit;
        self
    }

    pub fn set_submit_on_enter(&mut self, submit: bool) {
        self.submit_on_enter = submit;
    }

    /// The text as the field shows it: a folded paste as its chip's label. What it holds for
    /// everything else (a send, a draft, a copy) is `full_text`.
    pub fn text(&self) -> &str {
        self.buffer.text()
    }

    pub fn is_empty(&self) -> bool {
        self.buffer.is_empty()
    }

    /// The selected byte range (empty: the caret).
    pub fn selection(&self) -> Range<usize> {
        self.buffer.selection()
    }

    /// Replaces the text, caret at the end, history cleared: for restoring a draft or putting a
    /// failed message back. Emits nothing, since the user did not type it.
    pub fn set_text(&mut self, text: impl Into<String>, cx: &mut Context<Self>) {
        self.buffer.set_text(text);
        self.scroll_y = px(0.);
        self.goal_x = None;
        self.autoscroll = true;
        cx.notify();
    }

    /// Replaces the text with `text` that carries it on (a reply being written into the field),
    /// emitting nothing: a caret at the end follows the text while the view shows the end; one
    /// the user put elsewhere, a selection and a scroll up stay where they are.
    pub fn set_text_following(&mut self, text: impl Into<String>, cx: &mut Context<Self>) {
        let end = self.buffer.len();
        let (anchor, head) = (self.buffer.anchor(), self.buffer.head());
        self.buffer.set_text(text);
        if (anchor, head) == (end, end) {
            self.autoscroll = self.at_end;
        } else {
            let (anchor, head) = (self.buffer.clamp(anchor), self.buffer.clamp(head));
            self.buffer.set_selection(anchor, head);
        }
        self.goal_x = None;
        cx.notify();
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.set_text(String::new(), cx);
    }

    /// The caret at byte `offset` (kept inside the text), nothing selected, the text unchanged:
    /// emits nothing and records no step to undo.
    pub fn move_caret(&mut self, offset: usize, cx: &mut Context<Self>) {
        let at = self.buffer.clamp(offset);
        self.buffer.move_to(at);
        self.goal_x = None;
        self.autoscroll = true;
        cx.notify();
    }

    /// Selects everything, so what is typed next replaces it (renaming, for example).
    pub fn select_text(&mut self, cx: &mut Context<Self>) {
        self.buffer.select_all();
        cx.notify();
    }

    pub fn focus(&self, window: &mut Window) {
        window.focus(&self.focus_handle);
    }

    /// Where the field was drawn last (None: not drawn yet): an input handler registered for
    /// another element on its behalf places the input method's window there.
    pub fn bounds(&self) -> Option<Bounds<Pixels>> {
        self.last_bounds
    }

    /// Inserts text at the caret, as typing or pasting it would (line breaks normalized): for
    /// keys typed while the field had no focus yet.
    pub fn insert(&mut self, text: &str, cx: &mut Context<Self>) {
        let text = handlers::normalize_newlines(text);
        if text.is_empty() {
            return;
        }
        self.buffer.insert(&text, EditKind::Typing);
        self.edited(cx);
    }

    /// Inserts text at byte `offset` of the field, caret after it, undone on its own: what was
    /// selected stays (a quote put beside what is written).
    pub fn insert_at(&mut self, offset: usize, text: &str, cx: &mut Context<Self>) {
        let text = handlers::normalize_newlines(text);
        if text.is_empty() {
            return;
        }
        self.buffer.move_to(offset);
        self.buffer.insert(&text, EditKind::Other);
        self.edited(cx);
    }

    /// Byte range `range` of the field, as `text` shows it, replaced with `text`, caret after it,
    /// undone on its own: a word the field offered to complete (`@` and a conversation's name).
    pub fn replace_range(&mut self, range: Range<usize>, text: &str, cx: &mut Context<Self>) {
        self.buffer.replace(Some(range), text, EditKind::Other);
        self.edited(cx);
    }

    /// A paste read elsewhere (off the UI thread): undone on its own, as the field's paste.
    pub fn paste_text(&mut self, text: &str, cx: &mut Context<Self>) {
        let text = handlers::normalize_newlines(text);
        if text.is_empty() {
            return;
        }
        self.buffer.insert(&text, EditKind::Other);
        self.edited(cx);
    }

    pub(crate) fn is_selecting(&self) -> bool {
        self.selecting.is_some()
    }

    pub(crate) fn shaping(&self, theme: &Theme) -> Shaping {
        let font = gpui::font(theme.font_ui.clone());
        let placeholder = self.buffer.is_empty();
        let (text, color) = if placeholder {
            (
                self.placeholder_fn
                    .map_or_else(|| self.placeholder.clone(), |f| SharedString::from(f())),
                theme.text_faint,
            )
        } else {
            (
                SharedString::from(self.buffer.text().to_owned()),
                theme.text,
            )
        };
        let (muted, faint) = (theme.text_muted, theme.text_faint);
        // Owned: the code's font, its family name shared, once per frame.
        let mono = gpui::font(theme.font_mono.clone());
        let chip_bg = theme.code_inline_bg;
        let run = |len: usize, underline: bool, piece: bool, paint: styles::Paint| TextRun {
            len,
            font: {
                // Copied: a run's font (its family name shared), one per run: a few, and one per
                // stretch of Markdown in a long draft.
                let mut font = if paint.code {
                    mono.clone()
                } else {
                    font.clone()
                };
                // As a reply draws strong words and headings.
                if paint.bold {
                    font.weight = gpui::FontWeight::SEMIBOLD;
                }
                if paint.italic {
                    font.style = gpui::FontStyle::Italic;
                }
                font
            },
            // A piece reads as what it is, a chip standing for a paste, not as words typed; a
            // mark recedes, in a quote too.
            color: if paint.faint && !piece {
                faint
            } else if piece || paint.muted {
                muted
            } else {
                color
            },
            background_color: paint.chip.then_some(chip_bg),
            underline: underline.then_some(UnderlineStyle {
                color: Some(color),
                thickness: size::HAIRLINE,
                wavy: false,
            }),
            strikethrough: paint.strike.then_some(gpui::StrikethroughStyle {
                color: Some(color),
                thickness: size::HAIRLINE,
            }),
        };
        let runs = match placeholder {
            true => vec![run(text.len(), false, false, styles::Paint::default())],
            false => {
                // Without the focus, no caret: every mark recedes.
                let caret = self.focused.then(|| self.buffer.head());
                let paints = self.markdown.then(|| self.paints(&text, caret));
                fold::runs(
                    text.len(),
                    self.buffer.marked(),
                    self.buffer.pieces(),
                    paints.as_deref().unwrap_or(&[]),
                    run,
                )
            }
        };
        Shaping {
            text,
            runs,
            font_size: self.text_size.size(),
            line_height: self.text_size.line_height(),
            placeholder,
            min_lines: self.min_lines,
            max_lines: self.max_lines,
        }
    }

    /// The Markdown of `text` as drawn with the caret at `caret`, from the cache.
    fn paints(
        &self,
        text: &str,
        caret: Option<usize>,
    ) -> std::cell::RefMut<'_, [(std::ops::Range<usize>, styles::Paint)]> {
        std::cell::RefMut::map(self.md.borrow_mut(), |md| md.paints_mut(text, caret))
    }

    /// Keeps the scroll offset valid and, after a caret move, the caret in view.
    pub(crate) fn clamp_scroll(&mut self, layout: &TextLayout, viewport: Pixels) {
        let max = (layout.content_height() - viewport).max(px(0.));
        if std::mem::take(&mut self.autoscroll) {
            let y = layout.caret_position(self.buffer.head()).y;
            if y < self.scroll_y {
                self.scroll_y = y;
            } else if y + layout.line_height > self.scroll_y + viewport {
                self.scroll_y = y + layout.line_height - viewport;
            }
        }
        self.scroll_y = self.scroll_y.clamp(px(0.), max);
        self.at_end = self.scroll_y >= max - px(1.);
    }

    /// Follows the window's focus, and tells the owner when the field takes it or loses it.
    /// Called at every layout too, because GPUI does not report a focus given before the first
    /// frame to `on_focus` listeners, nor any focus move while the window is inactive.
    pub(crate) fn sync_focus(&mut self, focused: bool, cx: &mut Context<Self>) {
        if focused == self.focused {
            return;
        }
        self.focused = focused;
        cx.emit(if focused {
            TextAreaEvent::Focused
        } else {
            TextAreaEvent::Blurred
        });
        if focused {
            self.pause_blink(cx);
        } else {
            self._blink = None;
            self.selecting = None;
            self.edge_at = None;
            self.caret_visible = true;
        }
        // No notify: focus changes already redraw the window, and the paint that follows this
        // call reads the new state.
    }

    /// Shows the caret solid, then blinks it after a pause, while focused.
    pub(crate) fn pause_blink(&mut self, cx: &mut Context<Self>) {
        self.caret_visible = true;
        self.blink_epoch = self.blink_epoch.wrapping_add(1);
        if !self.focused || !self.window_active || cx.theme().reduce_motion {
            self._blink = None;
            return;
        }
        let epoch = self.blink_epoch;
        self._blink = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(BLINK_DELAY).await;
            loop {
                let blinking = this
                    .update(cx, |this, cx| {
                        if this.blink_epoch != epoch || !this.focused {
                            return false;
                        }
                        this.caret_visible = !this.caret_visible;
                        cx.notify();
                        true
                    })
                    .unwrap_or(false);
                if !blinking {
                    break;
                }
                cx.background_executor().timer(BLINK_INTERVAL).await;
            }
        }));
    }
}

impl Render for TextArea {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Its menu beside the field, out of its key context: the field's keys stay behind it.
        div()
            .w_full()
            .child(
                handlers::bind_actions(
                    div()
                        .key_context(keymap::KEY_CONTEXT)
                        .track_focus(&self.focus_handle)
                        .w_full(),
                    cx,
                )
                .child(TextAreaElement { input: cx.entity() }),
            )
            .children(self.render_menu())
    }
}
