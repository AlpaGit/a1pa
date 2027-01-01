use std::path::PathBuf;

use super::*;
use crate::projects::Projects;

fn meta(id: &str, title: &str, folder: Option<&str>) -> Meta {
    let mut m: Meta = serde_json::from_value(serde_json::json!({
        "id": id, "title": title, "created": 0, "updated": 0
    }))
    .unwrap();
    m.folders = folder.map(PathBuf::from).into_iter().collect();
    m
}

fn room(id: &str, r: Room) -> Meta {
    let mut m = meta(id, "Salon", None);
    m.room = Some(r);
    m
}

/// A project's conversations are in its room, unless taken out; one the user put in another
/// room is there, wherever its folder; a room is in none, and so is a conversation with no
/// folder until it is put in one.
#[test]
fn membership_by_project_and_by_hand() {
    let app = meta("a", "Revue du parser", Some("C:/work/app"));
    let docs = meta("b", "Docs", Some("C:/work/app"));
    let site = meta("c", "Site", Some("C:/work/site"));
    let chat = meta("d", "Idées", None);
    let mut proj = room(
        "r1",
        Room {
            projects: vec!["C:/work/app".into()],
            without: vec!["b".into()],
            off: vec!["a".into()],
            ..Room::default()
        },
    );
    proj.created = 1;
    let own = room(
        "r2",
        Room {
            with: vec!["c".into(), "d".into()],
            ..Room::default()
        },
    );
    let projects = Projects::default();
    let list = [&app, &docs, &site, &chat, &proj, &own];
    let in_room = |m: &Meta| room_of(&list, m, &projects).map(|r| r.id.as_str());
    assert_eq!(in_room(&app), Some("r1"));
    assert_eq!(in_room(&docs), None, "taken out of its project's room");
    assert_eq!(in_room(&site), Some("r2"));
    assert_eq!(in_room(&chat), Some("r2"), "put in a room without a folder");
    assert_eq!(in_room(&proj), None, "a room is in none");

    let found = members(&list, &proj, &projects);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].handle, "revue-du-parser");
    assert!(!found[0].on, "disconnected");
    let found = members(&list, &own, &projects);
    let names: Vec<&str> = found.iter().map(|m| m.handle.as_str()).collect();
    assert_eq!(names, ["site", "idées"]);
}

/// `@name` names a member by its short name (any case) or its id, once, never inside a word.
#[test]
fn mentions_name_members() {
    let a = meta("a1", "Revue du parser", None);
    let b = meta("b2", "Revue du parser", None);
    let c = meta("c3", "Docs", None);
    let list = [&a, &b, &c];
    let r = room(
        "r",
        Room {
            with: vec!["a1".into(), "b2".into(), "c3".into()],
            ..Room::default()
        },
    );
    let mut all = list.to_vec();
    all.push(&r);
    let found = members(&all, &r, &Projects::default());
    let names: Vec<&str> = found.iter().map(|m| m.handle.as_str()).collect();
    assert_eq!(names, ["revue-du-parser", "revue-du-parser-2", "docs"]);
    let named = |text: &str| -> Vec<String> {
        mentioned(text, &found)
            .iter()
            .map(|m| m.meta.id.clone())
            .collect()
    };
    assert_eq!(
        named("@Revue-du-parser-2, then @docs. And @docs again, @b2."),
        ["b2", "c3"]
    );
    assert_eq!(named("mail me at me@docs or @nobody"), Vec::<String>::new());
    assert_eq!(
        named("in code `@docs` or\n```\n@docs\n```\nnot, but @docs"),
        ["c3"]
    );
    assert_eq!(named("`@docs` only in code"), Vec::<String>::new());
    assert_eq!(handle_of("  !!  "), "chat");
}

/// A conversation a live branch was forked from is not a member: its branch takes its place
/// and its short name.
#[test]
fn a_branch_takes_its_parent_place() {
    let first = meta("a", "Fix parser", Some("C:/work/app"));
    let mut branch = meta("b", "Fix parser", Some("C:/work/app"));
    branch.created = 2;
    branch.parent = Some(crate::conversations::Parent {
        id: "a".into(),
        at: 3,
    });
    let r = room(
        "r",
        Room {
            projects: vec!["C:/work/app".into()],
            ..Room::default()
        },
    );
    let projects = Projects::default();
    let list = [&first, &branch, &r];
    let found = members(&list, &r, &projects);
    let ids: Vec<(&str, &str)> = found
        .iter()
        .map(|m| (m.meta.id.as_str(), m.handle.as_str()))
        .collect();
    assert_eq!(ids, [("b", "fix-parser")]);
}

/// A conversation another one started is in that one's room, whatever its folder: none before
/// that room is made (never its own project's), and its own project's when its launcher is in
/// no room. A loop of launchers ends.
#[test]
fn a_launched_conversation_is_in_its_launchers_room() {
    let launched = |id: &str, title: &str, by: &str| {
        let mut m = meta(id, title, Some("C:/work/carte"));
        m.launched_by = Some(by.into());
        m.created = 2;
        m
    };
    let lead = meta("lead", "Coordinateur", Some("C:/work/app"));
    let front = launched("front", "Front carte", "lead");
    let review = launched("review", "Revue carte", "front");
    let local = meta("local", "Carte", Some("C:/work/carte"));
    let loose = meta("loose", "Sans dossier", None);
    let stray = launched("stray", "Front seul", "loose");
    let (ping, pong) = (
        launched("ping", "Ping", "pong"),
        launched("pong", "Pong", "ping"),
    );
    let carte = room(
        "r-carte",
        Room {
            projects: vec!["C:/work/carte".into()],
            ..Room::default()
        },
    );
    let projects = Projects::default();

    let before = [
        &lead, &front, &review, &local, &loose, &stray, &ping, &pong, &carte,
    ];
    let in_room = |m: &Meta| room_of(&before, m, &projects).map(|r| r.id.as_str());
    assert_eq!(in_room(&front), None, "its launcher's room is not made yet");
    assert!(
        has_room(&before, &front, &projects),
        "its first post makes it"
    );
    assert_eq!(in_room(&local), Some("r-carte"));
    assert_eq!(
        in_room(&stray),
        Some("r-carte"),
        "its launcher is in no room"
    );
    assert_eq!(in_room(&ping), Some("r-carte"), "a loop of launchers ends");

    let app = room(
        "r-app",
        Room {
            projects: vec!["C:/work/app".into()],
            without: vec!["review".into()],
            ..Room::default()
        },
    );
    let after = [&lead, &front, &review, &local, &carte, &app];
    let in_room = |m: &Meta| room_of(&after, m, &projects).map(|r| r.id.as_str());
    assert_eq!(in_room(&front), Some("r-app"));
    assert_eq!(in_room(&review), None, "taken out of its launcher's room");
    let names = |r: &Meta| -> Vec<String> {
        let found = members(&after, r, &projects);
        found.into_iter().map(|m| m.handle).collect()
    };
    assert_eq!(names(&app), ["coordinateur", "front-carte"]);
    assert_eq!(names(&carte), ["carte"]);

    // A branch of the launched conversation takes its place in its launcher's room.
    let mut cut = meta("cut", "Front carte", Some("C:/work/carte"));
    cut.created = 3;
    cut.parent = Some(crate::conversations::Parent {
        id: "front".into(),
        at: 1,
    });
    let branched = [&lead, &front, &cut, &local, &carte, &app];
    let ids = |r: &Meta| -> Vec<&str> {
        let found = members(&branched, r, &projects);
        found.into_iter().map(|m| m.meta.id.as_str()).collect()
    };
    assert_eq!(ids(&app), ["lead", "cut"]);
    assert_eq!(ids(&carte), ["local"]);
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

/// Renamed, a member is still reached by the short name it had, and no other takes it.
#[test]
fn a_member_renamed_keeps_the_name_it_was_called_by() {
    let mut first = meta("a", "Worker", Some("C:/work/app"));
    let second = meta("b", "Worker", Some("C:/work/app"));
    let projects = Projects::default();
    let salon = room(
        "r",
        Room {
            projects: vec!["C:/work/app".into()],
            ..Room::default()
        },
    );
    first.title = "Parser".into();
    first.known_as = vec!["worker".into()];
    let list = [&first, &second, &salon];
    let found = members(&list, &salon, &projects);
    let names: Vec<&str> = found.iter().map(|m| m.handle.as_str()).collect();
    assert_eq!(names, ["parser", "worker-2"]);
    let reached = |text: &str| -> Vec<&str> {
        let named = mentioned(text, &found);
        named.iter().map(|m| m.meta.id.as_str()).collect()
    };
    assert_eq!(reached("@worker look"), ["a"]);
    assert_eq!(reached("@parser and @worker-2"), ["a", "b"]);
    assert_eq!(
        handle_in_room(&list, &second, &projects).unwrap(),
        "worker-2"
    );
}
