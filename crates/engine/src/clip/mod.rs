//! What a paste joins to a message (AGENTS.md §3: pasting an image makes an attachment), read
//! in every form the system's clipboard holds, so nothing has to be saved first:
//!
//! - an image itself (a browser's "Copy image", a screenshot tool, an editor): its PNG, else its
//!   bitmap, made a PNG losslessly before it is kept;
//! - a piece of a page holding an `<img>` and no text: the image inside it (a data URL), else its
//!   address, fetched on the user's paste (`files::fetch`);
//! - a data URL of an image, as text;
//! - files copied in a file manager.
//!
//! Words come first: a copy that holds words is pasted as words, whatever else it brings (a
//! spreadsheet's range comes with a picture of it, a page's text with its images). Only a copy
//! whose text is empty, an address alone or a data URL, or a page that is an image alone, gives
//! what it shows.
//!
//! The UI thread only asks which forms the clipboard names (`joinable`, which opens nothing);
//! the reading itself (`read`) is done off it: a program may hold the clipboard a moment, and
//! another renders its bitmap only when asked. The parsing is plain functions over the
//! clipboard's bytes (`parse`); reading the system's clipboard is per platform (`windows`,
//! `unix`).

pub mod parse;
#[cfg(not(windows))]
mod unix;
#[cfg(windows)]
mod windows;

use std::path::PathBuf;

/// One thing a paste joins to a message.
#[derive(Debug, PartialEq, Eq)]
pub enum Clip {
    /// An image's bytes, under the name it is joined with.
    Image { name: String, bytes: Vec<u8> },
    /// A device-independent bitmap (Windows), made a PNG once off the UI thread
    /// (`parse::dib_to_png`): decoding a large one takes a while.
    Bitmap(Vec<u8>),
    /// Files copied in a file manager.
    Files(Vec<PathBuf>),
    /// An image's address in a copied page.
    Url(String),
    /// Text selected in an editor (`editor`), joined as a text file under where it was taken
    /// from (`src/main.rs:12-18`).
    Excerpt { name: String, text: String },
}

/// What a paste brings.
#[derive(Debug, PartialEq, Eq)]
pub enum Pasted {
    /// Joined to the message.
    Join(Vec<Clip>),
    /// Words, which go into the field.
    Text(String),
    Nothing,
}

/// Whether the system's clipboard holds text: a look at the forms it names, which opens nothing
/// (cheap, on the UI thread). Where that cannot be known so cheaply, true.
pub fn has_text() -> bool {
    #[cfg(windows)]
    {
        windows::has_text()
    }
    #[cfg(not(windows))]
    {
        true
    }
}

/// Whether the system's clipboard may hold something to join (a file, an image, a page): a look
/// at the forms it names, which opens nothing (cheap, on the UI thread). False: a text alone,
/// which the field pastes itself. Where that cannot be known so cheaply, true.
pub fn joinable() -> bool {
    #[cfg(windows)]
    {
        windows::joinable()
    }
    #[cfg(not(windows))]
    {
        true
    }
}

/// What the system's clipboard brings to a paste. It reads the clipboard: never on the UI
/// thread (a program holding it, a large bitmap rendered on demand).
pub fn read() -> Pasted {
    #[cfg(windows)]
    {
        windows::read()
    }
    #[cfg(not(windows))]
    {
        unix::read()
    }
}

/// Puts `text` on the system's clipboard (the terminal's copy). It writes the clipboard: never on
/// the UI thread (another program may hold it a moment). False: nothing took it.
pub fn write(text: &str) -> bool {
    #[cfg(windows)]
    {
        windows::write(text)
    }
    #[cfg(not(windows))]
    {
        unix::write(text)
    }
}

/// The most text a terminal's clipboard is given (OSC 52): terminals keep a few hundred KB of
/// it at most, and a larger one would cross the drawing thread for nothing (the system's
/// clipboard still gets it all).
pub const OSC52_MOST: usize = 512 * 1024;

/// The sequence that puts `text` on a terminal's own clipboard (OSC 52): the clipboard of the
/// machine the terminal runs on, over SSH too, where the terminal takes it. None: too long.
pub fn osc52(text: &str) -> Option<String> {
    use base64::Engine as _;
    if text.len() > OSC52_MOST {
        return None;
    }
    // Allocated: the sequence written once to the terminal, filled in place.
    let mut out = String::with_capacity(text.len() * 4 / 3 + 16);
    out.push_str("\x1b]52;c;");
    base64::engine::general_purpose::STANDARD.encode_string(text, &mut out);
    out.push_str("\x1b\\");
    Some(out)
}

/// Whether a copy is words, pasted as words: a text that is not empty, nor an address alone, nor
/// a data URL, unless its page is an image alone (its text is then a caption, or the address).
pub fn words(text: Option<&str>, html: Option<&str>) -> bool {
    let Some(t) = text.map(str::trim).filter(|t| !t.is_empty()) else {
        return false;
    };
    if parse::data_url(t).is_some() || address(t) {
        return false;
    }
    !html.is_some_and(|h| parse::html_has_no_text(h) && !parse::html_images(h).is_empty())
}

/// An address alone, as a browser copies it beside an image.
fn address(t: &str) -> bool {
    (t.starts_with("https://") || t.starts_with("http://")) && !t.contains(char::is_whitespace)
}

/// The clipboard's forms as read, before they are sorted: what `pick` chooses from.
#[derive(Debug, Default)]
pub struct Forms {
    pub files: Vec<PathBuf>,
    /// An encoded image (PNG, JPEG, GIF) as the clipboard names it.
    pub image: Option<(&'static str, Vec<u8>)>,
    /// A device-independent bitmap (Windows' CF_DIBV5 or CF_DIB).
    pub dib: Option<Vec<u8>>,
    /// The "HTML Format" of a copied page.
    pub html: Option<String>,
    pub text: Option<String>,
}

/// What a paste brings, from the clipboard's forms: files first (a file manager's copy), then
/// words (`words`), then an image, then the images of a copied page, then a data URL as text,
/// then any text left (an address alone, with nothing to join).
pub fn pick(forms: Forms) -> Pasted {
    if !forms.files.is_empty() {
        return Pasted::Join(vec![Clip::Files(forms.files)]);
    }
    let text = forms.text.filter(|t| !t.trim().is_empty());
    if words(text.as_deref(), forms.html.as_deref()) {
        return text.map_or(Pasted::Nothing, Pasted::Text);
    }
    if let Some((ext, bytes)) = forms.image {
        return Pasted::Join(vec![Clip::Image {
            // Allocated: the attachment owns its name.
            name: format!("image.{ext}"),
            bytes,
        }]);
    }
    if let Some(dib) = forms.dib {
        return Pasted::Join(vec![Clip::Bitmap(dib)]);
    }
    if let Some(html) = &forms.html {
        let found = parse::html_images(html);
        if !found.is_empty() {
            // Allocated: one clip per image of the page.
            return Pasted::Join(found.into_iter().map(source_clip).collect());
        }
    }
    if let Some(src) = text.as_deref().and_then(|t| parse::data_url(t.trim())) {
        return Pasted::Join(vec![source_clip(src)]);
    }
    text.map_or(Pasted::Nothing, Pasted::Text)
}

/// How many files `clips` join.
pub fn count(clips: &[Clip]) -> usize {
    clips
        .iter()
        .map(|c| match c {
            Clip::Files(paths) => paths.len(),
            _ => 1,
        })
        .sum()
}

/// Keeps what a paste or a drop joins, off the UI thread: bytes through `put` (kept under a
/// name), a file on disk through `put_path` (read where it is, a piece at a time), an address
/// through `fetch` (fetched, then kept). Answers the attachments, in order, and how many could
/// not be had (a file gone, a folder, a page that did not answer).
pub fn keep(
    clips: Vec<Clip>,
    put: &dyn Fn(String, &[u8]) -> Option<crate::files::Attachment>,
    put_path: &dyn Fn(PathBuf) -> Option<crate::files::Attachment>,
    fetch: &dyn Fn(&str) -> Option<crate::files::Attachment>,
) -> (Vec<crate::files::Attachment>, usize) {
    // Allocated: the attachments, in their order.
    let mut kept = Vec::new();
    let mut failed = 0;
    let mut take = |a: Option<crate::files::Attachment>| match a {
        Some(a) => kept.push(a),
        None => failed += 1,
    };
    for clip in clips {
        match clip {
            Clip::Image { name, bytes } => take(put(name, &bytes)),
            Clip::Excerpt { name, text } => take(put(name, text.as_bytes())),
            Clip::Bitmap(dib) => {
                take(parse::dib_to_png(&dib).and_then(|png| put("image.png".into(), &png)))
            }
            Clip::Url(url) => take(fetch(&url)),
            Clip::Files(paths) => {
                for path in paths {
                    take(put_path(path));
                }
            }
        }
    }
    (kept, failed)
}

fn source_clip(src: parse::Source) -> Clip {
    match src {
        parse::Source::Data { ext, bytes } => Clip::Image {
            // Allocated: the attachment owns its name.
            name: format!("image.{ext}"),
            bytes,
        },
        parse::Source::Url(url) => Clip::Url(url),
    }
}

#[cfg(test)]
mod tests;
