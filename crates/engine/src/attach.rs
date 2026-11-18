//! The files of the user's messages (`files`), as the journal keeps them and as a model gets them.
//!
//! - An image is logged by its id with the message (docs/MEMORY.md §2.5), and goes to the model
//!   at each call, made smaller there if its API needs it. A model that reads no image gets a
//!   short note in its place, never a refusal (AGENTS.md §3).
//! - A text file goes into the message's text, whole, under its name. A coding agent at work in
//!   the conversation's folders gets one larger than `BY_PATH` by where a1pa keeps it instead,
//!   and reads what it needs of it with its own tools; the journal keeps it whole either way.
//! - Any other file (a PDF, an archive) is named in the text with where it is kept, from a1pa's
//!   data folder in the journal, on this machine in what a model gets: a coding agent reads it
//!   there with its own tools. A model that reads PDFs (`Caps::pdf_bytes`) gets them whole too.

use std::borrow::Cow;
use std::fmt::Write as _;

use alpaa_core::{Img, Kind, PDF, Provider, Say};
use alpaa_memory::store::ImageId;
use alpaa_memory::{Memory, NewMsg, Sent};

use crate::Inner;
use crate::chat::Range;
use crate::conversations::{Attachment, Out};
use crate::files::{self, Sort, Store};
use crate::sent_files::SentKind;

mod pages;

/// The tokens a PDF's page takes in a request: the high end of its text, plus the image of the
/// page (about 1,600 for a page-sized image), rounded up (platform.claude.com, PDF support, read
/// 2026-11-09: 1,500 to 3,000 tokens of text a page, and each page as an image).
pub(crate) const PAGE_TOKENS: u64 = 5_000;

/// The pages of PDFs a request carries at most: 100 under a window of a million tokens, 600
/// from there (platform.claude.com, PDF support, read 2026-11-09), the strictest documented
/// count, kept for every model that reads PDFs.
fn pages_at_most(context: u64) -> u64 {
    if context < 1_000_000 { 100 } else { 600 }
}

/// Past this many bytes, a text file goes to a coding agent at work in the conversation's
/// folders by where a1pa keeps it, not in its message (the user's choice, 2026-11-09): the agent
/// reads what it needs of it with its own tools. A model with no tools of its own gets it whole,
/// as the same text pasted.
pub(crate) const BY_PATH: usize = 64 * 1024;

/// What a model that reads no image gets for a message's images. Allocated: the note, added to
/// the message's text.
fn unseen(n: usize) -> String {
    if n == 1 {
        "[an image here, not shown: this model does not read images]".into()
    } else {
        format!("[{n} images here, not shown: this model does not read images]")
    }
}

/// The message to log for `out`: its text with its text files and the names of its other files
/// after it, and its images by id.
pub(crate) fn message(inner: &Inner, out: &Out) -> NewMsg {
    let (text, images) = compose(&inner.files, out);
    NewMsg {
        images,
        ..NewMsg::new(Kind::User, text)
    }
}

/// The text `out` is logged with (a crash's receipt is found by it, `chat::send`).
pub(crate) fn logged(store: &Store, out: &Out) -> String {
    compose(store, out).0
}

fn compose(store: &Store, out: &Out) -> (String, Vec<ImageId>) {
    if out.files.is_empty() {
        // Allocated: the journal takes its own copy; the meta keeps the message on its way.
        return (out.text.clone(), Vec::new());
    }
    // Allocated: the message's text grows by its files.
    let mut text = out.text.clone();
    // Allocated: the ids the journal logs with the message.
    let mut images = Vec::new();
    for f in &out.files {
        // What it is, from its first bytes alone: a file of any size is read whole only to go
        // into the text.
        let Some((head, len)) = store.head(&f.id, files::SNIFF) else {
            // Allocated: a note in the message's text, rare (a file the store lost).
            line(&mut text, &format!("[{} could not be read]", f.name));
            continue;
        };
        match files::sort(&head) {
            Sort::Image(_) => {
                if let Some(id) = files::parse(&f.id) {
                    images.push(id);
                }
            }
            Sort::Text => {
                let Some(bytes) = store.get(&f.id) else {
                    // Allocated: a note in the message's text, rare (a file the store lost).
                    line(&mut text, &format!("[{} could not be read]", f.name));
                    continue;
                };
                let content = String::from_utf8_lossy(&bytes);
                let fence = "`".repeat(longest_run(&content, '`').max(2) + 1);
                // Its last line end only: the fence closes on the next line, and the rest of its
                // ends (blank lines, spaces) stay, so `kept` finds the file by its words.
                let words = content.strip_suffix('\n').unwrap_or(&content);
                // Allocated: the file's block, its name and fence around its words, the fence
                // marked as a joined file's (`sent_files::MARK`).
                let mark = crate::sent_files::MARK;
                line(&mut text, &format!("{}:\n{fence}{mark}\n{words}", f.name));
                text.push('\n');
                text.push_str(&fence);
            }
            Sort::Pdf => {
                // Always `.pdf`, whatever the name says (`SCAN.PDF`, none): a model that reads
                // PDFs finds it by it (`pdfs`), an agent's tools open it by it.
                let at = store.link(&f.id, Some("pdf"));
                line(&mut text, &kept_note(&f.name, len, &at));
            }
            Sort::Other => {
                let at = store.link(&f.id, ext(&f.name));
                line(&mut text, &kept_note(&f.name, len, &at));
            }
        }
    }
    (text, images)
}

/// The extension a kept file is linked under (`Store::link`): its own, by which an agent's
/// tools know how to open it.
fn ext(name: &str) -> Option<&str> {
    std::path::Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .filter(|e| e.len() <= 16 && e.chars().all(|c| c.is_ascii_alphanumeric()))
}

/// How a message names a file by where a1pa keeps it, from its data folder: the journal holds
/// no machine's path (`Store::expand` gives it to the model). Allocated: the note, for the text.
pub(crate) fn kept_note(name: &str, len: u64, at: &str) -> String {
    format!("[file {name}, {}, {} {at}]", size(len), files::KEPT_AT)
}

/// `piece` after `text`, a blank line between.
fn line(text: &mut String, piece: &str) {
    if !text.trim().is_empty() {
        text.push_str("\n\n");
    } else {
        text.clear();
    }
    text.push_str(piece);
}

/// The longest run of `c` in `s`: a fence longer than it holds the file whole.
fn longest_run(s: &str, c: char) -> usize {
    let (mut best, mut run) = (0, 0);
    for ch in s.chars() {
        run = if ch == c { run + 1 } else { 0 };
        best = best.max(run);
    }
    best
}

/// A file's size as a note says it. Allocated: words of the note.
fn size(bytes: u64) -> String {
    match bytes {
        b if b < 1024 => format!("{b} B"),
        b if b < 1024 * 1024 => format!("{} KB", b.div_ceil(1024)),
        b => format!("{:.1} MB", b as f64 / (1024.0 * 1024.0)),
    }
}

/// The images of `ids` as a model gets them: their bytes from the store, under the type they
/// are. One the store lost is left out (the log says so). Allocated: the call's list of images,
/// their bytes shared with the store's read.
pub(crate) fn images(store: &Store, ids: &[ImageId]) -> Vec<Img> {
    ids.iter()
        .filter_map(|id| {
            let bytes = store.get(&files::hex(id))?;
            let Sort::Image(mime) = files::sort(&bytes) else {
                return None;
            };
            Some(Img {
                // Allocated: the call owns its media type.
                mime: mime.to_string(),
                data: bytes,
            })
        })
        .collect()
}

/// What the model of a call reads of a message's files. Copied: five plain values.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Reader {
    /// It reads images.
    pub vision: bool,
    /// The bytes of PDFs it reads whole, left in the request (0: none): each message's PDFs take
    /// their share (`for_model`).
    pub pdf_bytes: u64,
    /// The pages of PDFs left in the request: two thirds of the model's window at `PAGE_TOKENS`
    /// a page, and never past a provider's count of pages (`pages_at_most`).
    pub pdf_pages: u64,
    /// It reads the files a1pa keeps with its own tools: a coding agent at work in the
    /// conversation's folders.
    pub tools: bool,
    /// Each image of a message goes with a note of where it is kept (`[image kept at <path>]`):
    /// an agent names it to `generate_image` to start from it, or opens it with its tools. For
    /// the conversations begun with it (`IMAGE_FROM`): one begun before reads what it read.
    pub paths: bool,
}

impl Reader {
    /// What `model` of `provider` reads, in conversation `id` (as the model says: never by its
    /// name).
    pub(crate) fn of(
        inner: &Inner,
        id: &str,
        provider: &dyn Provider,
        pick: &alpaa_core::Pick,
    ) -> Reader {
        let model = &pick.model;
        let caps = provider.caps(model);
        Reader {
            vision: caps.vision,
            pdf_bytes: caps.pdf_bytes,
            pdf_pages: if caps.pdf_bytes > 0 {
                (caps.context * 2 / 3 / PAGE_TOKENS).min(pages_at_most(caps.context))
            } else {
                0
            },
            tools: !provider.modes(model).is_empty() && inner.work_with(id, Some(pick)).is_some(),
            paths: inner.began(id) >= crate::conversations::IMAGE_FROM,
        }
    }

    /// What the model conversation `id` runs on reads; nothing when it runs on none.
    pub(crate) fn for_chat(inner: &Inner, id: &str) -> Reader {
        let Some(pick) = inner.pick_of(id) else {
            return Reader::default();
        };
        inner
            .provider(&pick.connector)
            .map_or_else(Reader::default, |p| {
                Reader::of(inner, id, p.as_ref(), &pick)
            })
    }
}

/// A message's text and files for a model: a large text file by where it is kept for a coding
/// agent, the PDFs it names whole for a model that reads them, the images, or a note in their
/// place for a model that reads none. The PDFs it takes come off `reader.pdf_bytes`, so the
/// messages of one request share what the request can carry.
pub(crate) fn for_model(store: &Store, text: String, ids: &[ImageId], reader: &mut Reader) -> Say {
    let mut text = match by_path(store, &text, reader.tools) {
        Cow::Owned(cut) => cut,
        Cow::Borrowed(_) => text,
    };
    let mut imgs = if reader.pdf_bytes > 0 && reader.pdf_pages > 0 && !reader.tools {
        pdfs(store, &text, reader)
    } else {
        Vec::new()
    };
    // Where its images are kept, named as the journal names a file (made a path below); never
    // written to the journal, whose message stays as the user sent it.
    if reader.paths {
        for id in ids {
            let hex = files::hex(id);
            let ext = match store
                .head(&hex, files::SNIFF)
                .map(|(head, _)| files::sort(&head))
            {
                Some(Sort::Image(mime)) => files::ext_of_mime(mime),
                _ => continue,
            };
            let _ = write!(
                text,
                "\n\n[image {} {}]",
                files::KEPT_AT,
                store.link(&hex, Some(ext))
            );
        }
    }
    // The files it names, where they are on this machine.
    if let Cow::Owned(expanded) = store.expand(&text) {
        text = expanded;
    }
    if !ids.is_empty() {
        if reader.vision {
            imgs.extend(images(store, ids));
        } else {
            let _ = write!(text, "\n\n{}", unseen(ids.len()));
        }
    }
    Say { text, imgs }
}

/// The PDFs `text` names (`kept_note`) as a model gets them whole, in order, as long as they
/// fit in the bytes and pages `reader` has left, which they take; one past them stays named only
/// (the model reads its note). Only a PDF that fits is read whole.
fn pdfs(store: &Store, text: &str, reader: &mut Reader) -> Vec<Img> {
    // Allocated: the words a kept file's note starts with, looked for once per message.
    let named = format!("{} {}", files::KEPT_AT, files::SHOWN);
    // Allocated: the PDFs the call carries (their bytes shared with the store's read).
    let mut out: Vec<Img> = Vec::new();
    // Allocated: the ids already taken, so a PDF named twice goes once (a request names a few).
    let mut taken: Vec<&str> = Vec::new();
    for (at, _) in text.match_indices(&named) {
        let rest = &text[at + named.len()..];
        let Some(hex) = rest.get(..32) else { continue };
        // Linked as `.pdf`, or not linked at all (a disk without links): the bytes say a PDF.
        let tail = &rest[32..];
        if !(tail.starts_with(".pdf]") || tail.starts_with(']')) || taken.contains(&hex) {
            continue;
        }
        let Some((head, len)) = store.head(hex, files::SNIFF) else {
            continue;
        };
        if len > reader.pdf_bytes || files::sort(&head) != Sort::Pdf {
            continue;
        }
        let Some(data) = store.get(hex) else { continue };
        let pages = pages::count(&data);
        if pages > reader.pdf_pages {
            continue;
        }
        reader.pdf_bytes -= len;
        reader.pdf_pages -= pages;
        taken.push(hex);
        out.push(Img {
            // Allocated: the call owns its media type.
            mime: PDF.to_string(),
            data,
        });
    }
    out
}

/// The messages of `msgs` a coding agent gets smaller than the journal holds them, each large
/// text file in them named by where it is kept (`by_path`), for `Memory::whole_sent`.
pub(crate) fn sent(store: &Store, mem: &Memory, msgs: &[Range]) -> Vec<Sent> {
    // Allocated: the few messages that hold a large file, one entry each.
    let mut out = Vec::new();
    for &(start, end) in msgs {
        // Read whole: `by_path` finds a file only in the message's text from its first page.
        let (text, _) = mem.say(start, end);
        if let Cow::Owned(cut) = by_path(store, &text, true) {
            out.push(Sent {
                start,
                end,
                less: text.len().saturating_sub(cut.len()) as u64,
            });
        }
    }
    out
}

/// `text` with each text file larger than `BY_PATH` it holds (as `compose` wrote it) named by
/// where a1pa keeps it, for a coding agent (`tools`); borrowed when nothing changes. A block is a
/// file's only when its words are a kept file's: text the user typed stays as typed.
fn by_path<'a>(store: &Store, text: &'a str, tools: bool) -> Cow<'a, str> {
    if !tools || text.len() <= BY_PATH {
        return Cow::Borrowed(text);
    }
    // Allocated once a file is found (an empty string holds nothing): the text, its large files
    // named instead.
    let mut out = String::new();
    let (mut kept_to, mut from) = (0, 0);
    while let Some(block) = next_block(text, from) {
        // A block that is no large kept file is looked through again from past its name: what
        // looked like its end may be the start of a real one.
        from = block.start + block.name.len() + 1;
        if block.content.len() <= BY_PATH {
            continue;
        }
        let Some((hex, len)) = kept(store, block.content) else {
            continue;
        };
        from = block.end;
        let at = store.link(&hex, ext(block.name));
        out.push_str(&text[kept_to..block.start]);
        out.push_str(&kept_note(block.name, len, &at));
        kept_to = block.end;
    }
    if kept_to == 0 {
        return Cow::Borrowed(text);
    }
    out.push_str(&text[kept_to..]);
    Cow::Owned(out)
}

/// A text file as `compose` writes it into a message: `name:`, a fence, its words, the fence.
struct Block<'a> {
    start: usize,
    end: usize,
    name: &'a str,
    content: &'a str,
}

/// The first file block of `text` from byte `from` on: its name alone on a line that starts the
/// text or follows a blank line, in the shape `sent_files::block_at` reads (a block never closed
/// is passed over: a fence the user left open).
fn next_block(text: &str, from: usize) -> Option<Block<'_>> {
    let mut search = from;
    while let Some(found) = text[search..].find(":\n```") {
        let colon = search + found;
        search = colon + 1;
        let start = text[..colon].rfind('\n').map_or(0, |n| n + 1);
        if start != 0 && !text[..start].ends_with("\n\n") {
            continue;
        }
        let Some(block) = crate::sent_files::block_at(text, start) else {
            continue;
        };
        return Some(Block {
            start,
            end: block.end,
            name: &text[block.name],
            content: &text[block.content],
        });
    }
    None
}

/// The id and size of the kept file whose words `content` are (`compose` took its last line
/// end, which is tried back; a message logged before cut all of its last ends), if it is in the
/// store.
fn kept(store: &Store, content: &str) -> Option<(String, u64)> {
    use sha2::{Digest, Sha256};
    ["\n", "", "\r\n"].into_iter().find_map(|end| {
        let hash = Sha256::new()
            .chain_update(content.as_bytes())
            .chain_update(end.as_bytes())
            .finalize();
        let mut id = [0; 16];
        id.copy_from_slice(&hash[..16]);
        // Allocated: the id as the store names it, at most three tries for a large block.
        let hex = files::hex(&id);
        let (_, len) = store.head(&hex, 0)?;
        Some((hex, len))
    })
}

/// Images of messages no model got, back in the draft: named by their type. Allocated: the
/// draft's list.
pub(crate) fn back(store: &Store, ids: &[ImageId]) -> Vec<Attachment> {
    ids.iter()
        .map(|id| {
            let hex = files::hex(id);
            let ext = match store.head(&hex, files::SNIFF).map(|(h, _)| files::sort(&h)) {
                Some(Sort::Image(mime)) => files::ext_of_mime(mime),
                _ => "png",
            };
            Attachment {
                id: hex,
                // Allocated: the draft owns its files' names.
                name: format!("image.{ext}"),
            }
        })
        .collect()
}

/// What the id of a chip of an edit starts with for a file the store had lost when its message
/// was sent, numbered after it (two lost files are two chips): no file has such an id, so the
/// branch's message gets the same note again (`compose`).
pub(crate) const LOST: &str = "lost-";

/// A sent message back as an edit (AGENTS.md §3, "Messages"): its own words for the field, and
/// its files as the composer's chips: its images, then the files that end its text
/// (`sent_files`). A text file is found in the store by its words, or kept again from them; a
/// file the store had lost keeps its note (`LOST`). Sent again on a branch (`compose`), the
/// message is the one the user edited. Reads, and may write, the disk: called off a UI thread.
pub(crate) fn edited(store: &Store, text: &str, images: &[ImageId]) -> (String, Vec<Attachment>) {
    let mut chips = back(store, images);
    // Allocated: a lost file's id, distinct for each (rare).
    let lost = |k: usize| format!("{LOST}{k}");
    let Some(sent) = crate::sent_files::split(text) else {
        // Allocated: the field owns its words.
        return (text.to_string(), chips);
    };
    for (k, f) in sent.files.iter().enumerate() {
        let id = match &f.kind {
            SentKind::Text(words) => {
                let words = &text[words.clone()];
                match kept(store, words) {
                    Some((hex, _)) => hex,
                    // Kept again with the line end `compose` took off: the same block goes out.
                    // Allocated: the words and that end, once per file of the edit.
                    None => match store.put(format!("{words}\n").as_bytes()) {
                        Ok(id) => id,
                        Err(e) => {
                            tracing::warn!("a file of an edited message was not kept: {e}");
                            lost(k)
                        }
                    },
                }
            }
            SentKind::Kept { at, .. } => {
                // `files/<id>.<ext>`, as the note wrote it.
                let place = &text[at.clone()];
                let id = place.strip_prefix(files::SHOWN).unwrap_or(place);
                // Allocated: the chip owns its id.
                id.split_once('.').map_or(id, |(hex, _)| hex).to_string()
            }
            SentKind::Lost => lost(k),
        };
        chips.push(Attachment {
            id,
            // Allocated: the chip owns its name.
            name: text[f.name.clone()].to_string(),
        });
    }
    // Allocated: the field owns its words.
    (text[..sent.words].trim_end().to_string(), chips)
}

#[cfg(test)]
mod tests;
