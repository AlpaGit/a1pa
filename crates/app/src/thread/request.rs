//! The user's request kept within reach: once the message that opened what is read has scrolled
//! out above, a quiet line at the thread's top shows its words, and a click brings the thread
//! back to it. From the keyboard (AGENTS.md §3), Alt+Up goes up to the request above what is
//! read, Alt+Down down to the next one, and to the end after the last.

use std::cell::RefCell;

use alpaa_ui::{
    ActiveTheme, Icon, IconName, IconSize, OneLine, StyledExt, TextSize, Tooltip, radius, size,
    space,
};
use gpui::{
    AnyElement, App, Bounds, Context, InteractiveElement, IntoElement, ListOffset, ParentElement,
    Pixels, SharedString, StatefulInteractiveElement, Styled, div, px,
};

use super::ThreadView;
use super::shape::Row;
use crate::model::{Item, own_words};
use crate::strings as s;

/// The keys that step through the user's requests.
pub(crate) const REQUEST_UP_KEYS: &str = "alt-up";
pub(crate) const REQUEST_DOWN_KEYS: &str = "alt-down";

/// How tall the line at the top is: what it covers is not read.
fn band() -> Pixels {
    space::S2 + size::CONTROL_SM + space::S2
}
/// The most of a request the line lays out: it shows one line of it, and shaping a long paste
/// at every frame would cost for nothing.
const SHOWN: usize = 240;

/// The words the line shows, built once per request: those of message `first` of one
/// conversation. Another conversation, or a branch edited at that message, has other words at
/// the same place.
#[derive(Default)]
pub(super) struct Words(Option<Kept>);

struct Kept {
    conv: Option<String>,
    first: u64,
    words: SharedString,
}

impl Words {
    /// The words built for message `first` of `conv`, if they are the ones kept.
    fn of(&self, conv: Option<&str>, first: u64) -> Option<SharedString> {
        self.0
            .as_ref()
            .filter(|k| k.first == first && k.conv.as_deref() == conv)
            // Shared (a reference count): the line holds its words while the view keeps them.
            .map(|k| k.words.clone())
    }

    fn keep(&mut self, conv: Option<&str>, first: u64, words: SharedString) {
        self.0 = Some(Kept {
            // Owned: kept past the borrow of the view's id, once per request shown (never per
            // frame). A count of switches instead would need its upkeep on every path that
            // changes the conversation shown.
            conv: conv.map(str::to_owned),
            first,
            words,
        });
    }
}

/// Where the rows drawn in the last frame were, top to bottom: each row's probe writes its own.
#[derive(Default)]
pub(super) struct Drawn(RefCell<Vec<(usize, Bounds<Pixels>)>>);

impl Drawn {
    /// Row `ix` is drawn at `bounds`. The list lays its rows out from the top: a row at or above
    /// the last one noted starts another pass (a layout done again in the same frame).
    pub(super) fn note(&self, ix: usize, bounds: Bounds<Pixels>) {
        let mut rows = self.0.borrow_mut();
        if rows.last().is_some_and(|(last, _)| *last >= ix) {
            rows.clear();
        }
        rows.push((ix, bounds));
    }

    /// A new frame: the rows note themselves again (the buffer is kept, not freed).
    pub(super) fn clear(&self) {
        self.0.borrow_mut().clear();
    }

    /// The rows that show between `top` and `bottom`: the first and how far `top` is into it,
    /// the last and how far `bottom` is into it (shares of their heights, from 0 to 1).
    pub(super) fn between(
        &self,
        top: Pixels,
        bottom: Pixels,
    ) -> Option<((usize, f32), (usize, f32))> {
        let rows = self.0.borrow();
        let share = |b: &Bounds<Pixels>, y: Pixels| {
            if b.size.height > Pixels::ZERO {
                ((y - b.top()) / b.size.height).clamp(0., 1.)
            } else {
                0.
            }
        };
        let (first, f) = rows.iter().find(|(_, b)| b.bottom() > top)?;
        let (last, l) = rows.iter().rev().find(|(_, b)| b.top() < bottom)?;
        Some(((*first, share(f, top)), (*last, share(l, bottom))))
    }

    /// The first row drawn in the last frame: those before it are above the view.
    pub(super) fn first(&self) -> Option<usize> {
        self.0.borrow().first().map(|(ix, _)| *ix)
    }

    /// Row `ix`'s height, when it was drawn in the last frame.
    pub(super) fn height_of(&self, ix: usize) -> Option<Pixels> {
        self.0
            .borrow()
            .iter()
            .find(|(k, _)| *k == ix)
            .map(|(_, b)| b.size.height)
    }

    /// The first row that still shows below `line`, and where it starts.
    fn first_below(&self, line: Pixels) -> Option<(usize, Pixels)> {
        self.0
            .borrow()
            .iter()
            .find(|(_, b)| b.bottom() > line)
            .map(|(ix, b)| (*ix, b.top()))
    }
}

/// The user's message that opened what is read at message `at`: the nearest at or before it,
/// by its index in `items`. None when a report of another conversation opened the turn since.
pub(super) fn request_index(items: &[Item], at: u64) -> Option<usize> {
    let end = items.partition_point(|i| i.first() <= at);
    items[..end]
        .iter()
        .enumerate()
        .rev()
        .find_map(|(k, i)| match i {
            Item::User { .. } => Some(Some(k)),
            Item::Other { kind, .. } if kind.starts_turn() => Some(None),
            _ => None,
        })?
}

/// The row at the top of what is read, and whether its start is above the view (cut).
#[derive(Clone, Copy, Debug)]
pub(super) struct Top {
    pub row: usize,
    pub cut: bool,
}

/// Where a step goes among the rows of the user's messages `users` (in order), from `top`: up,
/// the last that starts above the view; down, the first after the row at its top. Nothing drawn
/// yet: up goes to the last.
pub(super) fn step(users: &[usize], top: Option<Top>, up: bool) -> Option<usize> {
    match (top, up) {
        (None, true) => users.last().copied(),
        (None, false) => None,
        (Some(t), true) => users
            .iter()
            .rev()
            .copied()
            .find(|&r| r < t.row || (r == t.row && t.cut)),
        (Some(t), false) => users.iter().copied().find(|&r| r > t.row),
    }
}

/// A request's words for the line: its own (not the files sent with it), on one line, and no
/// longer than the line can show.
fn line_words(text: &str, files: Option<&alpaa_engine::sent_files::SentFiles>) -> SharedString {
    let words = own_words(text, files);
    // Built once per request shown (`ThreadView::request`), never per frame.
    let mut line = String::with_capacity(words.len().min(SHOWN));
    for word in words.split_whitespace() {
        if line.is_empty() && word.len() >= SHOWN {
            // One word longer than the line (a link, a path, words written without spaces):
            // its start, cut between two characters.
            line.push_str(&word[..word.floor_char_boundary(SHOWN)]);
            break;
        }
        if line.len() + word.len() >= SHOWN {
            break;
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    if line.is_empty() {
        return s::request_untitled().into();
    }
    line.into()
}

impl ThreadView {
    /// The request to show at the top: the one that opened the row read under the line, once its
    /// start has scrolled out above. Read from where the rows were drawn in the last frame.
    pub(super) fn request_in_sight(&self, cx: &App) -> Option<u64> {
        if self.find.is_some() {
            return None;
        }
        let top = self.list.viewport_bounds().top();
        let (ix, start) = self.drawn.first_below(top + band())?;
        let row = self.rows.get(ix)?;
        // The reply being written, its questions and its failure come after every message.
        let at = match row {
            Row::Item(first) => first,
            Row::Note(before) => before.checked_sub(1)?,
            _ => u64::MAX,
        };
        let items = &self.model.read(cx).thread_of(self.id.as_deref())?.items;
        let first = items[request_index(items, at)?].first();
        // The row read is the request itself: it shows whole while its start is in sight (a row
        // brought to the top starts under the list's own margin).
        let whole = start >= top + self.list_top() - px(0.5);
        (row != Row::Item(first) || !whole).then_some(first)
    }

    /// Alt+Up or Alt+Down: the thread brought to the request above what is read, or below it
    /// (past the last: the end).
    pub fn step_request(&mut self, up: bool, cx: &mut Context<Self>) {
        let line = self.list.viewport_bounds().top() + self.list_top();
        let top = self.drawn.first_below(line).map(|(row, start)| Top {
            row,
            cut: start < line - px(0.5),
        });
        let Some(t) = self.model.read(cx).thread_of(self.id.as_deref()) else {
            return;
        };
        // The rows of the user's messages, per step: a key press, not a frame.
        let users: Vec<usize> = t
            .items
            .iter()
            .filter(|i| matches!(i, Item::User { .. }))
            .filter_map(|i| self.rows.row_of(i.first()))
            .collect();
        match step(&users, top, up) {
            Some(row) => self.go_to_row(row, cx),
            None if up => self
                .model
                .update(cx, |m, _| m.load_older(self.id.as_deref())),
            None => self.jump_to_bottom(cx),
        }
    }

    /// The thread from row `row` at its top, the reader's place kept.
    fn go_to_row(&mut self, row: usize, cx: &mut Context<Self>) {
        self.stop_glide();
        self.list.scroll_to(ListOffset {
            item_ix: row,
            offset_in_item: px(0.),
        });
        self.set_following(false, cx);
        if row < super::PREFETCH {
            self.model
                .update(cx, |m, _| m.load_older(self.id.as_deref()));
        }
        self.keep_place_soon(cx);
        cx.notify();
    }

    /// The line at the top for request `first`: its words, a click away from it.
    pub(super) fn render_request(&mut self, first: u64, cx: &mut Context<Self>) -> AnyElement {
        let words = match self.request.of(self.id.as_deref(), first) {
            Some(words) => words,
            None => {
                let words: SharedString = match self.item(first, cx) {
                    Some(Item::User { text, files, .. }) => line_words(&text, files.as_deref()),
                    _ => s::request_untitled().into(),
                };
                // Shared (a reference count): the line holds its words while the view keeps them.
                self.request.keep(self.id.as_deref(), first, words.clone());
                words
            }
        };
        let theme = cx.theme();
        div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .h(band())
            .pl(space::S8)
            .pr(space::S6)
            .flex()
            .items_center()
            .justify_end()
            // What scrolls under it is hidden, and not pointed at; the wheel still reads on.
            .bg(theme.bg_app)
            .block_mouse_except_scroll()
            .child(
                div()
                    .id("thread-request")
                    .flex()
                    .items_center()
                    .gap(space::S2)
                    .min_w_0()
                    .max_w(size::BUBBLE)
                    .h(size::CONTROL_SM)
                    .px(space::S3)
                    .rounded(radius::LG)
                    .bg(theme.bg_surface)
                    .text_scale(TextSize::Sm)
                    .text_color(theme.text_muted)
                    .cursor_pointer()
                    .hover(|d| d.text_color(theme.text))
                    .tooltip(Tooltip::with_shortcut(s::request_up(), REQUEST_UP_KEYS))
                    .child(
                        Icon::new(IconName::ArrowUp)
                            .size(IconSize::Sm)
                            .color(theme.text_muted),
                    )
                    .child(div().flex().min_w_0().child(OneLine::new(words)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(row) = this.rows.row_of(first) {
                            this.go_to_row(row, cx);
                        }
                    })),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alpaa_core::Kind;

    fn user(first: u64) -> Item {
        Item::User {
            first,
            text: "asked".into(),
            images: Vec::new().into(),
            files: None,
        }
    }

    fn agent(first: u64) -> Item {
        Item::Agent {
            first,
            text: "done".into(),
        }
    }

    #[test]
    fn the_request_is_the_nearest_message_of_the_user_unless_a_report_opened_the_turn() {
        let items = [user(0), agent(1), user(4), agent(5), agent(9)];
        assert_eq!(request_index(&items, 9), Some(2));
        assert_eq!(request_index(&items, 4), Some(2), "the request itself");
        assert_eq!(request_index(&items, 3), Some(0));
        let report = Item::Other {
            first: 6,
            kind: Kind::Work,
            text: "[Review] done".into(),
        };
        let items = [user(0), agent(1), report, agent(7)];
        assert_eq!(request_index(&items, 7), None);
        // A note of another author opens nothing: the turn is still the user's.
        let note = Item::Other {
            first: 2,
            kind: Kind::Note,
            text: "kept".into(),
        };
        assert_eq!(request_index(&[user(0), note, agent(3)], 3), Some(0));
    }

    #[test]
    fn the_words_kept_are_those_of_the_same_message_of_the_same_conversation() {
        let mut words = Words::default();
        words.keep(Some("a"), 0, "asked in a".into());
        assert_eq!(words.of(Some("a"), 0), Some("asked in a".into()));
        // Another conversation, or a branch, has its own words at the same place.
        assert_eq!(words.of(Some("b"), 0), None);
        assert_eq!(words.of(Some("a"), 4), None);
    }

    #[test]
    fn a_request_of_one_long_word_shows_its_start() {
        let link = format!("https://example.com/{}", "a".repeat(400));
        assert_eq!(line_words(&link, None).as_ref(), &link[..SHOWN]);
        // Words written without spaces are cut between two characters (three bytes each here).
        let text = format!("a{}", "\u{65e5}\u{672c}\u{8a9e}".repeat(100));
        assert_eq!(line_words(&text, None).as_ref(), &text[..SHOWN - 2]);
    }

    #[test]
    fn a_step_passes_a_request_already_at_the_top_and_down_from_the_last_finds_none() {
        let users = [0, 5, 9];
        let at = |row, cut| Some(Top { row, cut });
        // Reading the reply after the second request: up to it, then past it to the first.
        assert_eq!(step(&users, at(7, false), true), Some(5));
        assert_eq!(step(&users, at(5, false), true), Some(0));
        // Its start scrolled out: up brings that start back first.
        assert_eq!(step(&users, at(5, true), true), Some(5));
        assert_eq!(step(&users, at(0, false), true), None);
        assert_eq!(step(&users, at(5, false), false), Some(9));
        assert_eq!(step(&users, at(9, false), false), None, "the end follows");
        // Nothing drawn yet: up goes to the last request.
        assert_eq!(step(&users, None, true), Some(9));
    }
}
