//! Adversarial review (2026-11-08): store-level findings. Each test asserts what the specs require
//! (docs/STORAGE.md §1 and §2, docs/MEMORY.md §2.4, §14), and failed on the code the review
//! found.

use std::fs::{self, OpenOptions};
use std::path::Path;

use alpaa_core::{Kind, Part};
use alpaa_memory::store::record::unframe;
use alpaa_memory::store::{KeptView, MsgRecord, NodeRecord, Store};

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

/// Byte offsets (in the file) of each record's payload in a raw segment.
fn payload_offsets(seg: &Path) -> Vec<(usize, usize)> {
    let bytes = fs::read(seg).unwrap();
    let mut at = 8usize;
    let mut out = Vec::new();
    while at < bytes.len() {
        let (payload, n) = unframe(&bytes[at..]).unwrap();
        let start = at + n - payload.len();
        out.push((start, payload.len()));
        at += n;
    }
    out
}

fn flip(path: &Path, at: usize) {
    let mut b = fs::read(path).unwrap();
    b[at] ^= 0x5a;
    fs::write(path, b).unwrap();
}

/// STORAGE §1/§2, MEMORY §2.4: "un enregistrement illisible est ignoré et signalé dans les logs";
/// only an incomplete *end* is cut. A single damaged record in the middle of the active segment
/// makes `check_raw` truncate the file there: every later record is deleted from disk.
#[test]
fn review_a_damaged_record_mid_segment_deletes_every_later_record() {
    let dir = tempfile::tempdir().unwrap();
    {
        let (mut s, _, _) = Store::open(dir.path()).unwrap();
        s.append_messages(&(0..10).map(msg).collect::<Vec<_>>())
            .unwrap();
        s.save(KeptView::default(), KeptView::default(), vec![])
            .unwrap();
    }
    let seg = dir.path().join("main").join("000000.seg");
    let before = fs::metadata(&seg).unwrap().len();
    let (start, len) = payload_offsets(&seg)[3];
    flip(&seg, start + len / 2);
    let (s, _, opening) = Store::open(dir.path()).unwrap();
    let after = fs::metadata(&seg).unwrap().len();
    println!(
        "records left: {}, bytes cut: {}, file {} -> {} bytes",
        s.logged(),
        opening.main.cut,
        before,
        after
    );
    assert!(
        s.logged() >= 9,
        "one bad record cost {} of 10 messages",
        10 - s.logged()
    );
    assert_eq!(
        s.message(9).unwrap(),
        Some(msg(9)),
        "message 9 is intact on disk and must stay readable"
    );
}

/// STORAGE §1: "Rien n'est jamais perdu". A bit flip in the active segment's header makes
/// `check_raw` recreate the file empty: every message in it is wiped.
#[test]
fn review_a_damaged_header_of_the_active_segment_wipes_it() {
    let dir = tempfile::tempdir().unwrap();
    {
        let (mut s, _, _) = Store::open(dir.path()).unwrap();
        s.append_messages(&(0..10).map(msg).collect::<Vec<_>>())
            .unwrap();
        s.save(KeptView::default(), KeptView::default(), vec![])
            .unwrap();
    }
    let seg = dir.path().join("main").join("000000.seg");
    flip(&seg, 1);
    let (s, _, _) = Store::open(dir.path()).unwrap();
    println!(
        "records left: {}, file now {} bytes",
        s.logged(),
        fs::metadata(&seg).unwrap().len()
    );
    assert_eq!(s.logged(), 10, "a damaged magic byte wiped the segment");
}

/// STORAGE §1/§2 and the doc comment of `Stream::open` ("a damaged sealed file *whose raw segment
/// remains* is dropped"): the code deletes a damaged `.zst` even when its raw copy is gone, so the
/// data is destroyed, and every later segment shifts down: message ids are renumbered.
#[test]
fn review_a_damaged_sealed_segment_without_its_raw_copy_is_deleted_and_ids_shift() {
    let dir = tempfile::tempdir().unwrap();
    {
        let (mut s, _, _) = Store::open(dir.path()).unwrap();
        s.append_messages(&(0..3000).map(msg).collect::<Vec<_>>())
            .unwrap();
        s.roll(1).unwrap();
        s.seal_all().unwrap();
        s.append_messages(&(3000..3010).map(msg).collect::<Vec<_>>())
            .unwrap();
        s.save(KeptView::default(), KeptView::default(), vec![])
            .unwrap();
    }
    let zst = dir.path().join("main").join("000000.zst");
    assert!(zst.exists() && !dir.path().join("main").join("000000.seg").exists());
    // One byte of the frame table (just before the 24-byte trailer).
    let size = fs::metadata(&zst).unwrap().len() as usize;
    flip(&zst, size - 24 - 3);
    let (s, _, opening) = Store::open(dir.path()).unwrap();
    println!(
        "dropped {:?}; logged {}; message 0 is now {:?}",
        opening.main.dropped,
        s.logged(),
        s.message(0).unwrap().map(|m| m.text)
    );
    assert!(
        zst.exists(),
        "the damaged sealed segment (3000 messages, no other copy) was deleted from disk"
    );
    assert_ne!(
        s.message(0).unwrap(),
        Some(msg(3000)),
        "message 3000 was renumbered to 0"
    );
}

/// MEMORY §2.4, §14: a missing or damaged view file triggers a rebuild; the store must still open
/// ("Opening repairs what a crash or damage left; it never refuses"). One damaged zstd frame in a
/// sealed segment makes the rebuild scan fail, and `Store::open` returns an error: the
/// conversation can no longer be opened at all.
#[test]
fn review_one_damaged_sealed_frame_makes_the_conversation_unopenable() {
    let dir = tempfile::tempdir().unwrap();
    {
        let (mut s, _, _) = Store::open(dir.path()).unwrap();
        s.append_messages(&(0..3000).map(msg).collect::<Vec<_>>())
            .unwrap();
        s.roll(1).unwrap();
        s.seal_all().unwrap();
        s.save(KeptView::default(), KeptView::default(), vec![])
            .unwrap();
    }
    let zst = dir.path().join("main").join("000000.zst");
    flip(&zst, 8 + 200);
    fs::remove_file(dir.path().join("view.bin")).unwrap();
    let opened = Store::open(dir.path());
    if let Err(e) = &opened {
        println!("Store::open refused: {e}");
    }
    assert!(
        opened.is_ok(),
        "one damaged frame blocks the whole conversation"
    );
}

/// MEMORY §2.4, §14: "Un index absent ou incohérent est reconstruit". Only the main index is
/// checked (`index_valid`); an emptied tree index is trusted, so every built node reads as not
/// built: nodes get compacted again (built twice) and the saved view can no longer be restored.
#[test]
fn review_an_emptied_tree_index_is_not_rebuilt() {
    let dir = tempfile::tempdir().unwrap();
    {
        let (mut s, _, _) = Store::open(dir.path()).unwrap();
        s.append_messages(&(0..50).map(msg).collect::<Vec<_>>())
            .unwrap();
        s.append_nodes(&[
            NodeRecord {
                l: 2,
                i: 1,
                text: "x".into(),
            },
            NodeRecord {
                l: 0,
                i: 3,
                text: "y".into(),
            },
        ])
        .unwrap();
        s.save(KeptView::default(), KeptView::default(), vec![])
            .unwrap();
    }
    OpenOptions::new()
        .write(true)
        .open(dir.path().join("tree.idx"))
        .unwrap()
        .set_len(0)
        .unwrap();
    let (s, _, opening) = Store::open(dir.path()).unwrap();
    println!("reindexed: {}", opening.reindexed);
    assert_eq!(
        s.node(Part::new(2, 1)).unwrap().as_deref(),
        Some("x"),
        "a built node vanished"
    );
}

/// MEMORY §14 / AGENTS §3: opening never refuses. A damaged header on a raw segment that is not
/// the last one (rolled, waiting to be sealed) makes `Stream::open` return an error.
#[test]
fn review_a_damaged_header_on_a_rolled_raw_segment_refuses_to_open() {
    let dir = tempfile::tempdir().unwrap();
    {
        let (mut s, _, _) = Store::open(dir.path()).unwrap();
        s.append_messages(&(0..20).map(msg).collect::<Vec<_>>())
            .unwrap();
        s.roll(1).unwrap();
        s.append_messages(&(20..30).map(msg).collect::<Vec<_>>())
            .unwrap();
        s.save(KeptView::default(), KeptView::default(), vec![])
            .unwrap();
    }
    flip(&dir.path().join("main").join("000000.seg"), 0);
    let opened = Store::open(dir.path());
    if let Err(e) = &opened {
        println!("Store::open refused: {e}");
    }
    assert!(opened.is_ok());
}
