//! Images an agent shows the user in the chat (`show_image`, docs/MEMORY.md §7.16): the
//! screenshots it just took to check its work, for instance. Each image is kept once in the
//! files' store (`files::Store`), since its source is often a temporary capture that goes; the
//! answer names each one kept with its width and height, so the interfaces show it under the
//! turn's steps as they show an image made (`image_gen::kept_in`), its place held before it is
//! decoded. A name that gives no image is said in the answer, and the others still show.

use alpaa_core::{Say, ToolSpec};
use serde_json::{Value, json};

use crate::Inner;
use crate::image_gen::Miss;

#[cfg(test)]
mod tests;

/// The tool's name.
pub const TOOL: &str = "show_image";

/// What the tool's answer starts with when it showed an image (`image_gen::kept_ids`).
pub(crate) const HEAD: &str = "Shown to the user in the chat: ";

/// The tool, the same for every conversation that takes it (`conversations::SHOW_IMAGE`).
/// Allocated: the spec owns its words and its schema, made once per list of tools for the
/// process (`tools::kit`).
pub fn spec() -> ToolSpec {
    ToolSpec {
        name: TOOL.into(),
        description: "Show the user one or several images in the chat, such as screenshots you took to check your work: they see each one there and can open it large. a1pa keeps a copy, so the files may be deleted afterwards.".into(),
        schema: json!({
            "type": "object",
            "properties": {
                "images": {
                    "type": "array",
                    "items": { "type": "string" },
                    "minItems": 1,
                    "description": "The images to show, in order: each a path to a PNG, JPEG, WebP, GIF, BMP or TIFF file, absolute or relative to the conversation's first folder."
                },
                "caption": { "type": "string", "description": "A short line shown under the images." },
            },
            "required": ["images"],
        }),
    }
}

/// The images one `show_image` call showed, and the line said under them in plain words
/// (empty: none).
// Clone: the activity it is part of is copied with the turn's items.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    /// Shared: an interface draws it frame after frame without copying it.
    pub caption: std::sync::Arc<str>,
    pub images: Vec<crate::image_gen::Image>,
}

/// An image kept for the chat: as the journal names it (`files/<id>.png`), and its width and
/// height when its header says them.
pub(crate) struct Kept {
    pub named: String,
    pub size: Option<(u32, u32)>,
}

impl Inner {
    /// Whether conversation `id`'s tools take `show_image`: one that began with it.
    pub(crate) fn show_tool_offered(&self, id: &str) -> bool {
        self.began(id) >= crate::conversations::SHOW_IMAGE
    }

    /// The tool's answer for conversation `id`: each image named kept once and shown, said where
    /// it is kept (the path of this machine, for the model); a name that gives none is said, and
    /// the others still show.
    pub(crate) async fn show_tool(&self, id: &str, input: &Value) -> Say {
        let Some(names) = names(input) else {
            return Say::text("error: give the images to show in images, as a list of paths.");
        };
        // Where each one may be, looked through off the async threads. Allocated: a few paths
        // for each name, once per call.
        let places: Vec<_> = names.iter().map(|n| self.image_places(id, n)).collect();
        // Cloned: the store's folder goes to the blocking pool with them.
        let store = self.files.clone();
        let kept = tokio::task::spawn_blocking(move || {
            // Allocated: one answer for each name, in their order.
            places
                .into_iter()
                .map(|p| {
                    let homeless = p.homeless;
                    keep(&store, p).map_err(|miss| (miss, homeless))
                })
                .collect::<Vec<_>>()
        })
        .await;
        let kept = match kept {
            Ok(kept) => kept,
            Err(e) => return Say::text(format!("error: the images could not be read: {e}")),
        };
        // Allocated: the images shown and why the others were not, a few, once per call.
        let mut shown = Vec::with_capacity(kept.len());
        let mut missed = Vec::new();
        for (name, kept) in names.iter().zip(kept) {
            match kept {
                Ok(k) => shown.push(k),
                Err((miss, homeless)) => missed.push(miss.said(name, homeless)),
            }
        }
        let text = said(&shown, &missed);
        Say::text(self.files.expand(&text).into_owned())
    }
}

/// The names of the images `input` asks to show: `images`, a list (a blank name left out), or
/// one name there or in `image`; None: none. Allocated: the list, a few borrowed names (they
/// stay in the input), once per call.
fn names(input: &Value) -> Option<Vec<&str>> {
    let names: Vec<&str> = match (&input["images"], &input["image"]) {
        (Value::Array(list), _) => list
            .iter()
            .filter_map(Value::as_str)
            .map(str::trim)
            .filter(|n| !n.is_empty())
            .collect(),
        (Value::String(one), _) | (Value::Null, Value::String(one)) => Some(one.trim())
            .filter(|n| !n.is_empty())
            .into_iter()
            .collect(),
        _ => Vec::new(),
    };
    (!names.is_empty()).then_some(names)
}

/// The names of the files a call's input asks to show (`names`), each the last part of its path:
/// what the steps say of the call. Allocated: a few short names, once per call read.
pub(crate) fn files(input: &Value) -> Vec<String> {
    names(input)
        .unwrap_or_default()
        .into_iter()
        .map(|n| {
            let file = std::path::Path::new(n).file_name().and_then(|f| f.to_str());
            file.unwrap_or(n).to_string()
        })
        .collect()
}

/// The image `places` find, kept in `store` once (a file already kept is not written again).
/// Its type and its size are read on the copy kept, which never changes (a capture replaced on
/// its way is never named by what it was), its size from its header alone: nothing is decoded.
fn keep(store: &crate::files::Store, places: crate::image_gen::Places) -> Result<Kept, Miss> {
    // Its first bytes looked at first: a large file of another kind is never copied.
    let found = places.find(false)?;
    let hex = store
        .put_path(&found.path)
        .map_err(|e| Miss::Unread(e.kind()))?;
    let kept = store.path(&hex);
    let head = store
        .head(&hex, 16)
        .ok_or(Miss::Unread(std::io::ErrorKind::NotFound))?;
    let crate::files::Sort::Image(mime) = crate::files::sort(&head.0) else {
        return Err(Miss::Other);
    };
    let size = image::ImageReader::open(&kept)
        .and_then(|r| r.with_guessed_format())
        .ok()
        .and_then(|r| r.into_dimensions().ok());
    Ok(Kept {
        named: store.link(&hex, Some(crate::files::ext_of_mime(mime))),
        size,
    })
}

/// The answer, as the journal keeps it: the images shown, each where it is kept and its size,
/// then why the others were not; an `error:` when none shows. Allocated: the answer, once.
pub(crate) fn said(shown: &[Kept], missed: &[String]) -> String {
    use std::fmt::Write;
    let mut text = String::new();
    if shown.is_empty() {
        let _ = write!(text, "error: nothing was shown: {}.", missed.join("; "));
        return text;
    }
    text.push_str(HEAD);
    if shown.len() == 1 {
        text.push_str("the image");
    } else {
        let _ = write!(text, "{} images,", shown.len());
    }
    for (k, image) in shown.iter().enumerate() {
        let comma = if k == 0 { "" } else { "," };
        let _ = write!(text, "{comma} {} {}", crate::files::KEPT_AT, image.named);
        if let Some((w, h)) = image.size {
            let _ = write!(text, " ({w}x{h})");
        }
    }
    text.push('.');
    if !missed.is_empty() {
        let _ = write!(text, " Not shown: {}.", missed.join("; "));
    }
    text
}
