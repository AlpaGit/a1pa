//! The command palette (Ctrl+K): every action and every conversation, filtered as one types, then
//! the messages that hold what was typed (AGENTS.md §3: everything reachable from the keyboard
//! and the palette; the palette also searches the messages).

mod agent;
mod branches;
mod entries;
mod event;
mod gestures;
mod images;
mod models;
mod rooms;
mod rows;
mod settings;
mod suggested;

use std::time::Duration;

use alpaa_engine::search::{Hit, fold};
use alpaa_ui::{
    ActiveTheme, Autoscroll, Icon, IconName, IconSize, StyledExt, TextArea, TextAreaEvent,
    TextSize, radius, size, space,
};
use gpui::{
    App, AppContext, Context, Entity, EventEmitter, FocusHandle, Focusable, InteractiveElement,
    IntoElement, ListAlignment, ListOffset, ListState, ParentElement, Pixels, Render, Styled,
    Subscription, Task, Window, div, list, prelude::FluentBuilder,
};

use crate::actions::*;
use crate::model::Model;
use crate::strings as s;
use entries::{Does, Entry};
pub use entries::{ScriptDoes, TaskDoes, WorklistDo};
pub use event::PaletteEvent;
pub use gestures::Offers;
use rows::Row;

/// Messages shown at most.
const HITS: usize = 30;
/// Typing pauses this long before the messages are searched: each key does not start a search.
const PAUSE: Duration = Duration::from_millis(100);
/// While the index catches up, the messages are searched again this often.
const AGAIN: Duration = Duration::from_secs(1);

impl Palette {
    /// Row `k` is one of the entries offered first (under their title).
    pub(super) fn offered_row(&self, k: usize) -> bool {
        self.rows.get(..k).is_some_and(|before| {
            before.contains(&Row::Suggested) && !before.contains(&Row::Everything)
        })
    }
}

/// The rows of the entries: those offered first under their title, then the others under
/// theirs; nothing offered, the entries alone.
fn rows_of(offered: &[usize], shown: &[usize]) -> Vec<Row> {
    let entries = shown.iter().map(|&k| Row::Entry(k));
    if offered.is_empty() {
        return entries.collect();
    }
    std::iter::once(Row::Suggested)
        .chain(offered.iter().map(|&k| Row::Entry(k)))
        .chain(std::iter::once(Row::Everything))
        .chain(entries)
        .collect()
}

/// Whether there is enough to search the messages for: two letters or digits.
fn searchable(text: &str) -> bool {
    text.chars().filter(|c| c.is_alphanumeric()).count() >= 2
}

pub struct Palette {
    model: Entity<Model>,
    branch_scope: bool,
    input: Entity<TextArea>,
    entries: Vec<Entry>,
    /// The entries the full list and the filter go through: those after are made only to be
    /// offered first (`suggested`).
    listed: usize,
    /// Opened empty, the entries offered first (`suggested`).
    suggested: Vec<usize>,
    shown: Vec<usize>,
    /// The messages found for the text typed (or the text before, until the answer comes).
    hits: Vec<Hit>,
    /// An answer is shown (it stays while the next one is on its way: nothing flickers).
    answered: bool,
    /// The answer shown is for the text as it is.
    current: bool,
    /// The index was still catching up when it answered.
    partial: bool,
    /// The text last searched.
    searched: String,
    /// Enter was pressed before the answer for the text came: it chooses once it comes.
    submit: bool,
    rows: Vec<Row>,
    selected: usize,
    list: ListState,
    /// The search under way; replacing it drops the stale one, and its answer with it.
    _search: Option<Task<()>>,
    _subs: Vec<Subscription>,
}

impl EventEmitter<PaletteEvent> for Palette {}

impl Palette {
    /// `offers`: what the window can take back, do again or open again now (each entry listed
    /// only then). `versions`: an older
    /// and a newer version of a message are there to go to (their entries are listed).
    /// `folded`: the composer holds a folded paste (unfolding it is listed).
    pub fn new(
        model: Entity<Model>,
        offers: Offers,
        versions: (bool, bool),
        folded: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut entries = entries::entries(&model, &offers, versions, folded, cx);
        let listed = entries.len();
        let suggested = suggested::suggested(&mut entries, &model, cx);
        Self::with_entries(model, entries, listed, suggested, false, window, cx)
    }

    pub fn for_branches(
        model: Entity<Model>,
        family: &[String],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let entries = branches::entries(model.read(cx), family);
        let listed = entries.len();
        Self::with_entries(model, entries, listed, Vec::new(), true, window, cx)
    }

    fn with_entries(
        model: Entity<Model>,
        entries: Vec<Entry>,
        listed: usize,
        suggested: Vec<usize>,
        branch_scope: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| {
            TextArea::new(window, cx)
                .placeholder_fn(if branch_scope {
                    s::filter_branches
                } else {
                    s::palette_placeholder
                })
                .max_lines(1)
                .submit_on_enter(true)
        });
        // Owned: these subscriptions live as long as this palette instance.
        let mut subs = vec![cx.subscribe(
            &input,
            |this: &mut Palette, _, ev: &TextAreaEvent, cx| match ev {
                TextAreaEvent::Changed => this.filter(cx),
                TextAreaEvent::Submit => this.submit(cx),
                TextAreaEvent::Cancel => cx.emit(PaletteEvent::Dismiss),
                _ => {}
            },
        )];
        if branch_scope {
            subs.push(cx.subscribe(&model, |this: &mut Self, _, change, cx| {
                if branches::refresh(&mut this.entries, this.model.read(cx), change) {
                    cx.notify();
                }
            }));
        }
        // Owned: the filter retains matches by entry index, independently of the full list.
        let shown: Vec<usize> = (0..listed).filter(|k| !entries[*k].found_only).collect();
        let rows = rows_of(&suggested, &shown);
        Palette {
            model,
            branch_scope,
            input,
            entries,
            listed,
            suggested,
            shown,
            hits: Vec::new(),
            answered: false,
            current: true,
            partial: false,
            searched: String::new(),
            submit: false,
            list: ListState::new(rows.len(), ListAlignment::Top, size::ROW),
            selected: rows.iter().position(|r| r.selectable()).unwrap_or(0),
            rows,
            _search: None,
            _subs: subs,
        }
    }

    pub fn focus(&self, window: &mut Window, cx: &App) {
        self.input.read(cx).focus(window);
    }

    pub fn is_branch_picker(&self) -> bool {
        self.branch_scope
    }

    /// Opened to search for `words` (text selected in a reply): the field holds them, selected,
    /// so that what is typed next replaces them, and the results follow.
    pub fn search_for(&mut self, words: &str, cx: &mut Context<Self>) {
        self.input.update(cx, |i, cx| {
            i.set_text(words, cx);
            i.select_text(cx);
        });
        self.filter(cx);
    }

    fn filter(&mut self, cx: &mut Context<Self>) {
        let text = self.input.read(cx).text().trim().to_string();
        if text == self.searched {
            return;
        }
        // A query that starts with `/` lists the field's commands its first word names, in the
        // field's order, and nothing else (`alpaa_engine::slash::in_palette`).
        if !self.branch_scope
            && let Some((cmds, _)) = alpaa_engine::slash::in_palette(&text)
        {
            let at = |cmd| {
                self.entries[..self.listed]
                    .iter()
                    .position(|e| matches!(e.does, Does::Slash(c) if c == cmd))
            };
            self.shown = cmds.into_iter().filter_map(at).collect();
            self.search(String::new(), cx);
            self.searched = text;
            self.rebuild(true, cx);
            return;
        }
        // Case and accents aside, as the messages are matched.
        let words: Vec<String> = text.split_whitespace().map(fold).collect();
        self.shown = self.entries[..self.listed]
            .iter()
            .enumerate()
            .filter(|(_, e)| !(words.is_empty() && e.found_only))
            .filter(|(_, e)| !matches!(e.does, Does::Slash(_)))
            .filter(|(_, e)| words.iter().all(|w| e.key.contains(w.as_str())))
            .map(|(k, _)| k)
            .collect();
        // Found by its label or its value first, by a setting's other words after: "light"
        // gives the light theme first, not the theme's first value.
        let strong = |k: &usize| {
            words
                .iter()
                .all(|w| self.entries[*k].strong.contains(w.as_str()))
        };
        self.shown.sort_by_key(|k| !strong(k));
        if self.branch_scope {
            self.searched = text;
        } else {
            self.search(text, cx);
        }
        self.rebuild(true, cx);
    }

    /// Searches the messages once typing pauses, then again while the index catches up. What is
    /// shown stays until the answer replaces it: the list never empties and fills again at each
    /// key.
    fn search(&mut self, text: String, cx: &mut Context<Self>) {
        self.searched = text.clone();
        self.current = false;
        if !searchable(&text) {
            self.hits.clear();
            self.answered = false;
            self.current = true;
            self.partial = false;
            self._search = None;
            return;
        }
        let engine = self.model.read(cx).engine.clone();
        self._search = Some(cx.spawn(async move |this, cx| {
            let mut wait = PAUSE;
            loop {
                cx.background_executor().timer(wait).await;
                let found = engine.search(&text, HITS).await;
                let partial = found.partial;
                let shown = this.update(cx, |p, cx| {
                    p.hits = found.hits;
                    p.partial = found.partial;
                    p.answered = true;
                    p.current = true;
                    p.rebuild(false, cx);
                    if std::mem::take(&mut p.submit) {
                        p.choose(p.selected, cx);
                    }
                });
                if shown.is_err() || !partial {
                    return;
                }
                wait = AGAIN;
            }
        }));
    }

    /// The rows from the entries shown and the hits. `fresh`: the text changed, the selection
    /// goes back to the first row; else (hits came) the entries keep their place, and the row
    /// selected too if it is one of them.
    fn rebuild(&mut self, fresh: bool, cx: &mut Context<Self>) {
        let offered: &[usize] = if self.searched.is_empty() {
            &self.suggested
        } else {
            &[]
        };
        let mut rows = rows_of(offered, &self.shown);
        let entries = rows.len();
        if !self.hits.is_empty() {
            rows.push(Row::Messages);
            rows.extend((0..self.hits.len()).map(Row::Hit));
        } else if self.answered && self.partial {
            rows.push(Row::Messages);
            rows.push(Row::Indexing);
        }
        let keep = !fresh && matches!(self.rows.get(self.selected), Some(Row::Entry(_)));
        if fresh {
            self.list.reset(rows.len());
        } else {
            // Only what follows the entries changed: the scroll stays where it is.
            self.list.splice(
                entries.min(self.rows.len())..self.rows.len(),
                rows.len() - entries,
            );
        }
        self.rows = rows;
        if !keep {
            // The first row that can be chosen, the list at its top: the section's title stays
            // in view above a first hit.
            self.selected = (0..self.rows.len())
                .find(|&k| self.selectable(k))
                .unwrap_or(0);
            self.list.scroll_to(ListOffset {
                item_ix: 0,
                offset_in_item: Pixels::ZERO,
            });
        }
        cx.notify();
    }

    fn selectable(&self, k: usize) -> bool {
        match self.rows.get(k) {
            Some(Row::Entry(i)) => self.entries.get(*i).is_some_and(
                |e| !matches!(&e.does, Does::OpenBranch(b) if b.status.activity.is_none()),
            ),
            Some(row) => row.selectable(),
            None => false,
        }
    }

    fn select(&mut self, k: usize, cx: &mut Context<Self>) {
        self.selected = k.min(self.rows.len().saturating_sub(1));
        // Only scrolls when the row is out of view; the section's title shows with its first hit.
        if self.selected > 0
            && matches!(
                self.rows[self.selected - 1],
                Row::Messages | Row::Suggested | Row::Everything
            )
        {
            self.list.scroll_to_reveal_item(self.selected - 1);
        }
        self.list.scroll_to_reveal_item(self.selected);
        cx.notify();
    }

    /// The next row that can be chosen, down or up; stays put at the ends.
    fn step(&mut self, down: bool, cx: &mut Context<Self>) {
        let next = if down {
            (self.selected + 1..self.rows.len()).find(|&k| self.selectable(k))
        } else {
            (0..self.selected).rev().find(|&k| self.selectable(k))
        };
        if let Some(k) = next {
            self.select(k, cx);
        }
    }

    /// Page Up, Page Down, and Cmd/Ctrl+Home and End: a page of rows, or either end.
    fn jump(&mut self, m: crate::list_moves::Move, cx: &mut Context<Self>) {
        let shown = self.list.viewport_bounds().size.height;
        let rows = &self.rows;
        // Each row as tall as it is drawn: a message found takes two lines.
        let height = |k: usize| rows[k].height();
        let to = crate::list_moves::moved(self.selected, rows.len(), shown, height, m, |k| {
            self.selectable(k)
        });
        if let Some(k) = to {
            self.select(k, cx);
        }
    }

    /// Enter: the row selected. A message found for the text before is not what was asked for:
    /// the choice waits for the answer to the text as it is (a moment).
    fn submit(&mut self, cx: &mut Context<Self>) {
        let entry = matches!(self.rows.get(self.selected), Some(Row::Entry(_)));
        if !self.current && !entry {
            self.submit = true;
            return;
        }
        self.choose(self.selected, cx);
    }

    fn choose(&mut self, k: usize, cx: &mut Context<Self>) {
        if !self.selectable(k) {
            return;
        }
        match self.rows.get(k) {
            Some(&Row::Entry(i)) => {
                let Some(e) = self.entries.get(i) else { return };
                let event = event::of(&e.does, self.input.read(cx).text());
                cx.emit(event);
            }
            Some(&Row::Hit(h)) => {
                let Some(hit) = self.hits.get(h) else { return };
                let (id, index) = (hit.conversation.clone(), hit.index);
                let words = self.searched.clone();
                // The conversation opens on the message found.
                self.model.update(cx, |m, cx| m.reveal(&id, index, cx));
                cx.emit(PaletteEvent::Found { id, index, words });
            }
            _ => {}
        }
    }

    fn trash_branch(&self, entry: usize, cx: &mut Context<Self>) {
        if let Some(Does::OpenBranch(branch)) = self.entries.get(entry).map(|e| &e.does)
            && branch.status.activity.is_some()
        {
            // Owned: the workspace uses the id after it closes the picker.
            cx.emit(PaletteEvent::TrashBranch(branch.id.clone()));
        }
    }
}

impl Focusable for Palette {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.read(cx).focus_handle(cx)
    }
}

impl Render for Palette {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let count = self.rows.len();
        // Nothing shown yet, but the messages are being searched: no "nothing" before the answer.
        let waiting = count == 0 && !self.answered && self._search.is_some();
        // The list has no height of its own: its rows', up to what the window holds under the
        // search field (the list scrolls beyond).
        let room = window.viewport_size().height - size::PALETTE_TOP - space::S8;
        let field = size::ROW + space::S6;
        let rows_height = self
            .rows
            .iter()
            .map(|r| r.height())
            .fold(space::S2, |a, b| a + b)
            .min(size::PALETTE_HEIGHT.min(room) - field);
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_start()
            .justify_center()
            .pt(size::PALETTE_TOP)
            .when(self.branch_scope, |d| d.px(space::S3))
            .child(
                div()
                    .id("palette")
                    .key_context(if self.branch_scope {
                        "Overlay Palette BranchPicker"
                    } else {
                        "Overlay Palette"
                    })
                    .w(size::PALETTE_WIDTH)
                    .when(self.branch_scope, |d| d.max_w_full())
                    .max_h(size::PALETTE_HEIGHT.min(room))
                    .flex()
                    .flex_col()
                    .rounded(radius::LG)
                    .bg(theme.bg_raised)
                    .shadow(theme.floating_shadow())
                    .occlude()
                    .on_action(cx.listener(|this, _: &SelectNextItem, _, cx| this.step(true, cx)))
                    .on_action(cx.listener(|this, _: &TrashBranch, _, cx| {
                        if let Some(&Row::Entry(i)) = this.rows.get(this.selected) {
                            this.trash_branch(i, cx);
                        }
                    }))
                    .on_action(
                        cx.listener(|this, _: &SelectPreviousItem, _, cx| this.step(false, cx)),
                    )
                    .on_action(cx.listener(|this, _: &PageUp, _, cx| {
                        this.jump(crate::list_moves::Move::PageUp, cx)
                    }))
                    .on_action(cx.listener(|this, _: &PageDown, _, cx| {
                        this.jump(crate::list_moves::Move::PageDown, cx)
                    }))
                    .on_action(cx.listener(|this, _: &ScrollToStart, _, cx| {
                        this.jump(crate::list_moves::Move::First, cx)
                    }))
                    .on_action(cx.listener(|this, _: &ScrollToEnd, _, cx| {
                        this.jump(crate::list_moves::Move::Last, cx)
                    }))
                    .on_mouse_down_out(cx.listener(|_, _, _, cx| {
                        // A click on its field's context menu, drawn above it, is not one beside.
                        if !alpaa_ui::context_menu_open() {
                            cx.emit(PaletteEvent::Dismiss)
                        }
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(space::S3)
                            .px(space::S4)
                            .py(space::S3)
                            .child(
                                Icon::new(IconName::Search)
                                    .size(IconSize::Md)
                                    .color(theme.text_faint),
                            )
                            .child(div().flex_1().child(self.input.clone())),
                    )
                    .when(!waiting, |d| {
                        d.child(div().h(size::HAIRLINE).bg(theme.bg_active))
                    })
                    .when(count == 0 && !waiting, |d| {
                        d.child(
                            div()
                                .px(space::S4)
                                .py(space::S3)
                                .text_scale(TextSize::Sm)
                                .text_color(theme.text_faint)
                                .child(s::palette_nothing()),
                        )
                    })
                    .when(count > 0, |d| {
                        d.child(
                            // The rows' own box: a middle press there scrolls them, never one
                            // on the field above.
                            div().h(rows_height).autoscroll(&self.list).child(
                                list(
                                    self.list.clone(),
                                    cx.processor(|this: &mut Palette, k: usize, _window, cx| {
                                        this.render_row(k, cx)
                                    }),
                                )
                                .size_full()
                                .p(space::S1),
                            ),
                        )
                    }),
            )
    }
}
