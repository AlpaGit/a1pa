//! A work list as Markdown, out and back in (`markdown`).

use super::Event;
use super::list::{List, State};
use super::markdown;
use super::tests::added;

/// A list exported as Markdown reads back as it was: titles, texts, states, what waits for what.
#[test]
fn markdown_goes_out_and_back() {
    let mut l = List::new("l".into(), 0);
    for ev in [
        Event::Made {
            title: "Parser".into(),
            project: None,
        },
        Event::Rules("Tests first.\nNo new dependency.".into()),
        added(1, "Read", &[]),
        added(2, "Write", &[1]),
        added(3, "Ship", &[1, 2]),
        Event::State {
            item: 1,
            state: State::Verified,
        },
        Event::State {
            item: 3,
            state: State::Dropped,
        },
        Event::Note {
            item: 2,
            by: None,
            text: "Keep the old name.".into(),
        },
    ] {
        l.apply(ev, 1);
    }
    let text = markdown::export(&l);
    let read = markdown::import(&text);
    assert_eq!(read.title, "Parser");
    assert_eq!(read.rules, "Tests first.\nNo new dependency.");
    type Row<'a> = (&'a str, &'a str, &'a str, Option<State>, Vec<u32>);
    let got: Vec<Row> = read
        .items
        .iter()
        .map(|i| {
            (
                i.title.as_str(),
                i.what.as_str(),
                i.done_when.as_str(),
                i.state,
                i.after.clone(),
            )
        })
        .collect();
    assert_eq!(
        got,
        [
            (
                "Read",
                "What Read is.",
                "Read holds.",
                Some(State::Verified),
                vec![]
            ),
            (
                "Write",
                "What Write is.",
                "Write holds.",
                Some(State::Todo),
                vec![1]
            ),
            (
                "Ship",
                "What Ship is.",
                "Ship holds.",
                Some(State::Dropped),
                vec![1, 2]
            ),
        ]
    );
    assert_eq!(read.items[1].notes, ["Keep the old name."]);
    // Made into a list again, the same.
    let mut back = List::new("m".into(), 0);
    for ev in read.events() {
        back.apply(ev, 1);
    }
    let states: Vec<State> = back.items.iter().map(|i| i.state).collect();
    assert_eq!(states, [State::Verified, State::Todo, State::Dropped]);
    assert_eq!(back.item(3).unwrap().after, [1, 2]);
}

/// A plain checklist imports, and a list in the shape the user writes them (numbered headings,
/// "Fait" and "Vérifié" boxes, "Fini quand").
#[test]
fn checklists_import() {
    let plain = markdown::import("# Courses\n\n- [ ] Pain\n- [x] Lait\n* [ ] Oeufs\n");
    let got: Vec<(&str, Option<State>)> = plain
        .items
        .iter()
        .map(|i| (i.title.as_str(), i.state))
        .collect();
    assert_eq!(
        got,
        [("Pain", None), ("Lait", Some(State::Done)), ("Oeufs", None)]
    );
    let ours = "# Reprises\n\nIntro.\n\n### 9. Copie de travail (L)\n- [x] Fait\n- [ ] Vérifié\n\nQuoi : trois façons.\n\nFini quand : tests de chaque façon.\n\n### 10. Ligne de commande (M)\n- [x] Fait\n- [x] Vérifié\n\nAprès : 9\n\n```\n## not a heading\n```\n";
    let read = markdown::import(ours);
    assert_eq!(read.title, "Reprises");
    let got: Vec<(Option<u32>, &str, Option<State>)> = read
        .items
        .iter()
        .map(|i| (i.number, i.title.as_str(), i.state))
        .collect();
    assert_eq!(
        got,
        [
            (Some(9), "Copie de travail (L)", Some(State::Done)),
            (Some(10), "Ligne de commande (M)", Some(State::Verified)),
        ]
    );
    assert_eq!(read.items[0].done_when, "tests de chaque façon.");
    assert!(read.items[0].what.contains("trois façons"));
    assert_eq!(read.items[1].after, [9]);
    assert!(
        read.items[1].what.contains("## not a heading"),
        "{}",
        read.items[1].what
    );
    let events = read.events();
    assert!(
        events
            .iter()
            .any(|e| matches!(e, Event::Added { item: 2, after, .. } if after == &[1]))
    );
    assert!(markdown::import("Nothing here.").items.is_empty());
}

/// Lines of an item's text that look like the list's own markup (a heading, a label, a box)
/// come back as text, not as another item or a state.
#[test]
fn markup_in_a_text_comes_back_as_text() {
    let mut l = List::new("l".into(), 0);
    l.apply(added(1, "Parser", &[]), 0);
    let what = "Read the header.\n## Not an item\nState: not a state\n- [x] Done when it is fast\n```\n## in code\n```";
    l.apply(
        Event::Texts {
            item: 1,
            title: "Parser".into(),
            what: what.into(),
            done_when: "État : la suite passe".into(),
        },
        0,
    );
    let read = markdown::import(&markdown::export(&l));
    assert_eq!(read.items.len(), 1, "{read:#?}");
    assert_eq!(read.items[0].what, what);
    assert_eq!(read.items[0].done_when, "État : la suite passe");
    // Its own state, not the one its text names.
    assert_eq!(read.items[0].state, Some(State::Todo));
}
