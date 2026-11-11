//! The files that end a sent message (`alpaa_engine::sent_files`), above its bubble: a chip
//! each, as the composer shows a draft's files (its name, the end of a path for a piece of a
//! file), never the fences a model reads. A text file opens whole on a click, or with Enter on
//! the thread's cursor (`cursor_confirm`); another file is named, and one the store had lost
//! shows its own icon.

use std::sync::Arc;

use alpaa_engine::sent_files::{SentFiles, SentKind};
use alpaa_ui::{ActiveTheme, Icon, IconName, IconSize, OneLine, StyledExt, TextSize};
use alpaa_ui::{radius, size, space};
use gpui::{
    Context, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder,
};

use super::ThreadView;
use crate::model::Model;
use crate::strings as s;

impl ThreadView {
    /// The chips of the files that end message `first` (its text `text`).
    pub(super) fn render_sent_files(
        &mut self,
        first: u64,
        text: &SharedString,
        files: &Arc<SentFiles>,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        // Copied: a handful of colors, read while `cx` is lent to the model below.
        let theme = cx.theme().clone();
        let previewing = self.model.read(cx).previewing();
        let chips = files.files.iter().enumerate().map(|(k, f)| {
            let name = &text[f.name.clone()];
            // A piece of a file is named by its path (`src/main.rs:12-18`): the chip shows its
            // end, the tooltip all of it. Allocated: the line drawn, once per chip drawn (a
            // shared string owns its words).
            let shown = SharedString::from(
                name.rsplit_once('/')
                    .map_or(name, |(_, end)| end)
                    .to_string(),
            );
            let lost = f.kind == SentKind::Lost;
            let opens = matches!(f.kind, SentKind::Text(_));
            // Allocated: the tooltip's line, all of the name with what it is (its size, or that
            // it was lost); built only where a tooltip may show.
            let tip = move || -> SharedString {
                match &f.kind {
                    SentKind::Text(_) => name.to_string().into(),
                    SentKind::Kept { size, .. } => {
                        format!("{name}, {}", &text[size.clone()]).into()
                    }
                    SentKind::Lost => s::file_lost().replace("{name}", name).into(),
                }
            };
            let chip = div()
                // Allocated: a stable id, by the message and the file's place in it.
                .id(SharedString::from(format!("sent-file-{first}-{k}")))
                .h(size::CHIP)
                .max_w(size::CHIP_FILE)
                .flex()
                .items_center()
                .gap(space::S2)
                .px(space::S3)
                .rounded(radius::MD)
                .bg(theme.bg_surface)
                .child(
                    Icon::new(if lost {
                        IconName::AlertCircle
                    } else {
                        IconName::FileText
                    })
                    .size(IconSize::Md),
                )
                .child(
                    div()
                        .flex()
                        .min_w_0()
                        .text_scale(TextSize::Sm)
                        .text_color(if lost { theme.text_muted } else { theme.text })
                        .child(OneLine::new(shown)),
                )
                // None while something opened whole covers the window, nor under a context
                // menu: a tooltip would cover it.
                .when(!previewing && !alpaa_ui::context_menu_open(), |d| {
                    d.tooltip(alpaa_ui::Tooltip::text(tip()))
                });
            if !opens {
                return chip;
            }
            // Shared: the click's handler reaches the model and the message's text (a pointer,
            // never its words) and its files.
            let (model, text, files) = (self.model.clone(), text.clone(), Arc::clone(files));
            chip.cursor_pointer()
                .on_click(move |_, _, cx| open(&model, &text, &files, k, cx))
        });
        div()
            .flex()
            .flex_wrap()
            .justify_end()
            .gap(space::S2)
            .children(chips)
            .into_any_element()
    }
}

/// Opens file `k` of a message whole, if it is a text file.
fn open(model: &gpui::Entity<Model>, text: &str, files: &SentFiles, k: usize, cx: &mut gpui::App) {
    let Some(f) = files.files.get(k) else {
        return;
    };
    let SentKind::Text(words) = &f.kind else {
        return;
    };
    // Allocated: the preview owns the file's name, and its words in one shared buffer the
    // overlay reads, copied once per preview opened.
    let name = SharedString::from(text[f.name.clone()].to_string());
    let words = Arc::<str>::from(&text[words.clone()]);
    model.update(cx, |m, cx| m.preview_text(name, words, cx));
}

/// Opens the first text file of a message whole: Enter on the thread's cursor.
pub(super) fn open_first(
    model: &gpui::Entity<Model>,
    text: &str,
    files: &SentFiles,
    cx: &mut gpui::App,
) {
    if let Some(k) = files
        .files
        .iter()
        .position(|f| matches!(f.kind, SentKind::Text(_)))
    {
        open(model, text, files, k, cx);
    }
}
