//! The sign of a1pa working with its window closed, on Linux: a StatusNotifierItem on the session
//! bus, the icon the desktop's tray shows (KDE Plasma, and GNOME with its AppIndicator support,
//! among others), its tooltip and its menu's first line saying what keeps a1pa working (GNOME's
//! shows no tooltip); a click on it opens a1pa, its menu (`com.canonical.dbusmenu`) offers Open
//! and Quit (`item`). Registered with the bus's `org.kde.StatusNotifierWatcher`: with none on the
//! bus, there is no sign, and closing quits as it always did. A watcher started again (the tray
//! restarted) gets the icon back. The first time a run hides its window, a quiet notification
//! (`notify-send`) says once that a1pa goes on and where.
//!
//! The window itself (`x11`): on X11 it is withdrawn (unmapped, out of the taskbar too), through an
//! X connection of our own, and mapped again and activated on Open; GPUI stops drawing it while it
//! is unmapped and starts again once it is mapped. GPUI 0.2.2 gives no handle of an X11 window (it
//! panics when asked), so the window is the one that carries this process's `_NET_WM_PID`, found
//! before the sign is said to be shown: a window that cannot be found is never hidden. On Wayland
//! nothing can hide a window: it is minimized where the compositor offers that (else closing
//! quits), and Open asks the compositor to activate it, which it may refuse: the sign stays until
//! the window is active again (`stays_until_active`).
//!
//! The bus and the X server are spoken to on a thread of their own (`a1pa-sign`), one order at a
//! time in the order given, never on the interface's thread. No dependency of our own: `zbus`,
//! `async-io` and `x11rb`, the ones GPUI brings on Linux, with the same features.

mod item;
mod x11;

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc as std_mpsc;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use gpui::{App, Window};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use super::Asked;

const WATCHER: &str = "org.kde.StatusNotifierWatcher";
const WATCHER_PATH: &str = "/StatusNotifierWatcher";
/// How long closing waits for the bus to take the item: a session bus answers in milliseconds;
/// this bounds a bus that hangs (the same bound as the notification area's on Windows).
const PATIENCE: Duration = Duration::from_secs(2);

/// What the app asks the sign's thread, in order.
enum Order {
    /// The item shows this line (registered if it was not); whether it shows goes back. On X11
    /// (`true`), only once this process's window is found.
    Show(String, bool, std_mpsc::Sender<bool>),
    /// The item says this line now.
    Line(String),
    /// The item goes.
    Gone,
    /// This process's X window unmapped (false) or mapped again and activated (true).
    Mapped(bool),
    /// This process's X window asked to close, as its close button asks it.
    Close,
}

/// Where the sign's asks go, and the end the app takes once.
type Asks = (
    UnboundedSender<Asked>,
    Mutex<Option<UnboundedReceiver<Asked>>>,
);
static ASKS: OnceLock<Asks> = OnceLock::new();

fn channel() -> &'static Asks {
    ASKS.get_or_init(|| {
        // Made once for the process: the sign's clicks reach the app through it.
        let (tx, rx) = unbounded_channel();
        (tx, Mutex::new(Some(rx)))
    })
}

pub(super) fn asked() -> Option<UnboundedReceiver<Asked>> {
    channel().1.lock().ok()?.take()
}

/// The sign's thread, started on the first order. None: it could not start (said in the log).
fn orders() -> Option<&'static UnboundedSender<Order>> {
    static ORDERS: OnceLock<Option<UnboundedSender<Order>>> = OnceLock::new();
    ORDERS
        .get_or_init(|| {
            // Made once for the process: the orders' queue to the sign's thread.
            let (tx, rx) = unbounded_channel();
            let started = std::thread::Builder::new()
                // Allocated: the thread's name, once.
                .name("a1pa-sign".into())
                .spawn(move || async_io::block_on(serve(rx)));
            match started {
                Ok(_) => Some(tx),
                Err(e) => {
                    tracing::warn!("background: the sign's thread did not start: {e}");
                    None
                }
            }
        })
        .as_ref()
}

/// Whether the window is on Wayland (else X11): the compositor GPUI chose.
fn wayland(cx: &App) -> bool {
    cx.compositor_name() == "Wayland"
}

/// Showing the window only asks for it to come back (Wayland, where the compositor may refuse):
/// the sign stays until the window is active again.
pub(super) fn stays_until_active(cx: &App) -> bool {
    wayland(cx)
}

/// The sign shows `line`, and `first` once (a title and a line, as a quiet notification): true
/// once the bus's watcher took it, and the window can be hidden. False: no sign, and the window
/// must not hide (no tray, no window found on X11, a Wayland compositor that cannot minimize).
pub(super) fn show(
    window: Option<&Window>,
    line: &str,
    first: Option<Balloon>,
    cx: &mut App,
) -> bool {
    let on_wayland = wayland(cx);
    if on_wayland && window.is_some_and(|w| !w.window_controls().minimize) {
        return false;
    }
    let Some(orders) = orders() else {
        return false;
    };
    // Made per call: the bus's answer comes back on it.
    let (tx, rx) = std_mpsc::channel();
    // Owned: the line crosses to the sign's thread.
    if orders
        .send(Order::Show(
            line.to_string(),
            !on_wayland && window.is_some(),
            tx,
        ))
        .is_err()
    {
        return false;
    }
    let took = match rx.recv_timeout(PATIENCE) {
        Ok(took) => took,
        Err(_) => {
            tracing::warn!("background: the session bus did not answer in time");
            false
        }
    };
    if took && let Some((title, body)) = first {
        quietly(title, body);
    }
    took
}

/// A notification's title and line.
pub(super) type Balloon = (String, String);

/// The notification of the first hiding in a run: silent, low urgency (it says where a1pa went,
/// whatever the notifications' setting), waited for off the interface's thread; absent, nothing.
fn quietly(title: String, body: String) {
    std::thread::spawn(move || {
        let ran = std::process::Command::new("notify-send")
            .args([
                "--app-name=a1pa",
                "--icon=a1pa",
                "--urgency=low",
                "--hint=boolean:suppress-sound:true",
                "--hint=string:desktop-entry:a1pa",
                "--",
                &title,
                &body,
            ])
            .status();
        if let Err(e) = ran {
            tracing::debug!("background: notify-send: {e}");
        }
    });
}

/// The sign says `line` now (asked, not waited on).
pub(super) fn update(line: &str, _: &mut App) {
    if let Some(orders) = orders() {
        // Owned: as above.
        let _ = orders.send(Order::Line(line.to_string()));
    }
}

/// The sign goes (asked, not waited on).
pub(super) fn remove(_: &mut App) {
    if let Some(orders) = orders() {
        let _ = orders.send(Order::Gone);
    }
}

/// The app quits: nothing to wait for, the bus drops the item with this process's connection.
pub(super) fn remove_now() {
    if let Some(orders) = orders() {
        let _ = orders.send(Order::Gone);
    }
}

/// The window asked to close as its close button asks it (X11; on Wayland only the compositor
/// can, and a script's `close:` says so in its log).
pub(super) fn ask_close(_: &Window, cx: &mut App) {
    match (wayland(cx), orders()) {
        (false, Some(orders)) => {
            let _ = orders.send(Order::Close);
        }
        _ => crate::notify::logged("background: close is not played on Wayland"),
    }
}

/// The app's window hidden (X11: withdrawn; Wayland: minimized) or shown again (mapped and
/// activated on the sign's thread, or asked to be activated). A capture never takes the focus.
pub(super) fn set_shown(window: &Window, shown: bool, cx: &mut App) {
    match (wayland(cx), shown) {
        (true, true) if !crate::notify::scripted() => window.activate_window(),
        (true, true) => {}
        (true, false) => window.minimize_window(),
        (false, _) => {
            if let Some(orders) = orders() {
                let _ = orders.send(Order::Mapped(shown));
            }
        }
    }
}

/// The window's coming back is heard as it becomes active (`back_in_front`) or by Open.
pub(super) fn window_shown() -> bool {
    false
}

/// The sign's thread: one order after another, the item's connection held while it shows (its
/// method calls are heard on zbus's own executor meanwhile).
async fn serve(mut orders: UnboundedReceiver<Order>) {
    let mut held: Option<zbus::Connection> = None;
    while let Some(order) = orders.recv().await {
        match order {
            Order::Show(line, on_x11, took) => {
                // On X11, a window that cannot be found is never said hidden.
                let found = !on_x11 || x11::find().is_ok_and(|w| w.is_some());
                let ok = found
                    && match &held {
                        Some(conn) => item::retell(conn, line).await.is_ok(),
                        None => match put(line).await {
                            Ok(conn) => {
                                held = Some(conn);
                                true
                            }
                            Err(e) => {
                                tracing::warn!("background: the tray did not take the sign: {e}");
                                false
                            }
                        },
                    };
                if !found {
                    tracing::warn!("background: this process's X window was not found");
                }
                let _ = took.send(ok);
            }
            Order::Line(line) => {
                if let Some(conn) = &held
                    && let Err(e) = item::retell(conn, line).await
                {
                    tracing::debug!("background: the sign's line: {e}");
                }
            }
            Order::Gone => {
                // Closed: the bus drops the item with its name.
                if let Some(conn) = held.take() {
                    let _ = conn.close().await;
                }
            }
            Order::Mapped(mapped) => {
                if let Err(e) = x11::set_mapped(mapped) {
                    tracing::warn!("background: the window could not be shown or hidden: {e}");
                }
            }
            Order::Close => {
                if let Err(e) = x11::ask_close() {
                    tracing::warn!("background: the window could not be asked to close: {e}");
                }
            }
        }
    }
}

/// The item and its menu on a connection of their own, registered with the watcher, and again
/// whenever a watcher takes the watcher's name.
async fn put(line: String) -> zbus::Result<zbus::Connection> {
    // A new name each time: the previous connection's may not be released yet, and names are
    // asked without queueing.
    static SHOWN: AtomicU32 = AtomicU32::new(0);
    let n = SHOWN.fetch_add(1, Ordering::Relaxed) + 1;
    // Allocated: the bus name, once per sign shown (the specification's own form).
    let name = format!("org.kde.StatusNotifierItem-{}-{n}", std::process::id());
    let conn = item::serve(
        zbus::connection::Builder::session()?.name(name.as_str())?,
        line,
    )?
    .build()
    .await?;
    // Heard before the first registration: a watcher that starts in between is not missed.
    let dbus = zbus::fdo::DBusProxy::new(&conn).await?;
    let changes = dbus
        .receive_name_owner_changed_with_args(&[(0, WATCHER)])
        .await?;
    register(&conn, &name).await?;
    // Shared: the connection's handle, for the task that registers again (it ends once the
    // connection is closed, its stream with it).
    let watch = conn.clone();
    conn.executor()
        .spawn(register_again(watch, name, changes), "a1pa-sign-watcher")
        .detach();
    Ok(conn)
}

async fn register(conn: &zbus::Connection, name: &str) -> zbus::Result<()> {
    conn.call_method(
        Some(WATCHER),
        WATCHER_PATH,
        Some(WATCHER),
        "RegisterStatusNotifierItem",
        &(name,),
    )
    .await
    .map(drop)
}

/// The item registered again each time a watcher takes the watcher's name (a tray started again);
/// a registration that fails is said, and the next owner is waited for.
async fn register_again(
    conn: zbus::Connection,
    name: String,
    mut changes: zbus::fdo::NameOwnerChangedStream,
) {
    use std::pin::Pin;
    use zbus::export::futures_core::Stream;
    while let Some(change) = std::future::poll_fn(|cx| Pin::new(&mut changes).poll_next(cx)).await {
        if change.args().is_ok_and(|a| a.new_owner().is_some())
            && let Err(e) = register(&conn, &name).await
        {
            tracing::debug!("background: the sign could not register again: {e}");
        }
    }
}
