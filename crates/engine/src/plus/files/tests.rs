use super::read::{cut, lines_of, locate};
use super::*;

/// A range after a path names its lines, and is written back as typed; anything else stays
/// part of the path.
#[test]
fn a_range_names_lines() {
    assert_eq!(named("src/main.rs#20-45").lines, Some((20, 45)));
    assert_eq!(spelled("src/main.rs", Some((7, 7))), "src/main.rs#7");
    assert_eq!(spelled("src/main.rs", Some((20, 45))), "src/main.rs#20-45");
    assert_eq!(
        named("src/main.rs#7"),
        Named {
            path: "src/main.rs",
            lines: Some((7, 7))
        }
    );
    assert!(answers("sy", "sync#2"), "the start of what is typed");
    assert!(answers("sy", "sy#2-"), "a range being typed");
    assert_eq!(path_of("sy#"), "sy");
    assert_eq!(path_of("notes#todo"), "notes#todo");
    assert!(!answers("sync", "sy"), "longer than what is typed");
    assert!(!answers("sync.rs", "sync.rs "), "a mention made");
    assert_eq!(named("a.rs#9-3").lines, Some((3, 9)), "the other way round");
    for odd in ["notes#todo", "a.rs#0", "a.rs#"] {
        assert_eq!(
            named(odd),
            Named {
                path: odd,
                lines: None
            },
            "{odd}"
        );
    }
}

/// The kind of match comes first (the name typed whole, the path, letters in order), then a
/// name of this launch, then the points; what does not hold the letters is left out.
#[test]
fn the_kind_of_match_then_a_name_of_this_launch_come_first() {
    let list = |paths: &[&str]| {
        Arc::new(
            paths
                .iter()
                .map(|p| (p.to_string(), p.to_lowercase()))
                .collect::<Vec<_>>(),
        )
    };
    let lists = [list(&[
        "docs/main.md",
        "src/main.rs",
        "src/domain/mainline.rs",
        "crates/app/src/composer.rs",
        "crates/xapcs/src/x.rs",
    ])];
    let labels = labels(&[PathBuf::from("a")]);
    let paths = |typed: &str, named: &[&str]| -> Vec<String> {
        let named: Vec<String> = named.iter().map(|n| n.to_string()).collect();
        ranked(&lists, &labels, typed, &named, 9)
            .into_iter()
            .map(|r| r.2.to_string())
            .collect()
    };
    assert_eq!(paths("main.rs", &[])[0], "src/main.rs");
    assert_eq!(
        paths("main", &["src/domain/mainline.rs"])[0],
        "src/domain/mainline.rs",
        "a name of this launch first within its kind"
    );
    let acs = paths("acs", &[]);
    assert_eq!(
        acs[0], "crates/app/src/composer.rs",
        "letters that start parts"
    );
    assert!(paths("zz", &[]).is_empty());
    assert_eq!(paths("", &["docs/main.md"])[0], "docs/main.md");
}

/// Letter by letter, how well the letters fall comes before the date: `@mainrs` puts
/// `src/main.rs` first, before a newer file that only holds the letters; for the other kinds,
/// the newest first among equals.
#[tokio::test]
async fn letter_by_letter_the_best_match_comes_before_the_newest() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for (path, age) in [
        ("src/main.rs", 3_600),
        ("magazine/rules.txt", 0),
        ("a/notes.md", 3_600),
        ("b/notes.md", 0),
    ] {
        let at = root.join(path);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        let file = std::fs::File::create(&at).unwrap();
        let when = std::time::SystemTime::now() - Duration::from_secs(age);
        file.set_modified(when).unwrap();
    }
    let folders = [root.to_path_buf()];
    let first = |found: Vec<(String, String)>| found.into_iter().next().map(|f| f.0);
    assert_eq!(
        first(found(&folders, "mainrs", 9).await).as_deref(),
        Some("src/main.rs")
    );
    assert_eq!(
        first(found(&folders, "notes", 9).await).as_deref(),
        Some("b/notes.md"),
        "the newest among equal matches"
    );
}

/// Lines picked join under the path and the lines really there; a text past the most is cut
/// at a line's end, never inside a character; a path that leaves the folder joins nothing;
/// several folders are told apart by their labels.
#[tokio::test]
async fn a_file_joins_by_its_path_and_lines() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("src")).unwrap();
    std::fs::write(dir.path().join("src/main.rs"), "a\r\nb\nc\nd\n").unwrap();
    let folders = vec![dir.path().to_path_buf()];
    let got = clip(folders.clone(), "src/main.rs".into(), Some((2, 9))).await;
    assert_eq!(
        got,
        Some(Clip::Excerpt {
            name: "src/main.rs:2-4".into(),
            text: "b\nc\nd".into()
        })
    );
    // A range a client sent the other way round, or from 0: the same lines, from 1.
    let back = clip(folders.clone(), "src/main.rs".into(), Some((4, 2))).await;
    assert!(matches!(back, Some(Clip::Excerpt { name, .. }) if name == "src/main.rs:2-4"));
    let zero = clip(folders.clone(), "src/main.rs".into(), Some((0, 2))).await;
    assert!(matches!(zero, Some(Clip::Excerpt { name, .. }) if name == "src/main.rs:1-2"));
    let one = clip(folders.clone(), "src/main.rs".into(), Some((1, 1))).await;
    assert!(
        matches!(one, Some(Clip::Excerpt { name, text }) if name == "src/main.rs:1" && text == "a")
    );
    assert_eq!(
        clip(folders.clone(), "src/main.rs".into(), Some((9, 9))).await,
        None
    );
    assert_eq!(clip(folders.clone(), "../x".into(), None).await, None);
    // A line longer than the most is cut there; one after it waits.
    let long = format!("{}\nb\n", "x".repeat(MOST_BYTES + 10));
    let read = lines_of(std::io::Cursor::new(long.as_bytes()), 1, 2);
    assert!(read.is_some_and(|(last, text, more)| last == 1 && text.len() == MOST_BYTES && more));
    // A long text of two-byte letters, the most falling inside one.
    let long = format!("{}\n{}", "é".repeat(100), "é".repeat(MOST_BYTES));
    let kept = cut(long.into_bytes());
    assert!(!kept.contains('\u{FFFD}'), "no letter cut in two");
    // Lines ended the Windows way: no half of a line's end before the note.
    let crlf = "x\r\n".repeat(MOST_BYTES).into_bytes();
    assert!(!cut(crlf).contains("\r\n[... cut"));
    // A short line before one longer than the most: the most is kept, not the short line.
    let minified = format!("a\n{}", "x".repeat(MOST_BYTES * 2)).into_bytes();
    assert!(cut(minified).len() > MOST_BYTES);
    assert!(kept.starts_with('é') && kept.ends_with("[... cut: the file goes on]"));
    let two = [dir.path().join("src"), PathBuf::from("/elsewhere/src")];
    assert_eq!(
        labels(&two)[1],
        "/elsewhere/src",
        "a name two folders share"
    );
    assert_eq!(
        locate(&two, &format!("{}/main.rs", labels(&two)[0])),
        Some(dir.path().join("src").join("main.rs"))
    );
}
