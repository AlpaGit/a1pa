//! Maintenance at rest reports what it did (docs/STORAGE.md §5): the segments sealed, the bytes
//! their sealed copies hold and the bytes that freed, and nothing failed or lost.

use alpaa_core::Kind;
use alpaa_memory::{Memory, NewMsg};

#[tokio::test]
async fn a_maintenance_pass_says_what_it_sealed_and_freed() {
    let dir = tempfile::tempdir().unwrap();
    let mem = Memory::open(dir.path()).unwrap();
    // Short lines, alike enough to compress well.
    mem.push(
        (0..2000)
            .map(|k| NewMsg::new(Kind::User, format!("message {k}: the same words, again")))
            .collect(),
    )
    .unwrap();
    let before = mem.disk_bytes().unwrap();
    // Every active segment holding anything is closed and sealed.
    let pass = mem.maintain(1).await.unwrap();
    assert!(pass.sealed >= 1, "{pass:?}");
    assert!(pass.failed.is_empty(), "{pass:?}");
    assert!(pass.written > 0 && pass.freed > pass.written, "{pass:?}");
    assert_eq!(pass.later, 0, "every raw copy went: {pass:?}");
    assert_eq!(pass.kept_sealed, 0, "nothing was sealed before: {pass:?}");
    let after = mem.disk_bytes().unwrap();
    assert!(after.total() < before.total());
    // Nothing left to do: an empty pass.
    let again = mem.maintain(1).await.unwrap();
    assert_eq!((again.sealed, again.freed), (0, 0), "{again:?}");
    assert_eq!(
        again.kept_sealed, pass.written,
        "what is sealed is kept: {again:?}"
    );
    assert_eq!(
        mem.message(0).unwrap().text,
        "message 0: the same words, again"
    );
}

/// A raw copy that cannot go yet (another process holds it) is no failure: the sealed copy
/// serves at once, every message still reads, and the next opening removes what was left.
#[test]
fn a_raw_copy_left_behind_is_no_failure() {
    use alpaa_memory::store::{MsgRecord, Store, seal_file};
    let dir = tempfile::tempdir().unwrap();
    let (mut store, _, _) = Store::open(dir.path()).unwrap();
    let recs: Vec<MsgRecord> = (0..200)
        .map(|k| MsgRecord {
            kind: Kind::User,
            date: 0,
            text: format!("message {k}: the same words, again"),
            images: vec![],
            imported: false,
            more: false,
        })
        .collect();
    store.append_messages(&recs).unwrap();
    store.roll(1).unwrap();
    let raw = store.unsealed().into_iter().next().unwrap();
    let sealed = seal_file(&raw).unwrap();
    // Stands for a copy the system keeps a moment longer: its removal fails.
    let kept = raw.with_extension("held");
    std::fs::rename(&raw, &kept).unwrap();
    assert!(
        !store.install_sealed(&sealed).unwrap(),
        "installed, raw left"
    );
    assert_eq!(store.message(7).unwrap().unwrap().text, recs[7].text);
    store.close();
    std::fs::rename(&kept, &raw).unwrap();
    let (store, _, _) = Store::open(dir.path()).unwrap();
    assert!(!raw.exists(), "the opening removed the raw copy left");
    assert_eq!(store.message(199).unwrap().unwrap().text, recs[199].text);
}
