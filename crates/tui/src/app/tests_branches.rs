//! A family of branches seen through one row: what any of its branches waits for calls the user.

use alpaa_engine::EngineEvent;
use alpaa_engine::conversations::Parent;

use super::App;
use super::tests::{FakePort, app, meta};

/// Whether the row of the family of `root` says it waits for the user.
fn waits(a: &App<FakePort>, root: &str) -> bool {
    let risen = a.risen();
    let f = a.families().into_iter().find(|f| f.root == root).unwrap();
    a.placed_of(&f, &risen).waiting
}

#[test]
fn a_goal_blocked_on_a_branch_not_shown_still_calls_the_user_from_its_row() {
    let mut a = app();
    let mut branch = meta("a2", "Architecture", a.now_ms - 1_000);
    branch.parent = Some(Parent {
        id: "a".into(),
        at: 1,
    });
    let mut list = a.list.clone();
    list.push(branch);
    a.apply(EngineEvent::Conversations(list));
    // The user goes on in "a2": the row shows and opens it.
    a.select("a2");
    a.select("b");
    assert!(!waits(&a, "a"));

    // The first version's goal is blocked: only the user can unblock it.
    let mut list = a.list.clone();
    let first = list.iter_mut().find(|m| m.id == "a").unwrap();
    first.goal = Some(
        serde_json::from_value(serde_json::json!({
            "id": 1, "by": "user", "text": "Ship it.", "state": "blocked", "at": a.now_ms
        }))
        .unwrap(),
    );
    a.apply(EngineEvent::Conversations(list));
    let f = a.families().into_iter().find(|f| f.root == "a").unwrap();
    assert_eq!(a.family_member(&f).as_str(), "a2", "the row still opens a2");
    assert!(
        waits(&a, "a"),
        "a blocked goal on another branch calls the user"
    );
}
