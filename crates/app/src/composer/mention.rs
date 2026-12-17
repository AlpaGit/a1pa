//! `@` at the start of a word (`alpaa_engine::plus::mention`): a list above the field of the
//! files of the conversation's folders found by what follows it (`alpaa_engine::plus::files`),
//! then of the other conversations, the most recent first (the arrows move in it, Tab or Enter
//! picks, Escape puts it away while the field keeps its words). A file picked is named in the
//! field (`@src/main.rs`, a range typed in the word kept: `@src/main.rs#20-45`) and, unless a
//! coding agent works in the folders (it reads the file itself, by a path it resolves), joins the
//! draft as a text file named by its path (`Model::join_file`). A conversation picked is named
//! (`@Title`) and its short excerpt joins the draft as a text file, by the "+" menu's path
//! (`Model::join_context`): the same file twice is joined once (by its content).
//!
//! The offer is read when the field's words or its caret change, never on a frame: its rows stay
//! where they are while another conversation moves up the list (nothing moves under the user).
//! The files are read off the UI's thread when the words of the `@` under the caret change; the
//! last answer shows meanwhile only while it answers the start of those words, and never once
//! a space follows them (a mention made stays made). When files arrive, the line chosen stays on
//! what it was.

use std::ops::Range;

use alpaa_engine::plus::context::Shape;
use alpaa_engine::plus::files::{self, Offered};
use alpaa_engine::plus::mention::{self, offered};
use alpaa_ui::{
    ActiveTheme, Icon, IconName, IconSize, OneLine, Popover, StyledExt, TextSize, radius, size,
    space,
};
use gpui::{
    AnyElement, App, Context, Div, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Task, div, prelude::FluentBuilder,
};

use super::Composer;
use crate::actions::{CompleteItem, ConfirmItem, SelectNextItem, SelectPreviousItem};

/// The list's state for the field shown.
#[derive(Default)]
pub(super) struct MentionState {
    /// The line chosen.
    sel: usize,
    /// The field's words when Escape (or a pick) put the list away: it stays away while they do.
    hidden: Option<String>,
    /// The offer as last read, and what it was read for.
    kept: Option<Kept>,
    /// The files found, as last read: for which conversation and which path typed.
    files: Option<(String, String, Offered)>,
    /// The conversation and the path the files were last asked for, and the read under way: an
    /// answer for another is dropped.
    asked: Option<(String, String)>,
    files_read: Option<Task<()>>,
}

/// An offer, and the field it was read for: read again only when they differ.
struct Kept {
    conv: Option<String>,
    text: String,
    caret: usize,
    found: Option<Found>,
}

/// What the list offers: the bytes of the field a pick replaces, the files found (by their path,
/// and as a coding agent's pick writes them) over the conversations found (by id and title), the
/// word after the `@` up to its end (its range included) and where it ends (a file replaces
/// only it, never a title written whole after the `@`), and whether a coding agent reads the
/// files itself.
pub(super) struct Found {
    replaced: Range<usize>,
    word_end: usize,
    files: Vec<(SharedString, SharedString)>,
    rows: Vec<(String, SharedString)>,
    word: String,
    agent: bool,
}

impl Found {
    /// Its lines, the files first.
    fn len(&self) -> usize {
        self.files.len() + self.rows.len()
    }

    /// What line `k` stands for: a file's path or a conversation's id.
    fn key(&self, k: usize) -> Option<&str> {
        match self.files.get(k) {
            Some((path, _)) => Some(path.as_ref()),
            None => self
                .rows
                .get(k - self.files.len())
                .map(|(id, _)| id.as_str()),
        }
    }
}

impl Composer {
    /// The offer for the field as it is now, read again if its words, its caret or its
    /// conversation changed since; None while the field has no focus, or a selection.
    pub(super) fn mention_list(&mut self, cx: &App) -> Option<&Found> {
        // In a room, `@` names a member by its short name: the field keeps it as typed.
        if !self.slash.focused || self.in_room(cx) {
            return None;
        }
        let input = self.input.read(cx);
        let (text, caret) = (input.text(), input.selection());
        if !caret.is_empty() || self.mention.hidden.as_deref() == Some(text) {
            return None;
        }
        let same = self
            .mention
            .kept
            .as_ref()
            .is_some_and(|k| k.caret == caret.end && k.text == text && k.conv == self.draft_of);
        if !same {
            let m = self.model.read(cx);
            let here = self.draft_of.as_deref();
            // Borrowed: the draft's file names, to tell a mention already made.
            let joined: Vec<&str> = here.map_or(Vec::new(), |id| {
                m.files(id).iter().map(|f| f.name.as_str()).collect()
            });
            let at = mention::at(text, caret.end);
            // The files found for the start of these words (nothing once the words are no `@`,
            // or a mention made).
            let files = self.mention.files.as_ref().filter(|(of, asked, _)| {
                Some(of.as_str()) == here
                    && at.as_ref().is_some_and(|a| files::answers(asked, a.query))
            });
            // Shared: each path, once per change of the field (eight at most), and what a
            // coding agent's pick writes.
            let file_rows: Vec<(SharedString, SharedString)> =
                files.map_or(Vec::new(), |(_, _, o)| {
                    o.rows
                        .iter()
                        .zip(&o.written)
                        .map(|(r, w)| {
                            (SharedString::from(r.clone()), SharedString::from(w.clone()))
                        })
                        .collect()
                });
            let agent = files.is_some_and(|(_, _, o)| o.agent);
            let conversations = offered(&m.list, here, text, caret.end, &joined);
            // The word after the `@`, up to its end (a range past the caret included).
            let word_end = at.as_ref().map_or(0, |a| {
                let after = &text[a.end..];
                a.end + after.find(char::is_whitespace).unwrap_or(after.len())
            });
            // Owned: the word, kept with the offer.
            let word = at
                .as_ref()
                .map_or(String::new(), |a| text[a.start + 1..word_end].to_string());
            let found = match (conversations, at) {
                (None, Some(at)) if !file_rows.is_empty() => Some(Found {
                    word,
                    replaced: at.start..word_end,
                    word_end,
                    files: file_rows,
                    rows: Vec::new(),
                    agent,
                }),
                (None, _) => None,
                (Some(o), _) => Some(Found {
                    word,
                    word_end,
                    replaced: o.replaced,
                    files: file_rows,
                    agent,
                    // Copied: the rows outlive the model's borrow (eight short titles at most, read
                    // when the field changes).
                    rows: o
                        .found
                        .into_iter()
                        .map(|m| (m.id.clone(), SharedString::from(m.title.clone())))
                        .collect(),
                }),
            };
            self.mention.kept = Some(Kept {
                // Copied: the key the offer is kept for (the field's words, once a change).
                conv: self.draft_of.clone(),
                text: text.to_string(),
                caret: caret.end,
                found,
            });
        }
        self.mention.kept.as_ref()?.found.as_ref()
    }

    /// The field typed: the list starts at its top again, Escape's words are forgotten once they
    /// are no longer the field's, and the files the words after an `@` find are read again.
    pub(super) fn mention_typed(&mut self, cx: &mut Context<Self>) {
        self.mention.sel = 0;
        if self.mention.hidden.as_deref() != Some(self.input.read(cx).text()) {
            self.mention.hidden = None;
        }
        self.read_files(cx);
    }

    /// The files of the conversation's folders that the path typed after the `@` under the caret
    /// finds, read off the UI's thread when it differs from the last asked (a word typed, the
    /// caret on another `@`); an answer for another path is dropped. Nothing in a room, nor for a
    /// conversation with no folder.
    fn read_files(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.draft_of.as_deref() else {
            return;
        };
        if self.in_room(cx) || self.model.read(cx).folders_of(id).is_empty() {
            return;
        }
        let input = self.input.read(cx);
        let Some(at) = mention::at(input.text(), input.selection().end) else {
            return;
        };
        let path = files::path_of(at.query);
        if at.query.contains(char::is_whitespace)
            || self
                .mention
                .asked
                .as_ref()
                .is_some_and(|(of, asked)| of == id && asked == path)
        {
            return;
        }
        // Owned: the conversation and the path the answer is kept for.
        let asked = (id.to_string(), path.to_string());
        let read = self
            .model
            .read(cx)
            .engine
            .files_in(&asked.0, &asked.1, mention::ROWS);
        // Copied: the task checks the answer is still the one asked for.
        self.mention.asked = Some(asked.clone());
        self.mention.files_read = Some(cx.spawn(async move |this, cx| {
            let offered = read.await;
            this.update(cx, |this, cx| {
                if this.mention.asked.as_ref() != Some(&asked) {
                    return;
                }
                // The line chosen stays on what it was, the files coming above it.
                // Owned: its key leaves the offer's borrow.
                let chosen = this
                    .mention
                    .kept
                    .as_ref()
                    .and_then(|k| k.found.as_ref())
                    .and_then(|f| f.key(this.mention.sel))
                    .map(str::to_string);
                let (id, path) = asked;
                this.mention.files = Some((id, path, offered));
                // The rows read again with it.
                this.mention.kept = None;
                let sel = chosen.and_then(|key| {
                    let found = this.mention_list(cx)?;
                    (0..found.len()).find(|&k| found.key(k) == Some(key.as_str()))
                });
                this.mention.sel = sel.unwrap_or(0);
                cx.notify();
            })
            .ok();
        }));
    }

    /// Escape while the list shows: it goes away while the field keeps its words. True: it did.
    pub(super) fn hide_mention(&mut self, cx: &mut Context<Self>) -> bool {
        if self.mention_list(cx).is_none() {
            return false;
        }
        // Owned: the words the list stays away for.
        self.mention.hidden = Some(self.input.read(cx).text().to_string());
        cx.notify();
        true
    }

    /// The line `at` picked: a file or a conversation named in the field in place of the `@` and
    /// the word or mention after it; the list stays away after, its files forgotten.
    fn mention_choose(&mut self, at: usize, cx: &mut Context<Self>) {
        let Some(found) = self.mention_list(cx) else {
            return;
        };
        let replaced = found.replaced.clone();
        if let Some((path, written)) = found.files.get(at) {
            // Copied: the path picked, what an agent's pick writes and the word leave the
            // offer's borrow.
            let (path, written) = (path.to_string(), written.to_string());
            let (word, agent) = (found.word.clone(), found.agent);
            // A file replaces the word after the `@` only.
            let replaced = replaced.start..found.word_end;
            self.mention.files = None;
            self.mention.asked = None;
            let shown = if agent { &written } else { &path };
            return self.file_choose(replaced, &path, shown, &word, agent, cx);
        }
        // Copied: the line picked leaves the offer's borrow.
        let Some((from, title)) = found.rows.get(at - found.files.len()).cloned() else {
            return;
        };
        let after = &self.input.read(cx).text()[replaced.end..];
        let written = mention::written(&title, after);
        self.mention.sel = 0;
        self.mention.files = None;
        self.mention.asked = None;
        self.input
            .update(cx, |i, cx| i.replace_range(replaced, &written, cx));
        // Owned: the words the list stays away for, as the pick left them.
        self.mention.hidden = Some(self.input.read(cx).text().to_string());
        self.act(cx, |m, cx| m.join_context(&from, Shape::Points, cx));
        cx.notify();
    }

    /// The file `path` named in the field in place of `replaced` as `shown` (with the range
    /// typed in the word after the `@`, `word`), and joined to the draft unless a coding agent
    /// reads it itself.
    fn file_choose(
        &mut self,
        replaced: Range<usize>,
        path: &str,
        shown: &str,
        word: &str,
        agent: bool,
        cx: &mut Context<Self>,
    ) {
        let lines = files::named(word).lines;
        let after = &self.input.read(cx).text()[replaced.end..];
        let written = mention::written(&files::spelled(shown, lines), after);
        self.mention.sel = 0;
        self.input
            .update(cx, |i, cx| i.replace_range(replaced, &written, cx));
        // Owned: the words the list stays away for, as the pick left them.
        self.mention.hidden = Some(self.input.read(cx).text().to_string());
        files::note_named(path);
        if !agent {
            self.act(cx, |m, cx| m.join_file(path, lines, cx));
        }
        cx.notify();
    }

    /// The main button while the list shows: what Enter does. True: the list took it.
    pub(super) fn mention_button(&mut self, cx: &mut Context<Self>) -> bool {
        if self.mention_list(cx).is_none() {
            return false;
        }
        self.mention_choose(self.mention.sel, cx);
        true
    }

    /// While the list shows, the field's arrows, Tab and Enter drive it.
    pub(super) fn mention_keys(&self, d: Div, cx: &mut Context<Self>) -> Div {
        let step = |this: &mut Composer, down: bool, cx: &mut Context<Composer>| {
            let n = this.mention_list(cx).map_or(1, |f| f.len().max(1));
            this.mention.sel = match down {
                true => (this.mention.sel + 1) % n,
                false => (this.mention.sel + n - 1) % n,
            };
            cx.notify();
        };
        d.on_action(cx.listener(move |this, _: &SelectNextItem, _, cx| step(this, true, cx)))
            .on_action(
                cx.listener(move |this, _: &SelectPreviousItem, _, cx| step(this, false, cx)),
            )
            .on_action(cx.listener(|this, _: &CompleteItem, _, cx| {
                this.mention_choose(this.mention.sel, cx)
            }))
            .on_action(
                cx.listener(|this, _: &ConfirmItem, _, cx| {
                    this.mention_choose(this.mention.sel, cx)
                }),
            )
    }

    /// The list, floating above the card: as many lines as the room above it holds, the one
    /// chosen always among them, the title bar never covered. None: no list now. The files of the
    /// `@` under the caret are asked for first when it moved to another one.
    pub(super) fn render_mention(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.read_files(cx);
        // Copied: the rows take their colors while the listeners borrow the context.
        let theme = cx.theme().clone();
        let room = self.room_above();
        let sel = self.mention.sel;
        let found = self.mention_list(cx)?;
        let n = found.len();
        let sel = sel.min(n.saturating_sub(1));
        let room = room.unwrap_or(size::CONTROL_MD * mention::ROWS as f32) - size::TITLEBAR;
        let fit = ((room - space::S2 * 2.) / size::CONTROL_MD).floor().max(1.) as usize;
        let fit = fit.clamp(1, mention::ROWS).min(n.max(1));
        let first = sel.saturating_sub(fit - 1);
        // Copied: the rows shown leave the offer's borrow before their listeners are made
        // (sixteen short names at most, a file by its path, a conversation by its id, each
        // shared as its element's id): the files, then the conversations.
        let rows: Vec<(bool, SharedString, SharedString)> = found
            .files
            .iter()
            .map(|(p, _)| (true, SharedString::from(format!("file-{p}")), p.clone()))
            .chain(
                found
                    .rows
                    .iter()
                    .map(|(id, t)| (false, SharedString::from(id.clone()), t.clone())),
            )
            .skip(first)
            .take(fit)
            .collect();
        let mut col = Popover::new().width(size::PICKER_WIDTH);
        for (k, (file, id, title)) in rows.into_iter().enumerate() {
            let k = first + k;
            // A path is told apart by its end: cut at its start.
            let line = match file {
                true => OneLine::new(title).keep_end(),
                false => OneLine::new(title),
            };
            col = col.child(
                div()
                    // Its id by the conversation's or the file's, never its place.
                    .id(id)
                    .flex()
                    .items_center()
                    .gap(space::S3)
                    .h(size::CONTROL_MD)
                    .px(space::S3)
                    .rounded(radius::SM)
                    .text_scale(TextSize::Md)
                    .text_color(theme.text)
                    .cursor_pointer()
                    .when(k == sel, |d| d.bg(theme.bg_active))
                    .hover(|d| d.bg(theme.bg_hover))
                    .child(
                        Icon::new(match file {
                            true => IconName::FileText,
                            false => IconName::MessageSquare,
                        })
                        .size(IconSize::Sm)
                        .color(theme.text_faint),
                    )
                    // Flex: a block holding a line is laid out at no width when measured.
                    .child(div().flex().flex_1().min_w_0().child(line))
                    .on_click(cx.listener(move |this, _, _, cx| this.mention_choose(k, cx))),
            );
        }
        Some(col.child(div().h(space::S1)).into_any_element())
    }
}
