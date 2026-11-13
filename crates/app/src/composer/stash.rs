//! Drafts put aside (AGENTS.md §3: what was typed is never lost). Cmd/Ctrl+S takes the draft out
//! of the field and keeps it (`alpaa_engine::stash`, across restarts); in an empty field, it
//! takes back the one put aside, or opens their list when there are several. The palette takes
//! one back too. The list is frozen while it is open, driven from the field like the model
//! picker; a draft thrown away from it (Shift+Delete, or its button) comes back from the notice.

use alpaa_engine::stash::Stashed;
use alpaa_ui::{
    ActiveTheme, IconButton, IconName, OneLine, Popover, StyledExt, TextSize, radius, size, space,
};
use gpui::{
    AnyElement, App, Context, Div, Focusable, InteractiveElement, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder,
};

use super::Composer;
use crate::actions::{ConfirmItem, DropItem, SelectNextItem, SelectPreviousItem};
use crate::strings as s;

/// What the workspace tells of the stash, in its notice.
pub enum StashNews {
    /// The draft was put aside: how to take it back.
    Put,
    /// The draft was put aside for a command now in the field: how to take it back once the
    /// field is empty again.
    PutForCommand,
    /// Nothing is put aside: how to put a draft aside.
    Empty,
    /// One was thrown away from the list: the notice can bring it back.
    Dropped(Stashed),
}

/// Tells what the stash did (the workspace's notice says it).
pub type StashHook = Option<Box<dyn Fn(StashNews, &mut Window, &mut App)>>;

/// The list of the drafts put aside, as it was when it opened, and the one highlighted.
pub(super) struct StashMenu {
    list: Vec<Stashed>,
    sel: usize,
}

/// The key that puts a draft aside and takes it back, as the platform names it: the user's own
/// when the user changed it, None when the user left the action without a key.
pub fn stash_key() -> Option<String> {
    alpaa_ui::shown_keys("secondary-s").map(|k| alpaa_ui::shortcut_text(&k))
}

impl Composer {
    /// Cmd/Ctrl+S: puts the draft aside and empties the field, or takes one back if it is empty.
    /// A message being edited is not a draft: it stays.
    pub(super) fn stash_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.editing.is_some() {
            return;
        }
        let text = self.draft_text(cx);
        if text.trim().is_empty() {
            self.take_back(window, cx);
            return;
        }
        self.put_aside(text, StashNews::Put, window, cx);
    }

    /// Puts draft `text` aside and empties the field; `news` is what the notice says of it.
    pub(super) fn put_aside(
        &mut self,
        text: String,
        news: StashNews,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.model.read(cx).engine.stash(text);
        self.held_back = None;
        self._held_until_pause = None;
        self.input.update(cx, |i, cx| i.set_text(String::new(), cx));
        self.save_draft(cx);
        self.tell(news, window, cx);
        cx.notify();
    }

    /// Takes back a draft put aside: the only one at once, else their list opens.
    pub fn take_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.editing.is_some() {
            return;
        }
        let list = self.model.read(cx).engine.stashed();
        match list.as_slice() {
            [] => self.tell(StashNews::Empty, window, cx),
            [one] => self.restore(one.at, cx),
            _ => {
                // One menu at a time above the field.
                self.close_model_menus(window, cx);
                self.close_mode_menu(window, cx);
                self.recall = None;
                self.goto = None;
                self.stash_menu = Some(StashMenu { list, sel: 0 });
            }
        }
        cx.notify();
    }

    pub(super) fn close_stash(&mut self, cx: &mut Context<Self>) {
        if self.stash_menu.take().is_some() {
            cx.notify();
        }
    }

    /// The draft put aside at `at`, back in the field after what it holds.
    fn restore(&mut self, at: i64, cx: &mut Context<Self>) {
        self.stash_menu = None;
        let Some(back) = self.model.read(cx).engine.unstash(at) else {
            return;
        };
        // After what the field holds, never over it: the rule every interface follows.
        let text = alpaa_engine::history::joined(&self.draft_text(cx), &back);
        self.held_back = None;
        self._held_until_pause = None;
        self.show(text, cx);
        self.save_draft(cx);
        cx.notify();
    }

    /// Throws away the draft put aside at `at`; the notice can bring it back.
    fn drop_stashed(&mut self, at: i64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(text) = self.model.read(cx).engine.unstash(at) else {
            return;
        };
        if let Some(menu) = &mut self.stash_menu {
            menu.list.retain(|d| d.at != at);
            menu.sel = menu.sel.min(menu.list.len().saturating_sub(1));
            if menu.list.is_empty() {
                self.stash_menu = None;
            }
        }
        self.tell(StashNews::Dropped(Stashed { at, text }), window, cx);
        cx.notify();
    }

    fn tell(&self, news: StashNews, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(f) = &self.on_stash {
            f(news, window, cx);
        }
    }

    /// While the list is open, the field's arrows and Enter drive it.
    pub(super) fn stash_keys(&self, d: Div, cx: &mut Context<Self>) -> Div {
        d.on_action(cx.listener(|this, _: &SelectNextItem, _, cx| {
            if let Some(m) = &mut this.stash_menu {
                m.sel = (m.sel + 1).min(m.list.len().saturating_sub(1));
                cx.notify();
            }
        }))
        .on_action(cx.listener(|this, _: &SelectPreviousItem, _, cx| {
            if let Some(m) = &mut this.stash_menu {
                m.sel = m.sel.saturating_sub(1);
                cx.notify();
            }
        }))
        .on_action(cx.listener(|this, _: &ConfirmItem, _, cx| {
            if let Some(at) = this.stash_highlighted() {
                this.restore(at, cx);
            }
        }))
        .on_action(cx.listener(|this, _: &DropItem, window, cx| {
            if let Some(at) = this.stash_highlighted() {
                this.drop_stashed(at, window, cx);
            }
        }))
    }

    fn stash_highlighted(&self) -> Option<i64> {
        let m = self.stash_menu.as_ref()?;
        m.list.get(m.sel).map(|d| d.at)
    }

    pub(super) fn render_stash(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu = self.stash_menu.as_ref()?;
        let theme = cx.theme().clone();
        let now = chrono::Utc::now().timestamp_millis();
        let mut col = Popover::new().width(size::PICKER_WIDTH).child(
            div()
                .px(space::S3)
                .pt(space::S2)
                .pb(space::S1)
                .text_scale(TextSize::Xs)
                .text_color(theme.text_faint)
                .child(s::stashed_title()),
        );
        for (k, d) in menu.list.iter().enumerate() {
            let at = d.at;
            let group = SharedString::from(format!("stash-{at}"));
            let first = d.text.trim().lines().next().unwrap_or_default().to_string();
            let highlighted = k == menu.sel;
            col = col.child(
                div()
                    .id(group.clone())
                    .group(group.clone())
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(space::S2)
                    .h(size::CONTROL_MD)
                    .pl(space::S3)
                    .pr(space::S1)
                    .rounded(radius::SM)
                    .text_scale(TextSize::Md)
                    .text_color(theme.text)
                    .cursor_pointer()
                    .when(highlighted, |d| d.bg(theme.bg_active))
                    .hover(|d| d.bg(theme.bg_hover))
                    .child(div().flex().flex_1().min_w_0().child(OneLine::new(first)))
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(space::S1)
                            .text_scale(TextSize::Xs)
                            .text_color(theme.text_faint)
                            .child(match now - at {
                                ms if ms < 60_000 => s::just_now().to_string(),
                                ms => s::ago().replace("{d}", &s::duration(ms)),
                            })
                            .child(
                                IconButton::new(
                                    SharedString::from(format!("stash-drop-{at}")),
                                    IconName::X,
                                    s::stash_drop(),
                                )
                                .shortcut("shift-delete")
                                .reveal_on_hover(group.clone())
                                .revealed(highlighted)
                                .tab_stop(false)
                                .on_click(cx.listener(
                                    move |this, _, window, cx| {
                                        cx.stop_propagation();
                                        this.drop_stashed(at, window, cx);
                                    },
                                )),
                            ),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| this.restore(at, cx))),
            );
        }
        Some(col.child(div().h(space::S1)).into_any_element())
    }

    /// Under an empty field that has the focus: drafts are put aside, and the key that takes
    /// them back.
    pub(super) fn stash_hint(&self, window: &Window, cx: &App) -> Option<AnyElement> {
        let field = self.input.read(cx);
        if self.editing.is_some()
            || !field.is_empty()
            || !self.focus_handle(cx).is_focused(window)
            || self.model.read(cx).engine.stash_count() == 0
        {
            return None;
        }
        Some(
            div()
                .when_some(stash_key(), |d, key| {
                    d.child(s::stashed_hint().replace("{key}", &key))
                })
                .into_any_element(),
        )
    }
}
