//! The routes, started and stopped as the settings, the phones and the pairing screen ask
//! (docs/MOBILE.md §3): the relay while it is on and a phone is paired (or the screen is open),
//! the local route once a phone is paired (or the screen is open), unless the settings say
//! otherwise. A route that stops takes its phones' connections with it: switched off means off.

use std::io::ErrorKind;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::{Arc, Weak};
use std::time::Duration;

use alpaa_relay::e2e::{CloseReason, PcIdentity};
use tokio_util::sync::CancellationToken;

use super::{RouteState, Running, State, Way, close_links, emit, lan, relay, welcome};
use crate::Inner;
use crate::config::PhoneConfig;

/// Tries (2 s apart) after which a local route's port that stays taken moves.
const MOVE_AFTER: u32 = 30;

pub(super) fn reconcile(inner: &Arc<Inner>) {
    let ph = &inner.phones;
    if !ph.book.loaded() {
        return;
    }
    #[cfg(test)]
    {
        let step = ph.before_reconcile.lock().take();
        if let Some(step) = step {
            step();
        }
    }
    let dropped = {
        let mut st = ph.st.lock();
        // Everything the routes follow is read under the phones' lock, never before it: a phone
        // accepted (`answer`, which takes the waiting phone and pairs it under this same lock)
        // between a read of the paired phones and the lock would be neither waiting nor paired
        // here, and its route would close under it. Whatever changes after the lock is followed
        // by a reconcile of its own, which reads it then.
        // Copied out of the settings' lock: read below while other locks are taken.
        let cfg = inner.config.read().phone.clone();
        let any = ph.book.any_phone();
        let identity = ph.book.identity();
        let reachable = st.door.is_some() && identity.is_some();
        // A phone waiting for the user's answer keeps its route, the code closed or not: one
        // whose card shows, and one that spent the code and has not come back for its card yet.
        let asking = st.asking.is_some() || ph.book.pending().is_some();
        let want_relay = reachable && cfg.relay && (any || st.pairing || asking);
        // The screen needs the page served: the local route is open while it is.
        let want_lan = reachable && (st.pairing || asking || cfg.lan_on(any));
        // (`State::next_run` numbers each start.)
        let mut dropped = Vec::new();
        match (identity.as_ref(), want_relay) {
            (Some((id, _)), true) => {
                let address = cfg.relay_address();
                if st.relay.as_ref().is_none_or(|r| r.with != address) {
                    if st.relay.is_some() {
                        dropped.push(Way::Relay);
                    }
                    st.next_run += 1;
                    let run = st.next_run;
                    st.relay = Some(relay::start(inner, id, address, run));
                    st.relay_state = RouteState::Starting;
                }
                relay::check_app(inner, &mut st, address, false);
            }
            _ => {
                if st.relay.take().is_some() {
                    dropped.push(Way::Relay);
                }
                st.relay_state = RouteState::Off;
            }
        }
        match (identity.as_ref(), want_lan, listen_at(&cfg)) {
            (Some(_), true, None) => {
                // An address that is none: the user's to fix, nothing listens meanwhile.
                if st.lan.take().is_some() {
                    dropped.push(Way::Lan);
                }
                st.lan_state = RouteState::BadAddress;
                st.lan_at = None;
            }
            (Some((id, port)), true, Some(ip)) => {
                let at = SocketAddr::new(ip, *port);
                // Formatted once per change of route, to tell a change of address.
                let with = at.to_string();
                if st.lan.as_ref().is_none_or(|r| r.with != with) {
                    if st.lan.is_some() {
                        dropped.push(Way::Lan);
                    }
                    st.next_run += 1;
                    let run = st.next_run;
                    st.lan = Some(start_lan(inner, id, at, with, run));
                    st.lan_state = RouteState::Starting;
                    st.lan_at = None;
                }
            }
            _ => {
                if st.lan.take().is_some() {
                    dropped.push(Way::Lan);
                }
                st.lan_state = RouteState::Off;
                st.lan_at = None;
            }
        }
        let gone = take_links(&mut st, &dropped);
        drop(st);
        gone
    };
    close_links(inner, dropped, CloseReason::Normal);
    emit(inner);
}

/// The connections of the routes in `ways`, out of the list.
fn take_links(st: &mut State, ways: &[Way]) -> Vec<super::LinkEntry> {
    if ways.is_empty() {
        return Vec::new();
    }
    let (gone, kept) = std::mem::take(&mut st.links)
        .into_iter()
        .partition(|l| ways.contains(&l.way));
    st.links = kept;
    gone
}

/// Where the local route listens: the settings' address (a VPN's), every interface if none;
/// None if the settings name something that is no address (said in the log and the settings).
fn listen_at(cfg: &PhoneConfig) -> Option<IpAddr> {
    let Some(given) = cfg
        .listen
        .as_deref()
        .map(str::trim)
        .filter(|a| !a.is_empty())
    else {
        return Some(IpAddr::V4(Ipv4Addr::UNSPECIFIED));
    };
    let ip = given.parse::<IpAddr>().ok();
    if ip.is_none() {
        tracing::warn!("phones: the listening address in the settings is not one: {given}");
    }
    ip
}

/// `host:port` a phone reaches the route listening at `at` by: the address itself, or, on
/// every interface, the one the system routes out by now (a UDP socket's address once
/// connected: no packet is sent). Looked up each time: the PC may change networks.
pub(super) fn reachable_at(at: SocketAddr) -> Vec<String> {
    let ip = match at.ip() {
        ip if !ip.is_unspecified() => Some(ip),
        _ => UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))
            .and_then(|s| {
                // TEST-NET-1 (RFC 5737): never reached, only routed.
                s.connect((Ipv4Addr::new(192, 0, 2, 1), 9))?;
                s.local_addr()
            })
            .ok()
            .map(|a| a.ip())
            .filter(|ip| !ip.is_unspecified() && !ip.is_loopback()),
    };
    // One entry, formatted per question (a view, a connection).
    ip.map(|ip| SocketAddr::new(ip, at.port()).to_string())
        .into_iter()
        .collect()
}

fn start_lan(
    inner: &Arc<Inner>,
    id: &PcIdentity,
    at: SocketAddr,
    with: String,
    run: u64,
) -> Running {
    let stop = CancellationToken::new();
    let weak = Arc::downgrade(inner);
    // Shared by the server's connections, each on its own task.
    let server = Arc::new(lan::Lan {
        // Clone: the server owns its key pair for its whole life (32 bytes).
        key: id.key.clone(),
        book: Arc::clone(&inner.phones.book),
        // Boxed: the server keeps one of each, whatever closure the engine hands it.
        on_page: Box::new({
            let weak = Weak::clone(&weak);
            move || {
                if let Some(inner) = weak.upgrade() {
                    let first = {
                        let mut st = inner.phones.st.lock();
                        !std::mem::replace(&mut st.page_served, true)
                    };
                    if first {
                        emit(&inner);
                    }
                }
            }
        }),
        on_phone: Box::new({
            let weak = Weak::clone(&weak);
            move |accepted| {
                if let Some(inner) = weak.upgrade() {
                    welcome(&inner, accepted, Way::Lan);
                }
            }
        }),
    });
    // The task's handle on the same token: the guard kept below cancels both.
    let cancelled = stop.clone();
    inner.rt.spawn(async move {
        let mut taken = 0;
        let listener = loop {
            match tokio::net::TcpListener::bind(at).await {
                Ok(l) => break l,
                Err(e) => {
                    if taken == 0 {
                        tracing::info!("phones: the local route can't listen on {at} yet: {e}");
                    }
                    // Taken (the host before this one letting go, another program, a range
                    // the system reserved): tried again; taken for a minute, the port moves
                    // (a blocker repairs itself, AGENTS.md §3). Anything else (a VPN's address
                    // not up yet): tried again, never moved.
                    let busy =
                        matches!(e.kind(), ErrorKind::AddrInUse | ErrorKind::PermissionDenied);
                    if busy {
                        taken += 1;
                    }
                    if taken > MOVE_AFTER
                        && let Some(inner) = weak.upgrade()
                    {
                        let moved = inner.phones.book.move_port();
                        tracing::warn!(
                            "phones: {at} stays taken; the local route moves to {moved:?}"
                        );
                        reconcile(&inner);
                        return;
                    }
                    let state = if busy {
                        RouteState::Busy
                    } else {
                        RouteState::Unavailable
                    };
                    set_lan(&weak, run, state, None);
                    tokio::select! {
                        _ = cancelled.cancelled() => return,
                        _ = tokio::time::sleep(Duration::from_secs(2)) => {}
                    }
                }
            }
        };
        set_lan(&weak, run, RouteState::On, Some(at));
        lan::serve(listener, server, cancelled).await;
    });
    Running {
        with,
        run,
        _stop: stop.drop_guard(),
    }
}

/// The local route's state, as the task numbered `run` sees it (a task replaced since says
/// nothing).
fn set_lan(weak: &Weak<Inner>, run: u64, state: RouteState, at: Option<SocketAddr>) {
    let Some(inner) = weak.upgrade() else {
        return;
    };
    {
        let mut st = inner.phones.st.lock();
        if st.lan.as_ref().map(|r| r.run) != Some(run) {
            return;
        }
        st.lan_state = state;
        if at.is_some() {
            st.lan_at = at;
        }
    }
    emit(&inner);
}
