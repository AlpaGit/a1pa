//! `@` at the start of a word (`alpaa_engine::plus::mention`): a list above the field of the
//! other conversations found by what follows it, the most recent first (the arrows move in it,
//! Tab or Enter picks, Escape puts it away while the field keeps its words). The one picked is
//! named in the field (`@Title`) and its key points join the draft as a text file, by the "+"
//! menu's path (`Model::join_context`): the same file twice is joined once (by its content).
//!
//! The offer is read when the field's words or its caret change, never on a frame: its rows stay
//! where they are while another conversation moves up the list (nothing moves under the user).

use std::ops::Range;

use alpaa_engine::plus::context::Shape;
use alpaa_engine::plus::mention::{self, offered};
use alpaa_ui::{
    ActiveTheme, Icon, IconName, IconSize, OneLine, Popover, StyledExt, TextSize, radius, size,
    space,
};
use gpui::{
    AnyElement, App, Context, Div, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder,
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
}

/// An offer, and the field it was read for: read again only when they differ.
struct Kept {
    conv: Option<String>,
    text: String,
    caret: usize,
    found: Option<Found>,
}

/// What the list offers: the bytes of the field a pick replaces, and the conversations found, by
/// id and title.
pub(super) struct Found {
    replaced: Range<usize>,
    rows: Vec<(String, SharedString)>,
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
            let found = offered(&m.list, here, text, caret.end, &joined).map(|o| Found {
                replaced: o.replaced,
                // Copied: the rows outlive the model's borrow (eight short titles at most, read
                // when the field changes).
                rows: o
                    .found
                    .into_iter()
                    .map(|m| (m.id.clone(), SharedString::from(m.title.clone())))
                    .collect(),
            });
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

    /// The field typed: the list starts at its top again, and Escape's words are forgotten once
    /// they are no longer the field's.
    pub(super) fn mention_typed(&mut self, cx: &App) {
        self.mention.sel = 0;
        if self.mention.hidden.as_deref() != Some(self.input.read(cx).text()) {
            self.mention.hidden = None;
        }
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

    /// The conversation on line `at` named in the field in place of the `@` and the word or
    /// mention after it, its key points joined to the draft; the list stays away after.
    fn mention_choose(&mut self, at: usize, cx: &mut Context<Self>) {
        let Some(found) = self.mention_list(cx) else {
            return;
        };
        // Copied: the line picked and the range it replaces leave the offer's borrow.
        let Some((from, title)) = found.rows.get(at).cloned() else {
            return;
        };
        let replaced = found.replaced.clone();
        let after = &self.input.read(cx).text()[replaced.end..];
        let written = mention::written(&title, after);
        self.mention.sel = 0;
        self.input
            .update(cx, |i, cx| i.replace_range(replaced, &written, cx));
        // Owned: the words the list stays away for, as the pick left them.
        self.mention.hidden = Some(self.input.read(cx).text().to_string());
        self.act(cx, |m, cx| m.join_context(&from, Shape::Points, cx));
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
            let n = this.mention_list(cx).map_or(1, |f| f.rows.len().max(1));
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
    /// chosen always among them, the title bar never covered. None: no list now.
    pub(super) fn render_mention(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        // Copied: the rows take their colors while the listeners borrow the context.
        let theme = cx.theme().clone();
        let room = self.room_above();
        let sel = self.mention.sel;
        let found = self.mention_list(cx)?;
        let n = found.rows.len();
        let sel = sel.min(n.saturating_sub(1));
        let room = room.unwrap_or(size::CONTROL_MD * mention::ROWS as f32) - size::TITLEBAR;
        let fit = ((room - space::S2 * 2.) / size::CONTROL_MD).floor().max(1.) as usize;
        let fit = fit.clamp(1, mention::ROWS).min(n.max(1));
        let first = sel.saturating_sub(fit - 1);
        // Copied: the rows shown leave the offer's borrow before their listeners are made
        // (eight short titles at most, the conversation's id shared as its element's).
        let rows: Vec<(String, SharedString)> =
            found.rows.iter().skip(first).take(fit).cloned().collect();
        let mut col = Popover::new().width(size::PICKER_WIDTH);
        for (k, (id, title)) in rows.into_iter().enumerate() {
            let k = first + k;
            col = col.child(
                div()
                    // Its id by the conversation's, never its place.
                    .id(SharedString::from(id))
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
                        Icon::new(IconName::MessageSquare)
                            .size(IconSize::Sm)
                            .color(theme.text_faint),
                    )
                    // Flex: a block holding a line is laid out at no width when measured.
                    .child(div().flex().flex_1().min_w_0().child(OneLine::new(title)))
                    .on_click(cx.listener(move |this, _, _, cx| this.mention_choose(k, cx))),
            );
        }
        Some(col.child(div().h(space::S1)).into_any_element())
    }
}
