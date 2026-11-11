//! The request head, read by hand before anything else: health, routes, the owner proof and the
//! limits are settled before the upgrade, with plain HTTP answers that proxies pass on.

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use tokio::io::AsyncWriteExt;
use tokio::net::TcpStream;
use tokio::time::timeout;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::protocol::Role;

use super::hub::AttachError;
use super::limits::Refusal;
use super::{State, forward, proxy};
use crate::http::{HeadError, read_head, respond, switching_protocols, upgrade_key};
use crate::wire::{self, SessionId};

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Route {
    Root,
    Health,
    /// The phone's web app (`/app/<rest>`): static files, never user data.
    App(String),
    PcControl(SessionId),
    PcData(SessionId, String),
    Phone(SessionId),
    NotFound,
}

pub(crate) fn route(path: &str) -> Route {
    let path = path.split('?').next().unwrap_or_default();
    if let Some(rest) = path.strip_prefix(crate::app::PREFIX) {
        // Owned: the route outlives the head it was read from.
        return Route::App(rest.to_string());
    }
    let parts: Vec<&str> = path.split('/').skip(1).collect();
    match parts.as_slice() {
        [""] => Route::Root,
        ["health"] => Route::Health,
        ["v1", "pc", s] => SessionId::parse(s).map_or(Route::NotFound, Route::PcControl),
        ["v1", "pc", s, c] if wire::is_conn_id(c) => {
            SessionId::parse(s).map_or(Route::NotFound, |s| Route::PcData(s, c.to_string()))
        }
        ["v1", "phone", s] => SessionId::parse(s).map_or(Route::NotFound, Route::Phone),
        _ => Route::NotFound,
    }
}

pub(crate) async fn handle(state: Arc<State>, mut stream: TcpStream, peer: SocketAddr) {
    let cfg = &state.config;
    // Facing clients directly, a host holds at most its share of connections even before it
    // says anything; behind a proxy, every client comes from the proxy, so wait for the header.
    let mut admitted = None;
    if cfg.client_ip_header.is_none() {
        match state.limits.admit(peer.ip()) {
            Ok(a) => admitted = Some(a),
            Err(refusal) => return too_many(&mut stream, peer.ip(), refusal).await,
        }
    }
    let head = match timeout(cfg.head_timeout, read_head(&mut stream)).await {
        Ok(Ok(head)) => head,
        Ok(Err(HeadError::TooLarge)) => {
            return respond(&mut stream, 431, "Request Header Fields Too Large", &[], "").await;
        }
        Ok(Err(HeadError::Malformed)) => {
            return respond(&mut stream, 400, "Bad Request", &[], "").await;
        }
        Ok(Err(HeadError::Closed)) | Err(_) => return,
    };
    let ip = match cfg.client_ip_header.as_deref() {
        Some(name) => proxy::client_ip(head.header_last(name), peer.ip(), &cfg.trusted_proxies),
        None => peer.ip(),
    };
    let _admitted = match admitted {
        Some(a) => a,
        None => match state.limits.admit(ip) {
            Ok(a) => a,
            Err(refusal) => return too_many(&mut stream, ip, refusal).await,
        },
    };
    let route = route(&head.path);
    // The PC's own sockets, proven by their owner header, never spend the rate: a flood of
    // phones on its session must not lock the PC out of answering them.
    let owned = match &route {
        Route::PcControl(s) | Route::PcData(s, _) => head
            .header(wire::OWNER_HEADER)
            .is_some_and(|proof| s.is_owned_by(proof)),
        _ => false,
    };
    if !owned && let Err(refusal) = state.limits.take_rate(ip) {
        return too_many(&mut stream, ip, refusal).await;
    }
    if head.method != "GET" {
        let allow = [("Allow", "GET")];
        return respond(&mut stream, 405, "Method Not Allowed", &allow, "").await;
    }
    match &route {
        Route::Root => {
            let body = "a1pa relay\n";
            let ty = [("Content-Type", "text/plain; charset=utf-8")];
            return respond(&mut stream, 200, "OK", &ty, body).await;
        }
        Route::Health => return health(&state, &mut stream).await,
        Route::App(rest) => {
            return super::app::serve(state.apps.as_ref(), &mut stream, &head, rest).await;
        }
        Route::NotFound => {
            // Never kept by a cache on the way (a proxy keeps a 404 for a while otherwise).
            let gone = [("Cache-Control", "no-store")];
            return respond(&mut stream, 404, "Not Found", &gone, "").await;
        }
        Route::PcControl(_) | Route::PcData(..) if !owned => {
            return respond(&mut stream, 403, "Forbidden", &[], "").await;
        }
        _ => {}
    }
    let key = match upgrade_key(&head) {
        Ok(key) => key,
        Err((status, reason)) => {
            let extra = [("Upgrade", "websocket"), ("Sec-WebSocket-Version", "13")];
            return respond(&mut stream, status, reason, &extra, "").await;
        }
    };
    if let Route::PcData(s, conn) = &route {
        match state.hub.can_attach(s, conn) {
            Ok(()) => {}
            Err(AttachError::Missing) => {
                return respond(&mut stream, 404, "Not Found", &[], "no such phone").await;
            }
            Err(AttachError::Taken) => {
                return respond(&mut stream, 409, "Conflict", &[], "already joined").await;
            }
        }
    }

    if stream
        .write_all(switching_protocols(&key).as_bytes())
        .await
        .is_err()
    {
        return;
    }
    let ws =
        WebSocketStream::from_partially_read(stream, head.leftover, Role::Server, Some(state.ws))
            .await;
    state.sockets.fetch_add(1, Ordering::Relaxed);
    match route {
        Route::PcControl(session) => forward::pc_control(&state, ws, session).await,
        Route::PcData(session, conn) => forward::pc_data(&state, ws, session, conn).await,
        Route::Phone(session) => forward::phone(&state, ws, session).await,
        Route::Root | Route::Health | Route::App(_) | Route::NotFound => {}
    }
    state.sockets.fetch_sub(1, Ordering::Relaxed);
}

/// Answers 503 to a connection the full relay cannot take, then reads briefly what the client
/// sent (so that the answer is not lost to a reset). At most `REFUSERS` at once.
pub(crate) fn refuse_full(mut stream: TcpStream) {
    const REFUSERS: usize = 64;
    static BUSY: AtomicUsize = AtomicUsize::new(0);
    if BUSY.fetch_add(1, Ordering::AcqRel) >= REFUSERS {
        BUSY.fetch_sub(1, Ordering::AcqRel);
        return;
    }
    tokio::spawn(async move {
        let retry = [("Retry-After", "10")];
        respond(&mut stream, 503, "Service Unavailable", &retry, "").await;
        BUSY.fetch_sub(1, Ordering::AcqRel);
    });
}

async fn too_many(stream: &mut TcpStream, ip: IpAddr, refusal: Refusal) {
    tracing::debug!(%ip, ?refusal, "connection refused");
    let reason = match refusal {
        Refusal::TooMany => "too many connections from this address",
        Refusal::TooFast => "too many new connections from this address",
    };
    let retry = [("Retry-After", "10")];
    respond(stream, 429, "Too Many Requests", &retry, reason).await;
}

async fn health(state: &State, stream: &mut TcpStream) {
    let body = format!(
        "{{\"status\":\"ok\",\"version\":\"{}\",\"sessions\":{},\"sockets\":{},\"queued\":{}}}",
        env!("CARGO_PKG_VERSION"),
        state.hub.sessions(),
        state.sockets.load(Ordering::Relaxed),
        state.queued.bytes()
    );
    let extra = [
        ("Content-Type", "application/json"),
        ("Cache-Control", "no-store"),
        ("Access-Control-Allow-Origin", "*"),
    ];
    respond(stream, 200, "OK", &extra, &body).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: &str = "AAAAAAAAAAAAAAAAAAAAAA";

    #[test]
    fn routes() {
        let s = SessionId::parse(S).unwrap();
        assert_eq!(route("/"), Route::Root);
        assert_eq!(route("/health"), Route::Health);
        assert_eq!(route("/health?x=1"), Route::Health);
        assert_eq!(route(&format!("/v1/pc/{S}")), Route::PcControl(s.clone()));
        assert_eq!(
            route(&format!("/v1/pc/{S}/0123456789abcdef")),
            Route::PcData(s.clone(), "0123456789abcdef".into())
        );
        assert_eq!(route(&format!("/v1/phone/{S}")), Route::Phone(s));
        assert_eq!(route(&format!("/v1/pc/{S}/nothex")), Route::NotFound);
        assert_eq!(route("/v1/phone/short"), Route::NotFound);
        assert_eq!(route("/v2/phone/x"), Route::NotFound);
        assert_eq!(route(&format!("/v1/phone/{S}/")), Route::NotFound);
        assert_eq!(
            route(&format!("/app/{S}/sw.js?v=1")),
            Route::App(format!("{S}/sw.js"))
        );
        assert_eq!(route("/app"), Route::NotFound);
    }
}
