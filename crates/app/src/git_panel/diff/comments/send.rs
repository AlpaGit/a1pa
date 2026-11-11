//! The comments sent to an agent: to the conversation shown, or from a menu to another one at
//! work in the repository; and every comment of the draft in a menu, one a click away.

use alpaa_ui::{MenuEntry, MenuItem, PointerMenu};
use gpui::{Context, Pixels, Point, Window};

use super::lines_said;
use crate::git_panel::diff::DiffView;
use crate::strings as s;

impl DiffView {
    /// "Send to the agent": the conversation shown takes the comments, the field's words with
    /// them.
    pub(in crate::git_panel::diff) fn send_here(&mut self, cx: &mut Context<Self>) {
        self.take_editor(cx);
        let Some((conv, ..)) = self.commented() else {
            return;
        };
        // Owned: the model's call outlives this borrow.
        let conv = conv.to_string();
        self.model
            .update(cx, |m, cx| m.send_comments(&conv, &conv, cx));
    }

    /// The other conversations at work in the repository, in a menu (`at`: where the pointer
    /// was; None, under its button).
    pub(in crate::git_panel::diff) fn open_send_menu(
        &mut self,
        at: Option<Point<Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(open) = self.send_menu.take() {
            open.close(window, cx);
        }
        let Some((conv, ..)) = self.commented() else {
            return;
        };
        // Owned: each item's handler sends from it.
        let conv = conv.to_string();
        let view = cx.entity().downgrade();
        // The menu owns its items.
        let entries: Vec<MenuEntry> = self
            .others
            .iter()
            .map(|(id, title, working)| {
                // Cloned: each item's handler owns what it sends.
                let (view, conv, id) = (view.clone(), conv.clone(), id.clone());
                let title = match title.trim() {
                    "" => s::untitled(),
                    t => t,
                };
                // Owned: the item keeps its label.
                let label = if *working {
                    s::comments_to_working().replace("{title}", title)
                } else {
                    title.to_string()
                };
                MenuItem::new(label)
                    .on_select(move |_, cx| {
                        let _ = view.update(cx, |this, cx| {
                            this.take_editor(cx);
                            this.model
                                .update(cx, |m, cx| m.send_comments(&conv, &id, cx));
                        });
                    })
                    .into()
            })
            .collect();
        self.send_menu = Some(PointerMenu::open(
            entries,
            at,
            window,
            cx,
            |this, window, cx| {
                if let Some(menu) = this.send_menu.take() {
                    menu.close(window, cx);
                }
                cx.notify();
            },
        ));
        cx.notify();
    }

    /// Every comment of the draft, in a menu from the bar's count: one opens in the field, on
    /// whichever file it is (its lines gone or not).
    pub(in crate::git_panel::diff) fn open_all_menu(
        &mut self,
        at: Option<Point<Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(open) = self.send_menu.take() {
            open.close(window, cx);
        }
        let Some((conv, ..)) = self.commented() else {
            return;
        };
        let view = cx.entity().downgrade();
        // The menu owns its items: one per comment, a few.
        let entries: Vec<MenuEntry> = self
            .model
            .read(cx)
            .comments(conv)
            .iter()
            .map(|c| {
                let file = c.path.rsplit('/').next().unwrap_or(&c.path);
                let words = c.body.lines().next().unwrap_or("");
                // Owned: the item keeps its label.
                let label = s::comment_menu_line()
                    .replace("{file}", file)
                    .replace("{lines}", &lines_said(c.side, c.from, c.to))
                    .replace("{words}", words);
                let (view, n) = (view.clone(), c.n);
                MenuItem::new(label)
                    .on_select(move |window, cx| {
                        let _ = view.update(cx, |this, cx| this.edit_any(n, window, cx));
                    })
                    .into()
            })
            .collect();
        self.send_menu = Some(
            PointerMenu::open(entries, at, window, cx, |this, window, cx| {
                if let Some(menu) = this.send_menu.take() {
                    menu.close(window, cx);
                }
                cx.notify();
            })
            .width(gpui::px(480.), cx),
        );
        cx.notify();
    }
}
