//! Storage: round trips, sealing, crash repair and self-healing (docs/STORAGE.md §2, §3;
//! docs/MEMORY.md §12.6, §12.11).

use std::fs::{self, OpenOptions};
use std::io::Write;

use alpaa_core::{Kind, Part};
use alpaa_memory::store::{KeptView, MsgRecord, NodeRecord, Store, StoreError};

fn msg(k: u64) -> MsgRecord {
    MsgRecord {
        kind: if k.is_multiple_of(2) {
            Kind::User
        } else {
            Kind::Agent
        },
        date: 1_762_550_000_000 + k as i64 * 1000,
        text: format!(
            "message {k}: {}",
            "lorem ipsum dolor sit amet ".repeat((k % 7) as usize + 1)
        ),
        line: None,
        images: vec![],
        imported: false,
        more: false,
    }
}

#[test]
fn messages_and_nodes_round_trip_across_reopen() {
    let dir = tempfile::tempdir().unwrap();
    {
        let (mut s, saved, _) = Store::open(dir.path()).unwrap();
        assert!(saved.is_none());
        let msgs: Vec<_> = (0..500).map(msg).collect();
        s.append_messages(&msgs).unwrap();
        s.append_nodes(&[
            NodeRecord {
                l: 1,
                i: 3,
                text: "merged".into(),
            },
            NodeRecord {
                l: 0,
                i: 9,
                text: "leaf".into(),
            },
        ])
        .unwrap();
        s.save(
            KeptView {
                parts: vec![Part::new(0, 0)],
                batch: false,
            },
            KeptView::default(),
            b"state".to_vec(),
        )
        .unwrap();
        assert_eq!(s.message(42).unwrap(), Some(msg(42)));
    }
    let (s, saved, opening) = Store::open(dir.path()).unwrap();
    assert!(!opening.reindexed);
    let saved = saved.unwrap();
    assert_eq!(saved.state, b"state");
    assert_eq!(s.logged(), 500);
    for k in [0, 1, 250, 499] {
        assert_eq!(s.message(k).unwrap(), Some(msg(k)));
    }
    assert_eq!(s.message(500).unwrap(), None);
    assert_eq!(s.node(Part::new(1, 3)).unwrap().as_deref(), Some("merged"));
    assert_eq!(s.node(Part::new(0, 9)).unwrap().as_deref(), Some("leaf"));
    assert_eq!(s.node(Part::new(2, 0)).unwrap(), None);
}

#[test]
fn records_written_after_the_last_save_are_indexed_on_open() {
    let dir = tempfile::tempdir().unwrap();
    {
        let (mut s, _, _) = Store::open(dir.path()).unwrap();
        s.append_messages(&(0..10).map(msg).collect::<Vec<_>>())
            .unwrap();
        s.save(KeptView::default(), KeptView::default(), vec![])
            .unwrap();
        // Logged, not saved: a crash right after.
        s.append_messages(&(10..15).map(msg).collect::<Vec<_>>())
            .unwrap();
    }
    let (s, _, _) = Store::open(dir.path()).unwrap();
    assert_eq!(s.logged(), 15);
    assert_eq!(s.message(14).unwrap(), Some(msg(14)));
}

#[test]
fn sealing_keeps_every_byte_and_shrinks_the_disk() {
    let dir = tempfile::tempdir().unwrap();
    let n = 6000;
    {
        let (mut s, _, _) = Store::open(dir.path()).unwrap();
        for chunk in (0..n).collect::<Vec<_>>().chunks(100) {
            s.append_messages(&chunk.iter().map(|&k| msg(k)).collect::<Vec<_>>())
                .unwrap();
        }
        let before = s.disk_bytes().unwrap();
        s.roll(1).unwrap();
        s.seal_all().unwrap();
        let after = s.disk_bytes().unwrap();
        assert_eq!(
            after.main_raw, 22,
            "only the new empty active segment stays raw: its header"
        );
        assert!(
            after.main_sealed * 4 < before.main_raw,
            "sealed {} vs raw {}",
            after.main_sealed,
            before.main_raw
        );
        for k in [0, 1, 777, 3001, n - 1] {
            assert_eq!(s.message(k).unwrap(), Some(msg(k)));
        }
        s.save(KeptView::default(), KeptView::default(), vec![])
            .unwrap();
    }
    let (s, _, opening) = Store::open(dir.path()).unwrap();
    assert!(!opening.reindexed);
    for k in (0..n).step_by(397) {
        assert_eq!(s.message(k).unwrap(), Some(msg(k)));
    }
}

#[test]
fn a_record_cut_by_a_crash_is_dropped_and_the_log_repaired() {
    let dir = tempfile::tempdir().unwrap();
    {
        let (mut s, _, _) = Store::open(dir.path()).unwrap();
        s.append_messages(&(0..5).map(msg).collect::<Vec<_>>())
            .unwrap();
        s.save(KeptView::default(), KeptView::default(), vec![])
            .unwrap();
    }
    // Half a record at the end, as a crash mid-write would leave.
    let seg = dir.path().join("main").join("000000.seg");
    let mut f = OpenOptions::new().append(true).open(&seg).unwrap();
    f.write_all(&[0x40, 1, 2, 3, 4, 5]).unwrap();
    drop(f);
    let (mut s, _, opening) = Store::open(dir.path()).unwrap();
    assert_eq!(opening.main.cut, 6);
    assert_eq!(s.logged(), 5);
    // The log goes on cleanly after the repair.
    s.append_messages(&[msg(5)]).unwrap();
    assert_eq!(s.message(5).unwrap(), Some(msg(5)));
}

#[test]
fn a_deleted_index_is_rebuilt() {
    let dir = tempfile::tempdir().unwrap();
    {
        let (mut s, _, _) = Store::open(dir.path()).unwrap();
        s.append_messages(&(0..50).map(msg).collect::<Vec<_>>())
            .unwrap();
        s.append_nodes(&[NodeRecord {
            l: 2,
            i: 1,
            text: "x".into(),
        }])
        .unwrap();
        s.save(KeptView::default(), KeptView::default(), vec![])
            .unwrap();
    }
    fs::remove_file(dir.path().join("main.idx")).unwrap();
    fs::remove_file(dir.path().join("tree.idx")).unwrap();
    let (s, _, opening) = Store::open(dir.path()).unwrap();
    assert!(opening.reindexed);
    assert_eq!(s.logged(), 50);
    assert_eq!(s.message(33).unwrap(), Some(msg(33)));
    assert_eq!(s.node(Part::new(2, 1)).unwrap().as_deref(), Some("x"));
}

#[test]
fn a_damaged_view_file_never_blocks() {
    let dir = tempfile::tempdir().unwrap();
    {
        let (mut s, _, _) = Store::open(dir.path()).unwrap();
        s.append_messages(&(0..20).map(msg).collect::<Vec<_>>())
            .unwrap();
        s.save(KeptView::default(), KeptView::default(), vec![])
            .unwrap();
    }
    fs::write(dir.path().join("view.bin"), b"garbage").unwrap();
    let (s, saved, opening) = Store::open(dir.path()).unwrap();
    assert!(saved.is_none());
    assert!(opening.no_view);
    assert_eq!(s.logged(), 20);
    assert_eq!(s.message(19).unwrap(), Some(msg(19)));
}

#[test]
fn a_second_owner_is_refused_and_a_dead_ones_lock_is_free() {
    let dir = tempfile::tempdir().unwrap();
    let (first, _, _) = Store::open(dir.path()).unwrap();
    assert!(matches!(Store::open(dir.path()), Err(StoreError::Locked)));
    drop(first);
    // The owner gone (as a crash would make it), the lock is free again.
    assert!(Store::open(dir.path()).is_ok());
}
