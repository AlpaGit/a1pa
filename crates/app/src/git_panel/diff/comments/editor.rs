//! The field a comment is written in, at the page's foot: opened on the lines picked or on a
//! comment, what is typed kept as it is typed, a comment emptied taken out and offered back.

use alpaa_engine::feedback::{Comment, Target, target};
use alpaa_ui::{TextArea, TextAreaEvent, TextSize};
use gpui::{AppContext, Context, ScrollStrategy, Window};

use super::{Editor, Slot, lines_said};
use crate::git_panel::diff::draw::Row;
use crate::git_panel::diff::{Body, DiffEvent, DiffView};
use crate::strings as s;

impl DiffView {
    /// Enter on the line cursor: the comment on its last line opens, else a new one on the lines
    /// picked.
    pub fn comment_cursor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((first, last)) = self.picked() else {
            return;
        };
        let on = self
            .slot_of(last)
            .and_then(|s| match self.slots.get(s + 1) {
                Some(Slot::Comment(n, _)) => Some(*n),
                _ => None,
            });
        match on {
            Some(n) if first == last => self.edit_comment(n, window, cx),
            _ => self.new_comment(first, last, window, cx),
        }
    }

    /// The gutter or the numbers of line row `k`: the lines picked when it is among them, else
    /// that line.
    pub(in crate::git_panel::diff) fn comment_from_gutter(
        &mut self,
        k: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (first, last) = match self.picked() {
            Some((a, b)) if (a..=b).contains(&k) => (a, b),
            _ => {
                self.pick = Some((k, k));
                (k, k)
            }
        };
        self.new_comment(first, last, window, cx);
    }

    /// A field for a new comment on rows `first` to `last` of the lines read.
    pub(super) fn new_comment(
        &mut self,
        first: usize,
        last: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Body::Rows(drawn) = &self.body else {
            return;
        };
        let at = |k: usize| match drawn.rows.get(k) {
            Some(Row::Line { at, .. }) => Some(*at),
            _ => None,
        };
        let (Some(a), Some(b), Some(diff)) = (at(first), at(last), self.last.as_ref()) else {
            return;
        };
        let Some(t) = target(&diff.rows, a, b) else {
            return;
        };
        self.open_editor(None, t, "", window, cx);
        // The lines commented stay in view over the field.
        if let Some(slot) = self.slot_of(last) {
            self.scroll.scroll_to_item(slot, ScrollStrategy::Center);
        }
    }

    /// The field over comment `n`, its words in it.
    pub(in crate::git_panel::diff) fn edit_comment(
        &mut self,
        n: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((conv, ..)) = self.commented() else {
            return;
        };
        let Some(c) = self.model.read(cx).comments(conv).iter().find(|c| c.n == n) else {
            return;
        };
        // Copied: the field keeps where it goes while the comment may change.
        let t = Target {
            file: Some(c.path.clone()),
            part: c.part,
            side: c.side,
            from: c.from,
            to: c.to,
            passage: c.passage.clone(),
        };
        // Copied: the field starts from the words, and keeps them to offer back if emptied.
        let body = c.body.clone();
        self.open_editor(Some(n), t, &body, window, cx);
    }

    pub(super) fn open_editor(
        &mut self,
        n: Option<u32>,
        target: Target,
        body: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A field open over another closes it first: its words are kept already.
        self.take_editor(cx);
        let Some((conv, root, path)) = self.commented() else {
            return;
        };
        // Owned: the field keeps where it goes while the page may show another file. A file of
        // a new folder is its own path.
        let (conv, root) = (conv.to_string(), root.to_path_buf());
        let path = target.file.clone().unwrap_or_else(|| path.to_string());
        let field = cx.new(|cx| {
            let mut f = TextArea::new(window, cx)
                .placeholder_fn(s::comment_placeholder)
                .min_lines(2)
                .max_lines(8)
                .submit_on_enter(true)
                .text_size(TextSize::Md);
            f.set_text(body, cx);
            f
        });
        let sub = cx.subscribe(
            &field,
            |this: &mut DiffView, _, ev: &TextAreaEvent, cx| match ev {
                TextAreaEvent::Changed => this.keep_typed(cx),
                TextAreaEvent::Submit | TextAreaEvent::Cancel => this.close_editor(cx),
                _ => {}
            },
        );
        field.read(cx).focus(window);
        let file = path.rsplit('/').next().unwrap_or(&path);
        // Allocated: the head's words, once per field opened.
        let head = s::comment_head()
            .replace("{lines}", &lines_said(target.side, target.from, target.to))
            .replace("{file}", file);
        self.editor = Some(Editor {
            field,
            conv,
            root,
            path,
            n,
            // Owned: offered back if the comment is emptied.
            before: n.map(|_| body.to_string()),
            target,
            head: head.into(),
            _sub: sub,
        });
        cx.notify();
    }

    /// What the field holds kept in the draft as it is typed: the comment made with its first
    /// word, its words kept at each change.
    pub(super) fn keep_typed(&mut self, cx: &mut Context<Self>) {
        let Some(ed) = self.editor.as_mut() else {
            return;
        };
        // Owned: the model keeps the words.
        let words = ed.field.read(cx).text().trim().to_string();
        match ed.n {
            Some(n) => {
                let conv = &ed.conv;
                self.model
                    .update(cx, |m, cx| m.edit_comment(conv, n, words, cx));
            }
            None if words.is_empty() => {}
            None => {
                let t = &ed.target;
                let comment = Comment {
                    n: 0,
                    // Copied: the draft keeps them; the field keeps its own while it is open.
                    root: ed.root.clone(),
                    path: ed.path.clone(),
                    part: t.part,
                    side: t.side,
                    from: t.from,
                    to: t.to,
                    body: words,
                    passage: t.passage.clone(),
                };
                let conv = &ed.conv;
                let n = self
                    .model
                    .update(cx, |m, cx| m.add_comment(conv, comment, cx));
                ed.n = Some(n);
            }
        }
    }

    /// Closes the field (its words are kept already), and the focus goes back to the page.
    pub fn close_editor(&mut self, cx: &mut Context<Self>) {
        if self.editor.is_some() {
            self.take_editor(cx);
            cx.emit(DiffEvent::Unfocus);
        }
    }

    /// Takes the field away: a comment emptied is taken out, offered back with its words before
    /// the edit. The lines picked come back to the cursor's line.
    pub fn take_editor(&mut self, cx: &mut Context<Self>) {
        let Some(ed) = self.editor.take() else {
            return;
        };
        let empty = ed.field.read(cx).text().trim().is_empty();
        if let (true, Some(n)) = (empty, ed.n) {
            self.model
                .update(cx, |m, cx| m.remove_comment(&ed.conv, n, ed.before, cx));
        }
        self.pick = match (self.pick_seen, self.pick) {
            (true, Some((_, head))) => Some((head, head)),
            _ => None,
        };
        cx.notify();
    }

    /// Takes the comment of the field out (its Undo in the notice), and closes it.
    pub(in crate::git_panel::diff) fn remove_edited(&mut self, cx: &mut Context<Self>) {
        let Some(ed) = self.editor.take() else {
            return;
        };
        if let Some(n) = ed.n {
            // The words before an edit come back with Undo, else those typed.
            self.model
                .update(cx, |m, cx| m.remove_comment(&ed.conv, n, ed.before, cx));
        }
        self.pick = None;
        cx.emit(DiffEvent::Unfocus);
        cx.notify();
    }

    /// The field over comment `n` of the draft, whatever file the page shows.
    pub(super) fn edit_any(&mut self, n: u32, window: &mut Window, cx: &mut Context<Self>) {
        let Some((conv, ..)) = self.commented() else {
            return;
        };
        // Copied: the comment as it is, for the field, which keeps its own file.
        let Some(c) = self
            .model
            .read(cx)
            .comments(conv)
            .iter()
            .find(|c| c.n == n)
            .cloned()
        else {
            return;
        };
        let (root, path) = (c.root.clone(), c.path.clone());
        self.edit_comment(n, window, cx);
        if let Some(ed) = self.editor.as_mut() {
            ed.root = root;
            ed.path = path;
        }
    }
}
