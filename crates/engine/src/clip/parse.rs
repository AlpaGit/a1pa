//! The clipboard's forms read into what a paste joins: plain functions over bytes and text.

use base64::Engine as _;

/// An image found in a copied page or a data URL.
#[derive(Debug, PartialEq, Eq)]
pub enum Source {
    /// The image inside it, and the extension of its type.
    Data { ext: &'static str, bytes: Vec<u8> },
    /// Its address, to fetch.
    Url(String),
}

/// The extension of an image type models read (or that is made one they read before it goes).
fn ext_of(mime: &str) -> Option<&'static str> {
    Some(match mime.trim().to_ascii_lowercase().as_str() {
        "image/png" => "png",
        "image/jpeg" | "image/jpg" | "image/pjpeg" => "jpg",
        "image/gif" => "gif",
        "image/webp" => "webp",
        "image/bmp" => "bmp",
        "image/tiff" => "tiff",
        _ => return None,
    })
}

/// A data URL of an image (`data:image/png;base64,...`); None for anything else.
pub fn data_url(s: &str) -> Option<Source> {
    let rest = s
        .get(..5)
        .filter(|h| h.eq_ignore_ascii_case("data:"))
        .map(|_| &s[5..])?;
    let (head, data) = rest.split_once(',')?;
    let mut parts = head.split(';');
    let ext = ext_of(parts.next()?)?;
    if !parts.any(|p| p.trim().eq_ignore_ascii_case("base64")) {
        return None;
    }
    // A data URL copied from a page may be wrapped, or end with blanks.
    let clean: String = data.chars().filter(|c| !c.is_whitespace()).collect();
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(clean.as_bytes())
        .ok()?;
    Some(Source::Data { ext, bytes })
}

/// The fragment of Windows' "HTML Format": what lies between its `StartFragment` and
/// `EndFragment` offsets, else the markup after its header (another system's HTML is all
/// fragment).
fn fragment(html: &str) -> &str {
    let offset = |key: &str| -> Option<usize> {
        let rest = &html[html.find(key)? + key.len()..];
        let end = rest
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(rest.len());
        rest[..end].parse().ok()
    };
    match (offset("StartFragment:"), offset("EndFragment:")) {
        (Some(a), Some(b)) if a <= b => html.get(a..b).unwrap_or(html),
        _ => html.find('<').map_or(html, |at| &html[at..]),
    }
}

/// The images of a copied page, in their order: the image itself when it is inside (a data
/// URL), else its address (http or https); others (a relative address) are left.
pub fn html_images(html: &str) -> Vec<Source> {
    let frag = fragment(html);
    let lower = frag.to_ascii_lowercase();
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(k) = lower[at..].find("<img") {
        let start = at + k;
        let end = lower[start..].find('>').map_or(lower.len(), |e| start + e);
        if let Some(src) = attribute(&frag[start..end], &lower[start..end], "src") {
            let src = entities(src.trim());
            if let Some(data) = data_url(&src) {
                out.push(data);
            } else if src.starts_with("https://") || src.starts_with("http://") {
                out.push(Source::Url(src));
            }
        }
        at = end;
    }
    out
}

/// Whether a copied page holds no words outside its tags (an image copied alone).
pub fn html_has_no_text(html: &str) -> bool {
    let frag = fragment(html);
    let mut inside = false;
    // Allocated: the words outside the tags, read as their entities say (a blank written
    // `&nbsp;` is a blank); a copied piece of a page, once per paste.
    let mut text = String::new();
    for c in frag.chars() {
        match c {
            '<' => inside = true,
            '>' => inside = false,
            c if !inside => text.push(c),
            _ => {}
        }
    }
    entities(&text).trim().is_empty()
}

/// The value of attribute `name` in tag `tag` (`lower`: the same, in lowercase).
fn attribute<'a>(tag: &'a str, lower: &str, name: &str) -> Option<&'a str> {
    let mut at = 0;
    while let Some(k) = lower[at..].find(name) {
        let start = at + k;
        at = start + name.len();
        // A whole attribute name: `src`, not `data-src` nor `srcset`.
        let before = lower[..start].chars().next_back();
        let rest = &lower[at..];
        let gap = rest.len() - rest.trim_start().len();
        if !before.is_some_and(char::is_whitespace) || !rest[gap..].starts_with('=') {
            continue;
        }
        let value = tag[at + gap + 1..].trim_start();
        return Some(match value.chars().next() {
            Some(q @ ('"' | '\'')) => value[1..].split(q).next().unwrap_or(""),
            _ => value
                .split(|c: char| c.is_whitespace() || c == '>')
                .next()
                .unwrap_or(""),
        });
    }
    None
}

/// The few entities an address or a blank holds in copied markup. Allocated: each replace
/// makes a new string, on an address or a page's few words, once per paste.
fn entities(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&nbsp;", " ")
}

/// A device-independent bitmap (CF_DIBV5, CF_DIB), made a PNG, losslessly: the bitmap's file
/// header is put before it and the bitmap decoded as a file. None: not a bitmap read here.
pub fn dib_to_png(dib: &[u8]) -> Option<Vec<u8>> {
    let u32_at = |at: usize| -> Option<u32> {
        dib.get(at..at + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    let header = u32_at(0)? as usize;
    let bits = u16::from_le_bytes([*dib.get(14)?, *dib.get(15)?]);
    let compression = u32_at(16)?;
    let used = u32_at(32)? as usize;
    // The color masks follow a basic header for bit fields (BI_BITFIELDS, BI_ALPHABITFIELDS).
    let masks = match (header, compression) {
        (40, 3) => 12,
        (40, 6) => 16,
        _ => 0,
    };
    let colors = if used > 0 {
        used
    } else if bits <= 8 {
        1 << bits
    } else {
        0
    };
    let offset = 14 + header + masks + colors * 4;
    let mut file = Vec::with_capacity(14 + dib.len());
    file.extend_from_slice(b"BM");
    file.extend_from_slice(&((14 + dib.len()) as u32).to_le_bytes());
    file.extend_from_slice(&[0; 4]);
    file.extend_from_slice(&(offset as u32).to_le_bytes());
    file.extend_from_slice(dib);
    let mut pic = image::load_from_memory_with_format(&file, image::ImageFormat::Bmp).ok()?;
    // A bitmap whose alpha is zero everywhere (many programs leave it so) is opaque, not
    // invisible.
    if let image::DynamicImage::ImageRgba8(rgba) = &mut pic
        && rgba.pixels().all(|p| p[3] == 0)
    {
        for p in rgba.pixels_mut() {
            p[3] = 255;
        }
    }
    let mut png = std::io::Cursor::new(Vec::new());
    pic.write_to(&mut png, image::ImageFormat::Png).ok()?;
    Some(png.into_inner())
}

/// Files a paste names, as a terminal pastes a drag and drop or a file manager's copy: one path
/// or several (quoted, with escaped spaces, one per line, `file://` addresses). None unless every
/// one of them is a file (`is_file`) from the root of its disk: any other text stays text (a
/// name typed or copied, `Cargo.toml`, is words, whatever folder the terminal is in).
pub fn pasted_paths(
    text: &str,
    is_file: impl Fn(&std::path::Path) -> bool,
) -> Option<Vec<std::path::PathBuf>> {
    let text = text.trim();
    // Longer, a paste is words: a drop names far fewer bytes, and nothing is looked up.
    if text.is_empty() || text.len() > PATHS_MAX {
        return None;
    }
    let file = |p: std::path::PathBuf| (p.has_root() && is_file(&p)).then_some(p);
    let path = |token: &str| -> std::path::PathBuf {
        let token = token.trim();
        let unquoted = token
            .strip_prefix('"')
            .and_then(|t| t.strip_suffix('"'))
            .or_else(|| token.strip_prefix('\'').and_then(|t| t.strip_suffix('\'')))
            .unwrap_or(token);
        match unquoted.strip_prefix("file://") {
            Some(rest) => {
                // `file:///C:/x` on Windows, `file:///home/x` elsewhere.
                let rest = if rest.get(2..3) == Some(":") || rest.get(3..4) == Some(":") {
                    rest.trim_start_matches('/')
                } else {
                    rest
                };
                unescape_url(rest).into()
            }
            None => unquoted.into(),
        }
    };
    // The whole text as one path first: a path with spaces pasted as it is.
    if let Some(whole) = file(path(text)) {
        return Some(vec![whole]);
    }
    let tokens = if text.contains('\n') {
        // Allocated: one path per line.
        text.lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(str::to_string)
            .collect()
    } else {
        split_words(text)
    };
    // Allocated: the paths, in their order; the first that is no file ends the look.
    let paths: Option<Vec<std::path::PathBuf>> = tokens.iter().map(|t| file(path(t))).collect();
    paths.filter(|p| !p.is_empty())
}

/// The longest paste read as paths (`pasted_paths`).
const PATHS_MAX: usize = 64 * 1024;

/// Words as a shell splits them: blanks between, quotes kept whole, a backslash before a blank
/// keeping it (outside Windows, where a backslash separates folders).
fn split_words(text: &str) -> Vec<String> {
    // Allocated: the words, and the one being read.
    let mut out = Vec::new();
    let mut word = String::new();
    let mut quote: Option<char> = None;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), c) => word.push(c),
            (None, '"' | '\'') => quote = Some(c),
            (None, '\\') if !cfg!(windows) && chars.peek().is_some_and(|n| n.is_whitespace()) => {
                if let Some(n) = chars.next() {
                    word.push(n);
                }
            }
            (None, c) if c.is_whitespace() => {
                if !word.is_empty() {
                    out.push(std::mem::take(&mut word));
                }
            }
            (None, c) => word.push(c),
        }
    }
    if !word.is_empty() {
        out.push(word);
    }
    out
}

/// `%20` and its kind in a file address.
pub(super) fn unescape_url(s: &str) -> String {
    let bytes = s.as_bytes();
    // Allocated: the address read back as text.
    let mut out = Vec::with_capacity(bytes.len());
    let mut k = 0;
    while k < bytes.len() {
        match s
            .get(k + 1..k + 3)
            .filter(|_| bytes[k] == b'%')
            .and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            Some(b) => {
                out.push(b);
                k += 3;
            }
            None => {
                out.push(bytes[k]);
                k += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}
