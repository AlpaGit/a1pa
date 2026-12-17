use super::*;
use crate::model::items::tests::root;
use crate::model::window::{HOLD, KEEP};

/// A conversation of `n` messages: a user message, a reply in two pages, a tool call and its
/// result, again and again.
fn log(n: u64) -> Vec<Root> {
    (0..n)
        .map(|i| match i % 5 {
            0 => root(i, Kind::User, "question ", false),
            1 => root(i, Kind::Agent, "first page, ", true),
            2 => root(i, Kind::Agent, "second page", false),
            3 => root(i, Kind::Tool, "recall {\"id\":0}", false),
            _ => root(i, Kind::Echo, "lines", false),
        })
        .collect()
}

fn page(all: &[Root], from: u64, to: u64) -> Vec<Root> {
    all[from as usize..to as usize].to_vec()
}

/// The items `t` holds are those of its messages, as if built from scratch.
fn whole(t: &Thread) -> Vec<Item> {
    items_in(&t.roots, ..)
}

fn opened(count: u64) -> Thread {
    let mut t = Thread::default();
    t.opened(count);
    t
}

#[test]
fn items_follow_their_messages_edit_by_edit() {
    let all = log(1_000);
    let mut t = opened(1_000);
    // The end, then pages above it cut anywhere (inside a message's pages, inside steps), then
    // messages logged at the end one by one, some again.
    t.page(800, page(&all, 800, 1_000));
    assert_eq!(t.items, whole(&t));
    for (from, to) in [(777, 800), (600, 777), (599, 600), (401, 599)] {
        t.loading_older = None;
        t.page(from, page(&all, from, to));
        assert_eq!(t.items, whole(&t), "after the page {from}..{to}");
    }
    let more = log(1_010);
    for i in 1_000..1_010 {
        t.logged(page(&more, i, i + 1), true, false);
        assert_eq!(t.items, whole(&t), "after message {i}");
    }
    t.logged(page(&more, 1_005, 1_010), true, false);
    assert_eq!(t.items, whole(&t), "after messages logged again");
}

/// A message the user sends while calls wait on their cards answers them: the refusals logged
/// after it stay with those calls, one line of steps before the message, built message by
/// message as from scratch.
#[test]
fn results_after_a_message_sent_during_the_call_stay_with_their_calls() {
    let refused = format!("error: {}", alpaa_core::ANSWERED);
    let all = vec![
        root(0, Kind::User, "clean the build", false),
        root(1, Kind::Tool, r#"Bash {"command":"rm -rf target"}"#, false),
        root(2, Kind::Tool, r#"Edit {"file_path":"a.rs"}"#, false),
        root(3, Kind::User, "keep the logs", false),
        root(4, Kind::Echo, &refused, false),
        root(5, Kind::Echo, &refused, false),
        root(6, Kind::Agent, "Kept.", false),
    ];
    assert_eq!(
        logged_one_by_one(&all),
        ["0", "steps 1..=5 open 0 refused 1", "3", "6"]
    );
}

/// Words the agent wrote while a command ran in the background are logged before the command's
/// result: the result stays with its call, one line of steps before the words, built message by
/// message as from scratch.
#[test]
fn a_result_after_words_written_while_its_call_ran_stays_with_it() {
    let all = vec![
        root(0, Kind::User, "build it", false),
        root(1, Kind::Tool, r#"execute {"command":"cargo build"}"#, false),
        root(2, Kind::Agent, "Waiting for the build.", false),
        root(3, Kind::Echo, "ok", false),
        root(4, Kind::Agent, "Done.", false),
    ];
    assert_eq!(
        logged_one_by_one(&all),
        ["0", "steps 1..=3 open 0 refused 0", "2", "4"]
    );
}

/// The items of `all` logged one message at a time, each step checked against a rebuild from
/// scratch: where each item starts, and what each line of steps holds.
fn logged_one_by_one(all: &[Root]) -> Vec<String> {
    let mut t = opened(0);
    for i in 0..all.len() as u64 {
        t.logged(page(all, i, i + 1), true, false);
        assert_eq!(t.items, whole(&t), "after message {i}");
    }
    t.items
        .iter()
        .map(|it| match it {
            Item::Steps {
                first,
                last,
                activity,
            } => format!(
                "steps {first}..={last} open {} refused {}",
                activity.running(),
                activity.refused
            ),
            it => format!("{}", it.first()),
        })
        .collect()
}

#[test]
fn the_page_asked_for_above_frees_the_next_whatever_came_first() {
    // A message sent from a window: the end is asked for, and the message is logged before the
    // end's page comes. Older pages can still be asked for once it came.
    let all = log(1_001);
    let mut t = opened(1_000);
    t.page(800, page(&all, 800, 1_000));
    assert_eq!(t.window_around(100), Some((50, 300)));
    t.page(50, page(&all, 50, 300));
    let (from, to) = t.end_page().expect("from a window, the end is asked for");
    assert_eq!((from, to), (800, 1_000));
    t.logged(page(&all, 1_000, 1_001), true, true);
    assert!(t.older_page().is_none(), "the end's page has not come yet");
    t.page(from, page(&all, from, to));
    assert_eq!(t.older_page(), Some((600, 800)), "nothing stays stuck");
    assert_eq!(t.items, whole(&t));
    // A page asked for above that is no longer wanted (dropped) frees the next one as well.
    let mut t = opened(1_000);
    t.page(800, page(&all, 800, 1_000));
    assert_eq!(t.older_page(), Some((600, 800)));
    let (from, to) = (50, 300);
    assert_eq!(t.window_around(100), Some((from, to)));
    assert_eq!(t.page(600, page(&all, 600, 800)), None, "dropped: no gap");
    t.page(from, page(&all, from, to));
    assert_eq!(t.older_page(), Some((0, 50)));
}

#[test]
fn reading_back_from_the_end_reaches_the_first_message() {
    let all = log(1_000);
    let mut t = opened(1_000);
    t.page(800, page(&all, 800, 1_000));
    let mut asked = 0;
    while let Some((from, to)) = t.older_page() {
        assert!(t.older_page().is_none(), "one page at a time");
        t.page(from, page(&all, from, to));
        // The reader is at the top of what is loaded: the far end goes.
        t.unload(t.loaded_from);
        asked += 1;
    }
    assert_eq!(asked, 4);
    assert_eq!(t.loaded_from, 0);
    assert!(t.roots.len() <= HOLD);
    assert!(t.windowed(), "the end was given back");
    assert_eq!(t.items, whole(&t));
    // And down again to the end: the window grows, the top goes, the thread is live again.
    while let Some((from, to)) = t.newer_page() {
        t.page(from, page(&all, from, to));
        t.unload(t.roots.keys().next_back().map_or(0, |l| l + 1));
        assert_eq!(t.items, whole(&t));
    }
    assert!(!t.windowed());
    assert!(t.roots.len() <= HOLD);
    assert_eq!(t.roots.keys().next_back(), Some(&999));
}

/// A last page that fits on screen still has its past to reach: the thread does not hold it all.
#[test]
fn a_thread_holds_it_all_only_from_its_first_message_to_its_end() {
    let all = log(1_000);
    let mut end = opened(1_000);
    end.page(990, page(&all, 990, 1_000));
    assert!(!end.holds_all());
    let short = log(6);
    let mut t = opened(6);
    t.page(0, page(&short, 0, 6));
    assert!(t.holds_all());
}

#[test]
fn pages_far_from_what_is_read_are_given_back() {
    let all = log(1_000);
    let mut t = opened(1_000);
    t.page(800, page(&all, 800, 1_000));
    for _ in 0..3 {
        let (from, to) = t.older_page().expect("a page above");
        t.page(from, page(&all, from, to));
    }
    assert_eq!(t.roots.len(), 800);
    assert!(!t.unload(0), "at most HOLD messages are held");
    let (from, to) = t.older_page().expect("a page above");
    t.page(from, page(&all, from, to));
    assert!(t.roots.len() > HOLD);
    // Read at the end: the top goes, the thread stays live.
    let mut end = Thread {
        roots: t.roots.clone(),
        items: t.items.clone(),
        opened: true,
        count: t.count,
        ..Thread::default()
    };
    assert!(end.unload(u64::MAX));
    assert!(!end.windowed());
    assert!(end.roots.len() as u64 <= KEEP);
    assert_eq!(end.roots.keys().next_back(), Some(&999));
    assert_eq!(end.items, whole(&end));
    // Read in the middle: both sides go, cut where items start, what is read kept.
    assert!(t.unload(500));
    assert!(t.windowed());
    assert!(t.loaded_from <= 500 - KEEP / 2 + 5 && t.loaded_from > 0);
    assert!(t.loaded_to.is_some_and(|to| to >= 500 + KEEP / 2 - 5));
    assert_eq!(t.items, whole(&t));
    assert_eq!(t.items.first().map(Item::first), Some(t.loaded_from));
}

#[test]
fn a_message_logged_before_the_conversation_opens_is_kept() {
    // A branch: the user's edited message is logged before its memory answers, and the memory
    // answers with or without it.
    let all = log(201);
    for count in [200, 201] {
        let mut t = Thread::default();
        assert!(t.logged(page(&all, 200, 201), true, true));
        assert_eq!(t.turn_start, Some((200, true)));
        assert_eq!(t.opened(count), Some((count - PAGE, 200)));
        t.page(count - PAGE, page(&all, count - PAGE, 200));
        assert_eq!(t.items, whole(&t));
        assert_eq!(t.roots.len() as u64, 201 - (count - PAGE));
        assert_eq!(t.roots.keys().next_back(), Some(&200));
    }
}

#[test]
fn a_thread_not_shown_only_counts_what_is_logged() {
    let all = log(10);
    let mut t = Thread::default();
    t.logged(page(&all, 0, 10), false, false);
    assert!(t.roots.is_empty());
    assert_eq!(t.count, Some(10));
    assert_eq!(t.turn_start, None, "a conversation's past starts no turn");
    assert_eq!(t.opened(10), Some((0, 10)));
}

#[test]
fn a_page_for_a_thread_that_gave_its_pages_back_is_dropped() {
    let all = log(1_000);
    let mut t = opened(1_000);
    t.page(800, page(&all, 800, 1_000));
    assert_eq!(t.older_page(), Some((600, 800)));
    let epoch = t.epoch;
    t.unload_all();
    assert!(t.epoch > epoch);
    assert_eq!(t.page(600, page(&all, 600, 800)), None);
    assert!(t.roots.is_empty());
    // Shown again, it opens again and loads its end.
    assert_eq!(t.opened(1_000), Some((800, 1_000)));
}

#[test]
fn rebuilt_items_are_named_for_the_views() {
    let all = log(20);
    let mut t = opened(20);
    t.page(0, page(&all, 0, 10));
    let rev = t.rev;
    t.logged(page(&all, 10, 12), true, false);
    let grown: Vec<u64> = t
        .grown
        .iter()
        .filter(|(r, _)| *r > rev)
        .map(|(_, f)| *f)
        .collect();
    // The steps before (they may go on) and the new message's items.
    assert_eq!(grown, vec![8, 10, 11]);
}

#[test]
fn what_was_held_stays_shown_until_the_new_page_comes() {
    let all = log(1_000);
    let mut t = opened(1_000);
    t.page(800, page(&all, 800, 1_000));
    let shown = t.items.clone();
    let epoch = t.epoch;
    assert_eq!(t.window_around(100), Some((50, 300)));
    assert_eq!(
        t.items, shown,
        "never an empty thread while the window loads"
    );
    assert_eq!(t.epoch, epoch);
    assert!(t.replacing());
    assert!(!t.unload(0));
    t.page(50, page(&all, 50, 300));
    assert!(!t.replacing());
    assert!(t.epoch > epoch, "the view starts over");
    assert_eq!(t.items, whole(&t));
    assert_eq!(t.roots.keys().next(), Some(&50));
    assert_eq!(t.roots.keys().next_back(), Some(&299));
}

#[test]
fn a_message_counted_before_it_is_logged_still_starts_a_turn() {
    // A branch's memory answers with the edited message already counted, before it is logged.
    let all = log(201);
    let mut t = Thread::default();
    assert_eq!(t.opened(201), Some((1, 201)));
    assert!(t.logged(page(&all, 200, 201), true, true));
    assert_eq!(t.turn_start, Some((200, true)));
}

#[test]
fn a_thread_holding_messages_before_it_opens_never_has_a_gap() {
    // Logged while shown before its memory answered, then logged while another conversation
    // is shown: both are held, and opening loads only what comes before them.
    let all = log(400);
    let mut t = Thread::default();
    t.logged(page(&all, 300, 301), true, false);
    t.logged(page(&all, 301, 303), false, false);
    assert_eq!(t.roots.len(), 3);
    assert_eq!(t.opened(300), Some((100, 300)));
    t.page(100, page(&all, 100, 300));
    assert_eq!(t.items, whole(&t));
    assert_eq!(t.roots.len(), 203);
}

#[test]
fn only_the_first_page_of_a_window_ends_what_was_shown() {
    let all = log(1_000);
    let mut t = opened(1_000);
    t.page(800, page(&all, 800, 1_000));
    assert_eq!(t.window_around(100), Some((50, 300)));
    // A page that touches the window but is not its first one, come first: dropped.
    assert_eq!(t.page(0, page(&all, 0, 50)), None);
    assert!(t.replacing());
    assert_eq!(
        t.newer_page(),
        None,
        "nothing more is asked while it is replaced"
    );
    t.page(50, page(&all, 50, 300));
    assert!(!t.replacing());
    assert_eq!(t.loaded_from, 50);
    assert_eq!(t.roots.keys().next(), Some(&50));
    assert_eq!(t.items, whole(&t));
    assert_eq!(t.newer_page(), Some((300, 500)));
}
