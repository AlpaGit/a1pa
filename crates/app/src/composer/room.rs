//! Above a room's composer, its members (`alpaa_engine::rooms`): one quiet button each, its
//! `@name` (a disconnected one says so), whose menu opens the member's conversation, connects or
//! disconnects it, or takes it out of the room. Nothing in a conversation that is no room.

use std::cell::Cell;
use std::rc::Rc;

use alpaa_engine::conversations::Meta;
use alpaa_engine::rooms::{members, said};
use alpaa_ui::{
    ActiveTheme, Button, IconName, MenuItem, PointerMenu, StyledExt, TextSize, size, space,
};
use gpui::{
    AnyElement, Context, InteractiveElement, IntoElement, ParentElement, Pixels, SharedString,
    Styled, Window, canvas, div,
};

use super::Composer;
use alpaa_engine::rooms::gesture::Gesture;

/// The width the members' row was painted at. GPUI 0.2.2 measures an item of a flex column
/// before its largest width applies: the members wrap at the width painted, given to them as a
/// definite one, or a second row would be measured away under the field.
pub(super) type Width = Rc<Cell<Option<Pixels>>>;

impl Composer {
    /// Whether the conversation shown here is a room: its composer writes to the room, without
    /// a model, a mode or a folder.
    pub(super) fn in_room(&self, cx: &gpui::App) -> bool {
        let model = self.model.read(cx);
        self.draft_of
            .as_deref()
            .and_then(|id| model.meta(id))
            .is_some_and(|m| m.room.is_some())
    }

    pub(super) fn render_room(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        // Copied: the theme's colors, past the model's borrow.
        let faint = cx.theme().text_faint;
        let model = self.model.read(cx);
        let room = self.draft_of.as_deref().and_then(|id| model.meta(id))?;
        room.room.as_ref()?;
        // Borrowed: the list's metas, read once per drawing.
        let list: Vec<&Meta> = model.list.iter().collect();
        let found = members(&list, room, &model.projects);
        let off = found.iter().filter(|m| !m.on).count();
        // Allocated: one button per member, with its stable id, once per drawing.
        let buttons: Vec<AnyElement> = found
            .iter()
            .map(|m| {
                let label = match m.on {
                    true => format!("@{}", m.handle),
                    false => said::room_member_off().replace("{name}", &m.handle),
                };
                // Owned: the click keeps the room, the member, its title and its state.
                let (rid, id, on) = (room.id.clone(), m.meta.id.clone(), m.on);
                let title = alpaa_engine::words::plain(m.meta.title.trim());
                let button = Button::new(SharedString::from(format!("room-member-{id}")), label)
                    .small()
                    .ghost();
                // Its conversation named on hover; not over its own menu, which names it.
                let button = match self.room_menu {
                    // Cloned: the tooltip and the click each keep the title.
                    None => button.tooltip(title.clone()),
                    Some(_) => button,
                };
                button
                    .on_click(cx.listener(move |this, e: &gpui::ClickEvent, window, cx| {
                        this.open_member_menu(&rid, &id, &title, on, e.position(), window, cx)
                    }))
                    .into_any_element()
            })
            .collect();
        // Shared: the probe writes the width painted, the next drawing reads it.
        let width = Rc::clone(&self.room_width);
        let probe = canvas(
            move |bounds, window, _| {
                if width.replace(Some(bounds.size.width)) != Some(bounds.size.width) {
                    // Measured at another width: drawn again at this one.
                    window.on_next_frame(|window, _| window.refresh());
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();
        let row = div()
            .flex()
            .flex_wrap()
            .items_center()
            // On the folder chip's and the track's edge.
            .px(space::S1)
            .gap(space::S1)
            .child(
                alpaa_ui::Icon::new(IconName::Users)
                    .size(alpaa_ui::IconSize::Sm)
                    .color(faint),
            )
            .child(
                div()
                    .px(space::S1)
                    .text_scale(TextSize::Sm)
                    .text_color(faint)
                    .child(said::members_line(found.len(), off)),
            )
            .children(buttons);
        let row = match self.room_width.get() {
            Some(w) => row.w(w),
            None => row.w_full(),
        };
        Some(
            div()
                .id("room-members")
                .relative()
                .w_full()
                .max_w(size::READING_WIDTH)
                .child(probe)
                .child(row)
                .into_any_element(),
        )
    }

    /// A member's menu, where the pointer is (at its button for the keyboard).
    #[allow(clippy::too_many_arguments)]
    fn open_member_menu(
        &mut self,
        room: &str,
        id: &str,
        title: &str,
        on: bool,
        at: gpui::Point<gpui::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(open) = self.room_menu.take() {
            open.close(window, cx);
        }
        let weak = cx.entity().downgrade();
        let item = |label: &'static str, icon: IconName, does: Gesture| -> alpaa_ui::MenuEntry {
            // Shared: each item's handler reaches the composer.
            let weak = weak.clone();
            MenuItem::new(label)
                .icon(icon)
                .on_select(move |_, cx| {
                    // Cloned: the handler may run again on another opening.
                    let does = does.clone();
                    weak.update(cx, |this, cx| {
                        this.model.update(cx, |m, cx| m.room(does, cx));
                    })
                    .ok();
                })
                .into()
        };
        // Owned: the items keep what they act on.
        let (room, id) = (room.to_string(), id.to_string());
        let open = {
            let (weak, id) = (weak.clone(), id.clone());
            MenuItem::new(said::room_open_member())
                .icon(IconName::MessageSquare)
                .on_select(move |_, cx| {
                    weak.update(cx, |this, cx| {
                        this.model.update(cx, |m, cx| m.select(&id, cx));
                    })
                    .ok();
                })
                .into()
        };
        let connect = match on {
            true => item(
                said::room_disconnect(),
                IconName::EyeOff,
                Gesture::Connect {
                    room: room.clone(),
                    id: id.clone(),
                    on: false,
                },
            ),
            false => item(
                said::room_connect(),
                IconName::Eye,
                Gesture::Connect {
                    room: room.clone(),
                    id: id.clone(),
                    on: true,
                },
            ),
        };
        let remove = item(
            said::room_remove(),
            IconName::LogOut,
            Gesture::Remove { room, id },
        );
        // Owned: the menu's header names the member's conversation.
        let head = alpaa_ui::MenuEntry::Header(title.to_string().into());
        self.room_menu = Some(PointerMenu::open(
            vec![head, open, connect, remove],
            Some(at),
            window,
            cx,
            |this: &mut Composer, window, cx| {
                if let Some(menu) = this.room_menu.take() {
                    menu.close(window, cx);
                }
                cx.notify();
            },
        ));
        cx.notify();
    }
}
