//! An image made: kept once in the files' store and counted (`Inner::kept`), and the images a
//! `generate_image` or `show_image` answer names, which the chat shows (`kept_in`).

use std::sync::Arc;

use alpaa_connectors::image_gen::Made;
use alpaa_core::{Img, Pick, Say, Usage};

use super::{MADE, Source};
use crate::Inner;
use crate::tally::{About, Purpose};

impl Inner {
    /// `made` by `maker` for conversation `id`: kept once (written off the async threads), counted,
    /// and said where.
    pub(super) async fn kept(&self, id: &str, maker: &Source, made: Made, seen: bool) -> Say {
        // What it is (PNG from most, JPEG or WebP from some providers), named so; an answer of
        // another kind is kept as the PNG the APIs say they send.
        let mime = match crate::files::sort(&made.bytes) {
            crate::files::Sort::Image(m @ ("image/png" | "image/jpeg" | "image/webp")) => m,
            _ => "image/png",
        };
        // Cloned: the store's folder and the image's bytes go to the blocking pool and back.
        let store = self.files.clone();
        let bytes = made.bytes;
        let written = tokio::task::spawn_blocking(move || {
            let kept = store.put(&bytes).map(|hex| {
                let named = store.link(&hex, Some(crate::files::ext_of_mime(mime)));
                (hex, named)
            });
            (kept, bytes)
        })
        .await;
        let (kept, bytes) = match written {
            Ok(w) => w,
            Err(e) => return Say::text(format!("error: the image could not be kept: {e}")),
        };
        let made = Made { bytes, ..made };
        let (_hex, named) = match kept {
            Ok(k) => k,
            Err(e) => {
                tracing::warn!("conversation {id}: an image made was not kept: {e}");
                return Say::text(format!(
                    "error: the image was made but could not be kept: {e}"
                ));
            }
        };
        let micros = if self.pretend.get().is_some() {
            0
        } else {
            made.micros
        };
        // Owned: the pick the tally names (a connector's id and a model's).
        let pick = Pick {
            connector: maker.id.clone(),
            model: made.model.to_string(),
            effort: None,
            speed: None,
        };
        let usage = Usage {
            input: made.text_in + made.image_in,
            output: made.out,
            ..Usage::default()
        };
        self.count(
            &pick,
            None,
            usage,
            micros,
            About {
                conversation: Some(id),
                purpose: Purpose::Other,
            },
        );
        // Allocated: the answer, once per image; its path where it is on this machine.
        let text = format!(
            "{MADE}{}, on \"{}\"), {} {named}. It shows in the chat: the user sees it.",
            made.model,
            maker.name,
            crate::files::KEPT_AT
        );
        let text = self.files.expand(&text).into_owned();
        let imgs = match seen {
            // Shared: the image goes with the answer, read once.
            true => vec![Img {
                mime: mime.into(),
                data: Arc::from(made.bytes),
            }],
            false => Vec::new(),
        };
        Say { text, imgs }
    }
}

/// An image the chat shows under a turn's steps, kept in the files' store: one a
/// `generate_image` call made, or one a `show_image` call showed. Its id in the store, where it
/// is, and its width and height in pixels when the answer says them (`show_image` does: its
/// place is kept before it is decoded).
// Clone: the activity it is part of is copied with the turn's items.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    pub id: String,
    pub path: String,
    pub size: Option<(u32, u32)>,
}

/// The ids of the images a `generate_image` answer made or a `show_image` answer showed, the
/// record's images in the journal: none for any other result (a zoom that quotes one is no image
/// made). Allocated: a few ids.
pub(crate) fn kept_ids(result: &str) -> Vec<alpaa_memory::store::ImageId> {
    if !result.starts_with(MADE) && !result.starts_with(crate::show_image::HEAD) {
        return Vec::new();
    }
    kept_in(result)
        .iter()
        .filter_map(|i| crate::files::parse(&i.id))
        .collect()
}

/// The images a `generate_image` or `show_image` call's result names (`kept at <path>.png`, or
/// the extension of the image's type; the answer's words, the path where it is on the machine
/// that kept it), each with its size when ` (WxH)` follows it: what the chat shows of them.
pub fn kept_in(result: &str) -> Vec<Image> {
    let mut found = Vec::new();
    // Allocated: the words looked for, once per result read.
    let marker = format!("{} ", crate::files::KEPT_AT);
    let mut rest = result;
    while let Some(at) = rest.find(&marker) {
        rest = &rest[at + marker.len()..];
        let Some(end) = kept_end(rest) else {
            break;
        };
        let path = &rest[..end];
        let stem = std::path::Path::new(path)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        rest = &rest[end..];
        // The file a1pa kept, named by its id (32 hex): never another path that ends the same.
        if stem.len() == 32 && stem.chars().all(|c| c.is_ascii_hexdigit()) {
            // Owned: the activity keeps them past the logged text.
            found.push(Image {
                id: stem.to_string(),
                path: path.to_string(),
                size: size_at(rest),
            });
        }
    }
    found
}

/// The size that opens `text` as ` (1280x720)`: what `show_image` writes after each image.
fn size_at(text: &str) -> Option<(u32, u32)> {
    let inner = text.strip_prefix(" (")?;
    let (inner, _) = inner.split_once(')')?;
    let (w, h) = inner.split_once('x')?;
    Some((w.parse().ok()?, h.parse().ok()?))
}

/// Where the first name of a kept image ends in `text`: its id (32 hex digits) and the extension
/// of an image's type at the end of a word, never a folder's name that holds an extension's
/// letters.
fn kept_end(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    [".png", ".jpg", ".webp", ".gif", ".bmp", ".tiff"]
        .iter()
        .filter_map(|ext| {
            text.match_indices(ext)
                .map(|(at, _)| (at, at + ext.len()))
                .find(|&(at, end)| {
                    at >= 32
                        && bytes[at - 32..at].iter().all(u8::is_ascii_hexdigit)
                        && !bytes.get(end).is_some_and(u8::is_ascii_alphanumeric)
                })
                .map(|(_, end)| end)
        })
        .min()
}
