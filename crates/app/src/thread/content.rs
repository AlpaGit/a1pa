//! What the rows draw from the model: the turn's rows, rendered replies (parsed once, when first
//! drawn), the versions of a message, a quiet line.

use alpaa_ui::{ActiveTheme, Markdown, StyledExt, TextSize};
use gpui::{App, AppContext, Context, Entity, IntoElement, ParentElement, Styled, div};

use super::shape::Shape;
use super::{Row, ThreadView, flash, marks};

impl ThreadView {
    /// What the turn's row shows, from the user's message on.
    pub(super) fn turn_rows(&self, cx: &App) -> Vec<Row> {
        let model = self.model.read(cx);
        let Some(t) = model.thread_of(self.id.as_deref()) else {
            return Vec::new();
        };
        Shape {
            items: &t.items,
            note: marks::waiting(model, self.id.as_deref(), t),
            anchor: self.anchor,
            elsewhere: t.elsewhere,
            live: self.shows_live,
            decisions: self.shows_decisions,
            failure: self.shows_failure,
        }
        .turn()
    }

    /// The rendered reply starting at message `first`: kept from before, else parsed now, once
    /// (only the replies drawn are parsed).
    pub(super) fn markdown(
        &mut self,
        first: u64,
        text: &str,
        cx: &mut Context<Self>,
    ) -> Entity<Markdown> {
        self.rendered(first, text, false, cx)
    }

    /// The user's message starting at `first`, its Markdown drawn as a reply's, its line breaks
    /// kept (`Markdown::message`): its words selected, copied and quoted as a reply's, and a
    /// search's words marked the same way.
    pub(super) fn bubble(
        &mut self,
        first: u64,
        text: &str,
        cx: &mut Context<Self>,
    ) -> Entity<Markdown> {
        self.rendered(first, text, true, cx)
    }

    /// The words of a report of another conversation, the message starting at `first`,
    /// rendered as a reply's, once (`reports`); an action waiting for the user's approval (a
    /// command, a diff) shows as code, never formatted.
    pub(super) fn report_body(
        &mut self,
        first: u64,
        words: &str,
        said: alpaa_engine::subchats::said::Said,
        cx: &mut Context<Self>,
    ) -> Entity<Markdown> {
        if said != alpaa_engine::subchats::said::Said::Waits || self.markdowns.get(first).is_some()
        {
            return self.rendered(first, words, false, cx);
        }
        // A fence longer than any run of backticks in the action.
        let mut run = 0;
        let mut most = 0;
        for c in words.chars() {
            run = if c == '`' { run + 1 } else { 0 };
            most = most.max(run);
        }
        let fence = "`".repeat((most + 1).max(3));
        // Allocated: the fenced source, once per report (the rendering is kept).
        self.rendered(
            first,
            &format!("{fence}\n{}\n{fence}", words.trim()),
            false,
            cx,
        )
    }

    fn rendered(
        &mut self,
        first: u64,
        text: &str,
        message: bool,
        cx: &mut Context<Self>,
    ) -> Entity<Markdown> {
        if let Some(md) = self.markdowns.get(first) {
            return md.clone();
        }
        // The words a search found here, should it open on this reply.
        let marks = self
            .flashing
            .as_ref()
            .filter(|(f, _)| *f == first)
            .map(|(_, words)| flash::highlighter(words));
        // A reply's commands are links where they are known (`commands`): what the conversation
        // offers, as the last change of the list, the connectors or the templates told it.
        let known = self.commands_known().filter(|_| !message);
        let thread = cx.weak_entity();
        let md = cx.new(|cx| {
            // Owned: the rendering keeps its source.
            let mut md = match message {
                true => Markdown::message(text.to_string()),
                false => {
                    Markdown::new(text.to_string()).on_link(super::commands::reply_link(thread))
                }
            };
            if known.is_some() {
                md.set_commands(known, cx);
            }
            if marks.is_some() {
                md.set_highlight(marks, cx);
            }
            md
        });
        self.markdowns.insert(first, md.clone());
        md
    }

    /// The versions of the user's message `first`, found once for each list of conversations.
    pub(super) fn versions_of(&mut self, first: u64) -> Option<(usize, Vec<String>)> {
        let id = self.id.clone()?;
        self.versions
            .entry(first)
            .or_insert_with(|| self.forks.versions(&id, first))
            .clone()
    }

    /// A quiet line among the messages.
    pub(super) fn quiet(line: String, cx: &App) -> gpui::AnyElement {
        div()
            .text_scale(TextSize::Sm)
            .text_color(cx.theme().text_faint)
            .child(line)
            .into_any_element()
    }
}
