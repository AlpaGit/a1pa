//! The relay route (docs/MOBILE.md §3.1): the PC's endpoint on the relay, on the engine's
//! runtime, while the relay is on and a phone is paired (or the pairing screen is open). It
//! reconnects by itself; its state is the settings' calm line. Meanwhile the relay's host is
//! asked once whether it serves this build's web app (§2.1): the pairing QR code opens it there
//! when it does.

use std::sync::{Arc, Weak};
use std::time::Duration;

use alpaa_relay::client::{Admission, PcEndpoint, PcOptions, PcStatus, app_on_relay};
use alpaa_relay::e2e::PcIdentity;
use tokio_util::sync::CancellationToken;

use super::{AppCheck, RelayApp, RouteState, Running, State, Way, emit, web, welcome};
use crate::Inner;

/// How long the relay's host has to say whether it serves the app: the QR code waits that long
/// at most before it opens the local address.
const APP_WAIT: Duration = Duration::from_secs(3);

/// Starts the endpoint, as route number `run`.
pub(super) fn start(inner: &Arc<Inner>, id: &PcIdentity, address: &str, run: u64) -> Running {
    let stop = CancellationToken::new();
    let weak = Arc::downgrade(inner);
    // Shared with the endpoint's tasks, which ask it at each hello.
    let book: Arc<dyn Admission> = Arc::clone(&inner.phones.book) as Arc<dyn Admission>;
    let options = PcOptions {
        // Owned: the endpoint keeps its relay's address for its whole life.
        relay: address.to_string(),
        ..PcOptions::default()
    };
    // Clone: the endpoint owns its identity (the library takes it by value).
    let identity = id.clone();
    // The task's handle on the same token: the guard kept below cancels both.
    let cancelled = stop.clone();
    inner.rt.spawn(async move {
        let mut endpoint = PcEndpoint::start(identity, book, options);
        let mut status = endpoint.status();
        loop {
            tokio::select! {
                _ = cancelled.cancelled() => return,
                accepted = endpoint.accept() => match accepted {
                    Some(accepted) => match weak.upgrade() {
                        Some(inner) => welcome(&inner, accepted, Way::Relay),
                        None => return,
                    },
                    None => return,
                },
                changed = status.changed() => {
                    if changed.is_err() {
                        return;
                    }
                    let now = *status.borrow_and_update();
                    set(&weak, run, now);
                }
            }
        }
    });
    Running {
        // Owned: compared with the settings' address at each change.
        with: address.to_string(),
        run,
        _stop: stop.drop_guard(),
    }
}

/// The relay's state, as the endpoint numbered `run` sees it (one replaced since says nothing).
/// Online again, a relay whose host could not be asked about the app is asked now.
fn set(weak: &Weak<Inner>, run: u64, status: PcStatus) {
    let Some(inner) = weak.upgrade() else {
        return;
    };
    {
        let mut st = inner.phones.st.lock();
        let Some(address) = st
            .relay
            .as_ref()
            .filter(|r| r.run == run)
            // Owned: the check below takes the state mutably.
            .map(|r| r.with.clone())
        else {
            return;
        };
        st.relay_state = match status {
            PcStatus::Connecting => RouteState::Starting,
            PcStatus::Online => RouteState::On,
            PcStatus::Retrying => RouteState::Retrying,
            PcStatus::BadAddress => RouteState::BadAddress,
        };
        let unreachable = st
            .app
            .as_ref()
            .is_some_and(|c| c.relay == address && c.state == RelayApp::Unreachable);
        if status == PcStatus::Online && unreachable {
            check_app(&inner, &mut st, &address, true);
        }
    }
    emit(&inner);
}

/// Asks the host of the relay at `address` whether it serves this build's web app, unless the
/// answer is known or coming; `again`: a "no" or a failure is asked again. The answer comes as
/// a new view.
pub(super) fn check_app(inner: &Arc<Inner>, st: &mut State, address: &str, again: bool) {
    if let Some(c) = &st.app
        && c.relay == address
    {
        let settled = match c.state {
            RelayApp::Checking | RelayApp::Present => true,
            RelayApp::Missing | RelayApp::Unreachable => !again,
            RelayApp::Unknown => false,
        };
        if settled {
            return;
        }
    }
    st.next_run += 1;
    let run = st.next_run;
    st.app = Some(AppCheck {
        // Owned: kept to tell an answer for another relay.
        relay: address.to_string(),
        state: RelayApp::Checking,
        run,
    });
    let weak = Arc::downgrade(inner);
    // Owned: the task outlives the settings' borrow.
    let address = address.to_string();
    inner.rt.spawn(async move {
        let state = match app_on_relay(&address, &web::bundle().id, APP_WAIT).await {
            Ok(true) => RelayApp::Present,
            Ok(false) => RelayApp::Missing,
            Err(e) => {
                tracing::info!(
                    "phones: the relay's host could not say whether it serves the app: {e}"
                );
                RelayApp::Unreachable
            }
        };
        let Some(inner) = weak.upgrade() else {
            return;
        };
        {
            let mut st = inner.phones.st.lock();
            match st.app.as_mut() {
                Some(c) if c.run == run => c.state = state,
                _ => return,
            }
        }
        emit(&inner);
    });
}
