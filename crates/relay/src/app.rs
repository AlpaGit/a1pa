//! The phone's web app as a bundle the relay's host serves (docs/MOBILE.md §2.1): static code,
//! never user data, addressed by its content. A bundle is a set of files and a manifest that
//! lists each one with its SHA-256 (`bundle.txt`); its id is a hash of that manifest, so a
//! bundle can only ever be one set of bytes, and several versions live side by side under
//! `/app/<id>/`.
//!
//! Pure and without IO: the engine builds its bundle with it, the relay checks what it serves
//! with it, the deploy writes what it gives. The web app reproduces the same checks in
//! JavaScript (`crates/engine/web/bundle.js`).

use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use sha2::{Digest, Sha256};

/// The manifest's name, in each bundle's folder: `sha256-<base64> <name>` per file, sorted by
/// name, each line ended by `\n`. It does not list itself.
pub const MANIFEST: &str = "bundle.txt";

/// The page a bundle's folder opens.
pub const INDEX: &str = "index.html";

/// Where bundles are served, on the relay's host.
pub const PREFIX: &str = "/app/";

/// Length of a bundle id: the first 16 bytes of the manifest's SHA-256, unpadded base64url.
pub const ID_LEN: usize = 22;

/// The policy every file of the app is served with (by the relay's host and by the PC on its
/// local network; the phone's service worker keeps it with each file it checked): scripts, styles and
/// images from the app's own origin or locally decoded blobs, no inline script or style, nothing framed, the
/// sockets the link needs (`ws:` to the PC on the local network, `wss:` to a relay).
pub const CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' blob:; \
connect-src 'self' ws: wss:; manifest-src 'self'; worker-src 'self'; base-uri 'none'; \
form-action 'none'; frame-ancestors 'none'";

/// Why a set of files is not a bundle.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BundleError {
    #[error("`{0}` is not a file name a bundle may hold")]
    Name(String),
    #[error("`{0}` has no media type the app is served with")]
    Kind(String),
    #[error("`{0}` is listed twice")]
    Twice(String),
    #[error("the manifest is malformed")]
    Manifest,
}

/// `sha256-<base64>`: a file's hash as the manifest and the page's `integrity` attributes write
/// it (Subresource Integrity).
pub fn integrity(bytes: &[u8]) -> String {
    format!("sha256-{}", STANDARD.encode(Sha256::digest(bytes)))
}

/// `bytes` in standard base64, as the PC hands its bundle to a phone in the end-to-end channel.
pub fn base64(bytes: &[u8]) -> String {
    STANDARD.encode(bytes)
}

/// What [`base64`] wrote, back to bytes; None if it is not standard base64.
pub fn from_base64(text: &str) -> Option<Vec<u8>> {
    STANDARD.decode(text).ok()
}

/// The manifest of `files` (name, bytes), in any order.
pub fn manifest<'a>(
    files: impl IntoIterator<Item = (&'a str, &'a [u8])>,
) -> Result<String, BundleError> {
    // One line per file (a couple of dozen), sorted once.
    let mut lines: Vec<(&str, String)> = Vec::new();
    for (name, bytes) in files {
        check_name(name)?;
        if lines.iter().any(|(n, _)| *n == name) {
            return Err(BundleError::Twice(name.to_string()));
        }
        lines.push((name, integrity(bytes)));
    }
    lines.sort_unstable_by(|a, b| a.0.cmp(b.0));
    let mut out = String::with_capacity(lines.len() * 72);
    for (name, hash) in lines {
        out.push_str(&hash);
        out.push(' ');
        out.push_str(name);
        out.push('\n');
    }
    Ok(out)
}

/// The id of the bundle whose manifest is `manifest`.
pub fn bundle_id(manifest: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(&Sha256::digest(manifest)[..16])
}

/// The files a manifest lists, `(name, integrity)`, in its order. Only what [`manifest`] writes
/// reads back: sorted, each name once, each hash a SHA-256.
pub fn parse_manifest(text: &str) -> Result<Vec<(&str, &str)>, BundleError> {
    let body = text.strip_suffix('\n').ok_or(BundleError::Manifest)?;
    // One entry per line (a couple of dozen).
    let mut out: Vec<(&str, &str)> = Vec::new();
    for line in body.split('\n') {
        let (hash, name) = line.split_once(' ').ok_or(BundleError::Manifest)?;
        let digest = hash
            .strip_prefix("sha256-")
            .and_then(|b| STANDARD.decode(b).ok())
            .ok_or(BundleError::Manifest)?;
        if digest.len() != 32 {
            return Err(BundleError::Manifest);
        }
        check_name(name)?;
        if out.last().is_some_and(|(last, _)| *last >= name) {
            return Err(BundleError::Manifest);
        }
        out.push((name, hash));
    }
    Ok(out)
}

/// Whether `id` has the shape of a bundle id (it names a folder: nothing else gets through).
pub fn is_bundle_id(id: &str) -> bool {
    id.len() == ID_LEN
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// A file name a bundle may hold: lowercase letters, digits, `.`, `-` and `_`, starting with a
/// letter or a digit, at most 64 bytes, with a media type the app is served with. No `/`, no
/// `..`, no `%`: a request names a file of the bundle's folder or nothing.
pub fn check_name(name: &str) -> Result<(), BundleError> {
    let shaped = (1..=64).contains(&name.len())
        && name
            .bytes()
            .next()
            .is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        && name.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'-' | b'_')
        })
        && !name.contains("..");
    if !shaped || name == MANIFEST {
        return Err(BundleError::Name(name.to_string()));
    }
    media_type(name).ok_or_else(|| BundleError::Kind(name.to_string()))?;
    Ok(())
}

/// The media type a file is served with, by its extension; None for any other.
pub fn media_type(name: &str) -> Option<&'static str> {
    let ext = name.rsplit_once('.')?.1;
    Some(match ext {
        "html" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "webmanifest" => "application/manifest+json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "txt" => "text/plain; charset=utf-8",
        "json" => "application/json",
        _ => return None,
    })
}

/// An entity tag for a file whose integrity is `integrity`: the hash's first 16 characters,
/// quoted (one per file, made once).
pub fn etag(integrity: &str) -> String {
    let b64 = integrity.strip_prefix("sha256-").unwrap_or(integrity);
    let short: String = b64
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(16)
        .collect();
    format!("\"{short}\"")
}

/// Whether an `If-None-Match` header names `tag` (a list, weak tags and `*` included).
pub fn matches_tag(if_none_match: &str, tag: &str) -> bool {
    if_none_match
        .split(',')
        .map(|t| t.trim())
        .any(|t| t == "*" || t.strip_prefix("W/").unwrap_or(t) == tag)
}

/// The web address of the app's folder on a relay's host: `wss://host` serves it at
/// `https://host/app/<id>/`, `ws://host` (a local network, the tests) at `http://`.
pub fn app_url(relay: &str, id: &str) -> Option<String> {
    let relay = relay.trim().trim_end_matches('/');
    let web = if let Some(rest) = relay.strip_prefix("wss://") {
        format!("https://{rest}")
    } else if let Some(rest) = relay.strip_prefix("ws://") {
        format!("http://{rest}")
    } else {
        return None;
    };
    Some(format!("{web}{PREFIX}{id}/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bundle_is_its_manifest_and_its_id() {
        let files: [(&str, &[u8]); 3] = [
            ("sw.js", b"self"),
            ("index.html", b"<!doctype html>"),
            ("app.css", b""),
        ];
        let m = manifest(files).unwrap();
        // Sorted by name, one line each, the empty file's well-known hash included.
        let names: Vec<&str> = parse_manifest(&m)
            .unwrap()
            .into_iter()
            .map(|(n, _)| n)
            .collect();
        assert_eq!(names, ["app.css", "index.html", "sw.js"]);
        assert!(m.starts_with("sha256-47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU= app.css\n"));
        let id = bundle_id(m.as_bytes());
        // The same vector as the web app's own check (`web/test/bundle.test.mjs`).
        assert_eq!(id, "WieaBBetGlCm-9pO4AZazA");
        // The same files in another order: the same bundle; one byte changed: another.
        let again = manifest([files[2], files[0], files[1]]).unwrap();
        assert_eq!(bundle_id(again.as_bytes()), id);
        let other = manifest([("sw.js", &b"self!"[..])]).unwrap();
        assert_ne!(bundle_id(other.as_bytes()), id);
        assert_eq!(
            manifest([("a.js", &b""[..]), ("a.js", &b"x"[..])]),
            Err(BundleError::Twice("a.js".into()))
        );
    }

    #[test]
    fn names_are_one_file_of_the_folder() {
        for good in ["index.html", "nacl-fast.min.js", "icon-512.png", "a_b.css"] {
            assert_eq!(check_name(good), Ok(()), "{good}");
        }
        for bad in [
            "",
            "../x.js",
            "a/b.js",
            "..js",
            ".hidden.js",
            "A.js",
            "x%2f.js",
            "x.exe",
            "bundle.txt",
            "noext",
        ] {
            assert!(check_name(bad).is_err(), "{bad}");
        }
        assert!(!is_bundle_id("short"));
        assert!(!is_bundle_id("AAAAAAAAAAAAAAAAAAAA.."));
        assert!(is_bundle_id("Xw8HUmiI-5Up22tK7UItgQ"));
    }

    #[test]
    fn a_manifest_reads_back_only_as_written() {
        let m = manifest([("a.js", &b"1"[..]), ("b.js", &b"2"[..])]).unwrap();
        assert_eq!(parse_manifest(&m).unwrap().len(), 2);
        let lines: Vec<&str> = m.lines().collect();
        let unsorted = format!("{}\n{}\n", lines[1], lines[0]);
        assert_eq!(parse_manifest(&unsorted), Err(BundleError::Manifest));
        assert_eq!(parse_manifest(m.trim_end()), Err(BundleError::Manifest));
        assert_eq!(
            parse_manifest("sha256-AAAA a.js\n"),
            Err(BundleError::Manifest)
        );
        let escape = m.replace("a.js", "../a.js");
        assert!(parse_manifest(&escape).is_err());
    }

    #[test]
    fn tags_and_addresses() {
        let tag = etag("sha256-47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU=");
        assert_eq!(tag, "\"47DEQpj8HBSaTImW\"");
        assert!(matches_tag(&tag, &tag));
        assert!(matches_tag(&format!("\"x\", W/{tag}"), &tag));
        assert!(matches_tag("*", &tag));
        assert!(!matches_tag("\"x\"", &tag));
        let id = "Xw8HUmiI-5Up22tK7UItgQ";
        assert_eq!(
            app_url("wss://relay.noalpa.com", id).unwrap(),
            "https://relay.noalpa.com/app/Xw8HUmiI-5Up22tK7UItgQ/"
        );
        assert_eq!(
            app_url("ws://127.0.0.1:8787/", id).unwrap(),
            "http://127.0.0.1:8787/app/Xw8HUmiI-5Up22tK7UItgQ/"
        );
        assert_eq!(app_url("https://x", id), None);
    }
}
