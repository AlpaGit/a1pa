//! An image made: kept once in the files' store and counted (`Inner::kept`), and the images a
//! `generate_image` answer names, which the chat shows (`made_in`).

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

/// An image a `generate_image` call made: its id in the files' store, and where it is.
// Clone: the activity it is part of is copied with the turn's items.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    pub id: String,
    pub path: String,
}

/// The ids of the images a `generate_image` answer made, the record's images in the journal:
/// none for any other result (a zoom that quotes one is no image made). Allocated: a few ids.
pub(crate) fn made_ids(result: &str) -> Vec<alpaa_memory::store::ImageId> {
    if !result.starts_with(MADE) {
        return Vec::new();
    }
    made_in(result)
        .iter()
        .filter_map(|i| crate::files::parse(&i.id))
        .collect()
}

/// The images a `generate_image` call's result names (`kept at <path>.png`, or `.jpg` or `.webp`
/// as the provider made it; the answer's words, the path where it is on the machine that made
/// it): what the chat shows of them.
pub fn made_in(result: &str) -> Vec<Image> {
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
        // The file a1pa kept, named by its id (32 hex): never another path that ends the same.
        if stem.len() == 32 && stem.chars().all(|c| c.is_ascii_hexdigit()) {
            // Owned: the activity keeps them past the logged text.
            found.push(Image {
                id: stem.to_string(),
                path: path.to_string(),
            });
        }
        rest = &rest[end..];
    }
    found
}

/// Where the first name of a kept image ends in `text`: its id (32 hex digits) and `.png`,
/// `.jpg` or `.webp` at the end of a word, never a folder's name that holds an extension's
/// letters.
fn kept_end(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    [".png", ".jpg", ".webp"]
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
