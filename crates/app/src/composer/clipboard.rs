//! What the clipboard brings to the composer, read through GPUI (`files` reads the rest).

use alpaa_engine::clip::{Clip, Pasted};
use gpui::App;

/// What the clipboard brings, read through GPUI: a text alone on Windows (where the engine reads
/// every other form, off the UI thread), its images and its text elsewhere. A data URL of an
/// image copied as text is joined as that image.
pub(super) fn read(cx: &mut App) -> Pasted {
    let Some(item) = cx.read_from_clipboard() else {
        return Pasted::Nothing;
    };
    let mut text = None;
    // Allocated: the images the clipboard holds, joined in its order.
    let mut images = Vec::new();
    for entry in item.into_entries() {
        match entry {
            gpui::ClipboardEntry::Image(image) => images.push(Clip::Image {
                // Allocated: the attachment owns its name.
                name: format!(
                    "image.{}",
                    alpaa_engine::files::ext_of_mime(image.format.mime_type())
                ),
                bytes: image.bytes,
            }),
            gpui::ClipboardEntry::String(s) => text = Some(s.text().to_string()),
        }
    }
    if !images.is_empty() && !alpaa_engine::clip::words(text.as_deref(), None) {
        return Pasted::Join(images);
    }
    alpaa_engine::clip::pick(alpaa_engine::clip::Forms {
        text,
        ..Default::default()
    })
}
