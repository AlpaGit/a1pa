//! A project's icon, beside its name in the list: the one the user picked (`ProjectState::icon`,
//! a file of the files store, `files`), else the one its folder holds, found as web projects keep
//! theirs (a favicon, an icon, a logo: `PATTERNS`, in that order), first in the folders where
//! they usually lie (`PRIORITY`, and their folders two levels down, away from builds and
//! dependencies), then in each package of a monorepo (its usual folders, then its own files),
//! then among the project folder's own files; 32 KB at most, square, read off the interface's
//! thread and kept in memory while the app runs. None: the interfaces draw the name's initial on
//! a neutral box (`initial`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use parking_lot::Mutex;

use crate::{Engine, Inner};

/// The file names an icon goes by, the most telling first (`*`: any characters). SVG and PNG
/// before ICO, which only some decoders read.
const PATTERNS: [&str; 20] = [
    "favicon.svg",
    "favicon.png",
    "favicon-*.svg",
    "favicon-*.png",
    "favico.svg",
    "favico.png",
    "icon.svg",
    "icon.png",
    "app-icon.svg",
    "app-icon.png",
    "apple-touch-icon.png",
    "apple-touch-icon-*.png",
    "icon-*.png",
    "android-chrome-*.png",
    "safari-pinned-tab.svg",
    "mstile-*.png",
    "logo.svg",
    "logo.png",
    "favicon.ico",
    "favico.ico",
];

/// Where a project usually keeps its icon, looked at first.
const PRIORITY: [&str; 6] = ["public", "static", "priv/static", "assets", "images", "img"];
/// A monorepo's packages, each looked at like a project.
const PACKAGES: [&str; 2] = ["packages", "apps"];
/// Folders never looked into: builds, dependencies, sources, tests, caches.
const IGNORED: [&str; 22] = [
    ".git",
    "node_modules",
    "dist",
    "build",
    ".next",
    ".nuxt",
    ".output",
    "coverage",
    ".cache",
    "vendor",
    "src",
    "lib",
    "test",
    "tests",
    "__tests__",
    "target",
    "bin",
    "obj",
    "out",
    ".venv",
    ".gradle",
    "AppData",
];
/// How deep the search goes below the project's folder.
const DEPTH: usize = 3;
/// The largest icon read from a folder.
pub const MAX_FOUND: u64 = 32 * 1024;
/// The largest image the user may pick: it is made small before it is kept (`PICKED_SIDE`), so
/// this only bounds what is decoded once.
pub const MAX_PICKED: u64 = 16 << 20;
/// The largest SVG the user may pick: kept as it is, it is what the store keeps and the phone
/// receives.
pub const MAX_PICKED_SVG: u64 = 512 * 1024;
/// The longest side, in pixels, a picked raster icon is kept at, its shape kept: the list draws
/// it in a 16 px box, four times over on the sharpest screens.
pub const PICKED_SIDE: u32 = 64;

/// How an icon's bytes are drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Format {
    Png,
    Svg,
    Jpeg,
    Gif,
    Webp,
}

/// A project's icon. Cloned: its bytes are shared (an `Arc`), with each interface that draws it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Icon {
    pub bytes: Arc<[u8]>,
    pub format: Format,
}

/// An icon as it travels to a front end of the host (the phone): its format and its bytes in
/// base64.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Sent {
    pub format: Format,
    pub data: String,
}

impl Icon {
    /// The icon as it travels (`Sent`). Allocated: its base64, once per ask.
    pub fn sent(&self) -> Sent {
        use base64::Engine as _;
        Sent {
            format: self.format,
            data: base64::engine::general_purpose::STANDARD.encode(&self.bytes),
        }
    }
}

/// The icons found while the app runs, by project (None: none in its folder).
#[derive(Default)]
pub(crate) struct Found(Mutex<HashMap<PathBuf, Option<Icon>>>);

/// The initial an icon-less project shows: the first letter or digit of its name, in capitals.
pub fn initial(name: &str) -> String {
    name.chars()
        .find(|c| c.is_alphanumeric())
        .map(|c| c.to_uppercase().collect())
        // Allocated: a character, once per row drawn; a name of signs only shows its first.
        .unwrap_or_else(|| name.chars().take(1).collect())
}

/// Whether a file's name (in lower case) matches a pattern of `PATTERNS`.
fn matches(name: &str, pattern: &str) -> bool {
    match pattern.split_once('*') {
        Some((head, tail)) => {
            name.len() >= head.len() + tail.len() && name.starts_with(head) && name.ends_with(tail)
        }
        None => name == pattern,
    }
}

/// The best icon among a folder's own files, by `PATTERNS`'s order.
fn in_folder(dir: &Path) -> Option<PathBuf> {
    let entries: Vec<(String, PathBuf)> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        // Allocated: a folder's file names, in lower case once (each pattern reads them), and
        // their paths, once per folder looked into.
        .map(|e| (e.file_name().to_string_lossy().to_lowercase(), e.path()))
        .collect();
    PATTERNS.iter().find_map(|p| {
        entries
            .iter()
            .filter(|(n, _)| matches(n, p))
            .map(|(_, path)| path)
            .min()
            // Copied: the path found, once.
            .cloned()
    })
}

/// A folder and those under it, `depth` levels at most, the ignored ones left out: the first
/// icon found, the folder's own first.
fn below(dir: &Path, depth: usize) -> Option<PathBuf> {
    if let Some(found) = in_folder(dir) {
        return Some(found);
    }
    if depth == 0 {
        return None;
    }
    let mut subs: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter(|e| !IGNORED.contains(&e.file_name().to_string_lossy().as_ref()))
        // Allocated: a folder's subfolders, sorted, once per folder looked into.
        .map(|e| e.path())
        .collect();
    subs.sort();
    subs.iter().find_map(|s| below(s, depth - 1))
}

/// The usual places of a project-like folder (`PRIORITY`), and two levels under each.
fn in_usual_places(dir: &Path) -> Option<PathBuf> {
    PRIORITY
        .iter()
        // Allocated: each place's path, a few per search.
        .map(|p| dir.join(p))
        .filter(|p| p.is_dir())
        .find_map(|p| below(&p, DEPTH - 1))
}

/// The icon file of the project in `root`: its usual places, then each package of a monorepo
/// (its usual places, then its own files), then the project folder's own files.
pub(crate) fn find(root: &Path) -> Option<PathBuf> {
    in_usual_places(root)
        .or_else(|| {
            PACKAGES
                .iter()
                // Allocated: each packages folder's path, two per search.
                .map(|p| root.join(p))
                .filter(|p| p.is_dir())
                .find_map(|packages| {
                    let mut each: Vec<PathBuf> = std::fs::read_dir(&packages)
                        .ok()?
                        .flatten()
                        .map(|e| e.path())
                        .filter(|p| p.is_dir())
                        // Allocated: a monorepo's packages, sorted, once per search.
                        .collect();
                    each.sort();
                    each.iter()
                        .find_map(|p| in_usual_places(p).or_else(|| in_folder(p)))
                })
        })
        .or_else(|| in_folder(root))
}

/// An icon's bytes as drawn: sniffed, an ICO's largest PNG frame taken; None when it is none of
/// these. A found icon must be square (`square_only`): a folder's other images are not icons; one
/// the user picked is drawn whatever its shape, fitted in its box.
pub fn read(bytes: &[u8], square_only: bool) -> Option<Icon> {
    let (bytes, format) = match sniff(bytes)? {
        Sniffed::Ico => (ico_png(bytes)?, Format::Png),
        Sniffed::Format(f) => (bytes, f),
    };
    if square_only && !square(bytes, format) {
        return None;
    }
    Some(Icon {
        // Allocated: the icon's own bytes, shared with every interface that draws it.
        bytes: Arc::from(bytes),
        format,
    })
}

enum Sniffed {
    Format(Format),
    Ico,
}

/// What an image's first bytes say it is.
fn sniff(b: &[u8]) -> Option<Sniffed> {
    let head = |s: &[u8]| b.starts_with(s);
    if head(b"\x89PNG\r\n\x1a\n") {
        Some(Sniffed::Format(Format::Png))
    } else if head(b"\xff\xd8") {
        Some(Sniffed::Format(Format::Jpeg))
    } else if head(b"GIF8") {
        Some(Sniffed::Format(Format::Gif))
    } else if b.len() >= 12 && &b[..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        Some(Sniffed::Format(Format::Webp))
    } else if b.len() >= 6 && b[..4] == [0, 0, 1, 0] && b[4..6] != [0, 0] {
        Some(Sniffed::Ico)
    } else {
        // Read loosely: a character cut at the window's end, or a long comment first, is no reason
        // to miss the tag.
        let head = String::from_utf8_lossy(&b[..b.len().min(8192)]);
        head.contains("<svg")
            .then_some(Sniffed::Format(Format::Svg))
    }
}

/// The largest PNG frame of an ICO (an ICO of old bitmaps only has none).
fn ico_png(b: &[u8]) -> Option<&[u8]> {
    let frames = u16::from_le_bytes([b[4], b[5]]) as usize;
    (0..frames)
        .filter_map(|i| {
            let at = 6 + i * 16;
            let entry = b.get(at..at + 16)?;
            let width = if entry[0] == 0 { 256 } else { entry[0] as u32 };
            let size = u32::from_le_bytes([entry[8], entry[9], entry[10], entry[11]]) as usize;
            let offset = u32::from_le_bytes([entry[12], entry[13], entry[14], entry[15]]) as usize;
            let frame = b.get(offset..offset.checked_add(size)?)?;
            frame
                .starts_with(b"\x89PNG\r\n\x1a\n")
                .then_some((width, frame))
        })
        .max_by_key(|&(w, _)| w)
        .map(|(_, f)| f)
}

/// Whether an image is square (an SVG counts as such: it scales).
fn square(b: &[u8], format: Format) -> bool {
    let be32 = |i: usize| {
        b.get(i..i + 4)
            .map(|s| u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
    };
    let le16 = |i: usize| {
        b.get(i..i + 2)
            .map(|s| u16::from_le_bytes([s[0], s[1]]) as u32)
    };
    let be16 = |i: usize| {
        b.get(i..i + 2)
            .map(|s| u16::from_be_bytes([s[0], s[1]]) as u32)
    };
    let size = match format {
        Format::Svg => return true,
        Format::Png => be32(16).zip(be32(20)),
        Format::Gif => le16(6).zip(le16(8)),
        Format::Webp => match b.get(12..16) {
            Some(b"VP8 ") => le16(26)
                .zip(le16(28))
                .map(|(w, h)| (w & 0x3fff, h & 0x3fff)),
            Some(b"VP8L") => b.get(21..25).map(|s| {
                let bits = u32::from_le_bytes([s[0], s[1], s[2], s[3]]);
                ((bits & 0x3fff) + 1, ((bits >> 14) & 0x3fff) + 1)
            }),
            _ => None,
        },
        Format::Jpeg => {
            let mut at = 2;
            let mut found = None;
            while at + 9 < b.len() {
                if b[at] != 0xff {
                    at += 1;
                    continue;
                }
                if (0xc0..=0xc2).contains(&b[at + 1]) {
                    found = be16(at + 5).zip(be16(at + 7)).map(|(h, w)| (w, h));
                    break;
                }
                at += 2 + be16(at + 2).unwrap_or(0) as usize;
            }
            found
        }
    };
    size.is_some_and(|(w, h)| w > 0 && w == h)
}

impl Engine {
    /// Project `key`'s icon (its `state`'s pick, else found in its folder), read off the
    /// caller's thread, a found one kept in memory; None: its initial is drawn.
    pub fn project_icon(&self, key: &Path) -> impl Future<Output = Option<Icon>> + Send + use<> {
        // Shared with the task; the key and the pick owned for it.
        let inner = Arc::clone(&self.inner);
        let key = key.to_path_buf();
        let picked = self.inner.projects.get().state(&key).icon;
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.inner.rt.spawn_blocking(move || {
            let _ = tx.send(icon_of(&inner, &key, picked.as_deref()));
        });
        async move { rx.await.ok().flatten() }
    }

    /// The user picked file `file` as project `key`'s icon (an image a1pa draws, any shape): a
    /// raster made small (`PICKED_SIDE`), an SVG as it is (`MAX_PICKED_SVG` at most), kept in the
    /// files store, named in `projects.json`. Its words when it cannot be.
    pub fn pick_project_icon(
        &self,
        key: &Path,
        file: PathBuf,
    ) -> impl Future<Output = Result<(), String>> + Send + use<> {
        // Shared with the task; the key owned for it.
        let inner = Arc::clone(&self.inner);
        let key = key.to_path_buf();
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.inner.rt.spawn_blocking(move || {
            let _ = tx.send(pick(&inner, &key, file));
        });
        async move { rx.await.unwrap_or_else(|_| Err(String::new())) }
    }
}

/// `Engine::pick_project_icon`, on a blocking thread.
fn pick(inner: &Inner, key: &Path, file: PathBuf) -> Result<(), String> {
    let size = std::fs::metadata(&file)
        .map_err(|e| crate::words::system(&e))?
        .len();
    if size > MAX_PICKED {
        // Allocated: the words, once per refused pick.
        return Err(crate::sections::said::icon_too_large().to_string());
    }
    // Allocated: the file's bytes, once per pick (16 MB at most).
    let bytes = std::fs::read(&file).map_err(|e| crate::words::system(&e))?;
    // Allocated: the words, once per refused pick.
    let kept = kept_bytes(&bytes).map_err(|said| said.to_string())?;
    let id = inner
        .files
        .put(&kept)
        .map_err(|e| crate::words::system(&e))?;
    let state = inner.projects.get().state(key);
    if inner.projects.set(
        key,
        crate::projects::ProjectState {
            icon: Some(id),
            ..state
        },
    ) {
        inner.emit(crate::EngineEvent::Projects(inner.projects.get()));
    }
    Ok(())
}

/// What a picked image is kept as: an SVG as it is; a raster (an ICO by its largest PNG frame)
/// made small, its longest side `PICKED_SIDE` pixels at most and its shape kept, a JPEG kept a
/// JPEG and anything else a PNG (an icon's transparency, no blur of a flat logo); one already
/// that small and light (`MAX_FOUND`) as it is. The words of the refusal otherwise.
fn kept_bytes(bytes: &[u8]) -> Result<std::borrow::Cow<'_, [u8]>, &'static str> {
    use std::borrow::Cow;
    let not_one = crate::sections::said::not_an_icon;
    let (frame, format) = match sniff(bytes).ok_or_else(not_one)? {
        Sniffed::Format(Format::Svg) if bytes.len() as u64 > MAX_PICKED_SVG => {
            return Err(crate::sections::said::svg_too_large());
        }
        Sniffed::Format(Format::Svg) => return Ok(Cow::Borrowed(bytes)),
        Sniffed::Ico => (ico_png(bytes).ok_or_else(not_one)?, Format::Png),
        Sniffed::Format(f) => (bytes, f),
    };
    let as_image = match format {
        Format::Png => image::ImageFormat::Png,
        Format::Jpeg => image::ImageFormat::Jpeg,
        Format::Gif => image::ImageFormat::Gif,
        Format::Webp => image::ImageFormat::WebP,
        Format::Svg => return Ok(Cow::Borrowed(bytes)),
    };
    let unreadable = crate::sections::said::icon_unreadable;
    // Decoded once (the image crate's own memory limit bounds a huge one).
    let pic = image::load_from_memory_with_format(frame, as_image).map_err(|_| unreadable())?;
    if pic.width().max(pic.height()) <= PICKED_SIDE && frame.len() as u64 <= MAX_FOUND {
        return Ok(Cow::Borrowed(frame));
    }
    // Allocated: the small image, a few KB of pixels, once.
    let small = pic.thumbnail(PICKED_SIDE, PICKED_SIDE);
    // Allocated: the small icon's bytes, a few KB, handed to the store once.
    let mut out = std::io::Cursor::new(Vec::new());
    let written = if format == Format::Jpeg {
        // A JPEG has no transparency to keep. Allocated: its pixels without alpha, once.
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90)
            .encode_image(&small.to_rgb8())
    } else {
        small.write_to(&mut out, image::ImageFormat::Png)
    };
    written.map_err(|_| unreadable())?;
    Ok(Cow::Owned(out.into_inner()))
}

/// Project `key`'s icon: the pick (`picked`, a file of the store), else the one found in its
/// folder, kept for the next asks.
fn icon_of(inner: &Inner, key: &Path, picked: Option<&str>) -> Option<Icon> {
    if let Some(bytes) = picked.and_then(|id| inner.files.get(id)) {
        return read(&bytes, false);
    }
    if inner.pretend.get().is_some() {
        // A scenario's folders are not there: its initials.
        return None;
    }
    if let Some(kept) = inner.project_icons.0.lock().get(key) {
        // Cloned: the icon's bytes are shared.
        return kept.clone();
    }
    let found = find(key).and_then(|file| {
        let size = std::fs::metadata(&file).ok()?.len();
        (size <= MAX_FOUND)
            .then(|| std::fs::read(&file).ok())
            .flatten()
            .and_then(|b| read(&b, true))
    });
    // Owned: the map keeps its key; cloned: the icon's bytes are shared.
    inner
        .project_icons
        .0
        .lock()
        .insert(key.to_path_buf(), found.clone());
    found
}

#[cfg(test)]
mod tests;
