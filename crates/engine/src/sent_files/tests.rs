use super::*;

/// Words typed by the user stay words: a block with a language, one followed by more words, a
/// block under a label that is no file's name (an error pasted after a few words), a fence left
/// open, a note of another shape; only what ends the message in a file's shape is a file.
#[test]
fn only_the_files_that_end_a_message_are_files() {
    for typed in [
        "plain words",
        "main.rs:\n```rust\nfn main() {}\n```",
        "Error:\n```\ntrace\n```\n\nwhat does it mean?",
        "I get this error:\n```\npanic\n```",
        "Voici le log :\n```\nline\n```",
        "Error:\n```\npanic\n```",
        "v1.2 release notes:\n```\nnotes\n```",
        "notes:\n```\nnever closed",
        "[a link] and words",
        "[file x.pdf, 12 B, kept at somewhere]",
        "[file x.pdf, twelve, kept at files/0123456789abcdef0123456789abcdef.pdf]",
        "words\nname:\n```\nnot after a blank line\n```",
    ] {
        assert_eq!(split(typed), None, "{typed:?}");
    }
    let text = "see\n\n\nlog.txt:\n````\na ``` b\n````";
    let shown = split(text).unwrap();
    assert_eq!(&text[..shown.words], "see\n");
    assert_eq!(&text[shown.files[0].name.clone()], "log.txt");
    assert_eq!(shown.files[0].kind, SentKind::Text(20..27));
    assert_eq!(&text[20..27], "a ``` b");
    for name in [
        "My notes.txt",
        ".env",
        "src/main.rs:12-18",
        "lib.rs:3",
        r"C:\w\a.rs",
    ] {
        let text = format!("{name}:\n```\nx\n```");
        assert!(split(&text).is_some(), "{name}");
    }
}

/// A fence marked as a joined file's is a file under any name, one without an extension too; a
/// fence with another word after it (a language) stays words.
#[test]
fn a_marked_fence_is_a_file_whatever_its_name() {
    for name in ["Makefile", "LICENSE", "Error", "Voici le log "] {
        let text = format!("see\n\n{name}:\n```file\nall:\n```");
        let shown = split(&text).unwrap();
        assert_eq!(&text[..shown.words], "see");
        assert_eq!(&text[shown.files[0].name.clone()], name);
        let SentKind::Text(words) = shown.files[0].kind.clone() else {
            panic!("{name}: no text file");
        };
        assert_eq!(&text[words], "all:");
    }
    assert_eq!(split("Makefile:\n```files\nall:\n```"), None);
    assert_eq!(split("Makefile:\n```\nall:\n```"), None);
}
