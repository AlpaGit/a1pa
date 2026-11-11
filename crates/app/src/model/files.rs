//! The files joined to a conversation's draft (`alpaa_engine::files`): joined from a paste, a
//! drop or the file picker, kept by the engine off the UI thread, and their pictures decoded
//! once, small, off it too (AGENTS.md §8: no IO on the main thread).

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use alpaa_engine::conversations::Attachment;
use alpaa_engine::{Engine, clip};
use gpui::{AppContext, Context, RenderImage};

use super::{Change, Model};

/// A file's picture, as drawn.
// Clone: a view copies the handle of a decoded picture, never its pixels.
#[derive(Clone)]
pub enum Pic {
    Loading,
    Ready(Arc<RenderImage>),
    /// Not an image, or one that does not decode: shown as a file.
    None,
    /// A text file: shown as a file, opened whole as its words.
    Text,
}

/// The longest side a picture is decoded to: a chip and a sent message's image draw within it,
/// at twice their size for a sharp screen.
const SIDE: u32 = 480;
/// The longest side of an image opened whole, for its preview.
const PREVIEW_SIDE: u32 = 2560;
/// Pictures kept decoded: those shown recently.
const KEPT: usize = 96;

/// The decoded pictures, by file id, the least recent first.
#[derive(Default)]
pub struct Pics {
    pics: HashMap<String, Pic>,
    order: VecDeque<String>,
    /// The image opened whole, and its picture.
    pub preview: Option<(String, Pic)>,
    /// The images the preview goes through with the arrows (those of its message), in order.
    among: Vec<String>,
    /// The text file opened whole, if any.
    text: Option<TextPreview>,
    /// Counts the previews asked for: a draft's file read after another was asked for is left.
    asked: u64,
}

/// A text file opened whole (a file of the draft, a file of a sent message): its name and its
/// words. Shared: the overlay copies a pointer, never the words.
#[derive(Clone)]
pub struct TextPreview {
    /// Which preview this is (`Pics::asked`): the overlay takes the focus once per preview.
    pub seq: u64,
    pub name: gpui::SharedString,
    pub text: Arc<str>,
}

impl Model {
    /// The files joined to a conversation's draft, in their order.
    /// While a message of it is being edited, the edit's chips (`edit_files`).
    pub fn files(&self, id: &str) -> &[Attachment] {
        if let Some(e) = self.edit_files.get(id) {
            return &e.files;
        }
        self.meta(id).map_or(&[], |m| m.files.as_slice())
    }

    /// Joins files to the shown conversation's draft (a new conversation if none is shown):
    /// kept off the UI thread, then listed after those already there.
    pub fn join(&mut self, clips: Vec<clip::Clip>, cx: &mut Context<Model>) {
        // Copied: the conversation the files go to.
        let to = self.current.clone();
        self.join_in(to, clips, cx);
    }

    /// Joins files to conversation `to`'s draft (a new conversation for None): what a slow read
    /// asked for one conversation goes there, wherever the user is by then.
    pub fn join_in(&mut self, to: Option<String>, clips: Vec<clip::Clip>, cx: &mut Context<Model>) {
        if clips.is_empty() {
            return;
        }
        let id = match to {
            Some(id) => id,
            None => self.new_conversation(cx),
        };
        let n = clip::count(&clips);
        *self.joining.entry(id.clone()).or_default() += n;
        self.join_failed = None;
        self.editor_miss = None;
        // Copied: the event names its conversation; the chips on their way show at once.
        cx.emit(Change::Files(id.clone()));
        cx.notify();
        // Shared with the task that keeps the files.
        let engine = Arc::clone(&self.engine);
        cx.spawn(async move |this, cx| {
            let kept = cx
                .background_spawn(async move {
                    clip::keep(
                        clips,
                        &|name, bytes| engine.put_file(name, bytes),
                        &|path| engine.put_path(path),
                        &|url| engine.fetch_file(url),
                    )
                })
                .await;
            this.update(cx, |m, cx| m.joined(&id, n, kept, cx)).ok();
        })
        .detach();
    }

    /// What is selected in the editor open beside a1pa, joined to the shown conversation's
    /// draft (a new conversation if none is shown): read off the UI thread, then kept as a
    /// paste is. A read that finds nothing says why under the composer (`editor_miss`).
    pub fn join_editor(&mut self, cx: &mut Context<Model>) {
        // One read at a time: the editor keeps one client, a second would cut the first.
        if self.editor_reading.is_some() {
            return;
        }
        // None: the empty screen, where a conversation is made only once something comes.
        // Copied: the task names the conversation it reads for.
        let id = self.current.clone();
        // Copied: the read runs on another thread, the conversation's folders rank the
        // editors there.
        let folders = id
            .as_deref()
            .and_then(|id| self.meta(id))
            .map(|m| m.folders.clone())
            .unwrap_or_default();
        if let Some(id) = &id {
            // Counted as a file on its way, so a send waits for it; no chip shows for it (the
            // line under the composer says the read).
            *self.joining.entry(id.clone()).or_default() += 1;
        }
        // Copied: the line under the composer names its conversation ("" for none shown).
        self.editor_reading = Some(id.clone().unwrap_or_default());
        self.join_failed = None;
        self.editor_miss = None;
        cx.notify();
        // Shared with the task that keeps the files.
        let engine = Arc::clone(&self.engine);
        cx.spawn(async move |this, cx| {
            let read = cx
                .background_spawn(async move {
                    let pinned = alpaa_engine::editor::pinned_port();
                    alpaa_engine::editor::pick(&folders, pinned).map(|clips| {
                        clip::keep(
                            clips,
                            &|name, bytes| engine.put_file(name, bytes),
                            &|path| engine.put_path(path),
                            &|url| engine.fetch_file(url),
                        )
                    })
                })
                .await;
            this.update(cx, |m, cx| {
                m.editor_reading = None;
                match (read, id) {
                    (Ok(kept), Some(id)) => m.joined(&id, 1, kept, cx),
                    (Ok(kept), None) => {
                        let id = m.new_conversation(cx);
                        // Copied: counted as the others, taken back by `joined`.
                        *m.joining.entry(id.clone()).or_default() += 1;
                        m.joined(&id, 1, kept, cx);
                    }
                    (Err(miss), id) => {
                        m.editor_miss = Some((id.clone().unwrap_or_default(), miss));
                        match id {
                            Some(id) => m.joined(&id, 1, (Vec::new(), 0), cx),
                            None => cx.notify(),
                        }
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    fn joined(
        &mut self,
        id: &str,
        n: usize,
        (kept, failed): (Vec<Attachment>, usize),
        cx: &mut Context<Model>,
    ) {
        if let Some(left) = self.joining.get_mut(id) {
            *left = left.saturating_sub(n);
            if *left == 0 {
                self.joining.remove(id);
            }
        }
        if failed > 0 {
            self.join_failed = Some(id.to_string());
        }
        // Allocated: the draft's list as it will be, shown at once, and those it gains, handed
        // to the engine, which adds them to its own (another front end may add some at once).
        let mut files = self.files(id).to_vec();
        let mut added = Vec::with_capacity(kept.len());
        for a in kept {
            if !files.iter().any(|f| f.id == a.id) {
                // Copied: the list shows it now; the engine keeps its own.
                files.push(a.clone());
                added.push(a);
            }
        }
        if self.editing(id) {
            // Joined during an edit: a chip of the edit, the draft's files untouched.
            self.set_edit_chips(id, files, cx);
            return;
        }
        self.show_files(id, files, cx);
        if !added.is_empty() {
            self.engine.add_files(id, added);
        }
    }

    /// The draft's files from now on (a new order, one brought back): shown at once, kept by
    /// the engine.
    pub fn set_files(&mut self, id: &str, files: Vec<Attachment>, cx: &mut Context<Model>) {
        if self.editing(id) {
            self.set_edit_chips(id, files, cx);
            return;
        }
        // Copied: the list shows them now; the engine keeps its own.
        self.show_files(id, files.clone(), cx);
        self.engine.attach(id, files);
    }

    /// File `file` taken out of the draft: shown at once, told to the engine.
    pub fn remove_file(&mut self, id: &str, file: &str, cx: &mut Context<Model>) {
        // Allocated: the draft's list as it will be, shown at once.
        let files = self
            .files(id)
            .iter()
            .filter(|f| f.id != file)
            .cloned()
            .collect();
        if self.editing(id) {
            self.set_edit_chips(id, files, cx);
            return;
        }
        self.show_files(id, files, cx);
        self.engine.remove_file(id, file);
    }

    /// The draft's files as the list shows them, until the engine's list comes back.
    fn show_files(&mut self, id: &str, files: Vec<Attachment>, cx: &mut Context<Model>) {
        if let Some(m) = self.list.iter_mut().find(|m| m.id == id) {
            m.files = files;
        }
        // Copied: the event names its conversation.
        cx.emit(Change::Files(id.to_string()));
        cx.notify();
    }

    /// How many files are being joined to a conversation (read, kept, fetched).
    pub fn joining(&self, id: &str) -> usize {
        self.joining.get(id).copied().unwrap_or(0)
    }

    /// A file's picture: decoded once, off the UI thread; `Loading` meanwhile.
    pub fn pic(&mut self, file: &str, cx: &mut Context<Model>) -> Pic {
        if let Some(p) = self.pics.pics.get(file) {
            // Seen again: the most recent (a few dozen keys, looked through in place).
            if let Some(k) = self.pics.order.iter().position(|o| o == file)
                && let Some(o) = self.pics.order.remove(k)
            {
                self.pics.order.push_back(o);
            }
            return p.clone();
        }
        // Allocated: the cache's key, and the task's copy of it.
        let key = file.to_string();
        self.pics.pics.insert(key.clone(), Pic::Loading);
        self.pics.order.push_back(key.clone());
        while self.pics.order.len() > KEPT {
            if let Some(old) = self.pics.order.pop_front()
                && let Some(Pic::Ready(pic)) = self.pics.pics.remove(&old)
            {
                forget(pic, cx);
            }
        }
        // Shared with the task that reads the file.
        let engine = Arc::clone(&self.engine);
        cx.spawn(async move |this, cx| {
            let read = key.clone();
            let pic = cx
                .background_spawn(async move { decode(&engine, &read, SIDE, true) })
                .await;
            this.update(cx, |m, cx| {
                if let Some(p) = m.pics.pics.get_mut(&key) {
                    *p = pic;
                }
                cx.emit(Change::Pics);
                cx.notify();
            })
            .ok();
        })
        .detach();
        Pic::Loading
    }

    /// Opens an image whole, above everything; None closes it (or a text file opened whole).
    pub fn preview(&mut self, file: Option<String>, cx: &mut Context<Model>) {
        if let Some((_, Pic::Ready(pic))) = self.pics.preview.take() {
            forget(pic, cx);
        }
        self.pics.among.clear();
        self.pics.text = None;
        self.pics.asked += 1;
        let Some(file) = file else {
            cx.notify();
            return;
        };
        // Copied: the preview keeps the id it shows; the task reads the file by it.
        self.pics.preview = Some((file.clone(), Pic::Loading));
        let engine = Arc::clone(&self.engine);
        cx.spawn(async move |this, cx| {
            let read = file.clone();
            let pic = cx
                .background_spawn(async move { decode(&engine, &read, PREVIEW_SIDE, false) })
                .await;
            this.update(cx, |m, cx| {
                if let Some((shown, p)) = m.pics.preview.as_mut()
                    && *shown == file
                {
                    *p = pic;
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    pub fn previewed(&self) -> Option<&(String, Pic)> {
        self.pics.preview.as_ref()
    }

    /// The text file opened whole, if any.
    pub fn previewed_text(&self) -> Option<&TextPreview> {
        self.pics.text.as_ref()
    }

    /// Something opened whole covers the window (an image, a text file): nothing under it shows
    /// a tooltip.
    pub fn previewing(&self) -> bool {
        self.pics.preview.is_some() || self.pics.text.is_some()
    }

    /// Opens a text file whole, its words known (a file of a sent message).
    pub fn preview_text(
        &mut self,
        name: gpui::SharedString,
        text: Arc<str>,
        cx: &mut Context<Model>,
    ) {
        self.preview(None, cx);
        self.pics.text = Some(TextPreview {
            seq: self.pics.asked,
            name,
            text,
        });
        cx.notify();
    }

    /// Opens a draft's file whole if it is text: read off the UI thread, nothing opens for
    /// another sort of file (an archive) or one asked for since.
    pub fn preview_kept_text(&mut self, id: String, name: String, cx: &mut Context<Model>) {
        self.preview(None, cx);
        let asked = self.pics.asked;
        // Shared with the task that reads the file.
        let engine = Arc::clone(&self.engine);
        cx.spawn(async move |this, cx| {
            let text = cx
                .background_spawn(async move {
                    let bytes = engine.file(&id)?;
                    let text = alpaa_engine::files::sort(&bytes) == alpaa_engine::files::Sort::Text;
                    // Allocated: the words in one shared buffer the overlay reads, copied once
                    // from the file's bytes (twice only for a character cut past the first
                    // bytes looked at).
                    text.then(|| Arc::<str>::from(String::from_utf8_lossy(&bytes).as_ref()))
                })
                .await;
            this.update(cx, |m, cx| {
                if let Some(text) = text
                    && m.pics.asked == asked
                {
                    m.pics.text = Some(TextPreview {
                        seq: asked,
                        name: name.into(),
                        text,
                    });
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Opens image `at` of `ids` whole (a message's images): the arrows go through the others.
    pub fn preview_among(&mut self, ids: Vec<String>, at: usize, cx: &mut Context<Model>) {
        let Some(id) = ids.get(at).cloned() else {
            return;
        };
        self.preview(Some(id), cx);
        self.pics.among = ids;
    }

    /// The image `by` places from the one opened whole, among those of its message; nothing
    /// past the first or the last.
    pub fn preview_step(&mut self, by: isize, cx: &mut Context<Model>) {
        let Some((shown, _)) = &self.pics.preview else {
            return;
        };
        let Some(at) = self.pics.among.iter().position(|i| i == shown) else {
            return;
        };
        let Some(to) = at
            .checked_add_signed(by)
            .filter(|k| *k < self.pics.among.len())
        else {
            return;
        };
        // Taken: the list stays as it was once the preview moves (`preview` empties it).
        let among = std::mem::take(&mut self.pics.among);
        self.preview_among(among, to, cx);
    }
}

/// A picture no longer drawn, out of the GPU's memory, where GPUI keeps every picture it drew
/// until told. After the frame: a window being drawn is not among those it would look through.
fn forget(pic: Arc<RenderImage>, cx: &mut Context<Model>) {
    cx.defer(move |cx| cx.drop_image(pic, None));
}

/// A kept file decoded as a picture, its longest side `side` at most (`square`: its middle
/// square), in the BGRA order GPUI draws.
fn decode(engine: &Engine, file: &str, side: u32, square: bool) -> Pic {
    // An archive or a PDF is not read whole to learn it draws nothing.
    if !engine.is_image(file) {
        return if engine.is_text(file) {
            Pic::Text
        } else {
            Pic::None
        };
    }
    let Some(bytes) = engine.file(file) else {
        return Pic::None;
    };
    let Ok(mut pic) = image::load_from_memory(&bytes) else {
        return Pic::None;
    };
    // A chip and a sent message's image are squares: their picture is the image's middle.
    if square {
        let (w, h) = (pic.width(), pic.height());
        let s = w.min(h);
        pic = pic.crop_imm((w - s) / 2, (h - s) / 2, s, s);
    }
    let pic = if pic.width().max(pic.height()) > side {
        pic.thumbnail(side, side)
    } else {
        pic
    };
    let mut rgba = pic.into_rgba8();
    for px in rgba.chunks_exact_mut(4) {
        px.swap(0, 2);
    }
    // Allocated: the one frame of the picture, handed to GPUI.
    Pic::Ready(Arc::new(RenderImage::new(vec![image::Frame::new(rgba)])))
}
