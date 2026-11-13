//! The files joined to the draft, above the field (AGENTS.md §3: pasting an image or dropping a
//! file makes an attachment). They come from a paste (an image, files copied, a copied page's
//! image: `alpaa_engine::clip`), a drop, or the file picker (its button, Cmd/Ctrl+U, the
//! palette). Each one shows as a chip: an image's picture, a file's name. A click on an image
//! opens it whole; a chip with the focus (Shift+Tab from the field) opens with Enter, goes with
//! Delete (the notice can bring it back) and moves with Alt+arrows; a chip dragged onto another
//! takes its place.

use alpaa_engine::clip::Pasted;
use alpaa_engine::conversations::Attachment;
use alpaa_ui::{ActiveTheme, Icon, IconButton, IconName, IconSize, OneLine, StyledExt, TextSize};
use alpaa_ui::{radius, size, space};
use gpui::{
    App, AppContext, Context, FocusHandle, InteractiveElement, IntoElement, ObjectFit,
    ParentElement, PathPromptOptions, Render, SharedString, StatefulInteractiveElement, Styled,
    StyledImage, Window, div, img, prelude::FluentBuilder,
};

use super::Composer;
use crate::actions::{MoveFileLeft, MoveFileRight, OpenFile, RemoveFile};
use crate::model::Pic;
use crate::strings as s;

/// Tells the workspace a file left the draft (conversation, its place, the file): its notice
/// can bring it back.
pub type RemovedHook = Option<Box<dyn Fn(String, usize, Attachment, &mut Window, &mut App)>>;

/// A chip being dragged onto another: the file it carries.
#[derive(Clone)]
pub struct DraggedFile {
    id: String,
    name: SharedString,
}

impl Render for DraggedFile {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        // A width of its own: a drag's picture is laid out at its least width, where a line
        // has none.
        div()
            .flex()
            .w(size::CHIP_FILE)
            .px(space::S2)
            .py(space::S1)
            .rounded(radius::SM)
            .bg(theme.bg_raised)
            .text_scale(TextSize::Sm)
            .text_color(theme.text)
            // Copied: the drag's picture owns its line.
            .child(OneLine::new(self.name.clone()))
    }
}

impl Composer {
    /// A paste, into the field or the draft's files: what the clipboard holds to join (an
    /// image, files copied, a copied page's image) is joined, words go into the field. Where
    /// the clipboard names more than a text, it is read off the UI thread, and the words, if
    /// that is what it held, go in once read.
    pub fn paste(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        #[cfg(windows)]
        if alpaa_engine::clip::joinable() {
            let this = cx.entity().downgrade();
            window
                .spawn(cx, async move |cx| {
                    let pasted = cx
                        .background_spawn(async { alpaa_engine::clip::read() })
                        .await;
                    this.update_in(cx, |c, window, cx| c.pasted(pasted, window, cx))
                        .ok();
                })
                .detach();
            return;
        }
        let pasted = super::clipboard::read(cx);
        self.pasted(pasted, window, cx);
    }

    /// Words given as a paste brings them (a script's, never the system's clipboard); `plain`
    /// keeps them in line, as Cmd/Ctrl+Shift+V does.
    pub fn paste_words_given(
        &mut self,
        text: String,
        plain: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus(window, cx);
        match plain {
            true => self.input.update(cx, |i, cx| i.paste_text(&text, cx)),
            false => self.paste_words(text, cx),
        }
    }

    fn pasted(&mut self, pasted: Pasted, window: &mut Window, cx: &mut Context<Self>) {
        match pasted {
            Pasted::Join(clips) => {
                // Copied: the files go to this pane's conversation (a new one made here).
                let to = self.draft_of.clone();
                self.act(cx, |m, cx| m.join_in(to, clips, cx))
            }
            Pasted::Text(text) => {
                self.focus(window, cx);
                self.paste_words(text, cx);
            }
            Pasted::Nothing => {}
        }
    }

    /// A send while files are still being added: it waits for them, the text in the field, and
    /// goes once the last is kept (`files_changed`). True: held.
    pub(super) fn hold_for_files(&mut self, now: bool, cx: &mut Context<Self>) -> bool {
        let Some(id) = self.draft_of.as_deref() else {
            return false;
        };
        if self.model.read(cx).joining(id) == 0 {
            return false;
        }
        // The cards it answers are decided now, as Enter was pressed.
        self.model.update(cx, |m, _| m.decide_answer(id));
        // Copied: the hold names its conversation, the field may show another meanwhile.
        self.send_when_joined = Some((id.to_string(), now));
        cx.notify();
        true
    }

    /// The draft's files changed: a send held for them goes once the last is kept, if the field
    /// still shows its conversation.
    pub(super) fn files_changed(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.edit_chips_changed(id, cx);
        let Some((held, now)) = &self.send_when_joined else {
            return;
        };
        if held != id || self.model.read(cx).joining(id) > 0 {
            return;
        }
        let now = *now;
        self.send_when_joined = None;
        // The editor's selection or the context it waited for did not come: the message stays
        // in the field, the line says why, and the user sends it as it is or not.
        let model = self.model.read(cx);
        if model.editor_miss.as_ref().is_some_and(|(of, _)| of == id)
            || model.context_empty.as_deref() == Some(id)
            || model.forge_said.as_ref().is_some_and(|(of, _)| of == id)
        {
            cx.notify();
            return;
        }
        if self.draft_of.as_deref() != Some(id) {
            return;
        }
        if now {
            self.send_now(window, cx);
        } else {
            self.send(window, cx);
        }
    }

    /// What the line under the composer says of the draft's files: a send waiting for them, or
    /// one that could not be joined.
    pub(super) fn files_status(&self, model: &crate::model::Model) -> Option<&'static str> {
        let id = self.draft_of.as_deref()?;
        if self
            .send_when_joined
            .as_ref()
            .is_some_and(|(held, _)| held == id)
        {
            return Some(s::send_after_files());
        }
        (model.join_failed.as_deref() == Some(id)).then(s::join_failed)
    }

    /// What the line under the composer says of the editor's selection asked last, when
    /// nothing came of it. Allocated: the line, with the editor's name.
    pub(super) fn editor_status(&self, model: &crate::model::Model) -> Option<SharedString> {
        // "": the empty screen, where no conversation is shown yet.
        let id = self.draft_of.as_deref().unwrap_or("");
        if model.editor_reading.as_deref() == Some(id) {
            return Some(s::editor_reading().into());
        }
        let (of, miss) = model.editor_miss.as_ref()?;
        // Allocated: the line, with the editor's name, only while a miss is said.
        (of == id).then(|| miss.said().into())
    }

    /// Files dropped on the window.
    pub fn join_paths(&mut self, paths: Vec<std::path::PathBuf>, cx: &mut Context<Self>) {
        let clips = vec![alpaa_engine::clip::Clip::Files(paths)];
        // Copied: the files go to this pane's conversation (a new one made here).
        let to = self.draft_of.clone();
        self.act(cx, |m, cx| m.join_in(to, clips, cx));
    }

    /// What is selected in the editor open beside a1pa, joined (`alpaa_engine::editor`).
    pub fn join_editor(&mut self, cx: &mut Context<Self>) {
        self.act(cx, |m, cx| m.join_editor(cx));
    }

    /// The system's file picker; what is chosen is joined.
    pub fn pick_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some(s::attach_files().into()),
        });
        let model = self.model.clone();
        // Copied: what is chosen goes to this pane's conversation, wherever the user is by then.
        let to = self.draft_of.clone();
        window
            .spawn(cx, async move |cx| {
                if let Ok(Ok(Some(paths))) = chosen.await {
                    let clips = vec![alpaa_engine::clip::Clip::Files(paths)];
                    model.update(cx, |m, cx| m.join_in(to, clips, cx)).ok();
                }
            })
            .detach();
    }

    fn chip_focus_of(&mut self, id: &str, cx: &mut Context<Self>) -> FocusHandle {
        // Allocated: one handle per file shown, kept while the draft lists it.
        self.chip_focus
            .entry(id.to_string())
            .or_insert_with(|| cx.focus_handle().tab_stop(true))
            .clone()
    }

    /// A file of the draft opened whole (an image, a text file), on a click or Enter; another
    /// file stays named.
    fn open_file(&mut self, id: &str, cx: &mut Context<Self>) {
        match self.model.update(cx, |m, cx| m.pic(id, cx)) {
            // Copied: the preview keeps the id it shows.
            Pic::Ready(_) => self
                .model
                .update(cx, |m, cx| m.preview(Some(id.to_string()), cx)),
            Pic::Text => {
                let Some(conv) = self.draft_of.as_deref() else {
                    return;
                };
                // Copied: the preview keeps the file's id and name, the task reads it by id.
                let name = self
                    .model
                    .read(cx)
                    .files(conv)
                    .iter()
                    .find(|f| f.id == id)
                    .map(|f| f.name.clone());
                if let Some(name) = name {
                    self.model
                        .update(cx, |m, cx| m.preview_kept_text(id.to_string(), name, cx));
                }
            }
            Pic::Loading | Pic::None => {}
        }
    }

    /// A file out of the draft; the notice can bring it back. The focus goes to the next chip,
    /// else the field.
    fn remove_file(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(conv) = self.draft_of.clone() else {
            return;
        };
        // Allocated: the draft's list as it will be.
        let mut files = self.model.read(cx).files(&conv).to_vec();
        let Some(at) = files.iter().position(|f| f.id == id) else {
            return;
        };
        let gone = files.remove(at);
        let next = files.get(at).or(files.last()).map(|f| f.id.clone());
        self.model.update(cx, |m, cx| m.remove_file(&conv, id, cx));
        self.chip_focus.remove(id);
        match next {
            Some(next) => {
                let f = self.chip_focus_of(&next, cx);
                window.focus(&f);
            }
            None => self.focus(window, cx),
        }
        if let Some(f) = &self.on_file_removed {
            f(conv, at, gone, window, cx);
        }
    }

    /// A file moved by `by` places in the draft (Alt+arrows), or before file `before` (a drop).
    fn move_file(&mut self, id: &str, to: Move, cx: &mut Context<Self>) {
        let Some(conv) = self.draft_of.clone() else {
            return;
        };
        // Allocated: the draft's list as it will be.
        let mut files = self.model.read(cx).files(&conv).to_vec();
        let Some(at) = files.iter().position(|f| f.id == id) else {
            return;
        };
        let target = match to {
            Move::By(by) => at.saturating_add_signed(by).min(files.len() - 1),
            Move::To(other) => match files.iter().position(|f| f.id == other) {
                Some(k) => k,
                None => return,
            },
        };
        if target == at {
            return;
        }
        let f = files.remove(at);
        files.insert(target, f);
        self.model.update(cx, |m, cx| m.set_files(&conv, files, cx));
    }

    /// The draft's files above the field; None while it has none and none is on its way.
    pub(super) fn render_files(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let conv = self.draft_of.clone()?;
        // Copied: the row is drawn from the list while the model is updated for pictures.
        let files = self.model.read(cx).files(&conv).to_vec();
        // The editor being read counts as a file on its way, without a chip: the line under
        // the composer says it (nothing shows, then goes, for a read that finds nothing).
        let model = self.model.read(cx);
        let joining = model
            .joining(&conv)
            .saturating_sub(usize::from(model.editor_reading.as_deref() == Some(&conv)));
        if files.is_empty() && joining == 0 {
            self.chip_focus.clear();
            return None;
        }
        self.chip_focus
            .retain(|k, _| files.iter().any(|f| f.id == *k));
        let theme = cx.theme().clone();
        let previewing = self.model.read(cx).previewing();
        let mut chips = Vec::with_capacity(files.len() + joining);
        for f in files {
            let pic = self.model.update(cx, |m, cx| m.pic(&f.id, cx));
            let image = matches!(pic, Pic::Ready(_));
            let opens = image || matches!(pic, Pic::Text);
            let focus = self.chip_focus_of(&f.id, cx);
            let focused = focus.is_focused(window);
            // Allocated: the chip's stable id (its file's), its name drawn, and its file's id
            // for the handlers below, once per chip drawn.
            let group: SharedString = format!("chip-{}", f.id).into();
            let name: SharedString = f.name.clone().into();
            // A piece of a file is named by its path (`src/main.rs:12-18`): the chip shows its
            // end, the tooltip all of it. Allocated: that end, for such a piece only; else the
            // name shared.
            let shown: SharedString = match f.name.rsplit_once('/') {
                Some((_, end)) => end.to_string().into(),
                None => name.clone(),
            };
            let id = f.id.clone();
            let body = match &pic {
                Pic::Ready(pic) => div()
                    .size(size::CHIP)
                    .rounded(radius::MD)
                    .overflow_hidden()
                    .child(
                        img(std::sync::Arc::clone(pic))
                            .size(size::CHIP)
                            .rounded(radius::MD)
                            .object_fit(ObjectFit::Cover),
                    ),
                Pic::Loading => div()
                    .size(size::CHIP)
                    .rounded(radius::MD)
                    .bg(theme.bg_hover),
                Pic::None | Pic::Text => div()
                    .h(size::CHIP)
                    .max_w(size::CHIP_FILE)
                    .flex()
                    .items_center()
                    .gap(space::S2)
                    .px(space::S3)
                    .rounded(radius::MD)
                    .bg(theme.bg_hover)
                    .child(Icon::new(IconName::FileText).size(IconSize::Md))
                    .child(
                        div()
                            .flex()
                            .min_w_0()
                            .text_scale(TextSize::Sm)
                            .text_color(theme.text)
                            .child(OneLine::new(shown)),
                    ),
            };
            // Copied: each handler owns the id of the file it acts on.
            let (open_id, remove_id, left_id, right_id, drop_id) =
                (id.clone(), id.clone(), id.clone(), id.clone(), id.clone());
            chips.push(
                div()
                    .id(group.clone())
                    .group(group.clone())
                    .relative()
                    .track_focus(&focus)
                    .key_context("FileChip")
                    .rounded(radius::MD)
                    .when(focused && alpaa_ui::focus_visible(cx), |d| {
                        d.child(alpaa_ui::focus::focus_ring(radius::MD, cx))
                    })
                    // Only an image or a text file opens on a click.
                    .when(opens, |d| d.cursor_pointer())
                    // None while an image is open above: GPUI keeps a tooltip that something
                    // came to cover until the pointer leaves.
                    .when(!previewing, |d| {
                        d.tooltip(alpaa_ui::Tooltip::text(match pic {
                            Pic::Ready(_) => SharedString::from(s::image_open()),
                            // Copied: the tooltip owns its line.
                            _ => name.clone(),
                        }))
                    })
                    .on_click(cx.listener(move |this, _, _, cx| this.open_file(&open_id, cx)))
                    .on_action(cx.listener({
                        let id = id.clone();
                        move |this, _: &OpenFile, _, cx| this.open_file(&id, cx)
                    }))
                    .on_action(cx.listener(move |this, _: &RemoveFile, window, cx| {
                        this.remove_file(&remove_id, window, cx)
                    }))
                    .on_action(cx.listener(move |this, _: &MoveFileLeft, _, cx| {
                        this.move_file(&left_id, Move::By(-1), cx)
                    }))
                    .on_action(cx.listener(move |this, _: &MoveFileRight, _, cx| {
                        this.move_file(&right_id, Move::By(1), cx)
                    }))
                    .on_drag(
                        DraggedFile {
                            id: id.clone(),
                            name: name.clone(),
                        },
                        |dragged, _, _, cx| cx.new(|_| dragged.clone()),
                    )
                    .drag_over::<DraggedFile>(|style, _, _, cx| style.bg(cx.theme().bg_active))
                    .on_drop(cx.listener(move |this, dragged: &DraggedFile, _, cx| {
                        this.move_file(&dragged.id, Move::To(drop_id.clone()), cx)
                    }))
                    .child(body)
                    .child(
                        div().absolute().top(-space::S2).right(-space::S2).child(
                            IconButton::new(
                                SharedString::from(format!("chip-x-{}", f.id)),
                                IconName::X,
                                s::file_remove(),
                            )
                            .size(alpaa_ui::ButtonSize::Sm)
                            .tab_stop(false)
                            .reveal_on_hover(group)
                            .revealed(focused)
                            .on_click(cx.listener(
                                move |this, _, window, cx| this.remove_file(&id, window, cx),
                            )),
                        ),
                    )
                    .into_any_element(),
            );
        }
        // Those on their way: a quiet square each, where they will show.
        for k in 0..joining {
            chips.push(
                div()
                    .id(("chip-joining", k))
                    .size(size::CHIP)
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(radius::MD)
                    .bg(theme.bg_hover)
                    .text_scale(TextSize::Xs)
                    .text_color(theme.text_faint)
                    .child(s::file_joining())
                    .into_any_element(),
            );
        }
        Some(
            div()
                .flex()
                .flex_wrap()
                .gap(space::S2)
                .pt(space::S1)
                .children(chips)
                .into_any_element(),
        )
    }
}

/// Where a file moves.
enum Move {
    By(isize),
    To(String),
}
