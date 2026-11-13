//! The window on the X server, through a connection of our own (the server lets any client map,
//! unmap or write to any window): short-lived, on the sign's thread.

use std::sync::OnceLock;

use x11rb::connection::Connection as _;
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ClientMessageEvent, ConnectionExt as _, EventMask, UNMAP_NOTIFY_EVENT,
    UnmapNotifyEvent, Window,
};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

type Failed = Box<dyn std::error::Error>;

/// How deep under the root this process's window is looked for when no window manager lists its
/// clients (a manager's frame, and the wrapper some put inside it, hold the window).
const DEPTH: usize = 4;

/// This process's window, found once: it stays the same window for the process's life.
static OURS: OnceLock<Window> = OnceLock::new();

/// The X server and its root window.
fn reach() -> Result<(RustConnection, Window), Failed> {
    let (conn, screen) = x11rb::connect(None)?;
    let root = conn
        .setup()
        .roots
        .get(screen)
        .map(|s| s.root)
        .ok_or("no screen")?;
    Ok((conn, root))
}

/// This process's window, looked for once (None: none carries this process's `_NET_WM_PID`).
pub(super) fn find() -> Result<Option<Window>, Failed> {
    if let Some(w) = OURS.get() {
        return Ok(Some(*w));
    }
    let (conn, root) = reach()?;
    let found = ours(&conn, root)?;
    Ok(found.map(|w| *OURS.get_or_init(|| w)))
}

fn atom(conn: &RustConnection, name: &[u8]) -> Result<Atom, Failed> {
    Ok(conn.intern_atom(false, name)?.reply()?.atom)
}

/// The window whose `_NET_WM_PID` is this process's: among the clients a window manager lists
/// (`_NET_CLIENT_LIST`), else down the tree from the root. A window gone meanwhile is passed over.
fn ours(conn: &RustConnection, root: Window) -> Result<Option<Window>, Failed> {
    let pid_atom = atom(conn, b"_NET_WM_PID")?;
    let pid = std::process::id();
    let is_ours = |w: Window| {
        conn.get_property(false, w, pid_atom, AtomEnum::CARDINAL, 0, 1)
            .ok()
            .and_then(|c| c.reply().ok())
            .and_then(|r| r.value32().and_then(|mut v| v.next()))
            == Some(pid)
    };
    let list = atom(conn, b"_NET_CLIENT_LIST")?;
    let clients: Vec<Window> = conn
        .get_property(false, root, list, AtomEnum::WINDOW, 0, u32::MAX)?
        .reply()
        .ok()
        .and_then(|r| r.value32().map(Iterator::collect))
        .unwrap_or_default();
    if let Some(w) = clients.into_iter().find(|w| is_ours(*w)) {
        return Ok(Some(w));
    }
    // Allocated: one level of windows at a time, a few dozen ids.
    let mut level = vec![root];
    for _ in 0..DEPTH {
        let mut next = Vec::new();
        for w in &level {
            if let Ok(tree) = conn.query_tree(*w)?.reply() {
                next.extend(tree.children);
            }
        }
        if let Some(w) = next.iter().copied().find(|w| is_ours(*w)) {
            return Ok(Some(w));
        }
        level = next;
    }
    Ok(None)
}

/// Withdrawn (unmapped, and the window manager told so, as the ICCCM asks), or mapped again and
/// asked to be the active window (once mapped: a manager ignores it for a withdrawn window). A
/// capture's window is never made active.
pub(super) fn set_mapped(mapped: bool) -> Result<(), Failed> {
    let xid = find()?.ok_or("no window of this process")?;
    let (conn, root) = reach()?;
    let to_root = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
    if mapped {
        conn.map_window(xid)?;
        conn.sync()?;
        if !crate::notify::scripted() {
            // Source 1: an application's own request; no timestamp to give.
            let active = atom(&conn, b"_NET_ACTIVE_WINDOW")?;
            let asked = ClientMessageEvent::new(32, xid, active, [1, 0, 0, 0, 0]);
            conn.send_event(false, root, to_root, asked)?;
        }
    } else {
        conn.unmap_window(xid)?;
        let told = UnmapNotifyEvent {
            response_type: UNMAP_NOTIFY_EVENT,
            sequence: 0,
            event: root,
            window: xid,
            from_configure: false,
        };
        conn.send_event(false, root, to_root, told)?;
    }
    conn.sync()?;
    Ok(())
}

/// Asked to close as a window manager asks it (`WM_DELETE_WINDOW`).
pub(super) fn ask_close() -> Result<(), Failed> {
    let xid = find()?.ok_or("no window of this process")?;
    let (conn, _) = reach()?;
    let protocols = atom(&conn, b"WM_PROTOCOLS")?;
    let delete = atom(&conn, b"WM_DELETE_WINDOW")?;
    let asked = ClientMessageEvent::new(32, xid, protocols, [delete, 0, 0, 0, 0]);
    conn.send_event(false, xid, EventMask::NO_EVENT, asked)?;
    conn.sync()?;
    Ok(())
}
