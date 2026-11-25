//! The conversation list's frame: its top (hide, search, new), the rows (`sidebar`), its keys
//! (`side_keys`) and its foot (`side_foot`).

use alpaa_ui::scrollbar::Scrollbars;
use alpaa_ui::{ActiveTheme, Autoscroll, IconButton, IconName, StyledExt, TextSize, size, space};
use gpui::{
    Context, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled,
    div, list, prelude::FluentBuilder,
};

use super::Workspace;
use super::chrome::MovesWindow;
use crate::actions::{
    CollapseItem, ConfirmItem, ContextMenu, ExpandItem, NewConversation, PageDown, PageUp,
    RenameConversation, ScrollToEnd, ScrollToStart, SelectNextItem, SelectPreviousItem,
    TrashConversation,
};
use crate::strings as s;

impl Workspace {
    pub(super) fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let empty = self.side_rows.is_empty();
        div()
            // A row's menu opened at the pointer: here, not in its row, which the list stops
            // drawing once it scrolls out of view.
            .children(
                self.row_menu
                    .as_ref()
                    .filter(|m| m.menu.at_pointer())
                    .map(|m| m.menu.render()),
            )
            .track_focus(&self.zones.list)
            .relative()
            .w(self.list_width())
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .bg(theme.bg_sidebar)
            .child(
                div()
                    .id("sidebar-top")
                    .h(size::TITLEBAR)
                    .flex_none()
                    .flex()
                    .items_center()
                    .px(space::S3)
                    .child(
                        IconButton::new("hide-sidebar", IconName::PanelLeft, s::toggle_sidebar())
                            .hint_beside(true)
                            .shortcut("secondary-b")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.set_sidebar(false, window, cx)
                            })),
                    )
                    // Only the empty space drags the window, so the buttons get their clicks.
                    .child(
                        div()
                            .id("sidebar-drag")
                            .flex_1()
                            .h_full()
                            .moves_window()
                            .on_drop(cx.listener(|this, paths: &gpui::ExternalPaths, w, cx| {
                                // Copied: the paths are the drop's, read on another thread.
                                this.drop_files(paths.paths().to_vec(), w, cx)
                            })),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(space::S1)
                            .child(
                                IconButton::new("search", IconName::Search, s::search())
                                    .shortcut("secondary-k")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.open_palette(window, cx)
                                    })),
                            )
                            .child(
                                IconButton::new("new", IconName::Plus, s::create_choice_action())
                                    .menu_open(self.create_choice.is_some())
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.open_create(window, cx)
                                    })),
                            ),
                    ),
            )
            .when(empty, |d| {
                d.child(
                    div().px(space::S2).pt(space::S4).child(
                        div()
                            .px(space::S3)
                            .text_scale(TextSize::Sm)
                            .text_color(theme.text_faint)
                            .child(s::no_conversations()),
                    ),
                )
            })
            .child(
                div()
                    .id("side-list")
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .track_focus(&self.side_focus)
                    .key_context("SideList")
                    // A scroll moves the rows away from their card: it goes.
                    .on_scroll_wheel(cx.listener(|this, _, _, cx| this.close_card(cx)))
                    // So does autoscroll, from its press on (heard before the list's own, which
                    // keeps the press once it starts).
                    .autoscroll(&self.side_list)
                    .scrollbar("side-list-bar", &self.side_list)
                    // The list's width handle lies over its right edge.
                    .clear_of_handles()
                    .on_mouse_down(
                        gpui::MouseButton::Middle,
                        cx.listener(|this, _, _, cx| this.close_card(cx)),
                    )
                    .on_hover(
                        cx.listener(|this, hovered: &bool, _, cx| this.hold_list(*hovered, cx)),
                    )
                    .on_action(cx.listener(|this, _: &SelectNextItem, _, cx| this.side_move(1, cx)))
                    .on_action(
                        cx.listener(|this, _: &SelectPreviousItem, _, cx| this.side_move(-1, cx)),
                    )
                    // A page of rows (the window's Page Up and Down, here the list's), and its
                    // first and last rows (a move as long as the list; a Vec's length always
                    // fits an isize).
                    .on_action(cx.listener(|this, _: &PageUp, _, cx| this.side_jump(-1, cx)))
                    .on_action(cx.listener(|this, _: &PageDown, _, cx| this.side_jump(1, cx)))
                    .on_action(cx.listener(|this, _: &ScrollToStart, _, cx| {
                        this.side_move(-(this.side_rows.len() as isize), cx)
                    }))
                    .on_action(cx.listener(|this, _: &ScrollToEnd, _, cx| {
                        this.side_move(this.side_rows.len() as isize, cx)
                    }))
                    .on_action(
                        cx.listener(|this, _: &crate::actions::OpenBeside, window, cx| {
                            if let Some(id) = this.side_cursor_id(cx) {
                                this.open_beside(&id, None, window, cx)
                            }
                        }),
                    )
                    .on_action(
                        cx.listener(|this, _: &ConfirmItem, window, cx| this.side_open(window, cx)),
                    )
                    .on_action(cx.listener(|this, _: &ExpandItem, _, cx| this.side_fold(true, cx)))
                    .on_action(
                        cx.listener(|this, _: &CollapseItem, _, cx| this.side_fold(false, cx)),
                    )
                    .on_action(cx.listener(|this, _: &RenameConversation, window, cx| {
                        if let Some(key) = this.cursor_project_row(cx) {
                            this.start_project_rename(key, window, cx);
                        } else if let Some(id) = this.side_cursor_id(cx) {
                            this.side_rename(id, window, cx);
                        }
                    }))
                    // Cmd/Ctrl+N here: in the cursor's project, if it is in one.
                    .on_action(cx.listener(|this, _: &NewConversation, window, cx| {
                        this.side_new(window, cx)
                    }))
                    .on_action(
                        cx.listener(|this, _: &TrashConversation, _, cx| this.side_trash(cx)),
                    )
                    .on_action(cx.listener(|this, _: &ContextMenu, window, cx| {
                        this.cursor_row_menu(window, cx)
                    }))
                    .child(
                        list(
                            self.side_list.clone(),
                            cx.processor(|this: &mut Workspace, ix: usize, window, cx| {
                                this.render_side_row(ix, window, cx)
                            }),
                        )
                        .flex_1()
                        .min_h_0()
                        .pb(space::S4),
                    ),
            )
            .child(self.render_side_foot(cx))
            // Last: over the rows' ends, under nothing of the list.
            .child(self.list_split(cx))
    }

    /// Page Up (`dir` -1) or Page Down in the list: the cursor moves by the rows it shows less
    /// one, staying in the list.
    fn side_jump(&mut self, dir: isize, cx: &mut Context<Self>) {
        let shown = self.side_list.viewport_bounds().size.height;
        let rows = crate::list_moves::rows_in(shown, size::SIDE_ROW + space::S1);
        // A handful of rows, far below isize's range.
        let page = rows.saturating_sub(1).max(1) as isize;
        self.side_move(dir * page, cx);
    }
}
