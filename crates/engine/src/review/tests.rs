//! The review's rule: which turn is reviewed, what the reviewer reads, and how its findings are
//! counted.

use alpaa_core::Kind;

use super::*;

fn turn(messages: &[(Kind, &str)]) -> Option<Turn> {
    // The conversation "rev" is a reviewer.
    turn_of(
        messages.iter().map(|(k, t)| (*k, t.to_string())).collect(),
        |id| id == "rev",
    )
}

const EDIT: &str = r#"Edit {"file_path":"src/a.rs","old_string":"a","new_string":"b"}"#;
const EDITED: &str = "The file src/a.rs has been updated.";

#[test]
fn python_execution_uses_the_users_existing_review_preference() {
    let executed = turn(&[
        (Kind::User, "Change the file with Python."),
        (
            Kind::Tool,
            r#"python {"code":"from pathlib import Path; Path('a.txt').write_text('done')"}"#,
        ),
        (Kind::Echo, "4"),
        (Kind::Agent, "Written."),
    ]);
    assert!(wanted(true, false, false, executed.as_ref()));
    assert!(!wanted(false, false, false, executed.as_ref()));
}

/// A turn that changed a file or ran a command that does more than read is reviewed, whatever
/// opened it (the user, a wake-up, a child's report); one that only read or answered is not, nor
/// one whose change was refused, nor any turn a reviewer's report opened (its findings, a
/// failure), nor a child's, nor while the conversation's review is off.
#[test]
fn a_review_follows_a_turn_that_did_work() {
    let worked = turn(&[
        (Kind::User, "Fix the parser."),
        (Kind::Tool, EDIT),
        (Kind::Echo, EDITED),
        (Kind::Agent, "Fixed, the tests pass."),
    ]);
    assert!(wanted(true, false, false, worked.as_ref()));
    let ran = turn(&[
        (Kind::User, "Run the tests."),
        (Kind::Tool, r#"Bash {"command":"cargo test"}"#),
        (Kind::Echo, "test result: ok"),
        (Kind::Agent, "All pass."),
    ]);
    assert!(wanted(true, false, false, ran.as_ref()));
    for read in [
        r#"Read {"file_path":"src/a.rs"}"#,
        r#"Bash {"command":"rg parse src && git diff"}"#,
    ] {
        let t = turn(&[
            (Kind::User, "What does it do?"),
            (Kind::Tool, read),
            (Kind::Echo, "fn a() {}"),
            (Kind::Agent, "It parses."),
        ]);
        assert!(!wanted(true, false, false, t.as_ref()), "only read: {read}");
    }
    let refused = turn(&[
        (Kind::User, "Fix the parser."),
        (Kind::Tool, EDIT),
        (
            Kind::Echo,
            "error: The user doesn't want to proceed with this tool use.",
        ),
        (Kind::Agent, "Not changed."),
    ]);
    assert!(!wanted(true, false, false, refused.as_ref()), "refused");
    // A child's report, a wake-up: what they opened is reviewed as the user's would be.
    for opener in [
        "[Migration] Chat c3 finished its turn. Its last reply:\n\nThe schema moved.".to_string(),
        crate::wake::prompt::message(&crate::wake::Wake {
            name: "ci".into(),
            every: crate::wake::Every::Minutes(10),
            text: "Fix the CI.".into(),
            left: None,
            until: None,
            next: 0,
            waiting: false,
            late: false,
            paused: false,
        }),
    ] {
        let t = turn(&[
            (Kind::Work, opener.as_str()),
            (Kind::Tool, EDIT),
            (Kind::Echo, EDITED),
            (Kind::Agent, "Done."),
        ]);
        assert!(wanted(true, false, false, t.as_ref()), "{opener}");
    }
    let review =
        crate::subchats::prompt::reviewed("Review: Fix", "c2", "Sonnet 5.5", Some(1), "1. A test.");
    let failed =
        crate::subchats::prompt::failed("Review: Fix", "rev", crate::subchats::prompt::REFUSED);
    for opener in [review, failed] {
        let t = turn(&[
            (Kind::Work, opener.as_str()),
            (Kind::Tool, EDIT),
            (Kind::Echo, EDITED),
            (Kind::Agent, "Added the test."),
        ]);
        assert_eq!(t, None, "a reviewer's report opened it: {opener}");
    }
    assert!(!wanted(true, true, false, worked.as_ref()), "a child");
    assert!(!wanted(false, false, false, worked.as_ref()), "review off");
}

/// Results go to the calls in the order they were made: a refused edit beside a command that ran
/// stays refused, and the command keeps its own output.
#[test]
fn parallel_results_go_to_their_calls() {
    let t = turn(&[
        (Kind::User, "Fix and test."),
        (Kind::Tool, EDIT),
        (Kind::Tool, r#"Bash {"command":"cargo test"}"#),
        (
            Kind::Echo,
            "error: The user doesn't want to proceed with this tool use.",
        ),
        (Kind::Echo, "test result: ok"),
        (Kind::Agent, "Done."),
    ])
    .unwrap();
    let text = instruction(&t);
    assert!(!text.contains("src/a.rs (+1 -1)"), "refused: {text}");
    assert!(text.contains("cargo test\"}: test result: ok"), "{text}");
}

/// The reviewer reads what the turn was asked, the lines changed, the commands with the first and
/// last lines of their outcome and the reply's claims, never what the agent wrote along the way.
#[test]
fn the_reviewer_reads_the_request_the_changes_and_the_claims() {
    let t = turn(&[
        (Kind::User, "Make parse accept an empty input."),
        (
            Kind::Tool,
            r#"Edit {"file_path":"src/parse.rs","old_string":"Err(Empty)","new_string":"Ok(Ast::default())"}"#,
        ),
        (Kind::Echo, "The file src/parse.rs has been updated."),
        (Kind::Agent, "Let me run the tests now."),
        (Kind::Tool, r#"Bash {"command":"cargo test -p parse"}"#),
        (Kind::Echo, "Compiling parse\nrunning 3 tests\ntest result: ok. 3 passed"),
        (Kind::Agent, "Done: an empty input parses, the tests pass."),
    ])
    .unwrap();
    let text = instruction(&t);
    assert!(text.contains("user: Make parse accept an empty input."));
    assert!(text.contains("src/parse.rs (+1 -1)"), "{text}");
    assert!(text.contains("+Ok(Ast::default())"), "{text}");
    assert!(
        text.contains("Compiling parse [...] test result: ok. 3 passed"),
        "{text}"
    );
    assert!(text.contains("Done: an empty input parses, the tests pass."));
    assert!(!text.contains("Let me run the tests now."), "{text}");
    assert_eq!(t.named(), "Make parse accept an empty input.");
}

/// A review's findings are its numbered items at a line's start, a nested list and a code block
/// left out; a reply that begins "No findings" has none, whatever it lists after; a reply that
/// numbers none says no count. Its report reads back with its model and its count.
#[test]
fn a_reviews_findings_are_counted() {
    let two = "Two things:\n\n1. **parse.rs:12** A test is missing.\n   1. nested, not one\n```\n3. in code\n```\n2) The error is swallowed.";
    assert_eq!(findings(two), Some(2));
    assert_eq!(findings("No findings."), Some(0));
    assert_eq!(
        findings("**No findings.** I checked:\n1. the tests\n2. the diff"),
        Some(0)
    );
    assert_eq!(
        findings("### 1. Missing test\nText.\n### 2. Wrong error\nText."),
        Some(2)
    );
    assert_eq!(findings("It looks right to me."), None);
    assert_eq!(findings("2026. was a year"), None);
    for n in [Some(0), Some(1), Some(7), None] {
        let text =
            crate::subchats::prompt::reviewed("Review: Fix", "c2", "gpt-oss:20b, local", n, "x");
        let r = crate::subchats::said::read(Kind::Work, &text).unwrap();
        assert_eq!(
            (r.said, r.model, r.findings, r.body),
            (
                crate::subchats::said::Said::Reviewed,
                "gpt-oss:20b, local",
                n,
                "x"
            ),
            "{text}"
        );
    }
}

#[test]
fn both_languages_say_every_word_with_its_title() {
    for (name, fr, en) in super::ALL {
        assert!(fr.contains("{title}") && en.contains("{title}"), "{name}");
    }
}

/// A review's findings are addressed by a file change after its report, gone through, wherever
/// the report came in the turn; a command alone, a refused change, or a change decided before the
/// report reached the agent does not count, and a report counted once is not counted again.
#[tokio::test]
async fn a_reports_findings_are_addressed_by_a_change_after_it() {
    let report =
        |n| crate::subchats::prompt::reviewed("Fix", "c2", "Sonnet 5.5", Some(n), "1. A test.");
    let (_dir, mem) = crate::chat::native::tests::memory_of(&[
        (Kind::User, "Go on.".into()),
        (Kind::Tool, EDIT.into()),
        (Kind::Work, report(1)),
        (Kind::Echo, EDITED.into()),
        (Kind::Tool, r#"Bash {"command":"cargo test"}"#.into()),
        (Kind::Echo, "test result: ok".into()),
        (Kind::Agent, "Ran the tests.".into()),
        (Kind::Work, report(2)),
        (Kind::Tool, EDIT.into()),
        (
            Kind::Echo,
            "error: The user doesn't want to proceed with this tool use.".into(),
        ),
        (Kind::Tool, EDIT.into()),
        (Kind::Echo, EDITED.into()),
        (Kind::Agent, "Added the test.".into()),
    ]);
    let end = mem.count();
    // The first report's finding: only an edit decided before it, then a command. The second's
    // two: a refused edit, then one gone through, which addresses both reports' findings.
    assert_eq!(super::turn::addressed(&mem, 0, end, None), (3, Some(7)));
    assert_eq!(
        super::turn::addressed(&mem, 0, end, Some(7)),
        (0, None),
        "counted once"
    );
    // Only up to the first report's command: nothing addressed, its finding left to count.
    assert_eq!(super::turn::addressed(&mem, 0, 7, None), (0, None));
}
