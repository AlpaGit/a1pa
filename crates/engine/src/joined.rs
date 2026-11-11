//! The files the user joins to messages, as the engine keeps them for every front end (`files`):
//! kept by their bytes or by their path, an image's address fetched, listed in a draft, read
//! back. Each one reads or writes the disk: a front end calls them off its UI thread.

use std::path::PathBuf;
use std::sync::Arc;

use alpaa_memory::store::ImageId;

use crate::chat::Chat;
use crate::conversations::Attachment;
use crate::{Engine, Inner, attach, files};

impl Engine {
    /// A sent message of conversation `id` (its first id, its text as logged) back as an edit:
    /// its words for the field, and its files as chips (`attach::edited`), the message's images
    /// first. Reads, and may write, the disk, and opens the conversation if it is not open yet: a
    /// front end calls it off its UI thread, never from the engine's own.
    pub fn edit_of(&self, id: &str, first: u64, text: &str) -> (String, Vec<Attachment>) {
        let images = self
            .inner
            .rt
            .block_on(self.inner.chat(id))
            .map(|c| images_in(&c, first))
            .unwrap_or_default();
        attach::edited(&self.inner.files, text, &images)
    }

    /// Keeps a file the user joins to a message, once whatever its name; answers it as the
    /// draft lists it. None: the disk refused it (the log says why).
    pub fn put_file(&self, name: String, bytes: &[u8]) -> Option<Attachment> {
        kept(self.inner.files.put(bytes), name)
    }

    /// Keeps the file at `path` (dropped, picked, copied in a file manager), read a piece at a
    /// time, under its own name. None: gone, a folder, or the disk refused it (the log says why).
    pub fn put_path(&self, path: PathBuf) -> Option<Attachment> {
        // Allocated: the attachment owns its name.
        let name = path
            .file_name()
            .map_or_else(|| "file".into(), |n| n.to_string_lossy().into_owned());
        let kept_as = self.inner.files.put_path(&path);
        if let Err(e) = &kept_as {
            tracing::warn!("joining {}: {e}", path.display());
        }
        kept(kept_as, name)
    }

    /// The files joined to a conversation's draft from now on, in their order: every front end
    /// shows them (`Meta::files`).
    pub fn attach(&self, id: &str, files: Vec<Attachment>) {
        self.inner.convs.lock().update(id, |m| m.files = files);
        self.inner.emit_conversations();
    }

    /// Files joined to a conversation's draft, after those it lists; one already there stays
    /// where it is.
    pub fn add_files(&self, id: &str, files: Vec<Attachment>) {
        self.inner.convs.lock().update(id, |m| {
            for f in files {
                if !m.files.iter().any(|g| g.id == f.id) {
                    m.files.push(f);
                }
            }
        });
        self.inner.emit_conversations();
    }

    /// File `file` (its id) taken out of a conversation's draft.
    pub fn remove_file(&self, id: &str, file: &str) {
        self.inner
            .convs
            .lock()
            .update(id, |m| m.files.retain(|f| f.id != file));
        self.inner.emit_conversations();
    }

    /// The image at a web address (an image of a copied page), fetched on the user's gesture and
    /// kept; None: it could not be had (the log says why). It waits for the network, on the
    /// caller's thread: never the UI's, never the engine's own.
    pub fn fetch_file(&self, url: &str) -> Option<Attachment> {
        let (name, bytes) = files::fetch(url)?;
        self.put_file(name, &bytes)
    }

    /// A kept file's bytes (a front end draws an image from them).
    pub fn file(&self, id: &str) -> Option<Arc<[u8]>> {
        self.inner.files.get(id)
    }

    /// Whether a kept file is an image, from its first bytes alone: a file of any size is read
    /// whole only to be drawn.
    pub fn is_image(&self, id: &str) -> bool {
        self.inner
            .files
            .head(id, files::SNIFF)
            .is_some_and(|(head, _)| matches!(files::sort(&head), files::Sort::Image(_)))
    }

    /// Whether a kept file is text, from its first bytes alone (`files::sort`).
    pub fn is_text(&self, id: &str) -> bool {
        self.inner
            .files
            .head(id, files::SNIFF)
            .is_some_and(|(head, _)| files::sort(&head) == files::Sort::Text)
    }

    /// A kept image made small, its longest side `side` pixels at most (between 16 and 1024):
    /// a JPEG, or a PNG when it has transparency. None: not kept, or no image.
    pub fn picture(&self, id: &str, side: u32) -> Option<Vec<u8>> {
        if !self.is_image(id) {
            return None;
        }
        let bytes = self.inner.files.get(id)?;
        let pic = image::load_from_memory(&bytes).ok()?;
        let side = side.clamp(16, 1024);
        let pic = if pic.width().max(pic.height()) > side {
            pic.thumbnail(side, side)
        } else {
            pic
        };
        // Allocated: the small picture, handed to the front end.
        let mut out = std::io::Cursor::new(Vec::new());
        let written = if pic.color().has_alpha() {
            pic.write_to(&mut out, image::ImageFormat::Png)
        } else {
            image::DynamicImage::ImageRgb8(pic.to_rgb8())
                .write_to(&mut out, image::ImageFormat::Jpeg)
        };
        written.ok()?;
        Some(out.into_inner())
    }
}

fn kept(id: std::io::Result<String>, name: String) -> Option<Attachment> {
    match id {
        Ok(id) => Some(Attachment { id, name }),
        Err(e) => {
            tracing::error!("a file joined to a message was not kept: {e}");
            None
        }
    }
}

/// The images of the message that starts at `at` in `chat` (its pages joined).
fn images_in(chat: &Chat, at: u64) -> Vec<ImageId> {
    let end = (at..chat.mem.count())
        .find(|&i| chat.mem.message(i).is_none_or(|r| !r.more))
        .map_or(at, |i| i + 1);
    chat.mem.say(at, end).1
}

impl Inner {
    /// The images of the message that starts at `at` in conversation `id`, if it is open.
    pub(crate) fn images_of(&self, id: &str, at: u64) -> Vec<ImageId> {
        // Shared: the chat's handle, out of the lock before its memory is read.
        let chat = self.chats.lock().get(id).map(std::sync::Arc::clone);
        chat.map(|c| images_in(&c, at)).unwrap_or_default()
    }
}
