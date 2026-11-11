//! Whether an editor's extension has a client linked to it already (a `claude` the user runs in
//! that editor's terminal): the extension keeps one client at a time and closes the one before
//! when another connects, so a1pa never reads an editor that is linked (the user's choice,
//! 2026-11-09). Read in the system's table of TCP connections, never by connecting (AGENTS.md
//! §10: each platform in its module): `GetExtendedTcpTable` on Windows, `/proc/net/tcp` on
//! Linux, `netstat` on macOS.

use std::net::SocketAddr;

/// A TCP connection the system's table lists as established, its two ends.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Conn {
    pub local: SocketAddr,
    pub remote: SocketAddr,
}

/// Whether `table` holds a connection to the server an extension listens with on `port`: one
/// whose end on this machine is that port, whatever its address (a client may come through
/// another interface than the loopback, a `claude` in WSL). Every connection to the server has
/// that end; an unrelated one that happens to use the same port counts too, which leaves the
/// editor unread rather than a session cut.
pub(crate) fn linked(table: &[Conn], port: u16) -> bool {
    table.iter().any(|c| c.local.port() == port)
}

/// The established TCP connections of this machine; None: the system did not say (the log says
/// why), and the editor is read as before.
pub(crate) fn table() -> Option<Vec<Conn>> {
    let table = platform::table();
    if table.is_none() {
        tracing::warn!("the system's table of TCP connections could not be read");
    }
    table
}

/// The established connections of a `/proc/net/tcp` or `/proc/net/tcp6` file: an address is
/// the hex of its 32-bit words as the machine holds them, a port big-endian hex, state `01`
/// established.
#[cfg(any(target_os = "linux", test))]
pub(crate) fn proc_net(text: &str) -> Vec<Conn> {
    use std::net::IpAddr;

    fn addr(field: &str) -> Option<SocketAddr> {
        let (ip, port) = field.split_once(':')?;
        let port = u16::from_str_radix(port, 16).ok()?;
        let word = |k: usize| {
            ip.get(k * 8..k * 8 + 8)
                .and_then(|w| u32::from_str_radix(w, 16).ok())
                .map(u32::to_ne_bytes)
        };
        let ip = match ip.len() {
            8 => IpAddr::from(word(0)?),
            32 => {
                let mut bytes = [0u8; 16];
                for k in 0..4 {
                    bytes[k * 4..k * 4 + 4].copy_from_slice(&word(k)?);
                }
                IpAddr::from(bytes)
            }
            _ => return None,
        };
        Some(SocketAddr::new(ip, port))
    }
    text.lines()
        .skip(1)
        .filter_map(|line| {
            let mut fields = line.split_whitespace().skip(1);
            let (local, remote, state) = (fields.next()?, fields.next()?, fields.next()?);
            (state == "01").then_some(())?;
            Some(Conn {
                local: addr(local)?,
                remote: addr(remote)?,
            })
        })
        // Allocated: the connections of the table, a few hundred at most, once per gesture.
        .collect()
}

/// The established connections `netstat -an -p tcp` lists on macOS: `tcp4` or `tcp6`, the
/// queues, then each end as `host.port` and the state.
#[cfg(any(target_os = "macos", test))]
pub(crate) fn netstat(text: &str) -> Vec<Conn> {
    fn addr(field: &str) -> Option<SocketAddr> {
        let (host, port) = field.rsplit_once('.')?;
        // A scoped address (`fe80::1%lo0`) is never the loopback the extension listens on.
        let ip: std::net::IpAddr = host.parse().ok()?;
        Some(SocketAddr::new(ip, port.parse().ok()?))
    }
    text.lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let proto = fields.next()?;
            // Past the two queues.
            let (local, remote, state) = (fields.nth(2)?, fields.next()?, fields.next()?);
            (proto.starts_with("tcp") && state == "ESTABLISHED").then_some(())?;
            Some(Conn {
                local: addr(local)?,
                remote: addr(remote)?,
            })
        })
        // Allocated: the connections of the table, a few hundred at most, once per gesture.
        .collect()
}

#[cfg(windows)]
mod platform {
    use std::ffi::c_void;
    use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

    use super::Conn;

    const AF_INET: u32 = 2;
    const AF_INET6: u32 = 23;
    /// TCP_TABLE_OWNER_PID_CONNECTIONS: the connections, without the listeners, in rows both
    /// families take (the basic classes are IPv4's only).
    const OWNER_PID_CONNECTIONS: i32 = 4;
    const NO_ERROR: u32 = 0;
    const ERROR_INSUFFICIENT_BUFFER: u32 = 122;
    /// MIB_TCP_STATE_ESTAB.
    const ESTABLISHED: u32 = 5;
    /// The 32-bit words of a MIB_TCPROW_OWNER_PID (state, local address and port, remote
    /// address and port, process) and of a MIB_TCP6ROW_OWNER_PID (local address, scope and port,
    /// remote address, scope and port, state, process).
    const V4_ROW: usize = 6;
    const V6_ROW: usize = 14;

    #[link(name = "iphlpapi")]
    unsafe extern "system" {
        fn GetExtendedTcpTable(
            table: *mut c_void,
            size: *mut u32,
            order: i32,
            family: u32,
            class: i32,
            reserved: u32,
        ) -> u32;
    }

    pub(super) fn table() -> Option<Vec<Conn>> {
        let mut out = rows(AF_INET, V4_ROW, v4)?;
        // A machine without IPv6 has no such table: its IPv4 one says all.
        match rows(AF_INET6, V6_ROW, v6) {
            Some(v6) => out.extend(v6),
            None => tracing::debug!("no IPv6 table of TCP connections"),
        }
        Some(out)
    }

    /// The table of `family`, its rows of `words` 32-bit words each read by `read`.
    fn rows(family: u32, words: usize, read: fn(&[u32]) -> Option<Conn>) -> Option<Vec<Conn>> {
        // Allocated: the table as the system writes it, in 32-bit words (its alignment), grown
        // while connections come between the asking and the reading; a few tries at most.
        let mut buf: Vec<u32> = vec![0; 1024];
        for _ in 0..4 {
            let mut size = u32::try_from(buf.len() * 4).ok()?;
            // SAFETY: `buf` is writable for `size` bytes, aligned for the table's 32-bit words,
            // and outlives the call; `size` is a valid u32 the call reads and writes.
            let status = unsafe {
                GetExtendedTcpTable(
                    buf.as_mut_ptr().cast(),
                    &mut size,
                    0,
                    family,
                    OWNER_PID_CONNECTIONS,
                    0,
                )
            };
            match status {
                NO_ERROR => {
                    let count = buf.first().map_or(0, |n| *n as usize);
                    let body = buf.get(1..).unwrap_or_default();
                    return Some(
                        body.chunks_exact(words)
                            .take(count)
                            .filter_map(read)
                            // Allocated: the connections, a few hundred, once per gesture.
                            .collect(),
                    );
                }
                ERROR_INSUFFICIENT_BUFFER => buf.resize(size as usize / 4 + 256, 0),
                _ => return None,
            }
        }
        None
    }

    /// A port as the table holds it: network order, in the low two bytes of its word.
    fn port(word: u32) -> u16 {
        let b = word.to_ne_bytes();
        u16::from_be_bytes([b[0], b[1]])
    }

    fn v4(row: &[u32]) -> Option<Conn> {
        (row[0] == ESTABLISHED).then_some(())?;
        let ip = |w: u32| IpAddr::V4(Ipv4Addr::from(w.to_ne_bytes()));
        Some(Conn {
            local: SocketAddr::new(ip(row[1]), port(row[2])),
            remote: SocketAddr::new(ip(row[3]), port(row[4])),
        })
    }

    fn v6(row: &[u32]) -> Option<Conn> {
        (row[12] == ESTABLISHED).then_some(())?;
        let ip = |w: &[u32]| {
            let mut bytes = [0u8; 16];
            for (k, word) in w.iter().enumerate() {
                bytes[k * 4..k * 4 + 4].copy_from_slice(&word.to_ne_bytes());
            }
            IpAddr::V6(Ipv6Addr::from(bytes))
        };
        Some(Conn {
            local: SocketAddr::new(ip(&row[0..4]), port(row[5])),
            remote: SocketAddr::new(ip(&row[6..10]), port(row[11])),
        })
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use super::Conn;

    pub(super) fn table() -> Option<Vec<Conn>> {
        // Allocated: each file read whole, the way `fs` reads text, once per gesture.
        let mut out = super::proc_net(&std::fs::read_to_string("/proc/net/tcp").ok()?);
        // A system without IPv6 has no such file: its IPv4 one says all.
        match std::fs::read_to_string("/proc/net/tcp6") {
            Ok(v6) => out.extend(super::proc_net(&v6)),
            Err(e) => tracing::debug!("no IPv6 table of TCP connections: {e}"),
        }
        Some(out)
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use std::process::{Command, Stdio};
    use std::time::Duration;

    use super::Conn;

    /// How long `netstat` may take: it answers at once, and the gesture waits for nothing more.
    const PATIENCE: Duration = Duration::from_millis(800);

    /// The system has no file to read: its `netstat` lists the same table, without a name looked
    /// up (`-n`). Waited on beside: one that hangs is left, and the editor read as before.
    pub(super) fn table() -> Option<Vec<Conn>> {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            // Allocated: its output, a few kilobytes, once per gesture.
            let out = Command::new("/usr/sbin/netstat")
                .args(["-an", "-p", "tcp"])
                .stdin(Stdio::null())
                .stderr(Stdio::null())
                .output();
            let _ = tx.send(out);
        });
        let out = rx.recv_timeout(PATIENCE).ok()?.ok()?;
        // Allocated: its words as text, a lossy copy only for bytes that are not UTF-8.
        out.status
            .success()
            .then(|| super::netstat(&String::from_utf8_lossy(&out.stdout)))
    }
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
mod platform {
    /// A system whose table is not read here: the editor is read as before.
    pub(super) fn table() -> Option<Vec<super::Conn>> {
        None
    }
}
