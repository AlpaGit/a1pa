//! The commit message a quick model writes (`alpaa_engine::commit_msg`), in the commit field:
//! asked from the field's sparkle button (on hover and focus), its key, the palette, or a Commit
//! with an empty field, which writes the message first and leaves it to the user to commit. It
//! streams into the field; typing stops it and keeps what was typed, so does Escape or the
//! button's Stop. A failure that needs the user says so in a line above the field, which stays
//! theirs to type in.

use std::path::PathBuf;

use alpaa_engine::git::{Draft, Failure, Probe};
use alpaa_ui::{
    ActiveTheme, Button, Icon, IconButton, IconName, IconSize, StyledExt, TextAreaEvent, TextSize,
    radius, space,
};
use gpui::{
    AnyElement, App, Context, Focusable, InteractiveElement, IntoElement, ParentElement, Styled,
    Window, div, prelude::FluentBuilder,
};

use super::GitPanel;
use crate::model::writing;
use crate::strings as s;

/// The keys that ask for a commit message, as the keymap binds them.
pub const WRITE_MESSAGE_KEYS: &str = "secondary-shift-i";

const FIELD_GROUP: &str = "git-commit-field";

impl GitPanel {
    /// The draft of the folder shown.
    fn draft(&self, cx: &App) -> Option<Draft> {
        self.model.read(cx).repo().and_then(|r| r.draft.clone())
    }

    /// A message is being written into the field.
    pub fn writing_message(&self, cx: &App) -> bool {
        self.streaming.is_some() && self.draft(cx).as_ref().is_some_and(writing)
    }

    /// What the main button says while the message is written.
    pub(super) fn writing_label(&self, cx: &App) -> &'static str {
        match self.draft(cx) {
            Some(Draft::Retrying) => s::git_write_retrying(),
            _ => s::git_writing(),
        }
    }

    /// A model may write the message: the field is empty, or holds the last one written as it
    /// came (a new one never replaces what the user typed).
    fn may_write(&self, cx: &App) -> bool {
        let text = self.message.read(cx).text();
        text.trim().is_empty() || self.written.as_deref() == Some(text)
    }

    /// Some connector can write a commit message now.
    pub(super) fn can_write(&self, cx: &App) -> bool {
        let m = self.model.read(cx);
        m.engine.can_write_commit_message(m.current.as_deref())
    }

    /// Asks a quick model for the message of the folder shown, when there are changes to commit.
    pub fn write_message(&mut self, cx: &mut Context<Self>) {
        let has_changes = matches!(
            self.model.read(cx).repo().and_then(|r| r.probe.as_ref()),
            Some(Probe::Repo(st)) if !st.changes.is_empty()
        );
        if !has_changes || self.writing_message(cx) {
            return;
        }
        // Never over what the user typed: asked anyway, it says why nothing comes.
        if !self.may_write(cx) {
            self.kept_typed = true;
            cx.notify();
            return;
        }
        self.streaming = self.shown.clone();
        self.model.update(cx, |m, cx| m.write_commit_message(cx));
        cx.notify();
    }

    /// Stops the message being written; what streamed stays in the field.
    pub fn stop_message(&mut self, cx: &mut Context<Self>) {
        if self.streaming.take().is_some() {
            self.stopped_at = Some(std::time::Instant::now());
            self.model.update(cx, |m, cx| m.stop_commit_message(cx));
            cx.notify();
        }
    }

    /// The field's own events: typing stops the message being written (what the user typed
    /// stays), so does Escape; and conflicts being resolved (what is resolved stays).
    pub(super) fn on_field(&mut self, ev: &TextAreaEvent, cx: &mut Context<Self>) {
        if matches!(ev, TextAreaEvent::Changed | TextAreaEvent::Cancel) && self.resolving(cx) {
            self.stop_resolving(cx);
        }
        match ev {
            TextAreaEvent::Changed | TextAreaEvent::Cancel if self.streaming.is_some() => {
                self.stop_message(cx);
            }
            TextAreaEvent::Changed => {
                self.written = None;
                self.kept_typed = false;
            }
            _ => {}
        }
    }

    /// The draft of a folder changed: what streams goes in the field, while it is the folder
    /// shown and the message is still wanted.
    pub(super) fn on_draft(&mut self, folder: &PathBuf, cx: &mut Context<Self>) {
        if self.streaming.as_ref() != Some(folder) || self.shown.as_ref() != Some(folder) {
            return;
        }
        match self.draft(cx) {
            Some(Draft::Text(text)) => self.fill(text, cx),
            Some(Draft::Done(text)) => {
                self.fill(text, cx);
                self.streaming = None;
            }
            Some(Draft::Failed(_) | Draft::Stopped) => self.streaming = None,
            _ => {}
        }
    }

    fn fill(&mut self, text: String, cx: &mut Context<Self>) {
        self.kept_typed = false;
        // The field takes one copy, `written` the other (to tell it from what the user types).
        self.written = Some(text.clone());
        self.message.update(cx, |m, cx| m.set_text(text, cx));
    }

    /// The commit field, with its button in the corner: Generate (on hover and focus), or Stop
    /// while the message is written. The field keeps room for it, so nothing moves.
    pub(super) fn render_field(&self, window: &Window, cx: &Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let writing = self.writing_message(cx);
        let focused = self.message.read(cx).focus_handle(cx).is_focused(window);
        let button = if writing {
            Some(
                IconButton::new("git-write-stop", IconName::Stop, s::git_write_stop())
                    .shortcut("escape")
                    .on_click(cx.listener(|this, _, _, cx| this.stop_message(cx))),
            )
        } else if self.may_write(cx)
            && self.can_write(cx)
            && self
                .stopped_at
                .is_none_or(|t| t.elapsed() > std::time::Duration::from_millis(600))
        {
            Some(
                IconButton::new("git-write", IconName::Sparkles, s::git_write_message())
                    .shortcut(WRITE_MESSAGE_KEYS)
                    .reveal_on_hover(FIELD_GROUP)
                    .revealed(focused)
                    .on_click(cx.listener(|this, _, _, cx| this.write_message(cx))),
            )
        } else {
            None
        };
        div()
            .group(FIELD_GROUP)
            .relative()
            .pl(space::S3)
            .pr(space::S8)
            .py(space::S2)
            .rounded(radius::MD)
            .bg(theme.bg_surface)
            .child(self.message.clone())
            .when_some(button, |d, b| {
                d.child(div().absolute().top(space::S1).right(space::S1).child(b))
            })
            .into_any_element()
    }

    /// Why the message could not be written, in a line above the field; nothing otherwise.
    pub(super) fn render_message_failure(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let theme = cx.theme();
        if self.kept_typed {
            return Some(
                div()
                    .px(space::S3)
                    .text_scale(TextSize::Xs)
                    .text_color(theme.text_muted)
                    .child(s::git_write_kept())
                    .into_any_element(),
            );
        }
        let Some(Draft::Failed(failure)) = self.draft(cx) else {
            return None;
        };
        let now = chrono::Utc::now().timestamp_millis();
        // What only the user can repair has its action at hand: the settings, where connectors
        // are added, signed in again, or their key changed.
        let settings = matches!(
            failure,
            Failure::NoConnector | Failure::SignedOut(_) | Failure::Credit(_)
        );
        Some(
            div()
                .flex()
                .items_start()
                .gap(space::S2)
                .px(space::S3)
                .text_scale(TextSize::Xs)
                .text_color(theme.text_muted)
                .child(
                    div().pt(space::S1).child(
                        Icon::new(IconName::AlertCircle)
                            .size(IconSize::Sm)
                            .color(theme.text_muted),
                    ),
                )
                .child(div().flex_1().min_w_0().child(failure_line(&failure, now)))
                .when(settings, |d| {
                    d.child(
                        Button::new("git-write-settings", s::settings())
                            .link()
                            .small()
                            .on_click(|_, window, cx| {
                                window.dispatch_action(Box::new(crate::actions::ShowSettings), cx)
                            }),
                    )
                })
                .into_any_element(),
        )
    }
}

/// A failure, in one line for the user.
pub(super) fn failure_line(f: &Failure, now: i64) -> String {
    match f {
        Failure::NoConnector => s::git_write_no_connector().to_string(),
        Failure::Nothing => s::git_write_nothing().to_string(),
        Failure::Limit(Some(at)) if *at > now => {
            s::git_write_limit_in().replace("{in}", &s::duration(at - now))
        }
        Failure::Limit(_) => s::git_write_limit().to_string(),
        Failure::SignedOut(name) => s::git_write_signed_out().replace("{account}", name),
        Failure::Credit(name) => s::git_write_credit().replace("{account}", name),
        Failure::Refused(why) if why.is_empty() => s::git_write_refused_plain().to_string(),
        Failure::Refused(why) => s::git_write_refused().replace("{why}", why),
        Failure::Down | Failure::Cut => s::git_write_down().to_string(),
        Failure::Git(text) => text.clone(),
    }
}
