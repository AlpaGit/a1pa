//! The notice's groups of undos, and the keys and moments it goes by.

use std::path::Path;
use std::time::{Duration, Instant};

use gpui::SharedString;

use super::Page;
use super::notice::{Notice, Undoable, group_len};
use super::notice_view::{NoticePlace, beside_git, rise};
use super::press::{GitStarts, OncePerPress};

fn trash(id: &str) -> (SharedString, Undoable) {
    (
        "deleted".into(),
        Undoable::Trash {
            ids: vec![id.into()],
            shown: None,
            panes: Vec::new(),
        },
    )
}

fn folder(name: &str) -> (SharedString, Undoable) {
    (
        "removed".into(),
        Undoable::Folder {
            conversation: "c".into(),
            before: vec![],
            folder: name.into(),
            by: None,
        },
    )
}

/// Three deletions in a row are one group, taken back together; the removal before them is
/// the group after that.
#[test]
fn actions_of_a_kind_in_a_row_are_one_group() {
    assert_eq!(group_len(&[]), 0);
    let undos = vec![folder("a"), trash("x"), trash("y"), trash("z")];
    assert_eq!(group_len(&undos), 3);
    assert_eq!(group_len(&undos[..1]), 1);
    let undos = vec![trash("x"), folder("a"), trash("y")];
    assert_eq!(group_len(&undos), 1, "only those in a row");
    let _lang = crate::strings::tests::in_lang(alpaa_engine::lang::Lang::En);
    assert_eq!(undos[2].1.group_line(3), "3 conversations deleted");
}

/// A key held down undoes once: its repeats do nothing until it is let go.
#[test]
fn a_key_held_down_acts_once() {
    let mut key = OncePerPress::default();
    assert!(key.press());
    assert!(!key.press(), "a repeat");
    assert!(!key.press(), "a repeat");
    key.release();
    assert!(key.press(), "pressed again");
}

#[test]
fn a_git_action_counts_from_when_it_began() {
    let (a, b) = (Path::new("D:/a"), Path::new("D:/b"));
    let t = Instant::now();
    let at = |ms| t + Duration::from_millis(ms);
    let mut starts = GitStarts::default();
    assert_eq!(starts.began(a), None);
    starts.follow(a, true, at(10));
    // The same action, busy again (its progress, the engine's own word): still its start.
    starts.follow(a, true, at(50));
    assert_eq!(starts.began(a), Some(at(10)));
    // It ended: the moment stays for the notice that follows.
    starts.follow(a, false, at(90));
    assert_eq!(starts.began(a), Some(at(10)));
    // The next one starts anew; another folder keeps its own.
    starts.follow(b, true, at(100));
    starts.follow(a, true, at(120));
    assert_eq!(starts.began(a), Some(at(120)));
    assert_eq!(starts.began(b), Some(at(100)));
}

/// A line that only tells, over the undos, stops their time while it shows; once it goes, they
/// show again with the time they had left.
#[test]
fn a_line_that_tells_pauses_the_undos() {
    let start = Instant::now();
    let mut n = Notice::offering("deleted".into(), vec![trash("a")]);
    n.tell("copied".into(), start);
    let (left, info) = n.state(start + Duration::from_secs(4));
    assert_eq!(info.map(|s| s.as_ref()), Some("copied"));
    assert_eq!(left, Duration::from_secs(5), "no time ran while it told");
    n.told();
    let (left, info) = n.state(start + Duration::from_secs(9));
    assert!(info.is_none());
    assert_eq!(
        left,
        Duration::from_secs(5),
        "still paused until it is seen again"
    );
}

/// A reset counting down is the notice's to keep: it knows the account it holds a reset of (a
/// second click spends none), and it makes a group of its own, taken back alone.
#[test]
fn a_reset_counting_down_is_held_once() {
    let reset = |c: &str| {
        (
            SharedString::from("reset"),
            Undoable::Reset {
                connector: c.into(),
            },
        )
    };
    let notice = Notice::offering("reset".into(), vec![trash("x"), reset("gpt")]);
    assert!(notice.holds_reset("gpt"));
    assert!(!notice.holds_reset("other"));
    assert_eq!(
        group_len(&[trash("x"), reset("gpt")]),
        1,
        "taken back alone"
    );
}

/// The notice says the latest group, counting the conversations its deletions took (a family
/// counts each of its members), with Undo; a line that only tells goes over it, alone.
#[test]
fn the_notice_shows_the_latest_group_or_the_line_over_it() {
    let _lang = crate::strings::tests::in_lang(alpaa_engine::lang::Lang::En);
    let family = (
        SharedString::from("deleted"),
        Undoable::Trash {
            ids: vec!["a".into(), "b".into()],
            shown: None,
            panes: Vec::new(),
        },
    );
    let mut n = Notice::offering("deleted".into(), vec![folder("f"), family, trash("c")]);
    let shown = n.shown();
    assert_eq!(shown.text.as_ref(), "3 conversations deleted");
    assert!(!shown.info && shown.undo.is_some());
    n.tell("copied".into(), Instant::now());
    let shown = n.shown();
    assert_eq!(shown.text.as_ref(), "copied");
    assert!(
        shown.info && shown.undo.is_none(),
        "no Undo on the line that tells"
    );
}

/// On a page the notice has a band at the foot, from its coming (or the page's showing, a
/// notice up) until the page is left: nothing moves when it goes. The conversation has none:
/// the notice floats there.
#[test]
fn a_page_keeps_the_notice_band_until_it_is_left() {
    let mut place = NoticePlace::default();
    place.came(Page::Thread);
    assert!(!place.has_foot(Page::Thread));
    place.page_shown(Page::Settings, true);
    assert!(place.has_foot(Page::Settings), "shown while a notice is up");
    place.page_shown(Page::Thread, false);
    assert!(!place.has_foot(Page::Thread));
    place.page_shown(Page::Settings, false);
    assert!(
        !place.has_foot(Page::Settings),
        "left, then shown again with none up"
    );
    place.came(Page::Usage);
    assert!(place.has_foot(Page::Usage), "a notice that comes on a page");
    assert!(!place.has_foot(Page::Settings));
}

/// Over the conversation (here 800 by 600, its bottom at 600), the notice rises above the band
/// of "Jump to bottom"; above a card in its way, and above one more stacked on it; above what
/// floats while there is room, and under it when there is none; without room above a card, it
/// waits unseen; in a conversation too short for its usual place, at the top.
#[test]
fn the_notice_keeps_out_of_what_is_in_its_way() {
    use crate::clear::Spot;
    use gpui::{Bounds, point, px, size};
    let area = Bounds::new(point(px(0.), px(0.)), size(px(800.), px(600.)));
    let own = size(px(300.), px(44.));
    let spot = |x: f32, y: f32, w: f32, h: f32, over: bool| Spot {
        bounds: Bounds::new(point(px(x), px(y)), size(px(w), px(h))),
        over,
    };
    let at = |spots: &[Spot]| rise(area, px(16.), own, spots).map(f32::from);
    assert_eq!(at(&[]), Some(52.), "above the band of Jump to bottom");
    assert_eq!(at(&[spot(500., 500., 280., 60., false)]), Some(108.));
    // The first one lifts it into the second: above both.
    let stacked = [
        spot(500., 500., 280., 60., false),
        spot(600., 450., 100., 40., false),
    ];
    assert_eq!(at(&stacked), Some(158.));
    assert_eq!(
        at(&[spot(24., 400., 300., 200., false)]),
        Some(52.),
        "out of its way"
    );
    assert_eq!(at(&[spot(400., 420., 320., 140., true)]), Some(188.));
    assert_eq!(
        at(&[spot(400., 10., 320., 550., true)]),
        Some(52.),
        "under a float"
    );
    // A card's actions from 30 down with no room above: the top is not clear either.
    assert_eq!(at(&[spot(400., 30., 380., 550., false)]), None);
    assert_eq!(
        at(&[spot(400., 100., 380., 480., false)]),
        Some(508.),
        "above a tall card"
    );
    // A conversation too short for the band of Jump to bottom: at its top; shorter than the
    // notice: it waits.
    let short = |h: f32| {
        let area = Bounds::new(point(px(0.), px(0.)), size(px(800.), px(h)));
        rise(area, px(16.), own, &[]).map(f32::from)
    };
    assert_eq!(short(80.), Some(36.));
    assert_eq!(short(40.), None);
    // Narrower than the notice, it keeps 16 in from the conversation's left edge.
    let narrow = Bounds::new(point(px(0.), px(0.)), size(px(200.), px(600.)));
    let side = rise(narrow, px(16.), own, &[spot(0., 500., 12., 60., false)]);
    assert_eq!(
        side.map(f32::from),
        Some(52.),
        "a spot left of that edge is out of its way"
    );
}

/// Beside the git panel lying over a narrow window, while a line fits there; the minimum width
/// (560) leaves one.
#[test]
fn the_notice_stays_beside_the_git_panel_while_a_line_fits() {
    use gpui::px;
    assert!(beside_git(px(560.)));
    assert!(!beside_git(px(400.)));
}
