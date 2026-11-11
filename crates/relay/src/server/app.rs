//! The phone's web app, served from a read-only folder of bundles (docs/MOBILE.md §2.1):
//! `<folder>/<id>/bundle.txt` and the files it lists, at `/app/<id>/...`. Static code, never
//! user data: the relay still reads and keeps nothing of what crosses it.
//!
//! A bundle is checked whole before its first file is served (its manifest hashes to its id,
//! each file to its line), then kept in memory: content-addressed, it never changes. A bundle
//! that is missing or damaged is a 404, so a half-copied deploy never serves a mixed version.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::net::TcpStream;

use super::Lock;
use crate::app::{self, CSP};
use crate::http::{Head, not_modified, respond, respond_bytes};

/// Bundles kept in memory at once (a few hundred KiB each).
const KEPT: usize = 16;
/// A damaged bundle is looked at again after this long (a deploy may have repaired it).
const DAMAGED_FOR: Duration = Duration::from_secs(60);
/// Content-addressed: a file at its address never changes, anyone may keep it for a year, and
/// nothing on the way may rewrite it (a proxy's minifier, an injected script).
const CACHE: &str = "public, max-age=31536000, immutable, no-transform";

/// The bundles' folder and what was read of it.
pub(crate) struct Apps {
    dir: PathBuf,
    kept: Lock<HashMap<String, Kept>>,
    /// Held while a bundle is read: the many requests of a first page load wait for one read.
    reading: tokio::sync::Mutex<()>,
}

enum Kept {
    Ready(Arc<Bundle>),
    Damaged(Instant),
}

/// A bundle checked and read: its files by name, the manifest among them.
struct Bundle {
    files: HashMap<String, Served>,
}

struct Served {
    bytes: Vec<u8>,
    kind: &'static str,
    tag: String,
}

impl Apps {
    pub fn new(dir: PathBuf) -> Apps {
        Apps {
            dir,
            kept: Lock::default(),
            reading: tokio::sync::Mutex::new(()),
        }
    }

    /// Bundle `id`, read and checked the first time it is asked for.
    async fn bundle(&self, id: &str) -> Option<Arc<Bundle>> {
        if let Some(known) = self.known(id) {
            return known;
        }
        let _reading = self.reading.lock().await;
        // Read meanwhile by the request that held the lock.
        if let Some(known) = self.known(id) {
            return known;
        }
        // Owned: the read runs on a blocking thread, past this call's borrow.
        let folder = self.dir.join(id);
        let wanted = id.to_string();
        let read = tokio::task::spawn_blocking(move || read_bundle(&folder, &wanted))
            .await
            .unwrap_or(Read::Missing);
        match read {
            Read::Ready(b) => {
                // Shared by every request for this bundle from now on.
                let b = Arc::new(b);
                self.keep(id, Kept::Ready(Arc::clone(&b)));
                Some(b)
            }
            Read::Damaged => {
                tracing::warn!("app bundle {id} is damaged or incomplete: not served");
                self.keep(id, Kept::Damaged(Instant::now()));
                None
            }
            // Not kept: a bundle deployed a moment later is found at the next request.
            Read::Missing => None,
        }
    }

    /// What is known of bundle `id` already: kept, or damaged a moment ago; None: to be read.
    fn known(&self, id: &str) -> Option<Option<Arc<Bundle>>> {
        match self.kept.lock().get(id) {
            Some(Kept::Ready(b)) => Some(Some(Arc::clone(b))),
            Some(Kept::Damaged(at)) if at.elapsed() < DAMAGED_FOR => Some(None),
            _ => None,
        }
    }

    fn keep(&self, id: &str, what: Kept) {
        let mut kept = self.kept.lock();
        if kept.len() >= KEPT && !kept.contains_key(id) {
            // Full: a damaged one first, else any (it is read again if asked for).
            let drop = kept
                .iter()
                .find(|(_, k)| matches!(k, Kept::Damaged(_)))
                .or_else(|| kept.iter().next())
                // A copy of the key: the map is changed right after.
                .map(|(k, _)| k.clone());
            if let Some(k) = drop {
                kept.remove(&k);
            }
        }
        // Owned: the map outlives the request that named the bundle.
        kept.insert(id.to_string(), what);
    }
}

enum Read {
    Ready(Bundle),
    Missing,
    Damaged,
}

/// Reads the bundle in `folder` and checks it against `id`: the manifest's hash, then each file.
fn read_bundle(folder: &Path, id: &str) -> Read {
    let manifest = match std::fs::read(folder.join(app::MANIFEST)) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Read::Missing,
        Err(_) => return Read::Damaged,
    };
    if app::bundle_id(&manifest) != id {
        return Read::Damaged;
    }
    let Ok(text) = std::str::from_utf8(&manifest) else {
        return Read::Damaged;
    };
    let Ok(listed) = app::parse_manifest(text) else {
        return Read::Damaged;
    };
    // A couple of dozen files, read once for the relay's life.
    let mut files = HashMap::with_capacity(listed.len() + 1);
    for (name, hash) in listed {
        let Ok(bytes) = std::fs::read(folder.join(name)) else {
            return Read::Damaged;
        };
        if app::integrity(&bytes) != hash {
            return Read::Damaged;
        }
        let Some(kind) = app::media_type(name) else {
            return Read::Damaged;
        };
        files.insert(
            name.to_string(),
            Served {
                bytes,
                kind,
                tag: app::etag(hash),
            },
        );
    }
    let tag = app::etag(&app::integrity(&manifest));
    files.insert(
        app::MANIFEST.to_string(),
        Served {
            bytes: manifest,
            kind: "text/plain; charset=utf-8",
            tag,
        },
    );
    Read::Ready(Bundle { files })
}

/// What a path under `/app/` names.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum AppPath<'a> {
    /// A file of a bundle (`/app/<id>/` is its page).
    File {
        id: &'a str,
        name: &'a str,
    },
    /// `/app/<id>`: its folder is one slash away.
    Folder(&'a str),
    NotFound,
}

/// `rest` is the path after `/app/`, without its query.
pub(crate) fn app_path(rest: &str) -> AppPath<'_> {
    let (id, name) = match rest.split_once('/') {
        Some((id, name)) => (id, name),
        None if app::is_bundle_id(rest) => return AppPath::Folder(rest),
        None => return AppPath::NotFound,
    };
    let name = if name.is_empty() { app::INDEX } else { name };
    let named = name == app::MANIFEST || app::check_name(name).is_ok();
    if app::is_bundle_id(id) && named {
        AppPath::File { id, name }
    } else {
        AppPath::NotFound
    }
}

/// Answers a request for `/app/<rest>`.
pub(crate) async fn serve(apps: Option<&Apps>, stream: &mut TcpStream, head: &Head, rest: &str) {
    let gone = [("Cache-Control", "no-store")];
    let (id, name) = match app_path(rest) {
        AppPath::File { id, name } => (id, name),
        AppPath::Folder(id) => {
            // Relative: right behind a proxy that serves the relay under a prefix too.
            let to = format!("{id}/");
            let headers = [("Location", to.as_str()), ("Cache-Control", "no-store")];
            return respond(stream, 308, "Permanent Redirect", &headers, "").await;
        }
        AppPath::NotFound => return respond(stream, 404, "Not Found", &gone, "").await,
    };
    let Some(apps) = apps else {
        return respond(stream, 404, "Not Found", &gone, "").await;
    };
    let Some(bundle) = apps.bundle(id).await else {
        return respond(stream, 404, "Not Found", &gone, "").await;
    };
    let Some(file) = bundle.files.get(name) else {
        return respond(stream, 404, "Not Found", &gone, "").await;
    };
    let mut headers = vec![
        ("Content-Type", file.kind),
        ("Cache-Control", CACHE),
        ("ETag", file.tag.as_str()),
        ("Content-Security-Policy", CSP),
        ("X-Content-Type-Options", "nosniff"),
        ("Referrer-Policy", "no-referrer"),
        ("Cross-Origin-Opener-Policy", "same-origin"),
    ];
    if name == "sw.js" {
        // The worker of a bundle serves every bundle (`/app/`): the page asks for that scope.
        headers.push(("Service-Worker-Allowed", "../"));
    }
    if head
        .header("If-None-Match")
        .is_some_and(|v| app::matches_tag(v, &file.tag))
    {
        return not_modified(stream, &headers[1..]).await;
    }
    respond_bytes(stream, 200, "OK", &headers, &file.bytes).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "Xw8HUmiI-5Up22tK7UItgQ";

    #[test]
    fn paths_name_a_file_of_a_bundle_or_nothing() {
        assert_eq!(
            app_path(&format!("{ID}/")),
            AppPath::File {
                id: ID,
                name: "index.html"
            }
        );
        assert_eq!(
            app_path(&format!("{ID}/sw.js")),
            AppPath::File {
                id: ID,
                name: "sw.js"
            }
        );
        assert_eq!(
            app_path(&format!("{ID}/bundle.txt")),
            AppPath::File {
                id: ID,
                name: "bundle.txt"
            }
        );
        assert_eq!(app_path(ID), AppPath::Folder(ID));
        for bad in [
            String::new(),
            "short/".into(),
            format!("{ID}/../{ID}/sw.js"),
            format!("{ID}/..%2fsw.js"),
            format!("{ID}/a/b.js"),
            format!("{ID}/%2e%2e"),
            format!("{ID}/x.exe"),
            format!("../{ID}/sw.js"),
            "..".into(),
        ] {
            assert_eq!(app_path(&bad), AppPath::NotFound, "{bad}");
        }
    }
}
