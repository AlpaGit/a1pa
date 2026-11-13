use super::*;

fn out(store: &Store, files: &[(&str, &[u8])]) -> Out {
    Out {
        text: "look".into(),
        files: files
            .iter()
            .map(|(name, bytes)| Attachment {
                id: store.put(bytes).unwrap(),
                name: name.to_string(),
            })
            .collect(),
    }
}

/// `for_model` with a reader of its own (the budget it takes is the test's to look at).
fn model(store: &Store, text: String, ids: &[ImageId], mut reader: Reader) -> Say {
    for_model(store, text, ids, &mut reader)
}

const SEES: Reader = Reader {
    vision: true,
    pdf_bytes: 0,
    pdf_pages: 0,
    tools: false,
    paths: false,
};

#[test]
fn images_are_logged_by_id_text_files_whole_and_other_files_by_name() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path());
    let png = b"\x89PNG\r\n\x1a\nrest";
    let o = out(
        &store,
        &[
            ("shot.png", png),
            ("notes.md", b"a ``` fence\nline two\n"),
            ("report.pdf", b"%PDF-1.7 ..."),
        ],
    );
    let (text, images) = compose(&store, &o);
    assert_eq!(images, vec![files::id_of(png)]);
    assert!(text.starts_with("look\n\nnotes.md:\n````file\na ``` fence\nline two\n````"));
    // A PDF: named from a1pa's data folder in the journal, with its extension (a link to
    // the kept file); on this machine's path in what a model gets.
    let hex = files::hex(&files::id_of(b"%PDF-1.7 ..."));
    assert!(text.ends_with(&format!("[file report.pdf, 12 B, kept at files/{hex}.pdf]")));
    assert_eq!(
        std::fs::read(dir.path().join("files").join(format!("{hex}.pdf"))).unwrap(),
        b"%PDF-1.7 ..."
    );
    let sent = model(&store, text, &images, SEES).text;
    let local = store.path(&hex).with_extension("pdf");
    assert!(
        sent.ends_with(&format!("kept at {}]", local.display())),
        "{sent}"
    );
    // Only files: the text starts with the first.
    let only = Out {
        text: String::new(),
        ..out(&store, &[("a.txt", b"hi")])
    };
    assert_eq!(compose(&store, &only).0, "a.txt:\n```file\nhi\n```");
}

#[test]
fn a_model_that_reads_no_image_gets_a_note_in_their_place() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path());
    let id = files::id_of(b"\x89PNG\r\n\x1a\nx");
    store.put(b"\x89PNG\r\n\x1a\nx").unwrap();
    let seen = model(&store, "hi".into(), &[id], SEES);
    assert_eq!(seen.imgs.len(), 1);
    assert_eq!(seen.imgs[0].mime, "image/png");
    let blind = model(&store, "hi".into(), &[id, id], Reader::default());
    assert!(blind.imgs.is_empty());
    assert_eq!(blind.text, format!("hi\n\n{}", unseen(2)));
    // In a conversation begun with them, each image goes with where it is kept on this
    // machine, for an agent to name it or open it; the journal's text stays as sent.
    let noted = model(
        &store,
        "hi".into(),
        &[id],
        Reader {
            paths: true,
            ..SEES
        },
    );
    let at = store.path(&files::hex(&id)).with_extension("png");
    assert_eq!(
        noted.text,
        format!("hi\n\n[image kept at {}]", at.display())
    );
    assert_eq!(noted.imgs.len(), 1);
}

#[test]
fn a_large_file_ending_in_blank_lines_or_spaces_is_still_named_by_its_path() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path());
    let agent = Reader {
        tools: true,
        ..SEES
    };
    for end in ["\n\n\n", "  \t", "\r\n\r\n", ""] {
        let big = format!("{}{end}", "x = 1\r\n".repeat(BY_PATH / 6));
        let logged = compose(&store, &out(&store, &[("a.txt", big.as_bytes())])).0;
        let sent = model(&store, logged, &[], agent).text;
        assert!(
            sent.starts_with("look\n\n[file a.txt, "),
            "{end:?}: {}",
            &sent[..40]
        );
    }
}

#[test]
fn a_large_text_file_goes_to_a_coding_agent_by_where_it_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path());
    let big = "fn main() {}\n".repeat(BY_PATH / 10);
    let o = out(
        &store,
        &[("main.rs", big.as_bytes()), ("small.txt", b"a few words\n")],
    );
    let logged = compose(&store, &o).0;
    // The journal keeps both whole.
    assert!(logged.contains(big.trim_end()));

    let agent = Reader {
        tools: true,
        ..SEES
    };
    let sent = model(&store, logged.clone(), &[], agent).text;
    let hex = files::hex(&files::id_of(big.as_bytes()));
    let at = store.path(&hex).with_extension("rs");
    assert!(
        sent.contains(&format!(
            "[file main.rs, {} KB, kept at {}]",
            big.len().div_ceil(1024),
            at.display()
        )),
        "{sent}"
    );
    assert!(!sent.contains("fn main() {}\nfn main"));
    assert!(
        sent.ends_with("small.txt:\n```file\na few words\n```"),
        "{sent}"
    );
    assert_eq!(std::fs::read_to_string(&at).unwrap(), big);

    // A model with no tools of its own, or a chat: whole, as the same text pasted.
    let chat = model(&store, logged.clone(), &[], SEES).text;
    assert!(chat.contains(big.trim_end()));
    // The same words typed by the user are no file: they stay as typed.
    let typed = format!("mine.rs:\n```\n{}\n```", "let x = 1;\n".repeat(BY_PATH / 8));
    assert_eq!(model(&store, typed.clone(), &[], agent).text, typed);
}

#[test]
fn a_pdf_goes_whole_to_a_model_that_reads_pdfs_within_its_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path());
    let a = b"%PDF-1.7 first".as_slice();
    let b = b"%PDF-1.7 second one".as_slice();
    let logged = compose(&store, &out(&store, &[("a.pdf", a), ("b.pdf", b)])).0;
    let reads = Reader {
        pdf_bytes: (a.len() + 1) as u64,
        pdf_pages: 100,
        ..SEES
    };
    let sent = model(&store, logged.clone(), &[], reads);
    // The first fits, the second waits for its note to be read.
    assert_eq!(sent.imgs.len(), 1);
    assert_eq!(sent.imgs[0].mime, PDF);
    assert_eq!(&sent.imgs[0].data[..], a);
    assert!(sent.text.contains("[file b.pdf, 19 B, kept at"));
    // The messages of one request share its budget: a second message finds it spent.
    let mut shared = reads;
    assert_eq!(
        for_model(&store, logged.clone(), &[], &mut shared)
            .imgs
            .len(),
        1
    );
    assert!(
        for_model(&store, logged.clone(), &[], &mut shared)
            .imgs
            .is_empty()
    );
    // A model that reads none, or a coding agent that opens them itself: named only.
    assert!(model(&store, logged.clone(), &[], SEES).imgs.is_empty());
    let agent = Reader {
        tools: true,
        ..reads
    };
    assert!(model(&store, logged, &[], agent).imgs.is_empty());
}

#[test]
fn a_pdf_named_in_capitals_still_goes_whole() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path());
    let pdf = b"%PDF-1.7 scanned".as_slice();
    let logged = compose(&store, &out(&store, &[("SCAN.PDF", pdf)])).0;
    let reads = Reader {
        pdf_bytes: 1 << 20,
        pdf_pages: 100,
        ..SEES
    };
    let sent = model(&store, logged, &[], reads);
    assert_eq!(sent.imgs.len(), 1);
    assert_eq!(&sent.imgs[0].data[..], pdf);
}

#[test]
fn a_pdf_past_the_pages_left_in_the_request_stays_named() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path());
    let pdf = b"%PDF-1.7 <</Type/Page>> <</Type/Page>> <</Type/Page>>".as_slice();
    let logged = compose(&store, &out(&store, &[("long.pdf", pdf)])).0;
    let mut two = Reader {
        pdf_bytes: 1 << 20,
        pdf_pages: 2,
        ..SEES
    };
    assert!(
        for_model(&store, logged.clone(), &[], &mut two)
            .imgs
            .is_empty()
    );
    let mut three = Reader {
        pdf_pages: 3,
        ..two
    };
    assert_eq!(for_model(&store, logged, &[], &mut three).imgs.len(), 1);
    assert_eq!(three.pdf_pages, 0);
}

#[test]
fn a_fence_the_user_left_open_hides_no_file_after_it() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path());
    let big = "x = 1\n".repeat(BY_PATH / 5);
    let logged = compose(&store, &out(&store, &[("big.py", big.as_bytes())])).0;
    let text = format!("Error:\n````\nunclosed trace\n\n{logged}");
    let agent = Reader {
        tools: true,
        ..SEES
    };
    let sent = model(&store, text, &[], agent).text;
    assert!(sent.contains("[file big.py, "), "{sent}");
    assert!(sent.starts_with("Error:\n````\nunclosed trace"));
}

/// What a message logs of its files reads back as its own words and its files, whatever their
/// sort, for the front ends to show as chips (`sent_files`).
#[test]
fn a_sent_message_reads_back_as_its_words_and_its_files() {
    use crate::sent_files::{SentKind, split};
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path());
    let mut o = out(
        &store,
        &[
            ("notes.md", b"a ``` fence\n\nline, two\n"),
            ("src/main.rs:12-18", b"fn main() {}"),
            ("empty.txt", b""),
            ("Makefile", b"all:\n\tcargo build\n"),
            ("report, final.pdf", b"%PDF-1.7 ..."),
        ],
    );
    o.text = "look\n".into();
    o.files.push(Attachment {
        id: "0".repeat(32),
        name: "gone.txt".into(),
    });
    let (text, _) = compose(&store, &o);
    let shown = split(&text).unwrap();
    assert_eq!(&text[..shown.words], "look\n");
    let read: Vec<(&str, String)> = shown
        .files
        .iter()
        .map(|f| {
            let what = match &f.kind {
                SentKind::Text(words) => format!("text {:?}", &text[words.clone()]),
                SentKind::Kept { size, at } => {
                    format!("kept {} {}", &text[size.clone()], &text[at.clone()])
                }
                SentKind::Lost => "lost".into(),
            };
            (&text[f.name.clone()], what)
        })
        .collect();
    let hex = files::hex(&files::id_of(b"%PDF-1.7 ..."));
    assert_eq!(
        read,
        vec![
            ("notes.md", r#"text "a ``` fence\n\nline, two""#.to_string()),
            ("src/main.rs:12-18", "text \"fn main() {}\"".to_string()),
            ("empty.txt", "text \"\"".to_string()),
            ("Makefile", r#"text "all:\n\tcargo build""#.to_string()),
            ("report, final.pdf", format!("kept 12 B files/{hex}.pdf")),
            ("gone.txt", "lost".to_string()),
        ]
    );
    // Files alone: no words of the user's.
    let only = Out {
        text: String::new(),
        ..out(&store, &[("a.txt", b"hi")])
    };
    let (text, _) = compose(&store, &only);
    assert_eq!(split(&text).map(|s| s.words), Some(0));
}

/// A sent message edited comes back as its words and its files as chips, the files found in the
/// store (or kept again from the words when the store has them no more); sent again unchanged,
/// it is the same message, images included.
#[test]
fn an_edited_message_comes_back_as_its_words_and_chips_and_goes_out_the_same() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path());
    let png = b"\x89PNG\r\n\x1a\nrest";
    let mut o = out(
        &store,
        &[
            ("shot.png", png),
            ("Makefile", b"all:\n\tcargo build\n"),
            ("main.rs:1-2", b"fn main() {}"),
            ("report.pdf", b"%PDF-1.7 ..."),
        ],
    );
    o.files.push(Attachment {
        id: LOST.into(),
        name: "gone.txt".into(),
    });
    let (text, images) = compose(&store, &o);
    let (words, chips) = edited(&store, &text, &images);
    assert_eq!(words, "look");
    let names: Vec<&str> = chips.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "image.png",
            "Makefile",
            "main.rs:1-2",
            "report.pdf",
            "gone.txt"
        ]
    );
    let again = Out {
        text: words.clone(),
        files: chips.clone(),
    };
    assert_eq!(compose(&store, &again), (text.clone(), images.clone()));
    // A text file the store has no more is kept again from its words.
    std::fs::remove_file(store.path(&chips[1].id)).unwrap();
    let (_, chips) = edited(&store, &text, &images);
    let again = Out {
        text: words,
        files: chips,
    };
    assert_eq!(compose(&store, &again).0, text);
}
