//! A project in the list (`side_rows`): a chevron, its name, how many conversations it holds when
//! closed, and the button that starts a conversation in it, on hover and on the keyboard's cursor.
//! When a conversation inside waits for the user, its name is in bold with a short text ("1
//! waiting"), never a dot (AGENTS.md §4). Open or closed, it stays so (`projects.json`). A pinned
//! project with nothing active is drawn quieter. Its menu and renaming: `project_menu`.

use std::path::{Path, PathBuf};

use alpaa_ui::{
    ActiveTheme, Icon, IconButton, IconName, IconSize, OneLine, StyledExt, TextSize,
    focus::focus_ring, focus_visible, radius, size, space,
};
use gpui::{
    Context, FontWeight, InteractiveElement, IntoElement, MouseButton, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder,
};

use super::Workspace;
use crate::strings as s;

impl Workspace {
    /// Opens project `key` in the list, or closes it.
    pub(super) fn toggle_project(&mut self, key: &Path, cx: &mut Context<Self>) {
        let mut state = self.model.read(cx).projects.state(key);
        state.closed = !state.closed;
        // Owned: the state's setter keeps the key.
        self.set_project_state(key.to_path_buf(), state, cx);
    }

    /// A new conversation in project `key`, linked to its folder.
    pub(super) fn new_in_project(
        &mut self,
        key: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.keep_rename(cx);
        self.close_side(cx);
        self.model
            .update(cx, |m, cx| m.new_conversation_in(vec![key], cx));
        self.page = super::Page::Thread;
        self.follow_pairing(cx);
        self.follow_looking(cx);
        self.composer.read(cx).focus(window, cx);
        cx.notify();
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_project(
        &mut self,
        ix: usize,
        key: PathBuf,
        name: String,
        count: usize,
        open: bool,
        waiting: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let theme = cx.theme().clone();
        // Owned: the cursor's key and the element ids keep it.
        let stop = format!("project:{}", key.display());
        let cursor = self.side_focused(window)
            && focus_visible(cx)
            && self.side_cursor.as_deref() == Some(stop.as_str());
        let group: SharedString = format!("side-{stop}").into();
        let said = s::project_waiting(waiting);
        // A pinned project with nothing active: kept at hand, quieter.
        let quiet = count == 0;
        // Its name as a field, while it is renamed (a handle to the field, not a copy of it).
        let field = self
            .project_rename
            .as_ref()
            .filter(|(k, ..)| *k == key)
            .map(|(_, field, _)| field.clone());
        // While its name is a field, a click is the field's: the row neither folds nor opens a
        // menu.
        let renaming = field.is_some();
        let menu = self
            .row_menu
            .as_ref()
            .filter(|m| m.root == stop && !m.menu.at_pointer())
            .map(|m| m.menu.render());
        // Shared by the row's click, its right click and its button's: the project they act on
        // (a short path, copied once per row drawn).
        let (fold_key, menu_key, new_key) = (key.clone(), key.clone(), key);
        div()
            .px(space::S2)
            .pt(if ix == 0 { space::S2 } else { space::S1 })
            .child(
                div()
                    .id(SharedString::from(stop))
                    .group(group.clone())
                    .relative()
                    .flex()
                    .items_center()
                    .gap(space::S2)
                    .h(size::ROW)
                    .pl(space::S3)
                    .pr(space::S1)
                    .rounded(radius::MD)
                    .cursor_pointer()
                    .text_scale(TextSize::Md)
                    .text_color(theme.text_muted)
                    .hover(|d| d.bg(theme.bg_hover).text_color(theme.text))
                    .child(
                        // Nothing to show under a quiet one: drawn closed.
                        Icon::new(if open && !quiet {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronRight
                        })
                        .size(IconSize::Sm)
                        .color(theme.text_faint),
                    )
                    .when(quiet, |d| d.text_color(theme.text_faint))
                    .child(match field {
                        // The name's own place, on a surface: nothing beside it moves.
                        Some(field) => div()
                            .flex_1()
                            .min_w_0()
                            .px(space::S1)
                            .rounded(radius::SM)
                            .bg(theme.bg_surface)
                            .text_color(theme.text)
                            .child(field)
                            .into_any_element(),
                        None => div()
                            .flex()
                            .flex_1()
                            .min_w_0()
                            .when(said.is_some(), |d| {
                                d.font_weight(FontWeight::SEMIBOLD).text_color(theme.text)
                            })
                            .child(OneLine::new(name))
                            .into_any_element(),
                    })
                    .children(said.map(|said| {
                        div()
                            .flex_none()
                            .text_scale(TextSize::Xs)
                            .text_color(theme.text_muted)
                            .child(said)
                    }))
                    .when(!open && !quiet, |d| {
                        d.child(
                            div()
                                .flex_none()
                                .text_scale(TextSize::Xs)
                                .text_color(theme.text_faint)
                                .child(count.to_string()),
                        )
                    })
                    // Folded, with none waiting: the most important mark of its conversations, after its
                    // count (read as its own, never as "1 finished").
                    .children(
                        (!open && waiting == 0)
                            .then(|| self.project_mark(ix, cx))
                            .flatten(),
                    )
                    .child(
                        IconButton::new(
                            SharedString::from(format!("side-new-{}", new_key.display())),
                            IconName::Plus,
                            s::project_new_conversation(),
                        )
                        .reveal_on_hover(group)
                        .revealed(cursor)
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                cx.stop_propagation();
                                // Copied: the new conversation owns its folder.
                                this.new_in_project(new_key.clone(), window, cx)
                            },
                        )),
                    )
                    .when(cursor, |d| d.child(focus_ring(radius::MD, cx)))
                    // A right click: the project's menu, as Shift+F10 opens it on the cursor.
                    .when(!renaming, |d| {
                        d.on_mouse_down(
                            MouseButton::Right,
                            cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                                cx.stop_propagation();
                                // The pointer leads: no ring on what the menu gives back.
                                alpaa_ui::focus::note_pointer(window, cx);
                                // Copied: the menu's items own the project they act on.
                                this.open_project_menu(
                                    menu_key.clone(),
                                    Some(event.position),
                                    window,
                                    cx,
                                )
                            }),
                        )
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.toggle_project(&fold_key, cx)),
                        )
                    })
                    // Opened by the keyboard: under the row (at the pointer, the list draws it).
                    .when_some(menu, |d, menu| {
                        d.child(
                            div()
                                .absolute()
                                .top_full()
                                .right_0()
                                .w(size::MENU_WIDTH)
                                .child(menu),
                        )
                    }),
            )
            .into_any_element()
    }
}
