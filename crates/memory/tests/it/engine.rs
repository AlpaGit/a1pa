//! Whole messages, attachments and independent branches.
use alpaa_core::Kind;
use alpaa_memory::{Memory, NewMsg, PICS, Sent};

#[test]
fn long_texts_go_in_pages_with_their_images() {
    let dir = tempfile::tempdir().unwrap();
    let mem = Memory::open(dir.path()).unwrap();
    let text = "abcdefghij".repeat(7_000);
    let mut msg = NewMsg::new(Kind::User, text.clone());
    let images: Vec<_> = (0..=PICS).map(|k| [k as u8; 16]).collect();
    msg.images.clone_from(&images);
    let pages = mem.push(vec![msg]).unwrap();
    assert_eq!(pages.len(), 3);
    assert!(pages[0].more && pages[1].more && !pages[2].more);
    assert_eq!(pages[0].images.len(), 0);
    assert_eq!(pages[1].images.len(), 1);
    assert_eq!(pages[2].images.len(), PICS);
    assert_eq!(pages[2].size(), pages[2].show().len() as u64);
    assert_eq!(mem.count(), 3);
    assert_eq!(mem.say(0, 3), (text, images));
    assert_eq!(mem.whole(0), 2);
}

#[test]
fn a_message_a_call_gets_smaller_goes_whole_or_not_at_all() {
    let dir = tempfile::tempdir().unwrap();
    let mem = Memory::open(dir.path()).unwrap();
    // Seven pages, then a short message.
    mem.push(vec![
        NewMsg::new(Kind::User, "x".repeat(200_000)),
        NewMsg::new(Kind::User, "ok"),
    ])
    .unwrap();
    assert_eq!(mem.count(), 8);
    // As the journal holds it, only its last pages fit.
    assert_eq!(mem.whole(0), 3);
    // Sent as a short note, it goes whole from its first page.
    let small = Sent {
        start: 0,
        end: 7,
        less: 199_000,
    };
    assert_eq!(mem.whole_sent(0, &[small]), 0);
    // Still past the call's room: skip the whole attachment.
    let big = Sent {
        less: 1_000,
        ..small
    };
    assert_eq!(mem.whole_sent(0, &[big]), 7);
    // The last message, still past the room, goes by its pages, as any message.
    let dir = tempfile::tempdir().unwrap();
    let alone = Memory::open(dir.path()).unwrap();
    alone
        .push(vec![NewMsg::new(Kind::User, "x".repeat(200_000))])
        .unwrap();
    assert_eq!(alone.whole_sent(0, &[big]), alone.whole(0));
    assert_eq!(alone.whole_sent(0, &[small]), 0);
}

#[test]
fn a_branch_reads_its_past_in_its_parent_and_copies_none_of_it() {
    let parent_dir = tempfile::tempdir().unwrap();
    let branch_dir = tempfile::tempdir().unwrap();
    let parent = Memory::open(parent_dir.path()).unwrap();
    let original = parent
        .push(
            (0..300)
                .map(|k| NewMsg::new(Kind::User, format!("message {k} {}", "x".repeat(200))))
                .collect(),
        )
        .unwrap();
    let branch = parent.fork(280, branch_dir.path()).unwrap();
    assert_eq!(branch.count(), 280);
    for page in &original[..280] {
        assert_eq!(branch.message(page.i).as_ref(), Some(page));
    }
    // Its folder holds no page of the parent's: its journal is a segment's header alone.
    let parent_bytes = parent.disk_bytes().unwrap().main_raw;
    assert!(parent_bytes > 60_000, "{parent_bytes}");
    assert!(branch.disk_bytes().unwrap().main_raw < 64);
    let pages = branch
        .push(vec![NewMsg::new(Kind::User, "a different future")])
        .unwrap();
    assert_eq!(pages[0].i, 280);
    assert_eq!(branch.count(), 281);
    assert_eq!(
        branch.say(279, 281).0,
        format!("{}a different future", original[279].text)
    );
    // The parent goes on beside it, unchanged.
    parent
        .push(vec![NewMsg::new(Kind::User, "the parent's own future")])
        .unwrap();
    assert_eq!(parent.count(), 301);
    assert_eq!(parent.message(280).unwrap().text, original[280].text);
    assert_eq!(branch.count(), 281);
    // A branch of the branch reads through both.
    let deeper_dir = tempfile::tempdir().unwrap();
    let deeper = branch.fork(281, deeper_dir.path()).unwrap();
    assert_eq!(deeper.message(5).as_ref(), Some(&original[5]));
    assert_eq!(deeper.message(280).unwrap().text, "a different future");
    deeper.close();
    branch.close();
    // Alone, its pages would be misnumbered: it opens with its parent only.
    assert!(Memory::open(branch_dir.path()).is_err());
    let reopened = Memory::open_on(branch_dir.path(), &parent).unwrap();
    assert_eq!(reopened.count(), 281);
    assert_eq!(reopened.message(3).as_ref(), Some(&original[3]));
    assert_eq!(reopened.message(280).unwrap().text, "a different future");
}
