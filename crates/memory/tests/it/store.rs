//! Storage: round trips, sealing, crash repair and self-healing (docs/STORAGE.md §2, §3).

use std::fs::{self, OpenOptions};
use std::io::Write;

use alpaa_core::Kind;
use alpaa_memory::store::{MsgRecord, Store, StoreError};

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
        images: vec![],
        imported: false,
        more: false,
    }
}

#[test]
fn messages_round_trip_across_reopen() {
    let dir = tempfile::tempdir().unwrap();
    {
        let (mut s, saved, _) = Store::open(dir.path()).unwrap();
        assert!(saved.is_none());
        let msgs: Vec<_> = (0..500).map(msg).collect();
        s.append_messages(&msgs).unwrap();
        s.save(b"state").unwrap();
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
}

#[test]
fn records_written_after_the_last_save_are_indexed_on_open() {
    let dir = tempfile::tempdir().unwrap();
    {
        let (mut s, _, _) = Store::open(dir.path()).unwrap();
        s.append_messages(&(0..10).map(msg).collect::<Vec<_>>())
            .unwrap();
        s.save(&[]).unwrap();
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
        s.save(&[]).unwrap();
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
        s.save(&[]).unwrap();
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
        s.save(&[]).unwrap();
    }
    fs::remove_file(dir.path().join("main.idx")).unwrap();
    let (s, _, opening) = Store::open(dir.path()).unwrap();
    assert!(opening.reindexed);
    assert_eq!(s.logged(), 50);
    assert_eq!(s.message(33).unwrap(), Some(msg(33)));
}

#[test]
fn a_damaged_checkpoint_never_blocks() {
    let dir = tempfile::tempdir().unwrap();
    {
        let (mut s, _, _) = Store::open(dir.path()).unwrap();
        s.append_messages(&(0..20).map(msg).collect::<Vec<_>>())
            .unwrap();
        s.save(&[]).unwrap();
    }
    fs::write(dir.path().join("main.state"), b"garbage").unwrap();
    let (s, saved, _) = Store::open(dir.path()).unwrap();
    assert!(saved.is_none());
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

/// Messages read from the start with no lock, while the owner still holds the conversation: the
/// sealed segment, then the raw one, whole and in order; a damaged one leaves a gap in the ids.
#[test]
fn messages_read_forth_read_only() {
    let dir = tempfile::tempdir().unwrap();
    let forth = || {
        let mut read = Vec::new();
        let unread =
            alpaa_memory::store::messages_forth(dir.path(), |i, rec| read.push((i, rec))).unwrap();
        (read, unread)
    };
    let (mut s, _, _) = Store::open(dir.path()).unwrap();
    s.append_messages(&(0..300).map(msg).collect::<Vec<_>>())
        .unwrap();
    s.roll(1).unwrap();
    s.seal_all().unwrap();
    s.append_messages(&(300..320).map(msg).collect::<Vec<_>>())
        .unwrap();
    let all: Vec<_> = (0..320u64).map(|i| (i, msg(i))).collect();
    assert_eq!(forth(), (all.clone(), 0));
    let count = || alpaa_memory::store::count_in(dir.path());
    assert_eq!(count(), Some(320));
    drop(s);
    // The process stopped after the last message, before its entry in the index.
    let index = fs::OpenOptions::new()
        .write(true)
        .open(dir.path().join("main.idx"))
        .unwrap();
    index.set_len(319 * 5).unwrap();
    assert_eq!(count(), Some(320));
    let raw = fs::read_dir(dir.path().join("main"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| p.extension().is_some_and(|x| x == "seg"))
        .unwrap();
    // One byte of the raw segment's first message goes bad: that message alone is missing.
    let mut bytes = fs::read(&raw).unwrap();
    bytes[22 + 12] ^= 1;
    fs::write(&raw, bytes).unwrap();
    let (read, unread) = forth();
    assert_eq!((read.len(), unread), (319, 0));
    assert!(read.iter().all(|(i, _)| *i != 300));
}

/// Messages read from the end with no lock, while the owner still holds the conversation:
/// across a sealed segment and the raw one, the last first, a torn last record skipped, and not
/// a byte of the folder written.
#[test]
fn messages_read_back_read_only() {
    let dir = tempfile::tempdir().unwrap();
    let back = |n: usize| {
        let mut read = Vec::new();
        alpaa_memory::store::messages_back(dir.path(), |i, rec| {
            read.push((i, rec));
            read.len() < n
        })
        .unwrap();
        read
    };
    let (mut s, _, _) = Store::open(dir.path()).unwrap();
    s.append_messages(&(0..300).map(msg).collect::<Vec<_>>())
        .unwrap();
    s.roll(1).unwrap();
    s.seal_all().unwrap();
    s.append_messages(&(300..320).map(msg).collect::<Vec<_>>())
        .unwrap();
    // Read while the owner holds the folder and its lock.
    let read = back(30);
    let ids: Vec<u64> = read.iter().map(|(i, _)| *i).collect();
    assert_eq!(ids, (290..320).rev().collect::<Vec<_>>());
    assert_eq!(read[0].1, msg(319));
    assert_eq!(read[29].1, msg(290), "from the sealed segment");
    drop(s);
    let files = || {
        let mut all: Vec<(String, u64)> = fs::read_dir(dir.path().join("main"))
            .unwrap()
            .map(|e| e.unwrap())
            .map(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                (name, e.metadata().unwrap().len())
            })
            .collect();
        all.sort();
        all
    };
    let before = files();
    assert_eq!(back(320).len(), 320);
    assert_eq!(files(), before, "nothing written");
    // A write a crash left half done: the torn record is not read.
    let raw = fs::read_dir(dir.path().join("main"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| p.extension().is_some_and(|x| x == "seg"))
        .unwrap();
    OpenOptions::new()
        .append(true)
        .open(&raw)
        .unwrap()
        .write_all(&[0x40, 1, 2, 3])
        .unwrap();
    assert_eq!(back(1)[0].0, 319);
}
