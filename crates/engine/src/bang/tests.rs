use std::path::Path;

use super::prompt::{Ended, Ran, read, report};
use super::{Line, line};

#[test]
fn a_line_that_starts_with_one_bang_is_a_command_and_two_send_one() {
    assert_eq!(line("!git status"), Line::Command("git status"));
    assert_eq!(line("! npm test "), Line::Command("npm test"));
    assert_eq!(line("!cd web\nnpm test"), Line::Command("cd web\nnpm test"));
    assert_eq!(line("!!wow"), Line::Escaped("!wow"));
    assert_eq!(line("!"), Line::Text);
    assert_eq!(line("!  "), Line::Text);
    assert_eq!(line(" !ls"), Line::Text);
    assert_eq!(line("hello !ls"), Line::Text);
}

#[test]
fn a_report_reads_back_whatever_its_command_and_output_hold() {
    let dir = Path::new("/work/shop; old");
    let cases = [
        ("git status", Ended::Code(0), "On branch main\n"),
        (
            "npm test",
            Ended::Code(1),
            "1 failed\n```\nfence inside\n````",
        ),
        ("echo `date`", Ended::Stopped, ""),
        (
            "missing",
            Ended::Unstarted("The system cannot find the file specified"),
            "",
        ),
        ("kill -9 $$", Ended::NoCode, "partial"),
    ];
    for (command, ended, output) in cases {
        let text = report(dir, command, ended, output, None);
        let ran = read(&text).expect(&text);
        assert_eq!(
            Ran { output: "", ..ran },
            Ran {
                dir: "/work/shop; old",
                ended,
                command,
                output: "",
                kept: None,
                left_out: 0,
            },
            "{text}"
        );
        // The output's block holds the output as written, or nothing when it wrote nothing.
        match output.trim_end() {
            "" => assert_eq!(ran.output, ""),
            out => {
                let inner = ran.output.trim_matches('`').trim_matches('\n');
                assert_eq!(inner, out, "{text}");
            }
        }
    }
    // The system's words keep to one line and lose their own stop.
    let text = report(
        dir,
        "x",
        Ended::Unstarted("Access is denied.\r\nTry again."),
        "",
        None,
    );
    assert_eq!(
        read(&text).map(|r| r.ended),
        Some(Ended::Unstarted("Access is denied. Try again"))
    );
    assert_eq!(read("[Shell] something else"), None);
}

#[test]
fn a_long_output_keeps_its_head_and_its_end_and_counts_the_middle() {
    let mut kept = super::kept::Kept::default();
    let line = "0123456789".repeat(10) + "\n";
    for _ in 0..12_000 {
        kept.add(line.as_bytes());
    }
    kept.add(b"the last line");
    let (text, cut) = kept.text();
    assert!(cut);
    let cap = alpaa_memory::text::CAP;
    assert!(text.starts_with("0123456789"));
    assert!(
        text.ends_with("the last line"),
        "{}",
        &text[text.len() - 40..]
    );
    let total = 12_000 * line.len() + "the last line".len();
    let note = format!(
        "[... {} characters cut ...]",
        total - (cap / 2) - (cap / 2 - 64)
    );
    assert!(text.contains(&note), "{note}");
}

/// An output longer than its message keeps is kept whole in the store, named in the message and
/// read back from it; a short one leaves no file behind.
#[test]
fn a_cut_output_is_kept_whole_in_the_store_and_named() {
    let data = tempfile::tempdir().unwrap();
    let store = crate::files::Store::new(data.path());
    let mut kept = super::kept::Kept::spilling_to(store.scratch());
    let line = "0123456789".repeat(10) + "\n";
    for _ in 0..1_000 {
        kept.add(line.as_bytes());
    }
    let (output, cut) = kept.text();
    assert!(cut && output.chars().count() < 1_000 * line.len());
    let name = kept.keep(&store, cut).expect("kept");
    assert_eq!(name.left_out, 0);
    let whole = std::fs::read(data.path().join(&name.link)).unwrap();
    assert_eq!(whole, line.repeat(1_000).into_bytes());
    let text = report(
        Path::new("/w"),
        "make",
        Ended::Code(0),
        &output,
        Some((&name.link, 0)),
    );
    let ran = read(&text).expect(&text);
    assert_eq!(ran.kept, Some(name.link.as_str()));
    assert!(ran.output.trim_end().ends_with('`'), "{}", ran.output);
    // Nothing beside the kept file and its link: the scratch file went.
    let left = std::fs::read_dir(store.dir()).unwrap().count();
    assert_eq!(left, 2);
    let mut short = super::kept::Kept::spilling_to(store.scratch());
    short.add(b"ok\n");
    let (_, cut) = short.text();
    assert_eq!(short.keep(&store, cut), None);
    assert_eq!(std::fs::read_dir(store.dir()).unwrap().count(), 2);
}

/// Past its ceiling, a kept output holds its first bytes and its last, a line between them that
/// counts the middle, and the message says the bytes left out; under it, the file is the whole
/// output, its end read back from the ring in order.
#[test]
fn an_output_past_the_ceiling_keeps_its_start_and_its_end() {
    let data = tempfile::tempdir().unwrap();
    let store = crate::files::Store::new(data.path());
    // One byte past a multiple of the lines: the ring's oldest byte is not at its start, so its
    // end is read back around it.
    let each = 40_001;
    // Numbered lines, written in pieces that fall across the ring's edges.
    let all: String = (0..20_000).map(|n| format!("{n:07}\n")).collect();
    let fill = |kept: &mut super::kept::Kept, text: &str| {
        for piece in text.as_bytes().chunks(4_093) {
            kept.add(piece);
        }
    };
    let mut kept = super::kept::Kept::spilling_within(store.scratch(), each);
    fill(&mut kept, &all);
    let (output, cut) = kept.text();
    let stored = kept.keep(&store, cut).expect("kept");
    let left = all.len() as u64 - 2 * each;
    assert_eq!(stored.left_out, left);
    let mut want = all.as_bytes()[..each as usize].to_vec();
    want.extend(format!("\n[... {left} bytes left out ...]\n").into_bytes());
    want.extend(&all.as_bytes()[all.len() - each as usize..]);
    assert_eq!(std::fs::read(data.path().join(&stored.link)).unwrap(), want);
    let text = report(
        Path::new("/w"),
        "make",
        Ended::Code(0),
        &output,
        Some((&stored.link, stored.left_out)),
    );
    let ran = read(&text).expect(&text);
    assert_eq!((ran.kept, ran.left_out), (Some(stored.link.as_str()), left));
    // A count it never writes (another form, or 0): the line stays the output's.
    for odd in ["+12", "0"] {
        let other = text.replace(&format!("; {left} bytes"), &format!("; {odd} bytes"));
        assert_eq!(read(&other).expect(&other).kept, None, "{odd}");
    }
    // Neither the scratch file nor its ring stays beside the kept file and its link.
    assert_eq!(std::fs::read_dir(store.dir()).unwrap().count(), 2);
    // Named by its content: the store's id of what it holds.
    assert_eq!(
        stored.link,
        store.link(&store.put(&want).unwrap(), Some("txt"))
    );
    let some = &all[..70_000];
    let mut whole = super::kept::Kept::spilling_within(store.scratch(), each);
    fill(&mut whole, some);
    let (_, cut) = whole.text();
    let stored = whole.keep(&store, cut).expect("kept");
    assert_eq!(stored.left_out, 0);
    let file = std::fs::read(data.path().join(&stored.link)).unwrap();
    assert_eq!(file, some.as_bytes());
}

#[test]
fn the_words_have_the_same_holes_in_both_languages() {
    let holes = |s: &'static str| -> Vec<&'static str> {
        s.split('{')
            .skip(1)
            .filter_map(|p| p.split('}').next())
            .collect()
    };
    for (name, fr, en) in super::said::WORDS {
        assert_eq!(holes(fr), holes(en), "{name}");
    }
}

#[test]
fn a_hint_reads_the_line_as_it_is_sent() {
    let folder = Path::new("/work/shop");
    assert!(super::hint("\n\n!ls", false, Some(folder)).is_some());
    assert_eq!(super::hint("  !ls", false, Some(folder)), None);
    assert_eq!(super::hint("!ls", true, Some(folder)), None);
    assert!(super::hint("!ls", false, Some(Path::new("/"))).is_some_and(|h| h.ends_with('/')));
    // What went as a message comes back escaped: sent again, it goes the same way.
    assert_eq!(super::back_to_field("!wow".into()), "!!wow");
    assert_eq!(super::back_to_field("wow".into()), "wow");
}
