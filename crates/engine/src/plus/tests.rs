use std::path::{Path, PathBuf};

use alpaa_core::Mode;

use super::context::{Shape, file};
use super::folders::{chip, chosen, recent, restored, typed};
use super::*;
use crate::conversations::Meta;
use crate::lang::Lang;

/// Only what applies: the editor where an editor can be read, another conversation's context
/// where there is one, Plan where the agent works in it; files, folders and the goal always.
#[test]
fn the_menu_shows_only_what_applies() {
    assert_eq!(
        entries(Facts::default()),
        [Entry::Files, Entry::Folder, Entry::Goal]
    );
    let all = Facts {
        editor: true,
        others: true,
        plan: true,
    };
    assert_eq!(
        entries(all),
        [
            Entry::Files,
            Entry::Editor,
            Entry::Context,
            Entry::Folder,
            Entry::Goal,
            Entry::Plan
        ]
    );
    let phone = Facts {
        editor: false,
        ..all
    };
    assert!(!entries(phone).contains(&Entry::Editor));
}

fn meta(id: &str, updated: i64, folders: &[&str], trashed: bool) -> Meta {
    let mut m: Meta = serde_json::from_value(serde_json::json!({
        "id": id, "created": 1, "updated": updated,
    }))
    .expect("a meta");
    m.folders = folders.iter().map(PathBuf::from).collect();
    m.trashed = trashed.then_some(5);
    m
}

/// The other conversations' folders, the most recently active first, then those a CLI worked
/// in, each once, the conversation's own and the trash's left out.
#[test]
fn recent_folders_come_from_the_list_newest_first() {
    let list = [
        meta("a", 10, &["D:/old"], false),
        meta("b", 30, &["D:/app", "D:/lib"], false),
        meta("c", 20, &["D:/app", "D:/site"], false),
        meta("d", 40, &["D:/gone"], true),
    ];
    let linked = [PathBuf::from("D:/lib")];
    let worked = [PathBuf::from("D:/site"), PathBuf::from("D:/cli")];
    let got = recent(&list, &linked, &worked);
    let want: Vec<PathBuf> = ["D:/app", "D:/site", "D:/old", "D:/cli"]
        .into_iter()
        .map(PathBuf::from)
        .collect();
    assert_eq!(got, want);
}

/// The chip names the first folder, counts the others, and says when there is none; choosing
/// puts a folder first and keeps the others once.
#[test]
fn the_chip_names_the_first_folder_and_counts_the_others() {
    crate::lang::set(Lang::En);
    assert_eq!(chip(&[]), ("No folder".to_string(), None));
    let two = [PathBuf::from("D:/work/app"), PathBuf::from("D:/work/lib")];
    assert_eq!(chip(&two), ("app".to_string(), Some("+1".to_string())));
    let two = [PathBuf::from("D:/app"), PathBuf::from("D:/lib")];
    assert_eq!(
        chosen(&two, PathBuf::from("D:/site")),
        [PathBuf::from("D:/site"), PathBuf::from("D:/lib")]
    );
    assert_eq!(
        chosen(&two, PathBuf::from("D:/lib")),
        [PathBuf::from("D:/lib"), PathBuf::from("D:/app")],
        "one of its own comes first, none dropped"
    );
}

/// The context's file: named after the conversation and its form, its memory's lines under a
/// head the model reads; nothing when the memory says nothing.
#[test]
fn a_conversations_context_is_a_named_text_file() {
    crate::lang::set(Lang::En);
    assert_eq!(file(Shape::Points, "Plan", &[]), None);
    let lines = ["first summary".to_string(), "second summary".to_string()];
    let taken = file(Shape::Points, "Migration plan", &lines).expect("a file");
    assert_eq!(taken.name, "Migration plan, key points.md");
    assert!(
        taken
            .text
            .starts_with("Key points of the conversation \"Migration plan\"")
    );
    assert!(taken.text.ends_with("first summary\nsecond summary\n"));
    let view = file(Shape::View, "", &lines).expect("a file");
    assert_eq!(view.name, "Untitled conversation, view.md");
}

fn titled(id: &str, title: &str, updated: i64, trashed: bool) -> Meta {
    let mut m = meta(id, updated, &[], trashed);
    m.title = title.to_string();
    m
}

/// The conversations offered: found by every word typed, case and accents aside, the most recent
/// first; never the one written in, the trash or one not named yet.
#[test]
fn the_other_conversations_are_found_by_their_words_newest_first() {
    let list = [
        titled("a", "Plan de migration", 10, false),
        titled("b", "Migration de la base", 30, false),
        titled("c", "Écrire le plan", 20, false),
        titled("d", "Plan perdu", 40, true),
        titled("e", "", 50, false),
        titled("here", "Plan d'ici", 60, false),
    ];
    let ids = |found: Vec<&Meta>| found.iter().map(|m| m.id.clone()).collect::<Vec<_>>();
    use super::context::others;
    assert_eq!(ids(others(&list, Some("here"), "", 9)), ["b", "c", "a"]);
    assert_eq!(ids(others(&list, Some("here"), "PLAN", 9)), ["c", "a"]);
    assert_eq!(ids(others(&list, Some("here"), "ecrire plan", 9)), ["c"]);
    assert_eq!(ids(others(&list, None, "plan", 1)), ["here"]);
}

/// `@` at the start of a word offers the conversations found by what follows it; an address's
/// `@`, a space after it or another line do not, nor a mention made: its key points joined, or
/// words written after a whole title that no longer one begins.
#[test]
fn an_at_offers_conversations_until_one_is_named_whole() {
    use super::mention::{At, at, offered, written};
    crate::lang::set(Lang::En);
    let list = [
        titled("a", "Plan de migration", 10, false),
        titled("b", "Plan", 30, false),
        titled("c", "Recettes", 20, false),
        titled("d", "Cœur du système", 5, false),
        titled("e", "   ", 40, false),
    ];
    let offer = |text: &str, caret: usize, joined: &[&str]| {
        offered(&list, None, text, caret, joined).map(|o| {
            let ids: Vec<&str> = o.found.iter().map(|m| m.id.as_str()).collect();
            (ids.join(" "), o.replaced)
        })
    };
    let ids = |text: &str, joined: &[&str]| offer(text, text.len(), joined).map(|(ids, _)| ids);
    assert_eq!(ids("Vois @", &[]).as_deref(), Some("b c a d"));
    assert_eq!(ids("@plan", &[]).as_deref(), Some("b a"));
    assert_eq!(
        ids("@coeur", &[]).as_deref(),
        Some("d"),
        "a ligature spelled out"
    );
    assert_eq!(
        ids("@plan de", &[]).as_deref(),
        Some("a"),
        "a longer title typed"
    );
    assert_eq!(
        ids("@Plan ", &[]).as_deref(),
        Some("b a"),
        "a longer title may follow"
    );
    // "Plan" picked: its key points joined, the list stays away, the text put back too.
    let plan = ["Plan, key points.md"];
    assert_eq!(ids("@Plan ", &plan), None);
    assert_eq!(ids("@Plan", &plan), None);
    assert_eq!(ids("@Plan de", &plan), None, "words written after it");
    assert_eq!(ids("@Recettes ", &[]), None, "named whole, no longer title");
    assert_eq!(
        ids("@Plan de migration ensuite", &[]),
        None,
        "words no title holds"
    );
    assert_eq!(ids("mail a@plan", &[]), None, "an address");
    assert_eq!(ids("@ plan", &[]), None, "a space after it");
    assert_eq!(ids("@plan\nla suite", &[]), None, "another line");
    // A pick replaces the word the caret is in, or a whole title written after the `@`.
    assert_eq!(offer("@Plan et", 4, &[]).map(|o| o.1), Some(0..5));
    assert_eq!(
        offer("@Plan de migration et", 4, &[]).map(|o| o.1),
        Some(0..18)
    );
    assert_eq!(
        at("voir @pl et", 8),
        Some(At {
            start: 5,
            end: 8,
            query: "pl"
        }),
        "read up to the caret"
    );
    assert_eq!(written("Plan ", ""), "@Plan ");
    assert_eq!(
        written("Plan", " et"),
        "@Plan",
        "the field's own space kept"
    );
}
#[test]
fn both_languages_carry_the_same_placeholders() {
    let holes = |s: &str| {
        let mut v: Vec<String> = s
            .split('{')
            .skip(1)
            .filter_map(|p| p.split_once('}').map(|(h, _)| h.to_string()))
            .collect();
        v.sort();
        v
    };
    for (name, fr, en) in said::WORDS {
        assert_eq!(holes(fr), holes(en), "{name}");
    }
}

/// Turning Plan off goes back to the mode the conversation had, not to the settings' (a
/// Supervised conversation never lands in full access that way); one put in Plan elsewhere goes
/// back to the settings'.
#[test]
fn plan_turned_off_goes_back_to_the_mode_before_it() {
    let mut before = BeforePlan::default();
    before.note("a", Some(Mode::Supervised), Some(Mode::Plan));
    before.note("a", Some(Mode::Plan), Some(Mode::Plan));
    assert_eq!(before.back("a"), Some(Mode::Supervised));
    before.note("b", None, Some(Mode::Plan));
    assert_eq!(before.back("b"), None, "as the settings say");
    before.note("a", Some(Mode::Plan), Some(Mode::Edits));
    assert_eq!(before.back("a"), None, "left by another way: forgotten");
    assert_eq!(before.back("c"), None, "never seen");
}

/// An Undo puts the folder back where it was, in the list as it is now: what was added
/// meanwhile stays, and the folder that took its place leaves only while it is still first.
#[test]
fn undo_puts_a_folder_back_in_the_list_as_it_is_now() {
    let p = |s: &str| PathBuf::from(s);
    let before = [p("/a"), p("/b"), p("/c")];
    // Untied, then another added meanwhile.
    let now = [p("/a"), p("/c"), p("/d")];
    assert_eq!(
        restored(&now, &before, Path::new("/b"), None),
        [p("/a"), p("/b"), p("/c"), p("/d")]
    );
    // Replaced by /x, which is still first.
    let now = [p("/x"), p("/b"), p("/c")];
    assert_eq!(
        restored(&now, &before, Path::new("/a"), Some(Path::new("/x"))),
        [p("/a"), p("/b"), p("/c")]
    );
    // Replaced by /x, then /y chosen in its place: /x is no longer first, /y stays.
    let now = [p("/y"), p("/x"), p("/b")];
    assert_eq!(
        restored(&now, &before, Path::new("/a"), Some(Path::new("/x"))),
        [p("/a"), p("/y"), p("/x"), p("/b")]
    );
    // Already back (another interface): nothing doubles.
    assert_eq!(restored(&before, &before, Path::new("/b"), None), before);
}

/// A folder typed: the home folder for `~`, a relative path from where the terminal runs.
#[test]
fn a_typed_folder_is_made_whole() {
    let home = std::env::temp_dir().join("home");
    let cwd = std::env::temp_dir().join("work");
    assert_eq!(typed("  ", Some(&home), &cwd), None);
    assert_eq!(typed("~", Some(&home), &cwd), Some(home.clone()));
    assert_eq!(typed("~/src", Some(&home), &cwd), Some(home.join("src")));
    assert_eq!(typed("shop", Some(&home), &cwd), Some(cwd.join("shop")));
    assert_eq!(
        typed("~x", Some(&home), &cwd),
        Some(cwd.join("~x")),
        "a name, not a home"
    );
    let whole = std::env::temp_dir().join("abs");
    let text = whole.to_string_lossy().into_owned();
    assert_eq!(typed(&text, Some(&home), &cwd), Some(whole));
}
