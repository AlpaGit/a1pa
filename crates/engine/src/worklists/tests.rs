use std::sync::Arc;

use super::journal::{self, Event};
use super::list::{Phase, State};
use super::*;

pub(super) fn added(item: u32, title: &str, after: &[u32]) -> Event {
    Event::Added {
        item,
        title: title.into(),
        what: format!("What {title} is."),
        done_when: format!("{title} holds."),
        after: after.to_vec(),
        by: None,
    }
}

/// Every event reads back as it was written; a long text is packed, a short one stays raw.
#[test]
fn events_read_back_as_written() {
    let long = "The parser reads the input as it streams, line after line. ".repeat(40);
    let events = vec![
        Event::Made {
            title: "Parser".into(),
            project: Some("C:/work/app".into()),
        },
        Event::Titled("Le parseur".into()),
        Event::Rules(long.clone()),
        Event::Parallel(3),
        Event::Profiles {
            executor: Some("Exécutant".into()),
            reviewer: None,
        },
        Event::Coordinator(Some("c1".into())),
        Event::Running(true),
        Event::Handoff {
            by: Some("c2".into()),
            text: "Next: 3.".into(),
        },
        Event::Trashed(false),
        added(1, "Read", &[]),
        added(2, "Write", &[1]),
        Event::Texts {
            item: 1,
            title: "Read it".into(),
            what: String::new(),
            done_when: "Done.".into(),
        },
        Event::After {
            item: 2,
            after: vec![1, 7],
        },
        Event::Moved {
            item: 2,
            before: Some(1),
        },
        Event::Moved {
            item: 1,
            before: None,
        },
        Event::Claimed {
            item: 1,
            by: "c3".into(),
            from: 42,
        },
        Event::Released { item: 1 },
        Event::State {
            item: 2,
            state: State::Dropped,
        },
        Event::Note {
            item: 2,
            by: None,
            text: long.clone(),
        },
        Event::Asked {
            item: 2,
            n: 9,
            text: "Keep the old name?".into(),
        },
        Event::Answered {
            item: 2,
            n: 9,
            text: "Yes".into(),
        },
        Event::Review {
            item: 2,
            phase: Phase::Running("r1".into()),
        },
        Event::Review {
            item: 2,
            phase: Phase::Answering,
        },
        Event::Removed { item: 2 },
    ];
    let mut bytes = journal::MAGIC.to_vec();
    for (k, ev) in events.iter().enumerate() {
        bytes.extend_from_slice(&journal::encode(ev, 1_000 + k as i64));
    }
    let read = journal::read(&bytes);
    assert_eq!(read.whole, bytes.len() as u64);
    let got: Vec<Event> = read.events.iter().map(|(_, e)| e.clone()).collect();
    assert_eq!(got, events);
    assert_eq!(read.events[3].0, 1_003, "its moment kept");
    // The long rules went packed: their event is much shorter than its text.
    let rules = journal::encode(&Event::Rules(long.clone()), 0);
    assert!(
        rules.len() * 4 < long.len(),
        "{} for {}",
        rules.len(),
        long.len()
    );
    let short = journal::encode(&Event::Running(true), 0);
    assert!(short.len() <= 10, "{}", short.len());
}

/// A damaged event costs that event: the next is found again; a torn tail is not counted as
/// whole (the next append cuts it); an event of a later version is stepped over and kept.
#[test]
fn damage_costs_only_its_event() {
    let mut bytes = journal::MAGIC.to_vec();
    bytes.extend_from_slice(&journal::encode(&added(1, "A", &[]), 1));
    let second = bytes.len();
    bytes.extend_from_slice(&journal::encode(&added(2, "B", &[]), 2));
    let third = bytes.len();
    bytes.extend_from_slice(&journal::encode(&added(3, "C", &[]), 3));
    // One byte of the second event's payload flipped.
    bytes[second + 8] ^= 0x55;
    let read = journal::read(&bytes);
    let titles: Vec<u32> = read
        .events
        .iter()
        .filter_map(|(_, e)| match e {
            Event::Added { item, .. } => Some(*item),
            _ => None,
        })
        .collect();
    assert_eq!(titles, [1, 3]);
    assert_eq!(read.whole, bytes.len() as u64);
    // A torn tail: half of a fourth event.
    let whole = bytes.len();
    let fourth = journal::encode(&added(4, "D", &[]), 4);
    bytes.extend_from_slice(&fourth[..fourth.len() / 2]);
    assert_eq!(journal::read(&bytes).whole, whole as u64);
    // A later version's event (a tag this one does not know), framed whole: kept.
    let mut later = vec![0u8];
    alpaa_memory::store::record::put_varint(&mut later, 5);
    later.push(200);
    let mut framed = Vec::new();
    alpaa_memory::store::record::frame(&later, &mut framed);
    let mut bytes = bytes[..third].to_vec();
    bytes.extend_from_slice(&framed);
    let read = journal::read(&bytes);
    assert_eq!(read.whole, bytes.len() as u64);
    assert!(!read.foreign);
    assert!(journal::read(b"not ours at all").foreign);
}

/// The lists outlive the process: written as they change, read back whole at the next start,
/// a torn tail cut before the next append.
#[test]
fn lists_come_back_after_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let book = Book::load(dir.path());
    let id = book.make(
        "Parser".into(),
        None,
        vec![added(1, "Read", &[]), added(2, "Write", &[1])],
    );
    book.change(&id, |_| {
        (
            vec![
                Event::Claimed {
                    item: 1,
                    by: "c1".into(),
                    from: 3,
                },
                Event::Note {
                    item: 1,
                    by: Some("c1".into()),
                    text: "Halfway.".into(),
                },
            ],
            (),
        )
    });
    let before = book.get(&id).unwrap();
    // A crash in the middle of a write: half an event at the end.
    let path = dir.path().join("worklists").join(format!("{id}.wl"));
    let mut bytes = std::fs::read(&path).unwrap();
    let half = journal::encode(&added(3, "Torn", &[]), 9);
    bytes.extend_from_slice(&half[..half.len() / 2]);
    std::fs::write(&path, &bytes).unwrap();
    let again = Book::load(dir.path());
    let after = again.get(&id).unwrap();
    assert_eq!(after.items, before.items);
    assert_eq!(after.items[0].holder.as_deref(), Some("c1"));
    assert_eq!(after.items[0].state, State::Doing);
    again.change(&id, |_| (vec![added(3, "Next", &[])], ()));
    let third = Book::load(dir.path());
    let titles: Vec<String> = third
        .get(&id)
        .unwrap()
        .items
        .iter()
        .map(|i| i.title.clone())
        .collect();
    assert_eq!(titles, ["Read", "Write", "Next"]);
}

/// An item is free once to do and held by no conversation alive, and ready once every item it
/// waits for finished; the next free one goes in rank.
#[test]
fn the_next_item_waits_for_what_it_is_after() {
    let mut l = List::new("l".into(), 0);
    for ev in [added(1, "A", &[]), added(2, "B", &[1]), added(3, "C", &[])] {
        l.apply(ev, 1);
    }
    let alive = |h: &str| h == "live";
    assert_eq!(l.next_free(alive).map(|i| i.id), Some(1));
    l.apply(
        Event::Claimed {
            item: 1,
            by: "live".into(),
            from: 0,
        },
        2,
    );
    assert_eq!(l.next_free(alive).map(|i| i.id), Some(3), "2 waits for 1");
    l.apply(
        Event::State {
            item: 1,
            state: State::Done,
        },
        3,
    );
    assert_eq!(l.next_free(alive).map(|i| i.id), Some(2));
    // An item whose holder is gone is free again.
    l.apply(
        Event::Claimed {
            item: 3,
            by: "gone".into(),
            from: 0,
        },
        4,
    );
    assert!(l.free(l.item(3).unwrap(), &alive));
}

/// Two conversations that take the same item at once: one holds it, the other is refused.
#[test]
fn two_claims_of_one_item_make_one_holder() {
    let dir = tempfile::tempdir().unwrap();
    let book = Arc::new(Book::load(dir.path()));
    let id = book.make("Parser".into(), None, vec![added(1, "Read", &[])]);
    let threads: Vec<_> = (0..8)
        .map(|k| {
            let (book, id) = (Arc::clone(&book), id.clone());
            std::thread::spawn(move || {
                let me = format!("c{k}");
                let said = book
                    .change(&id, |l| {
                        super::tools::claim_in(l, Some(1), &me, 0, |_| true)
                    })
                    .unwrap();
                said.starts_with("You hold item 1")
            })
        })
        .collect();
    let won = threads
        .into_iter()
        .map(|t| t.join().unwrap())
        .filter(|won| *won)
        .count();
    assert_eq!(won, 1);
    let claims = journal::read(
        &std::fs::read(dir.path().join("worklists").join(format!("{id}.wl"))).unwrap(),
    )
    .events
    .iter()
    .filter(|(_, e)| matches!(e, Event::Claimed { .. }))
    .count();
    assert_eq!(claims, 1, "one claim written");
    // A holder gone (its chat in the trash), the item is free again for another chat.
    let said = book
        .change(&id, |l| {
            super::tools::claim_in(l, Some(1), "next", 0, |_| false)
        })
        .unwrap();
    assert!(said.starts_with("You hold item 1"), "{said}");
}

/// An answer holds an item whole and the list's rules and handoff within their share: never the
/// whole list.
#[test]
fn answers_are_bounded() {
    let mut l = List::new("l".into(), 0);
    l.apply(
        Event::Made {
            title: "Parser".into(),
            project: None,
        },
        0,
    );
    l.apply(Event::Rules("rule ".repeat(5_000)), 0);
    for k in 1..=200 {
        l.apply(added(k, &format!("Item {k}"), &[]), 0);
    }
    for _ in 0..100 {
        l.apply(
            Event::Note {
                item: 1,
                by: Some("c".into()),
                text: "A note of some length about what was found. ".repeat(4),
            },
            0,
        );
    }
    let i = l.item(1).unwrap();
    let words = prompt::item_words(&l, i) + &prompt::list_words(&l) + &prompt::notes_words(i);
    assert!(words.len() < prompt::MOST, "{}", words.len());
    assert!(words.contains("older notes left out"), "{words}");
    assert!(!words.contains("Item 200"), "the other items are not in it");
    let task = prompt::task(&l, i);
    assert!(task.contains("You hold this item"), "{task}");
    assert!(task.len() < prompt::MOST);
}

/// What a busy list weighs on the disk: 40 items, each taken, noted three times, done and
/// verified, a question asked and answered, a handoff after each.
#[test]
fn a_busy_list_stays_small() {
    let dir = tempfile::tempdir().unwrap();
    let book = Book::load(dir.path());
    let id = book.make("Parser".into(), Some("C:/work/app".into()), Vec::new());
    for k in 1..=40u32 {
        book.change(&id, |l| {
            let n = l.next;
            let mut ev = vec![Event::Added {
                item: n,
                title: format!("Item {k}: make the parser read part {k}"),
                what: format!("Read part {k} of the input as it streams, keep the old names, and add a test for each case the issue lists. ").repeat(3),
                done_when: format!("The tests of part {k} pass, and the old names still read."),
                after: if k > 1 { vec![k - 1] } else { Vec::new() },
                by: None,
            }];
            ev.push(Event::Claimed {
                item: n,
                by: format!("019a{k:012x}"),
                from: 0,
            });
            for j in 0..3 {
                ev.push(Event::Note {
                    item: n,
                    by: Some(format!("019a{k:012x}")),
                    text: format!("Note {j}: part {k} reads its header first; the tests cover the empty case."),
                });
            }
            ev.push(Event::Asked {
                item: n,
                n: 1_789_000_000 + k,
                text: "Keep the old name as an alias?".into(),
            });
            ev.push(Event::Answered {
                item: n,
                n: 1_789_000_000 + k,
                text: "Yes, for one release".into(),
            });
            ev.push(Event::State {
                item: n,
                state: State::Done,
            });
            ev.push(Event::Review {
                item: n,
                phase: Phase::Running(format!("019b{k:012x}")),
            });
            ev.push(Event::State {
                item: n,
                state: State::Verified,
            });
            ev.push(Event::Handoff {
                by: Some(format!("019a{k:012x}")),
                text: format!("Part {k} done. Next: part {}. Watch the header's length.", k + 1),
            });
            (ev, ())
        });
    }
    let bytes = book.bytes(&id);
    println!(
        "a busy list: {bytes} bytes for 40 items, {} per item",
        bytes / 40
    );
    assert!(bytes < 64 << 10, "{bytes}");
}

#[test]
fn both_languages_carry_the_same_placeholders() {
    fn holes(s: &str) -> Vec<&str> {
        let mut v: Vec<&str> = s
            .split('{')
            .skip(1)
            .filter_map(|p| p.split_once('}').map(|(h, _)| h))
            .collect();
        v.sort_unstable();
        v
    }
    for (name, fr, en) in said::WORDS {
        assert!(!fr.trim().is_empty() && !en.trim().is_empty(), "{name}");
        assert_eq!(holes(fr), holes(en), "{name}: placeholders differ");
    }
}

/// A list a later version wrote is left as it is: never put aside, never read as damage.
#[test]
fn a_later_versions_list_is_left_alone() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("worklists");
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("later.wl");
    std::fs::write(&path, b"a1pawl\x00\x02what a later version writes").unwrap();
    let book = Book::load(dir.path());
    assert!(book.all().is_empty());
    assert_eq!(
        std::fs::read(&path).unwrap(),
        b"a1pawl\x00\x02what a later version writes"
    );
}

/// Each answer of a set fills its next open question; back to do, an item has no holder; an
/// event that changes nothing is not written.
#[test]
fn answers_fill_in_turn_and_to_do_frees() {
    let dir = tempfile::tempdir().unwrap();
    let book = Book::load(dir.path());
    let id = book.make("P".into(), None, vec![added(1, "A", &[])]);
    let events = vec![
        Event::Claimed {
            item: 1,
            by: "c".into(),
            from: 0,
        },
        Event::Asked {
            item: 1,
            n: 7,
            text: "Which name?".into(),
        },
        Event::Asked {
            item: 1,
            n: 7,
            text: "Which port?".into(),
        },
        Event::Answered {
            item: 1,
            n: 7,
            text: "parse".into(),
        },
        Event::Answered {
            item: 1,
            n: 7,
            text: "8080".into(),
        },
    ];
    book.change(&id, |_| (events, ()));
    let item = |b: &Book| b.get(&id).unwrap().item(1).unwrap().clone();
    assert_eq!(item(&book).open_questions(), 0);
    book.change(&id, |_| {
        let ev = Event::State {
            item: 1,
            state: State::Todo,
        };
        (vec![ev], ())
    });
    assert_eq!(item(&book).holder, None);
    let before = book.bytes(&id);
    book.change(&id, |_| {
        (vec![Event::Running(false), Event::Titled("P".into())], ())
    });
    assert_eq!(book.bytes(&id), before, "nothing changed, nothing written");
}
