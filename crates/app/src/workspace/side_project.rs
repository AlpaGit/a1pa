//! A project in the list (`side_rows`): its icon (the one the user picked, else the one its folder
//! holds, read off the interface's thread by the engine, `project_icon`; else its name's initial
//! on a neutral box), the chevron in its place on hover and on the keyboard's cursor; its name,
//! in a medium weight, quiet; how many conversations it holds when closed, and the button that
//! starts a conversation in it, on hover and on the cursor. Closed, the most pressing of what it
//! holds sits small on its icon's corner, an icon of the set, never a dot (AGENTS.md §4). Open or
//! closed, it stays so (`projects.json`). A pinned project with nothing active is drawn quieter.
//! Its menu and renaming: `project_menu`.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use alpaa_engine::project_icon::{self, Format};
use alpaa_engine::sections::Urgent;

use alpaa_ui::{
    ActiveTheme, Icon, IconButton, IconName, IconSize, OneLine, StyledExt, TextSize,
    focus::focus_ring, focus_visible, radius, size, space,
};
use gpui::{
    App, Context, FontWeight, InteractiveElement, IntoElement, MouseButton, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder,
};

use super::Workspace;
use super::sidebar::SideRow;
use crate::strings as s;

/// An icon read for a project, as drawn: the pick it was read for (another pick reads again),
/// and the image (none: its initial).
pub(super) type ShownIcon = (Option<String>, Option<Arc<gpui::Image>>);

impl Workspace {
    /// Each project the list shows has its icon asked for once, and again when the user picks
    /// another: read off the interface's thread, kept while the app runs.
    pub(super) fn follow_project_icons(&mut self, cx: &mut Context<Self>) {
        let model = self.model.read(cx);
        // The few projects to ask for, gathered before the asks borrow the workspace.
        let asks: Vec<(PathBuf, Option<String>)> = self
            .side_rows
            .iter()
            .filter_map(|r| match r {
                SideRow::Project { key, .. } => Some(key),
                _ => None,
            })
            .filter_map(|key| {
                let pick = model.projects.state(key).icon;
                let asked = self.project_icons.get(key).is_some_and(|(p, _)| *p == pick);
                // Owned: the ask outlives the borrow of the rows.
                (!asked).then(|| (key.clone(), pick))
            })
            .collect();
        for (key, pick) in asks {
            let reading = self.model.read(cx).engine.project_icon(&key);
            // Marked asked at once: one read per project and pick, not one per list made.
            // Owned: the map keeps the key and the pick.
            self.project_icons.insert(key.clone(), (pick.clone(), None));
            cx.spawn(async move |this, cx| {
                let icon = reading.await;
                this.update(cx, |this, cx| {
                    let image = icon.map(|i| {
                        let format = match i.format {
                            Format::Png => gpui::ImageFormat::Png,
                            Format::Svg => gpui::ImageFormat::Svg,
                            Format::Jpeg => gpui::ImageFormat::Jpeg,
                            Format::Gif => gpui::ImageFormat::Gif,
                            Format::Webp => gpui::ImageFormat::Webp,
                        };
                        // Copied once: GPUI's image owns its bytes (32 KB at most found, a few KB
                        // picked, made small), shared by every frame that draws it.
                        Arc::new(gpui::Image::from_bytes(format, i.bytes.to_vec()))
                    });
                    this.project_icons.insert(key, (pick, image));
                    cx.notify();
                })
                .ok();
            })
            .detach();
        }
    }

    /// The system's file picker for project `key`'s icon: what is chosen is kept by the engine
    /// (made small, `project_icon::PICKED_SIDE`), or its words said in the notice. Never in a
    /// capture, which opens nothing of the machine's.
    pub(super) fn pick_project_icon(&mut self, key: PathBuf, cx: &mut Context<Self>) {
        if crate::screen::capture() {
            return;
        }
        let chosen = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(s::pick_icon().into()),
        });
        // Shared with the task that keeps what is chosen.
        let engine = Arc::clone(&self.model.read(cx).engine);
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = chosen.await else {
                return;
            };
            let Some(file) = paths.into_iter().next() else {
                return;
            };
            if let Err(said) = engine.pick_project_icon(&key, file).await {
                this.update(cx, |this, cx| this.notify(&said, None, cx))
                    .ok();
            }
        })
        .detach();
    }

    /// Takes the icon the user picked for project `key` away, with Undo: its folder's own, or
    /// its initial, shows again.
    pub(super) fn drop_project_icon(&mut self, key: PathBuf, cx: &mut Context<Self>) {
        let was = self.model.read(cx).projects.state(&key);
        let state = alpaa_engine::projects::ProjectState {
            icon: None,
            // Copied: the notice keeps the state before.
            ..was.clone()
        };
        // Copied: the notice keeps the project it gives back.
        let undo = super::notice::Undoable::Project {
            key: key.clone(),
            state: was,
        };
        self.notify(s::icon_dropped(), Some(undo), cx);
        self.set_project_state(key, state, cx);
    }

    /// Project `key`'s icon at the start of its row, 16 px: its image, else its initial on a
    /// neutral box; the chevron in its place on hover and on the cursor (`chevron`), and closed,
    /// the badge of what it holds.
    #[allow(clippy::too_many_arguments)]
    fn project_lead(
        &self,
        key: &Path,
        name: &str,
        chevron: IconName,
        cursor: bool,
        group: SharedString,
        badge: Option<gpui::AnyElement>,
        cx: &App,
    ) -> gpui::AnyElement {
        let theme = cx.theme();
        // A handle to the image (shared), not its bytes.
        let image = self
            .project_icons
            .get(key)
            .and_then(|(_, i)| i.as_ref().map(Arc::clone));
        let icon = match image {
            Some(image) => gpui::img(image)
                .size(size::ICON_MD)
                .rounded(radius::SM)
                .into_any_element(),
            None => div()
                .size(size::ICON_MD)
                .rounded(radius::SM)
                .bg(theme.bg_active)
                .flex()
                .items_center()
                .justify_center()
                .text_scale(TextSize::Xs)
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text_muted)
                .child(project_icon::initial(name))
                .into_any_element(),
        };
        div()
            .relative()
            .flex_none()
            .size(size::ICON_MD)
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .when(cursor, |d| d.invisible())
                    .group_hover(group.clone(), |s| s.invisible())
                    .child(icon),
            )
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .when(!cursor, |d| d.invisible())
                    .group_hover(group.clone(), |s| s.visible())
                    .child(
                        Icon::new(chevron)
                            .size(IconSize::Md)
                            .color(theme.text_faint),
                    ),
            )
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .group_hover(group, |s| s.invisible())
                    .children(badge),
            )
            .into_any_element()
    }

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
        urgent: Option<Urgent>,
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
        // A pinned project with nothing active: kept at hand, quieter.
        let quiet = count == 0;
        // Nothing to show under a quiet one: drawn closed.
        let chevron = match open && !quiet {
            true => IconName::ChevronDown,
            false => IconName::ChevronRight,
        };
        let badge = urgent
            .filter(|_| !open)
            .map(|u| self.urgent_badge(&stop, u, cx));
        let lead = self.project_lead(&key, &name, chevron, cursor, group.clone(), badge, cx);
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
        // Shared by the row's click, its right click, its requests badge and its button's: the
        // project they act on (a short path, copied once per row drawn).
        let pending_requests = self
            .model
            .read(cx)
            .requests
            .get(&key)
            .map_or(0, alpaa_engine::requests::ProjectRequests::pending_count);
        let (fold_key, menu_key, req_key, new_key) = (key.clone(), key.clone(), key.clone(), key);
        // After another project's conversations, a little more room: each project reads as a
        // group with its own, by space rather than a line (AGENTS.md §3).
        let top = match ix
            .checked_sub(1)
            .and_then(|above| self.side_rows.get(above))
        {
            None => space::S2,
            Some(SideRow::Section { .. }) => space::S1,
            Some(_) => space::S3,
        };
        div()
            .px(space::S2)
            .pt(top)
            .pb(space::S1)
            .child(
                div()
                    .id(SharedString::from(stop))
                    .group(group.clone())
                    .relative()
                    .flex()
                    .items_center()
                    .gap(space::S2)
                    .h(size::SIDE_ROW)
                    // Its icon in the list's glyph column, its name on its conversations' column.
                    .pl(super::side_grid::glyph_at(0))
                    .pr(space::S1)
                    .rounded(radius::MD)
                    .cursor_pointer()
                    .text_scale(TextSize::Md)
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.text_muted)
                    .hover(|d| d.bg(theme.bg_hover).text_color(theme.text))
                    .child(lead)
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
                            .child(OneLine::new(name))
                            .into_any_element(),
                    })
                    .when(pending_requests > 0, |d| {
                        let req_tip = s::requests_project_badge()
                            .replace("{n}", &pending_requests.to_string());
                        d.child(
                            div()
                                .id(SharedString::from(format!(
                                    "side-req-{}",
                                    req_key.display()
                                )))
                                .flex()
                                .flex_none()
                                .items_center()
                                .gap(space::S1)
                                .px(space::S1)
                                .rounded(radius::SM)
                                .bg(theme.bg_surface)
                                .text_scale(TextSize::Xs)
                                .text_color(theme.text_muted)
                                .cursor_pointer()
                                .hover(|d| d.bg(theme.bg_active).text_color(theme.text))
                                .tooltip(alpaa_ui::Tooltip::text(req_tip))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    cx.stop_propagation();
                                    this.show_requests(req_key.clone(), window, cx);
                                }))
                                .child(pending_requests.to_string()),
                        )
                    })
                    .when(!open && !quiet, |d| {
                        d.child(
                            div()
                                .flex_none()
                                .text_scale(TextSize::Xs)
                                .text_color(theme.text_faint)
                                .child(count.to_string()),
                        )
                    })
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
