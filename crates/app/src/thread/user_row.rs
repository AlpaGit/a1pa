//! A message of the user's in the thread: its pictures and files, its bubble (its Markdown drawn
//! as a reply's, `content::bubble`), its actions beside it, and its versions.

use alpaa_ui::focus::focus_ring;
use alpaa_ui::{ActiveTheme, IconButton, IconName, StyledExt, TextSize, radius, size, space};
use gpui::{
    Context, InteractiveElement, IntoElement, ParentElement, SharedString, Styled, div,
    prelude::FluentBuilder,
};

use alpaa_engine::sent_files::SentFiles;

use super::ThreadView;
use crate::strings as s;

impl ThreadView {
    /// When the message starting at `first` was logged, as the thread shows it
    /// (`strings::message_time`); None for a message with no date.
    pub(super) fn message_time(&self, first: u64, cx: &Context<Self>) -> Option<String> {
        let thread = self.model.read(cx).thread_of(self.id.as_deref())?;
        let date = thread.roots.get(&first)?.date;
        s::message_time(date, chrono::Local::now())
    }

    /// The row of the user's message starting at `first`; `revealed`: the keyboard's cursor is on
    /// it, its buttons show as on hover.
    pub(super) fn render_user(
        &mut self,
        first: u64,
        text: SharedString,
        images: std::sync::Arc<[alpaa_memory::store::ImageId]>,
        files: Option<std::sync::Arc<SentFiles>>,
        revealed: bool,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        // A copy of the theme: read while `self` is lent to the row's parts below.
        let theme = cx.theme().clone();
        // The row's hover group, named once per frame it shows.
        let group: SharedString = format!("user-{first}").into();
        // Shared (a reference count): the copy button and the edit button each keep the words.
        let edit_text = text.clone();
        let pictures = self.render_pictures(first, &images, cx);
        let chips = files
            .as_ref()
            .map(|f| self.render_sent_files(first, &text, f, cx));
        let words = crate::model::own_words(&text, files.as_deref());
        // Its actions sit beside it, shown on hover: they take no line of their own. The group's
        // name and the words are shared strings, handed to each part that uses them.
        div()
            .group(group.clone())
            .flex()
            .items_start()
            .justify_end()
            .gap(space::S2)
            .child(
                div()
                    .flex()
                    .flex_none()
                    .gap(space::S1)
                    .pt(space::S1)
                    .child(
                        self.copy_button(
                            format!("copy-user-{first}").into(),
                            group.clone(),
                            edit_text.clone(),
                            cx,
                        )
                        .revealed(revealed),
                    )
                    .child(
                        IconButton::new(("edit-user", first as usize), IconName::Pencil, s::edit())
                            .reveal_on_hover(group)
                            .revealed(revealed)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                if let Some(f) = &this.on_edit {
                                    f(first, edit_text.to_string(), window, cx);
                                }
                            })),
                    ),
            )
            // A narrow window narrows the bubble, its text wrapping: it never crosses the
            // margin.
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_end()
                    .gap(space::S1)
                    .min_w_0()
                    .max_w(size::BUBBLE)
                    .children(pictures)
                    .children(chips)
                    // A message of images or files alone has no bubble.
                    .when(!words.is_empty(), |d| {
                        d.child(
                            // A column: its message, as wide as its widest line, then
                            // stretched to it, every block as wide as the bubble (a
                            // block box here left each block as wide as its own words).
                            div()
                                .relative()
                                .flex()
                                .flex_col()
                                .max_w_full()
                                .px(space::S4)
                                .py(space::S2)
                                .rounded(radius::LG)
                                .bg(theme.bg_surface)
                                // The keyboard's ring hugs the bubble, not the whole row.
                                .when(revealed, |d| d.child(focus_ring(radius::LG, cx)))
                                // Its words, their Markdown drawn as a reply's,
                                // selected and quoted as a reply's (a search's words
                                // marked in it, a moment).
                                .child(self.bubble(first, words, cx)),
                        )
                    })
                    .children(
                        self.versions_of(first)
                            .map(|(shown, all)| self.render_versions(first, shown, all, cx)),
                    )
                    // When it was sent, quiet, under it, as a message says it.
                    .children(self.message_time(first, cx).map(|when| {
                        div()
                            .px(space::S1)
                            .text_scale(TextSize::Xs)
                            .text_color(theme.text_faint)
                            .child(when)
                    })),
            )
            .into_any_element()
    }
}
