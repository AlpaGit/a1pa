//! The web app's bundles served by the relay (docs/MOBILE.md §2.1): content-addressed paths,
//! media types, tags and 304s, the policy, and nothing outside a checked bundle.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::{TestRelay, config};
use crate::app;
use crate::client::app_on_relay;

/// A folder of its own under the system's temporary one, removed when dropped.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Folder {
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "a1pa-relay-app-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Folder(dir)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const FILES: [(&str, &[u8]); 4] = [
    ("index.html", b"<!doctype html><title>a1pa</title>"),
    ("app.js", b"console.log(1)"),
    ("sw.js", b"self.addEventListener('fetch', () => {})"),
    ("icon-512.png", b"\x89PNG"),
];

/// Writes a bundle of `files` into `root`, as the deploy does: its id.
fn write_bundle(root: &Path, files: &[(&str, &[u8])]) -> String {
    let manifest = app::manifest(files.iter().copied()).unwrap();
    let id = app::bundle_id(manifest.as_bytes());
    let dir = root.join(&id);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(app::MANIFEST), &manifest).unwrap();
    for (name, bytes) in files {
        std::fs::write(dir.join(name), bytes).unwrap();
    }
    id
}

struct Answer {
    status: u16,
    head: String,
    body: Vec<u8>,
}

impl Answer {
    fn header(&self, name: &str) -> Option<&str> {
        self.head.lines().find_map(|l| {
            let (k, v) = l.split_once(": ")?;
            k.eq_ignore_ascii_case(name).then_some(v)
        })
    }
}

async fn get(relay: &TestRelay, path: &str, extra: &str) -> Answer {
    let mut s = tokio::net::TcpStream::connect(relay.addr).await.unwrap();
    let req = format!("GET {path} HTTP/1.1\r\nHost: x\r\n{extra}\r\n");
    s.write_all(req.as_bytes()).await.unwrap();
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).await.unwrap();
    let at = raw.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    let head = String::from_utf8_lossy(&raw[..at]).into_owned();
    let status = head[9..12].parse().unwrap();
    Answer {
        status,
        head,
        body: raw[at + 4..].to_vec(),
    }
}

async fn relay_on(folder: &Folder) -> TestRelay {
    let mut c = config();
    c.app_dir = Some(folder.0.clone());
    TestRelay::start(c).await
}

#[tokio::test]
async fn a_bundle_is_served_at_its_address_with_its_types_and_tags() {
    let folder = Folder::new();
    let id = write_bundle(&folder.0, &FILES);
    let mut relay = relay_on(&folder).await;

    let page = get(&relay, &format!("/app/{id}/"), "").await;
    assert_eq!(page.status, 200, "{}", page.head);
    assert_eq!(page.body, FILES[0].1);
    assert_eq!(
        page.header("Content-Type"),
        Some("text/html; charset=utf-8")
    );
    assert_eq!(page.header("Content-Security-Policy"), Some(app::CSP));
    assert_eq!(page.header("X-Content-Type-Options"), Some("nosniff"));
    let cache = page.header("Cache-Control").unwrap();
    assert!(
        cache.contains("immutable") && cache.contains("no-transform"),
        "{cache}"
    );
    assert_eq!(page.header("Service-Worker-Allowed"), None);

    let script = get(&relay, &format!("/app/{id}/app.js?x=1"), "").await;
    assert_eq!(
        script.header("Content-Type"),
        Some("text/javascript; charset=utf-8")
    );
    let icon = get(&relay, &format!("/app/{id}/icon-512.png"), "").await;
    assert_eq!(icon.header("Content-Type"), Some("image/png"));
    let worker = get(&relay, &format!("/app/{id}/sw.js"), "").await;
    assert_eq!(worker.header("Service-Worker-Allowed"), Some("../"));
    let manifest = get(&relay, &format!("/app/{id}/bundle.txt"), "").await;
    assert_eq!(
        app::bundle_id(&manifest.body),
        id,
        "the manifest hashes to the address"
    );

    // The tag a browser kept: 304, no body, no length.
    let tag = script.header("ETag").unwrap().to_string();
    assert_eq!(tag, app::etag(&app::integrity(FILES[1].1)));
    let again = get(
        &relay,
        &format!("/app/{id}/app.js"),
        &format!("If-None-Match: W/{tag}\r\n"),
    )
    .await;
    assert_eq!(again.status, 304, "{}", again.head);
    assert!(again.body.is_empty());
    assert_eq!(again.header("Content-Length"), None);
    assert_eq!(again.header("ETag"), Some(tag.as_str()));
    let stale = get(
        &relay,
        &format!("/app/{id}/app.js"),
        "If-None-Match: \"old\"\r\n",
    )
    .await;
    assert_eq!(stale.status, 200);

    // The folder without its slash is one redirect away.
    let bare = get(&relay, &format!("/app/{id}"), "").await;
    assert_eq!(bare.status, 308);
    assert_eq!(bare.header("Location"), Some(format!("{id}/").as_str()));
    relay.stop().await;
}

#[tokio::test]
async fn nothing_outside_a_checked_bundle_is_served() {
    let folder = Folder::new();
    let id = write_bundle(&folder.0, &FILES);
    // A file in the folder that the manifest does not list, and one beside the folders.
    std::fs::write(folder.0.join(&id).join("extra.js"), b"x").unwrap();
    std::fs::write(folder.0.join("secret.txt"), b"x").unwrap();
    // A bundle whose file was changed after the fact.
    let other = write_bundle(&folder.0, &[("app.js", b"one")]);
    std::fs::write(folder.0.join(&other).join("app.js"), b"two").unwrap();
    let mut relay = relay_on(&folder).await;

    let unknown = "AAAAAAAAAAAAAAAAAAAAAA";
    for path in [
        format!("/app/{unknown}/"),
        format!("/app/{id}/extra.js"),
        format!("/app/{id}/nothing.js"),
        format!("/app/{id}/../secret.txt"),
        format!("/app/{id}/..%2fsecret.txt"),
        format!("/app/{id}/%2e%2e/secret.txt"),
        "/app/../secret.txt".into(),
        "/app/secret.txt".into(),
        "/app/".into(),
        format!("/app/{other}/app.js"),
        format!("/app/{other}/"),
    ] {
        let a = get(&relay, &path, "").await;
        assert_eq!(a.status, 404, "{path}");
        assert_eq!(a.header("Cache-Control"), Some("no-store"), "{path}");
    }
    // The good bundle is untouched by its damaged neighbour.
    assert_eq!(
        get(&relay, &format!("/app/{id}/app.js"), "").await.status,
        200
    );
    relay.stop().await;

    // Without a folder, no app at all.
    let mut bare = TestRelay::start(config()).await;
    assert_eq!(get(&bare, &format!("/app/{id}/"), "").await.status, 404);
    bare.stop().await;
}

#[tokio::test]
async fn the_pc_learns_whether_the_relay_has_its_bundle() {
    let folder = Folder::new();
    let id = write_bundle(&folder.0, &FILES);
    let mut relay = relay_on(&folder).await;
    let wait = std::time::Duration::from_secs(5);
    assert_eq!(app_on_relay(&relay.url, &id, wait).await, Ok(true));
    let missing = "AAAAAAAAAAAAAAAAAAAAAA";
    assert_eq!(app_on_relay(&relay.url, missing, wait).await, Ok(false));
    // A bundle deployed while the relay runs is found at once.
    let later = write_bundle(&folder.0, &[("app.js", b"later")]);
    assert_eq!(app_on_relay(&relay.url, &later, wait).await, Ok(true));
    assert!(app_on_relay("nope://x", &id, wait).await.is_err());
    relay.stop().await;
}
