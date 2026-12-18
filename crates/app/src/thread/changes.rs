//! What a turn's steps changed in its folders, each change under the unfolded call that made it:
//! each file, how many lines it gained and lost, and its changes, read from the calls logged
//! (`alpaa_engine::changes`). Nothing shows for a call that changed nothing. A file's lines are selected, copied
//! and quoted as a reply's text is, their signs left out.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use alpaa_engine::activity::unfold::{self, changed};
use alpaa_engine::changes::Mark;
use alpaa_ui::{ActiveTheme, Markdown, OneLine, StyledExt, TextSize, radius, space};
use gpui::{
    AnyElement, AppContext, Context, Entity, IntoElement, ParentElement, SharedString, Styled, div,
    prelude::FluentBuilder,
};

use super::ThreadView;
use crate::strings as s;

/// The files the steps unfolded changed, by their first message, with the last message they
/// were read to; inside the view (drawn from `&self`), on its thread alone.
pub(super) type Cache = RefCell<HashMap<u64, (u64, Rc<[Shown]>)>>;

/// A file changed, ready to draw: its texts made once, when its calls are read.
pub(super) struct Shown {
    /// The call that made it, by its place among the steps' calls.
    call: usize,
    path: SharedString,
    /// The lines gained and lost, as drawn ("+3", "−1"); None for none.
    added: Option<SharedString>,
    removed: Option<SharedString>,
    /// Its changed lines, drawn by the text that holds what is selected in them.
    lines: Entity<Markdown>,
    /// None of its lines fit in the turn's share: no block, its counts and what is left out.
    bare: bool,
    /// What says the lines left out, past the file's or the turn's share.
    more: Option<SharedString>,
}

/// The sign a line starts with in the text `Markdown::changes` reads.
fn sign(mark: Mark) -> char {
    match mark {
        Mark::Added => '+',
        Mark::Removed => '-',
        Mark::Kept => ' ',
    }
}

impl ThreadView {
    /// Whether `md` draws a text of a turn's steps here: a call's details, a file's changed
    /// lines.
    pub(super) fn steps_hold(&self, md: &Entity<Markdown>) -> bool {
        self.tool_details.borrow().values().any(|(_, m)| m == md)
            || self
                .step_changes
                .borrow()
                .values()
                .any(|(_, files)| files.iter().any(|f| f.lines == *md))
    }

    /// Whether `md` draws the lines of a file the steps starting at `first` changed.
    pub(super) fn step_changes_hold(&self, first: u64, md: &Entity<Markdown>) -> bool {
        self.step_changes
            .borrow()
            .get(&first)
            .is_some_and(|(_, files)| files.iter().any(|f| f.lines == *md))
    }

    /// The files the steps `first..=last` changed, call by call: read again only when a call
    /// came since, once for all their calls (`call_changes` draws each call's own).
    pub(super) fn shown_changes(
        &self,
        first: u64,
        last: u64,
        cx: &mut Context<Self>,
    ) -> Rc<[Shown]> {
        // The files drawn until now, if any (a share of the list, not a copy).
        let before = match self.step_changes.borrow().get(&first) {
            Some((end, files)) if *end == last => return Rc::clone(files),
            Some((_, files)) => Some(Rc::clone(files)),
            None => None,
        };
        let files: Rc<[Shown]> = self
            .read_changes(first, last, cx)
            .into_iter()
            .map(|f| {
                // Owned by the text that draws them: the lines as `Markdown::changes` reads
                // them, built once per reading of the calls.
                let mut source =
                    String::with_capacity(f.lines.iter().map(|l| l.text.len() + 2).sum());
                for l in &f.lines {
                    source.push(sign(l.mark));
                    source.push_str(&l.text);
                    source.push('\n');
                }
                // A change drawn before keeps its text, and with it what is selected there: the
                // same call's change of the same file (a result that comes late puts its call's
                // changes before those of calls answered first).
                let was = before.as_deref().and_then(|b| {
                    b.iter()
                        .find(|was| was.call == f.call && was.path.as_ref() == f.path.as_str())
                });
                let lines = match was {
                    Some(was) => {
                        was.lines.update(cx, |md, cx| md.set_source(source, cx));
                        // A second handle to the same text, not a copy of it.
                        was.lines.clone()
                    }
                    None => cx.new(|_| Markdown::changes(source)),
                };
                Shown {
                    call: f.call,
                    // The path moves in; the counts as drawn, made once.
                    path: f.path.into(),
                    added: (f.added > 0).then(|| format!("+{}", f.added).into()),
                    removed: (f.removed > 0).then(|| format!("\u{2212}{}", f.removed).into()),
                    more: (f.more > 0)
                        .then(|| s::changes_more().replace("{n}", &f.more.to_string()).into()),
                    bare: f.lines.is_empty(),
                    lines,
                }
            })
            .collect();
        self.step_changes
            .borrow_mut()
            .insert(first, (last, Rc::clone(&files)));
        files
    }

    /// The files the steps changed, as read from their calls (`alpaa_engine::activity::unfold`).
    fn read_changes(&self, first: u64, last: u64, cx: &Context<Self>) -> Vec<unfold::Shown> {
        let model = self.model.read(cx);
        let Some(thread) = model.thread_of(self.id.as_deref()) else {
            return Vec::new();
        };
        // The conversation's folders, borrowed: a path in one of them is shown from it.
        let folders = self
            .id
            .as_ref()
            .and_then(|id| model.meta(id))
            .map_or(&[][..], |m| &m.folders[..]);
        changed(thread.roots.range(first..=last).map(|(_, r)| r), folders)
    }

    /// What the call `n` of the steps changed (`files`: all of theirs), under its line; None
    /// when it changed nothing.
    pub(super) fn call_changes(
        &self,
        files: &[Shown],
        n: usize,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        // Files stay in the order of their calls: the call's own are side by side.
        let from = files.partition_point(|f| f.call < n);
        let to = files.partition_point(|f| f.call <= n);
        let files = &files[from..to];
        if files.is_empty() {
            return None;
        }
        let theme = cx.theme();
        // The call's line names its one file already: only a call that changed several names
        // each.
        let named = files.len() > 1;
        let file =
            |f: &Shown| {
                // Shares of the texts made when the calls were read: no copy per frame.
                div()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(space::S1)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(space::S2)
                            .font_family(theme.font_mono.clone())
                            .text_scale(TextSize::Xs)
                            .text_color(theme.text_muted)
                            .when(named, |d| d.child(OneLine::new(f.path.clone()).keep_end()))
                            .children(f.added.clone().map(|added| {
                                div().flex_none().text_color(theme.success).child(added)
                            }))
                            .children(f.removed.clone().map(|removed| {
                                div().flex_none().text_color(theme.danger).child(removed)
                            })),
                    )
                    // A change none of whose lines fit says only how many are left out.
                    .when(f.bare, |d| {
                        d.children(f.more.clone().map(|more| {
                            div()
                                .font_family(theme.font_mono.clone())
                                .text_scale(TextSize::Xs)
                                .text_color(theme.text_faint)
                                .child(more)
                        }))
                    })
                    .when(!f.bare, |d| {
                        d.child(
                            div()
                                .w_full()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .px(space::S3)
                                .py(space::S2)
                                .rounded(radius::SM)
                                .bg(theme.code_bg)
                                .font_family(theme.font_mono.clone())
                                .text_scale(TextSize::Xs)
                                // A handle to the text that draws the lines, not a copy of them.
                                .child(f.lines.clone())
                                .children(f.more.clone().map(|more| {
                                    div().pt(space::S1).text_color(theme.text_faint).child(more)
                                })),
                        )
                    })
            };
        Some(
            div()
                .w_full()
                .min_w_0()
                .pl(space::S6)
                .pr(space::S4)
                .py(space::S2)
                .flex()
                .flex_col()
                .gap(space::S3)
                .children(files.iter().map(file))
                .into_any_element(),
        )
    }
}
