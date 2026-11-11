//! The folders a CLI last worked in, offered on the empty state of a conversation without a
//! folder: "Work in" and a quiet button per folder (its name, its path in the tooltip); a click
//! links it (`Model::choose_folder`: from the empty screen, a new conversation in it).

use alpaa_ui::{ActiveTheme, Button, IconName, StyledExt, TextSize, space};
use gpui::{Context, ElementId, IntoElement, ParentElement, Styled, div};

use super::ThreadView;

impl ThreadView {
    /// The folders' line, or None: the conversation has a folder, or none was found.
    pub(super) fn render_worked(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let m = self.model.read(cx);
        let linked = self
            .id
            .as_deref()
            .is_some_and(|id| !m.folders_of(id).is_empty());
        if m.worked_in.is_empty() || linked {
            return None;
        }
        // Copied: each button keeps its folder past the borrow of the model (three at most).
        let folders = m.worked_in.clone();
        let muted = cx.theme().text_muted;
        let name = alpaa_engine::plus::folders::name;
        // Allocated: the names shown, three at most; two alike say their parent folder too.
        let names: Vec<String> = folders.iter().map(|f| name(f)).collect();
        let buttons = folders.into_iter().enumerate().map(|(k, folder)| {
            // Allocated: an id that stays with the folder, never its place in the line.
            let id = ElementId::Name(format!("worked-{}", folder.display()).into());
            let alike = names.iter().filter(|n| **n == names[k]).count() > 1;
            let label = match folder.parent().filter(|_| alike) {
                // Allocated: the name and its parent's, said once.
                Some(parent) => format!("{} ({})", names[k], name(parent)),
                // Copied: the button keeps its words (a short name).
                None => names[k].clone(),
            };
            Button::new(id, label)
                .ghost()
                .small()
                .icon(IconName::FolderOpen)
                // Allocated: the whole path, said on hover and focus.
                .tooltip(folder.display().to_string())
                .on_click(cx.listener(move |this, _, _, cx| {
                    // Copied: the click may come again, each takes its own.
                    let folder = folder.clone();
                    this.model.update(cx, |m, cx| m.choose_folder(folder, cx));
                }))
        });
        Some(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_center()
                .gap(space::S2)
                .pt(space::S3)
                .child(
                    div()
                        .text_scale(TextSize::Sm)
                        .text_color(muted)
                        .child(alpaa_engine::plus::said::folder_worked()),
                )
                .children(buttons)
                .into_any_element(),
        )
    }
}
