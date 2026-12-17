//! The window drawn: the list on the left, the page in the middle (the thread and the composer,
//! or another page), the git panel on the right, the notice at the page's bottom right
//! (`notice_view`), the palette above.

use alpaa_ui::{ActiveTheme, FocusNavigation, radius, size, space};
use gpui::{
    AnyElement, App, Context, InteractiveElement, IntoElement, ParentElement, Render, Styled,
    Window, div, prelude::FluentBuilder,
};

use super::{Page, Workspace};

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::frames::begin();
        let theme = cx.theme().clone();
        let settings_side = self.settings_side(window);
        // The list, unless the settings take its place.
        let sidebar = self.sidebar_shown(window) && self.page != Page::Settings;
        // What the column on the left holds: the list, or the settings' index.
        let left = sidebar || settings_side;

        let narrow = window.viewport_size().width < size::NARROW_WINDOW;
        // The work lists' panel takes the git panel's place while it is open (one at a time).
        let work_open = self.worklist.read(cx).is_open();
        let requests_open = self.requests.read(cx).is_open();
        let browser_open = self.browser.read(cx).open;
        let bench_open = self.bench.read(cx).open;
        let progress_open = self.progress.read(cx).open;
        let git_open = self.git.read(cx).is_open()
            || work_open
            || requests_open
            || browser_open
            || bench_open
            || progress_open;
        // The git panel given the focus by F6 (itself, not one of its controls) says so too.
        let git_ring = self.zones.git.is_focused(window) && alpaa_ui::focus_visible(cx);
        let ring = |cx: &gpui::App| {
            div()
                .absolute()
                .top(space::S2)
                .bottom(space::S2)
                .left(space::S2)
                .right(space::S2)
                .child(alpaa_ui::focus::focus_ring(radius::LG, cx))
        };
        let page: gpui::AnyElement = match self.page {
            // The panes side by side, one as it always was (`panes`).
            Page::Thread => div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .child(self.render_panes(git_open && narrow, window, cx))
                .into_any_element(),
            // The other pages hold the focus, in an overlay context: Escape closes them. The
            // notice's band at the foot, when the page has one, is theirs too.
            other => div()
                .id("page")
                .key_context(if other == Page::Diff {
                    "Overlay DiffView"
                } else {
                    "Overlay"
                })
                .track_focus(&self.page_focus)
                .map(|d| match other {
                    Page::Diff => self.diff_keys(d, cx),
                    _ => d,
                })
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .child(div().flex_1().min_h_0().map(|d| match other {
                    Page::Settings => d.child(self.settings.clone()),
                    Page::Phone => d.child(self.phone.clone()),
                    Page::Analytics | Page::Usage => d.child(self.spend.clone()),
                    Page::Diff => d.child(self.diff.clone()),
                    Page::Machine => d.child(self.machine.clone()),
                    _ => d.child(self.trash.clone()),
                }))
                // The lines of a file already keep left of the git panel (below).
                .children(self.render_notice_foot(
                    git_open && narrow && other != Page::Diff && {
                        let list = if left {
                            self.list_width()
                        } else {
                            gpui::px(0.)
                        };

                        super::notice_view::beside_git(window.viewport_size().width - list)
                    },
                    cx,
                ))
                .into_any_element(),
        };
        // An approval waits in the conversation shown: its keys answer it from anywhere.
        let asking = self.model.read(cx).asking();
        let context = match (self.undo_armed, asking) {
            (false, false) => "Workspace",
            (true, false) => "Workspace Undoable",
            (false, true) => "Workspace Asking",
            (true, true) => "Workspace Undoable Asking",
        };
        let root = div()
            .id("workspace")
            .key_context(context)
            .track_focus(&self.focus);
        let content = self
            .bind_actions(root, cx)
            .focus_navigation()
            .size_full()
            .relative()
            .on_drag_move(cx.listener(
                |this, e: &gpui::DragMoveEvent<super::browser_size::BrowserResize>, _, cx| {
                    this.move_browser(e, cx)
                },
            ))
            .on_drag_move(cx.listener(
                |this, e: &gpui::DragMoveEvent<super::list_size::ListResize>, _, cx| {
                    this.move_list(e, cx)
                },
            ))
            .flex()
            .bg(theme.bg_app)
            .text_color(theme.text)
            .font_family(theme.font_ui.clone())
            // First of all: the middle button's autoscroll hears the pointer before anything
            // else while it runs, and draws its marker over everything.
            .child(alpaa_ui::autoscroll::layer(window, cx))
            // Then the wheel with Cmd/Ctrl held, before anything that scrolls: the text size.
            .child(self.text_wheel(cx))
            // First laid down: what the notice reads is the last frame's (`crate::clear`).
            .child(crate::clear::begin())
            .when(self.types_into_composer(), |d| {
                d.children(self.composer_input(window, cx))
            })
            // The settings take the list's place: their index in a wide window, nothing in a
            // narrow one (the page shows its sections first).
            .map(|d| match (self.page == Page::Settings, settings_side) {
                (true, true) => d.child(self.render_settings_side(cx)),
                (true, false) => d,
                (false, _) => d.when(sidebar, |d| d.child(self.render_sidebar(cx))),
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_col()
                    .child(self.render_titlebar(sidebar || self.page == Page::Settings, window, cx))
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_h_0()
                            .flex()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .h_full()
                                    .flex()
                                    .flex_col()
                                    // A file's lines go with the panel they are opened from: in a
                                    // narrow window, where the panel lies over the page, they
                                    // take what it leaves (its buttons never under it).
                                    .when(git_open && narrow && self.page == Page::Diff, |d| {
                                        d.pr(size::SIDE_PANEL)
                                    })
                                    .child(page),
                            )
                            // Beside the conversation; in a narrow window, over it.
                            .when(git_open && !narrow, |d| {
                                d.child(
                                    div()
                                        .relative()
                                        .h_full()
                                        .flex_none()
                                        .track_focus(&self.zones.git)
                                        .when(browser_open, |d| {
                                            // Shared entity: the wrapper owns only window geometry.
                                            d.w(self.browser_width(cx))
                                                .child(self.browser.clone())
                                                .child(self.browser_split(cx))
                                        })
                                        .when(bench_open, |d| d.child(self.bench.clone()))
                                        // Shared gallery entity, no image data is copied by the wrapper.
                                        .when(progress_open, |d| d.child(self.progress.clone()))
                                        .when(requests_open, |d| d.child(self.requests.clone()))
                                        .map(|d| match work_open {
                                            true => d.child(self.worklist.clone()),
                                            false
                                                if !browser_open
                                                    && !bench_open
                                                    && !progress_open
                                                    && !requests_open =>
                                            {
                                                d.child(self.git.clone())
                                            }
                                            false => d,
                                        })
                                        .when(git_ring, |d| d.child(ring(cx))),
                                )
                            })
                            .when(git_open && narrow, |d| {
                                d.child(
                                    div()
                                        .absolute()
                                        .top_0()
                                        .bottom_0()
                                        .right_0()
                                        .shadow(theme.floating_shadow())
                                        .track_focus(&self.zones.git)
                                        .when(browser_open, |d| {
                                            // Shared entity: the wrapper owns only window geometry.
                                            d.w(self.browser_width(cx))
                                                .child(self.browser.clone())
                                                .child(self.browser_split(cx))
                                        })
                                        .when(bench_open, |d| d.child(self.bench.clone()))
                                        // Shared gallery entity, no image data is copied by the wrapper.
                                        .when(progress_open, |d| d.child(self.progress.clone()))
                                        .when(requests_open, |d| d.child(self.requests.clone()))
                                        .map(|d| match work_open {
                                            true => d.child(self.worklist.clone()),
                                            false
                                                if !browser_open
                                                    && !bench_open
                                                    && !progress_open
                                                    && !requests_open =>
                                            {
                                                d.child(self.git.clone())
                                            }
                                            false => d,
                                        })
                                        .when(git_ring, |d| d.child(ring(cx))),
                                )
                            }),
                    ),
            )
            // A row's card, over the thread beside the list (`side_card`).
            .when(sidebar, |d| d.children(self.render_card(window, cx)))
            .when_some(self.palette.clone(), |d, p| d.child(p))
            .children(self.render_create(window, cx))
            // A share of the dialog for this frame.
            .when_some(self.side.as_ref().map(|(s, _)| s.clone()), |d, s| {
                d.child(s)
            })
            // A share of the subagent's thread for this frame.
            .when_some(self.cli_agent.as_ref().map(|(a, _)| a.clone()), |d, a| {
                d.child(a)
            })
            // A share of the fresh start's dialog for this frame.
            .when_some(self.fresh.as_ref().map(|(f, _)| f.clone()), |d, f| {
                d.child(f)
            })
            // A share of the export's dialog for this frame.
            .when_some(self.export.as_ref().map(|(e, _)| e.clone()), |d, e| {
                d.child(e)
            })
            // A share of the import's dialog for this frame.
            .when_some(self.import_pick.as_ref().map(|(p, _)| p.clone()), |d, p| {
                d.child(p)
            })
            .children(self.render_floating_asking(cx))
            .children(self.render_preview(window, cx))
            .children(self.progress.update(cx, |p, cx| p.render_zoom(cx)))
            // Last: its paint ends the frame's time (`A1PA_FRAMES` only).
            .children(crate::frames::end())
            .into_any_element();
        // Where the window decorates itself, a frame around it holds its shadow and its edges.
        super::chrome::frame(window, cx, content)
    }
}

/// How long the code outlives its showing: a window left for a moment and come back to keeps its
/// code (and the local route its socket), rather than a new token each time.
const PAIRING_LINGERS: std::time::Duration = std::time::Duration::from_secs(10);

impl Workspace {
    /// Whether the code shows now: the phone's page asks for one.
    fn pairing_shown(&self, cx: &App) -> bool {
        // Hidden while a1pa works behind it: no one sees a code, none lives.
        if crate::background::away() {
            return false;
        }
        self.page == Page::Phone && self.phone.read(cx).wants_code()
    }

    /// The pairing's token lives as long as its page shows, and `PAIRING_LINGERS` after: called
    /// wherever that changes (a page, the phones), never from a frame (`render` changes nothing).
    /// The engine only spawns: nothing waits here.
    pub(super) fn follow_pairing(&mut self, cx: &mut Context<Self>) {
        let shown = self.pairing_shown(cx);
        if shown {
            self._pairing_close = None;
        }
        if shown == self.pairing {
            return;
        }
        if shown {
            self.pairing = true;
            self.model.read(cx).engine.open_pairing();
            return;
        }
        if self._pairing_close.is_some() {
            return;
        }
        self._pairing_close = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PAIRING_LINGERS).await;
            let _ = this.update(cx, |this, cx| {
                this._pairing_close = None;
                if this.pairing && !this.pairing_shown(cx) {
                    this.pairing = false;
                    this.model.read(cx).engine.close_pairing();
                }
            });
        }));
    }

    /// The card of a phone waiting for the user's answer, while the list that holds it is
    /// folded: floating at the window's top left, under the title bar, where it covers only the
    /// thread (at its foot, a narrow window's composer would be under it).
    pub(super) fn render_floating_asking(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.list_open() {
            return None;
        }
        let card = self.render_phone_asking(cx)?;
        let theme = cx.theme();
        Some(
            div()
                .absolute()
                .left(space::S4)
                .top(size::TITLEBAR + space::S2)
                .w(size::SIDEBAR)
                .rounded(radius::LG)
                .shadow(theme.floating_shadow())
                .child(card)
                .into_any_element(),
        )
    }
}
