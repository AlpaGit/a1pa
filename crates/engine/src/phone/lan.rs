//! The local network route (docs/MOBILE.md §3): a small HTTP server on the PC's own port. It
//! serves the web app's bundle (`web`, the same bytes as the relay's host, with the same
//! policy), and on `/ws` the same end-to-end socket as the relay,
//! with the same handshake and records (`accept_direct`): confidentiality never depends on
//! HTTPS, and only a paired phone (or the holder of the screen's token) gets in. The request
//! head is read by hand (`alpaa_relay::http`), as the relay does: no HTTP server dependency.

use std::sync::Arc;
use std::time::Duration;

use alpaa_relay::app::{self, CSP};
use alpaa_relay::client::{Accepted, DirectOptions, accept_direct};
use alpaa_relay::e2e::KeyPair;
use alpaa_relay::http::{self, HeadError};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Semaphore;
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;

use super::book::Book;
use super::web;

/// Connections served at once (page loads and sockets): a phone or two needs a handful.
const AT_ONCE: usize = 64;
/// Time a client has to send its request head.
const HEAD_WAIT: Duration = Duration::from_secs(10);

/// What the server needs, shared by its connections.
pub(crate) struct Lan {
    pub key: KeyPair,
    pub book: Arc<Book>,
    /// The page was served: a phone reached the PC on this route.
    pub on_page: Box<dyn Fn() + Send + Sync>,
    /// Where a phone let in goes.
    pub on_phone: Box<dyn Fn(Accepted) + Send + Sync>,
}

/// Serves until `stop`.
pub(crate) async fn serve(listener: TcpListener, lan: Arc<Lan>, stop: CancellationToken) {
    // Shared by every connection's task, which gives its permit back as it ends.
    let room = Arc::new(Semaphore::new(AT_ONCE));
    loop {
        let accepted = tokio::select! {
            _ = stop.cancelled() => return,
            accepted = listener.accept() => accepted,
        };
        let Ok((stream, _)) = accepted else {
            // Out of descriptors, a connection reset before it was taken: a moment, then on.
            tokio::time::sleep(Duration::from_millis(100)).await;
            continue;
        };
        let Ok(permit) = Arc::clone(&room).try_acquire_owned() else {
            continue;
        };
        let _ = stream.set_nodelay(true);
        let lan = Arc::clone(&lan);
        // The connection's handle on the server's token: stopping the server ends it too.
        let stop = stop.clone();
        tokio::spawn(async move {
            tokio::select! {
                _ = stop.cancelled() => {}
                _ = connection(stream, &lan) => {}
            }
            drop(permit);
        });
    }
}

async fn connection(mut stream: TcpStream, lan: &Lan) {
    let head = match timeout(HEAD_WAIT, http::read_head(&mut stream)).await {
        Ok(Ok(head)) => head,
        Ok(Err(HeadError::TooLarge)) => {
            let reason = "Request Header Fields Too Large";
            return http::respond(&mut stream, 431, reason, &[], "").await;
        }
        Ok(Err(HeadError::Malformed)) => {
            return http::respond(&mut stream, 400, "Bad Request", &[], "").await;
        }
        Ok(Err(HeadError::Closed)) | Err(_) => return,
    };
    if head.method != "GET" {
        let allow = [("Allow", "GET")];
        return http::respond(&mut stream, 405, "Method Not Allowed", &allow, "").await;
    }
    let path = head.path.split('?').next().unwrap_or_default();
    if http::wants_upgrade(&head) {
        if path != "/ws" {
            return http::respond(&mut stream, 404, "Not Found", &[], "").await;
        }
        let options = DirectOptions::default();
        if let Some(accepted) = accept_direct(stream, head, &lan.key, &*lan.book, &options).await {
            (lan.on_phone)(accepted);
        }
        return;
    }
    let Some(file) = web::bundle().get(path) else {
        return http::respond(&mut stream, 404, "Not Found", &[], "").await;
    };
    if matches!(path, "/" | "/index.html") {
        (lan.on_page)();
    }
    // The page checks for a newer copy at each load (`no-cache`): the PC may have been updated.
    let headers = [
        ("Content-Type", file.kind),
        ("Cache-Control", "no-cache"),
        ("ETag", file.tag),
        ("Content-Security-Policy", CSP),
        ("X-Content-Type-Options", "nosniff"),
        ("Referrer-Policy", "no-referrer"),
    ];
    if head
        .header("If-None-Match")
        .is_some_and(|v| app::matches_tag(v, file.tag))
    {
        return http::not_modified(&mut stream, &headers[1..]).await;
    }
    http::respond_bytes(&mut stream, 200, "OK", &headers, &file.bytes).await;
}
