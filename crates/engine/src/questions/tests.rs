use alpaa_core::{Answer, Choice, Kind, Question};
use serde_json::json;

use super::said::{Line, Said, read};
use super::{asks_user, prompt, waits_for_user};

fn question(text: &str, labels: &[&str], recommended: Option<usize>) -> Question {
    Question {
        head: String::new(),
        text: text.into(),
        context: String::new(),
        choices: labels
            .iter()
            .enumerate()
            .map(|(k, l)| Choice {
                label: (*l).into(),
                detail: String::new(),
                recommended: Some(k) == recommended,
            })
            .collect(),
        multi: false,
        blocks: false,
        secret: false,
        closed: false,
    }
}

/// A call of the tool reads its questions with the recommended choice first, the others in
/// their order; one with neither questions nor a next step answers how to call it.
#[test]
fn the_tool_reads_its_questions_with_the_recommended_choice_first() {
    let (qs, next) = prompt::read(&json!({
        "questions": [{
            "question": " Publish now? ",
            "context": "The build is green.",
            "options": [{"label": "Wait"}, {"label": "Publish", "recommended": true}, {"label": "Drop"}],
            "blocks": true,
            "multiple": true
        }, {"question": "Branch name?"}],
        "next": "run the tests"
    }))
    .unwrap();
    assert_eq!(qs[0].text, "Publish now?");
    let labels: Vec<&str> = qs[0].choices.iter().map(|c| c.label.as_str()).collect();
    assert_eq!(labels, ["Publish", "Wait", "Drop"]);
    assert!(qs[0].blocks && qs[0].multi);
    assert!(qs[1].choices.is_empty() && !qs[1].multi, "an open question");
    assert_eq!(next.as_deref(), Some("run the tests"));
    assert_eq!(prompt::read(&json!({})), Err(prompt::NOTHING));
    assert_eq!(
        prompt::read(&json!({"questions": [{"options": [{"label": "A"}]}]})),
        Err(prompt::NO_QUESTION)
    );
    // Only a next step: the chip alone.
    assert_eq!(
        prompt::read(&json!({"next": "deploy"})),
        Ok((Vec::new(), Some("deploy".to_string())))
    );
}

/// What the tool answers: an answer known now, else what the agent does meanwhile, by whether
/// the question blocks and whether it recommends a choice.
#[test]
fn the_tool_answers_what_to_do_meanwhile() {
    let blocks = Question {
        blocks: true,
        secret: false,
        closed: false,
        ..question("Publish?", &["Publish", "Wait"], Some(0))
    };
    let applied = question("Remove skin 1?", &["Remove", "Keep"], Some(0));
    let open = question("Name?", &[], None);
    let taken = question("Tabs?", &["Tabs", "Spaces"], Some(1));
    let said = prompt::answer(
        &[blocks, applied, open, taken],
        &[None, None, None, Some(Answer::Picked(vec![1]))],
        true,
    );
    let lines: Vec<&str> = said.lines().collect();
    assert_eq!(lines[0], "Asked 4 questions; their cards show to the user.");
    assert!(lines[1].starts_with("1. \"Publish?\": waits for the user's answer."));
    assert!(lines[2].contains("Apply your recommendation (Remove)"));
    assert!(lines[3].starts_with("3. \"Name?\": not answered yet. Go on with what does not"));
    assert_eq!(lines[4], "4. \"Tabs?\": the user's answer: Spaces.");
    assert!(lines[5].starts_with("Your next step shows"));
}

/// The user's message reads back as it was made: each answer, the user's own words told apart,
/// one that replaces an answer taken on its own; words holding blank lines stay whole.
#[test]
fn the_answers_message_reads_back_as_made() {
    let publish = question("Publish\nnow?", &["Publish", "Wait"], Some(0));
    let name = question("Branch name?", &[], None);
    let skin = question("Remove skin 1?", &["Remove", "Keep"], Some(0));
    let own = Answer::Own("feature/x\n\nand then 2. main".into());
    let text = prompt::message(&[
        (&publish, &Answer::Picked(vec![0]), None),
        (&name, &own, None),
        (&skin, &Answer::Picked(vec![1]), Some("Remove")),
    ]);
    assert!(text.starts_with(prompt::ANSWERS));
    let Some(Said::Answers(lines)) = read(Kind::User, &text) else {
        panic!("{text}");
    };
    assert_eq!(
        lines,
        [
            Line {
                question: "Publish now?",
                answer: "Publish",
                own: false,
                was: None
            },
            Line {
                question: "Branch name?",
                answer: "feature/x\nand then 2. main",
                own: true,
                was: None
            },
            Line {
                question: "Remove skin 1?",
                answer: "Keep",
                own: false,
                was: Some("Remove")
            },
        ]
    );
    assert_eq!(
        read(Kind::User, &prompt::go_on(" deploy ")),
        Some(Said::GoOn("deploy"))
    );
    assert_eq!(read(Kind::Agent, &text), None, "the user's alone");
    assert_eq!(read(Kind::User, "Answers to your questions: none"), None);

    // A secret is never written in the message: a fixed sentence stands for it, shown hidden.
    let token = Question {
        secret: true,
        ..question("Registry token?", &[], None)
    };
    let text = prompt::message(&[(&token, &Answer::Own("npm_x".into()), Some("npm_old"))]);
    assert!(!text.contains("npm_"), "{text}");
    let said = read(Kind::User, &text).unwrap();
    let shown = super::said::shown(&said);
    assert!(
        shown.contains(super::said::decisions_hidden()) && !shown.contains("secret"),
        "{shown}"
    );
}

/// A conversation waits for the user while a question that blocks has no answer; any question
/// without an answer, blocking or not, asks the user.
#[test]
fn a_question_that_blocks_makes_the_conversation_wait() {
    let mut m = crate::conversations::fresh("c".into(), None, None, String::new(), Vec::new());
    assert!(!waits_for_user(&m));
    assert!(!asks_user(&m));
    let q = Question {
        blocks: false,
        secret: false,
        closed: false,
        ..question("Publish?", &["Publish"], None)
    };
    m.questions.push(super::Set {
        n: 1,
        cli: false,
        from_cli: false,
        questions: vec![super::Asked {
            question: q,
            answer: None,
            was: None,
        }],
        next: None,
        from: None,
    });
    assert!(!waits_for_user(&m), "the agent went on");
    assert!(asks_user(&m), "the decision is still the user's");
    m.questions[0].questions[0].question.blocks = true;
    assert!(waits_for_user(&m));
    m.questions[0].questions[0].answer = Some(super::Taken {
        answer: Answer::Picked(vec![0]),
        auto: false,
        told: false,
    });
    assert!(!waits_for_user(&m));
    assert!(!asks_user(&m));
}

/// Own words with a blank line and what looks like the next answer stay one answer, for the
/// model as for the interfaces; their Markdown marks show as written.
#[test]
fn own_words_stay_one_answer() {
    let q1 = question("Which branch?", &["main"], None);
    let q2 = question("Publish?", &["Publish"], None);
    let own = Answer::Own("Two options:\n\n2. drop it\n3. keep **it**".into());
    let pick = Answer::Picked(vec![0]);
    let text = super::prompt::message(&[(&q1, &own, None), (&q2, &pick, None)]);
    let Some(super::said::Said::Answers(lines)) = super::said::read(Kind::User, &text) else {
        panic!("read back: {text}");
    };
    assert_eq!(lines.len(), 2, "{text}");
    assert_eq!(lines[1].answer, "Publish");
    assert!(lines[0].own && lines[0].answer.contains("2. drop it"));
    let shown = super::said::shown(&super::said::Said::Answers(lines));
    assert!(shown.contains("keep \\*\\*it\\*\\*"), "{shown}");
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
    for (name, fr, en) in super::said::WORDS {
        assert_eq!(holes(fr), holes(en), "{name}");
    }
}
