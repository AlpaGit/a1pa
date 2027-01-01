use alpaa_core::Approval;
use alpaa_memory::NewMsg;
use serde_json::{Value, json};

use super::*;
use crate::config::Paths;
use crate::conversations::{Meta, Parent, RENAME_CHAT, Titled};

fn engine() -> (tokio::runtime::Runtime, tempfile::TempDir, Engine) {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (e, _rx) = Engine::start_on(
        rt.handle().clone(),
        crate::Options {
            paths: Paths::in_dir(dir.path()),
            factory: Arc::new(|_, _| None),
            pricer: Arc::new(|_, _| 0),
        },
    );
    e.tests_without_search_index();
    (rt, dir, e)
}

/// One that wrote to a conversation at work waits for nothing: its goal is reviewed, and what
/// that conversation asks its user is not its business, unless it asked for the turn's end.
#[test]
fn only_the_one_told_of_a_turns_end_waits_for_it() {
    let (rt, _dir, e) = engine();
    let (from, to) = (e.create().id, e.create().id);
    let chat = rt.block_on(e.inner.chat(&to)).unwrap();
    chat.st.lock().busy = true;
    let approval = Approval {
        id: "p".into(),
        need: alpaa_core::Need::Command,
        tool: "Bash".into(),
        what: "ls".into(),
        why: None,
        input: serde_json::Value::Null,
        covers: Default::default(),
    };
    let mail = || e.inner.convs.lock().get(&from).unwrap().mail.len();
    for done in [false, true] {
        let (_, told) = e.inner.mail_chat(&from, &to, "A question", done).unwrap();
        assert_eq!(told, done);
        assert_eq!(e.inner.awaits_reports(&from), done);
        e.inner.approval_asked(&to, &approval);
        assert_eq!(mail(), usize::from(done));
    }
    chat.st.lock().busy = false;
    e.shutdown();
}

/// A question on its way to one at rest will be told its end: its writer's goal waits for it.
/// What another conversation reports in the same call hides it from no one.
#[test]
fn each_question_of_a_call_waits_for_its_end() {
    let (rt, _dir, e) = engine();
    tests_quiet(std::time::Duration::from_secs(3_600));
    let (from, to) = (e.create().id, e.create().id);
    let (_, told) = e.inner.mail_chat(&from, &to, "A question", false).unwrap();
    assert!(told && e.inner.awaits_reports(&from));
    assert_eq!(e.inner.convs.lock().get(&to).unwrap().answer_to, [""; 0]);

    let question = e.inner.convs.lock().get(&to).unwrap().mail[0].text.clone();
    let report = prompt::finished("C", "0123", "Done.");
    let chat = rt.block_on(e.inner.chat(&to)).unwrap();
    let logged = [report, question].map(|t| NewMsg::new(Kind::Work, t));
    chat.mem.push(logged.into()).unwrap();
    e.inner.asked_in(&chat, &[(0, 1), (1, 2)]);
    assert_eq!(e.inner.convs.lock().get(&to).unwrap().answer_to, [from]);
    e.shutdown();
}

/// A message no turn read opens one, whose end its writer is told; a branch that answers it
/// again tells no one.
#[test]
fn a_branch_that_answers_a_question_again_reports_to_no_one() {
    let (rt, _dir, e) = engine();
    let (from, to) = (e.create().id, e.create().id);
    let chat = rt.block_on(e.inner.chat(&to)).unwrap();
    let text = prompt::wrote("A", &from, prompt::ASKS, "A question");
    chat.mem.push(vec![NewMsg::new(Kind::Work, text)]).unwrap();
    let parent = Parent {
        id: to.clone(),
        at: 1,
    };
    let branch = e
        .inner
        .convs
        .lock()
        .create(None, Some(parent), "B".into(), Vec::new())
        .id;
    let again = rt.block_on(e.inner.chat(&branch)).unwrap();
    e.inner.asked_in(&again, &[(0, 1)]);
    e.inner.asked_in(&chat, &[(0, 1)]);
    let asked = |id: &str| e.inner.convs.lock().get(id).unwrap().answer_to.clone();
    assert_eq!(asked(&branch), [""; 0]);
    assert_eq!(asked(&to), [from]);
    e.shutdown();
}

/// What the agent of `caller` is answered when it calls `rename_chat`.
fn rename(rt: &tokio::runtime::Runtime, e: &Engine, caller: &str, input: Value) -> String {
    rt.block_on(e.inner.subchat_tool(caller, prompt::RENAME, &input))
}

fn title(e: &Engine, id: &str) -> String {
    e.inner.convs.lock().get(id).unwrap().title.clone()
}

/// An agent renames its own conversation, its branches with it, and those its sub-agents work
/// in, however deep; never the one that started it, nor any other.
#[test]
fn an_agent_renames_its_own_and_its_sub_agents_conversations_only() {
    let (rt, _dir, e) = engine();
    let [parent, own, child, below, other] = [(); 5].map(|()| e.create().id);
    let branch = {
        let mut convs = e.inner.convs.lock();
        for (id, by) in [(&own, &parent), (&child, &own), (&below, &child)] {
            convs.update(id, |m| m.launched_by = Some(by.clone()));
        }
        let from = Parent {
            id: own.clone(),
            at: 0,
        };
        convs.create(None, Some(from), String::new(), Vec::new()).id
    };
    // An em dash, as a model writes it, between two words.
    let dash = char::from_u32(0x2014).unwrap();
    let messy = format!(" Le  parseur\nde {dash} tables. ");
    let said = rename(&rt, &e, &own, json!({ "title": messy }));
    assert_eq!(
        said,
        format!("Chat {own} is now called \"Le parseur de, tables\".")
    );
    assert_eq!(title(&e, &branch), "Le parseur de, tables");
    for id in [&child, &below] {
        rename(&rt, &e, &own, json!({ "title": "Tests", "id": id }));
        assert_eq!(title(&e, id), "Tests");
    }
    for id in [&parent, &other] {
        let said = rename(
            &rt,
            &e,
            &own,
            json!({ "title": "Mine", "id": id, "asked": true }),
        );
        assert_eq!(said, prompt::NOT_YOURS);
        assert_eq!(title(&e, id), "");
    }
    // Nothing, or the same: nothing changes.
    let before = title(&e, &own);
    rename(&rt, &e, &own, json!({ "title": " \n" }));
    let said = rename(&rt, &e, &own, json!({ "title": before }));
    assert!(said.starts_with("It is already called"), "{said}");
    assert_eq!(title(&e, &own), before);
    let long = "mot ".repeat(60);
    rename(&rt, &e, &own, json!({ "title": long }));
    assert_eq!(title(&e, &own).chars().count(), 79);
    e.shutdown();
}

/// The title the user wrote stays until they ask an agent for another, which is theirs too. In a
/// conversation of before that was kept, one that only they can have written is theirs.
#[test]
fn the_users_title_stays_unless_they_ask() {
    let (rt, _dir, e) = engine();
    let id = e.create().id;
    e.rename(&id, "Mon sujet".into());
    let said = rename(&rt, &e, &id, json!({ "title": "Autre" }));
    assert!(said.contains("The user called it \"Mon sujet\""), "{said}");
    assert_eq!(title(&e, &id), "Mon sujet");
    rename(&rt, &e, &id, json!({ "title": "Autre", "asked": true }));
    assert_eq!(title(&e, &id), "Autre");
    rename(&rt, &e, &id, json!({ "title": "Encore" }));
    assert_eq!(title(&e, &id), "Autre");

    let chat = rt.block_on(e.inner.chat(&id)).unwrap();
    let said = [(Kind::User, "Répare le parseur"), (Kind::Agent, "Fait.")];
    let said = said.map(|(k, t)| NewMsg::new(k, t));
    chat.mem.push(said.into()).unwrap();
    for (old, theirs) in [
        ("Répare le parseur", false),
        // As the title model writes them.
        ("Réparation du parseur", false),
        ("Le parseur, à finir cette semaine.", true),
    ] {
        let before = |m: &mut Meta| {
            (m.prompt, m.titled) = (RENAME_CHAT - 1, None);
            m.title = old.into();
        };
        e.inner.convs.lock().update(&id, before);
        rename(&rt, &e, &id, json!({ "title": "Nouveau" }));
        let now = title(&e, &id);
        assert_eq!(now, if theirs { old } else { "Nouveau" });
    }
    e.inner
        .convs
        .lock()
        .update(&id, |m| m.titled = Some(Titled::Agent));
    rename(&rt, &e, &id, json!({ "title": "Plus loin" }));
    assert_eq!(title(&e, &id), "Plus loin", "an agent's own is no user's");
    e.shutdown();
}
