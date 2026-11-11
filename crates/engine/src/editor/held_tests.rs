use std::net::{SocketAddr, TcpListener, TcpStream};

use super::held::{self, Conn};
use super::tests::{lock_in, zed_db};
use super::*;

fn conn(local: &str, remote: &str) -> Conn {
    Conn {
        local: local.parse().unwrap(),
        remote: remote.parse().unwrap(),
    }
}

/// A server that accepts nothing: a connection would wait in its queue, seen after.
fn quiet_server() -> (TcpListener, u16) {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = server.local_addr().unwrap().port();
    server.set_nonblocking(true).unwrap();
    (server, port)
}

fn never_connected(server: &TcpListener) -> bool {
    server
        .accept()
        .is_err_and(|e| e.kind() == std::io::ErrorKind::WouldBlock)
}

/// An editor whose extension has a client already is never connected to (its client keeps its
/// link) and the line says so; another editor on another project is not read in its place, while
/// Zed showing the same folder, read without the extension, still answers.
#[test]
fn an_editor_linked_to_a_client_is_never_connected_to() {
    let dir = tempfile::tempdir().unwrap();
    let locks = dir.path().join("ide");
    std::fs::create_dir_all(&locks).unwrap();
    let project = dir.path().join("proj");
    std::fs::create_dir_all(&project).unwrap();
    let folders = std::slice::from_ref(&project);
    let dirs = std::slice::from_ref(&locks);
    let (db, conn_db) = zed_db(dir.path());
    let file = project.join("lib.rs");
    conn_db
        .execute_batch(&format!(
            "INSERT INTO workspaces VALUES (1, '{}', '2026-11-09 08:00:00', 's');
             INSERT INTO panes VALUES (10, 1, 1);
             INSERT INTO items VALUES (100, 1, 10, 'Editor', 0, 1);
             INSERT INTO editors VALUES (100, 1, NULL, 'fn a() {{}}\n', '{}');
             INSERT INTO editor_selections VALUES (1, 100, 1, 0, 9);",
            project.display(),
            file.display()
        ))
        .unwrap();
    // Written after Zed's database: the linked editor ranks first.
    let (linked_ide, port) = quiet_server();
    lock_in(&locks, port, "t", &[project.to_str().unwrap()]);
    let (other_ide, other) = quiet_server();
    let elsewhere = dir.path().join("elsewhere");
    lock_in(&locks, other, "t", &[elsewhere.to_str().unwrap()]);
    // The faked table: a `claude` linked to the first, seen from the server's end.
    let table = [conn(&format!("127.0.0.1:{port}"), "127.0.0.1:50123")];
    let linked = |p| held::linked(&table, p);

    assert_eq!(
        pick_in(folders, None, dirs, None, &linked),
        Err(Miss::Linked)
    );
    assert!(
        never_connected(&linked_ide),
        "a1pa connected to a linked editor"
    );
    assert!(
        never_connected(&other_ide),
        "another project's editor was read"
    );

    assert_eq!(
        pick_in(folders, None, dirs, Some(&db), &linked),
        Ok(vec![crate::clip::Clip::Excerpt {
            name: "lib.rs:1".into(),
            text: "fn a() {}".into()
        }])
    );
    assert!(never_connected(&linked_ide));
}

/// A link is a connection whose end on this machine is the extension's port, whatever its
/// address (a client may come through another interface); a connection that only goes to that
/// port elsewhere, or uses another port, is not.
#[test]
fn a_link_is_a_connection_to_the_extensions_port() {
    let port = 41922;
    assert!(held::linked(
        &[conn("127.0.0.1:41922", "127.0.0.1:50000")],
        port
    ));
    assert!(held::linked(
        &[conn("172.20.0.1:41922", "172.20.5.9:50000")],
        port
    ));
    assert!(held::linked(&[conn("[::1]:41922", "[::1]:50000")], port));
    assert!(!held::linked(
        &[conn("127.0.0.1:50000", "127.0.0.1:41923")],
        port
    ));
    assert!(!held::linked(
        &[conn("192.168.1.5:50001", "140.82.112.4:41922")],
        port
    ));
    assert!(!held::linked(&[], port));
}

/// What Linux's `/proc/net/tcp` files and macOS's `netstat` say, read: the established
/// connections only. The `/proc` lines are a little-endian machine's.
#[test]
fn the_systems_tables_say_their_established_connections() {
    let tcp = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode
   0: 0100007F:A3C2 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 41 1 0000000000000000 100 0 0 10 0
   1: 0100007F:A3C2 0100007F:D431 01 00000000:00000000 00:00000000 00000000  1000        0 42 1 0000000000000000 20 4 30 10 -1
   2: 0100007F:D432 0100007F:A3C2 06 00000000:00000000 03:00000F43 00000000     0        0 0 3 0000000000000000
";
    assert_eq!(
        held::proc_net(tcp),
        vec![conn("127.0.0.1:41922", "127.0.0.1:54321")]
    );
    let tcp6 = "  sl  local_address                         remote_address                        st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode
   0: 00000000000000000000000001000000:A3C2 0000000000000000FFFF00000100007F:D433 01 00000000:00000000 00:00000000 00000000  1000        0 43 1 0000000000000000 20 4 30 10 -1
";
    assert_eq!(
        held::proc_net(tcp6),
        vec![conn("[::1]:41922", "[::ffff:127.0.0.1]:54323")]
    );
    let netstat = "Active Internet connections (including servers)
Proto Recv-Q Send-Q  Local Address          Foreign Address        (state)
tcp4       0      0  127.0.0.1.54321        127.0.0.1.41922        ESTABLISHED
tcp4       0      0  127.0.0.1.41922        *.*                    LISTEN
tcp6       0      0  ::1.50000              ::1.41923              ESTABLISHED
tcp4       0      0  192.168.1.5.50001      140.82.112.4.443       TIME_WAIT
";
    assert_eq!(
        held::netstat(netstat),
        vec![
            conn("127.0.0.1:54321", "127.0.0.1:41922"),
            conn("[::1]:50000", "[::1]:41923"),
        ]
    );
}

/// The system's own table, read for real, holds the connections made on the loopback just now,
/// IPv4 and, where the machine has it, IPv6.
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
#[test]
fn the_live_table_holds_a_loopback_connection() {
    let link = |addr: &str| {
        let server = TcpListener::bind(addr).ok()?;
        let at: SocketAddr = server.local_addr().ok()?;
        let client = TcpStream::connect(at).ok()?;
        let accepted = server.accept().ok()?;
        Some((at.port(), server, client, accepted))
    };
    let v4 = link("127.0.0.1:0").unwrap();
    let v6 = link("[::1]:0");
    let table = held::table().unwrap();
    assert!(held::linked(&table, v4.0), "{table:?}");
    if let Some(v6) = &v6 {
        assert!(held::linked(&table, v6.0), "{table:?}");
    }
}
