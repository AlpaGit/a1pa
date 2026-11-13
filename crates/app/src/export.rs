//! Exporting a conversation (`alpaa_engine::export`), in a small dialog above the thread: the
//! format (Markdown to read, JSON to process), the tool steps or not, then "Save…" (the main
//! action, Enter or Cmd/Ctrl+Enter: the system's dialog picks where, from the downloads folder)
//! or "Copy". Opened by the palette and a row's menu; Escape, a click beside it, another dialog,
//! conversation or page closes it. The place is picked first, then the export is made on the
//! engine's runtime and written beside the window's thread (a file in full or none, renamed into
//! place), or put on the clipboard there; the buttons wait meanwhile, and what came of it is said
//! in the notice. Its words are the engine's (`export::said`), the same in every interface.

use std::path::PathBuf;

use alpaa_engine::export::{Format, said as w};
use alpaa_ui::{ActiveTheme, Button, IconName, StyledExt, TextSize, radius, size, space};
use gpui::{
    Context, Entity, EventEmitter, FocusHandle, InteractiveElement, IntoElement, ParentElement,
    Render, SharedString, Styled, Task, Window, div,
};

use crate::actions::ConfirmItem;
use crate::model::Model;

pub enum ExportEvent {
    Dismiss,
    /// Done: what the notice says (copied, saved, or why not).
    Done(String),
}

pub struct ExportView {
    model: Entity<Model>,
    /// The conversation it exports.
    id: String,
    format: Format,
    steps: bool,
    focus: FocusHandle,
    /// The place being picked, the export being made, written or copied: the buttons wait for
    /// it, and closing the dialog drops it.
    _work: Option<Task<()>>,
}

impl EventEmitter<ExportEvent> for ExportView {}

/// Writes `text` to `path` in full or not at all: beside it first, then renamed into place (the
/// user's dialog already agreed to replace a file there).
fn write_whole(path: &std::path::Path, text: &str) -> std::io::Result<()> {
    // Owned: the name beside the file, once per save.
    let mut part = path.as_os_str().to_owned();
    part.push(".part");
    let part = PathBuf::from(part);
    std::fs::write(&part, text)
        .and_then(|()| std::fs::rename(&part, path))
        .inspect_err(|_| {
            let _ = std::fs::remove_file(&part);
        })
}

impl ExportView {
    pub fn new(model: Entity<Model>, id: String, cx: &mut Context<Self>) -> ExportView {
        ExportView {
            model,
            id,
            format: Format::Markdown,
            steps: false,
            focus: cx.focus_handle(),
            _work: None,
        }
    }

    pub fn focus(&self, window: &mut Window) {
        window.focus(&self.focus);
    }

    /// The conversation's title as the dialog and a file name show it.
    fn title(&self, cx: &gpui::App) -> String {
        let title = self
            .model
            .read(cx)
            .meta(&self.id)
            .map(|m| m.title.trim())
            .filter(|t| !t.is_empty())
            .unwrap_or(w::export_untitled());
        // Owned: the frame's words, and the file's name.
        alpaa_engine::words::plain(title)
    }

    /// Enter on the dialog itself saves; on one of its buttons, the button does what it says.
    fn confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.focus.is_focused(window) {
            self.save(cx);
        }
    }

    fn copy(&mut self, cx: &mut Context<Self>) {
        if self._work.is_some() {
            return;
        }
        let made = self
            .model
            .read(cx)
            .engine
            .export(&self.id, self.format, self.steps);
        self._work = Some(cx.spawn(async move |this, cx| {
            let said = match made.await {
                None => w::export_unread().to_string(),
                // The clipboard is written beside the window's thread (another program may hold
                // it a moment).
                Some(text) => match cx
                    .background_executor()
                    .spawn(async move { alpaa_engine::clip::write(&text) })
                    .await
                {
                    true => w::export_copied().to_string(),
                    false => w::export_failed().replace("{why}", w::export_clipboard()),
                },
            };
            this.update(cx, |this, cx| {
                this._work = None;
                cx.emit(ExportEvent::Done(said));
            })
            .ok();
        }));
        cx.notify();
    }

    /// The system's dialog picks where first (from the downloads folder, else home), named after
    /// the conversation; then the export is made and written.
    fn save(&mut self, cx: &mut Context<Self>) {
        if self._work.is_some() {
            return;
        }
        let name = alpaa_engine::export::file_name(&self.title(cx), self.format);
        let folder = alpaa_engine::files::save_folder().unwrap_or_default();
        let picked = cx.prompt_for_new_path(&folder, Some(&name));
        // A share of the engine's handle for the export, asked once the place is known.
        let engine = self.model.read(cx).engine.clone();
        // Owned: the export is asked after the dialog, past this borrow.
        let (id, format, steps) = (self.id.clone(), self.format, self.steps);
        self._work = Some(cx.spawn(async move |this, cx| {
            let said = match picked.await {
                Ok(Ok(Some(path))) => match engine.export(&id, format, steps).await {
                    None => Some(w::export_unread().to_string()),
                    Some(text) => {
                        let written = cx
                            .background_executor()
                            .spawn({
                                // Owned: the write's thread keeps the path; the notice names it.
                                let path = path.clone();
                                async move { write_whole(&path, &text) }
                            })
                            .await;
                        Some(match written {
                            Ok(()) => {
                                w::export_saved().replace("{file}", &path.display().to_string())
                            }
                            Err(e) => w::export_failed().replace("{why}", &e.to_string()),
                        })
                    }
                },
                // The system's dialog did not open: said, in its words.
                Ok(Err(e)) => Some(w::export_failed().replace("{why}", &e.to_string())),
                // Closed without a place: nothing to say, the dialog stays.
                Ok(Ok(None)) | Err(_) => None,
            };
            this.update(cx, |this, cx| {
                this._work = None;
                match said {
                    Some(said) => cx.emit(ExportEvent::Done(said)),
                    None => cx.notify(),
                }
            })
            .ok();
        }));
        cx.notify();
    }
}

impl Render for ExportView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Copied: the theme's colors, read while the frame is built.
        let theme = cx.theme().clone();
        // Allocated: the title's words, once per frame.
        let title = w::export_title().replace("{title}", &self.title(cx));
        let busy = self._work.is_some();
        // One format or the other: the one chosen filled, as a segmented choice.
        let choice = |id: &'static str, label: &'static str, on: bool, format: Format| {
            Button::new(id, label)
                .variant(match on {
                    true => alpaa_ui::ButtonVariant::Secondary,
                    false => alpaa_ui::ButtonVariant::Ghost,
                })
                .small()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.format = format;
                    cx.notify();
                }))
        };
        let formats = div()
            .flex()
            .gap(space::S2)
            .child(choice(
                "export-markdown",
                w::export_markdown(),
                self.format == Format::Markdown,
                Format::Markdown,
            ))
            .child(choice(
                "export-json",
                w::export_json(),
                self.format == Format::Json,
                Format::Json,
            ));
        let steps = Button::new("export-steps", w::export_steps())
            .ghost()
            .small()
            .icon(match self.steps {
                true => IconName::SquareCheck,
                false => IconName::Square,
            })
            .on_click(cx.listener(|this, _, _, cx| {
                this.steps = !this.steps;
                cx.notify();
            }));
        let foot = div()
            .flex()
            .items_center()
            .justify_end()
            .gap(space::S2)
            .child(
                Button::new("export-copy", w::export_copy())
                    .ghost()
                    .small()
                    .icon(IconName::Copy)
                    .busy(busy)
                    .on_click(cx.listener(|this, _, _, cx| this.copy(cx))),
            )
            .child(
                Button::new("export-save", w::export_save())
                    .primary()
                    .small()
                    .icon(IconName::Download)
                    .shortcut("secondary-enter")
                    .busy(busy)
                    .on_click(cx.listener(|this, _, _, cx| this.save(cx))),
            );
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_start()
            .justify_center()
            .pt(size::PALETTE_TOP)
            .px(space::S4)
            .child(
                div()
                    .id("export")
                    .key_context("Overlay Export")
                    .track_focus(&self.focus)
                    .on_action(
                        cx.listener(|this, _: &ConfirmItem, window, cx| this.confirm(window, cx)),
                    )
                    .w(size::PICKER_WIDTH)
                    .max_w_full()
                    .flex()
                    .flex_col()
                    .gap(space::S3)
                    .p(space::S4)
                    .rounded(radius::LG)
                    .bg(theme.bg_raised)
                    .shadow(theme.floating_shadow())
                    .occlude()
                    .on_mouse_down_out(cx.listener(|_, e: &gpui::MouseDownEvent, _, cx| {
                        // A click on the notice is not one beside.
                        if !crate::clear::on_notice(e.position, cx) {
                            cx.emit(ExportEvent::Dismiss)
                        }
                    }))
                    // The notice keeps out of it while it has room (`crate::clear`).
                    .relative()
                    .child(crate::clear::keep_clear(true))
                    .child(
                        div()
                            .text_scale(TextSize::Sm)
                            .text_color(theme.text_muted)
                            .child(alpaa_ui::OneLine::new(SharedString::from(title))),
                    )
                    .child(formats)
                    .child(div().flex().child(steps))
                    .child(foot),
            )
    }
}
