//! A coding turn's steps, for the screenshots: files read and changed (one far from any folder,
//! its path long), a change refused, a search, a command run in the background (words written
//! while it ran, before its result), a message recalled; then a turn at work, its command still
//! running.

use alpaa_core::Kind;
use alpaa_memory::NewMsg;

use crate::Engine;

pub(super) fn steps(engine: &Engine) {
    let meta = engine.create();
    engine.rename(&meta.id, "Corriger le test qui échoue".into());
    // The calls as a coding agent logs them: its own names, their JSON input, then the result.
    let calls = [
        (
            r#"Read {"file_path":"src/parse.rs"}"#,
            Some("fn parse() {}"),
        ),
        (r#"Read {"file_path":"src/lib.rs"}"#, Some("mod parse;")),
        (r#"Grep {"pattern":"fn parse"}"#, Some("src/parse.rs:1")),
        (
            r#"Read {"file_path":"src/parse.rs"}"#,
            Some("fn parse() {}"),
        ),
        (
            r#"Edit {"file_path":"src/parse.rs","old_string":"pub fn parse(s: &str) -> Result<Ast> {\n    let first = s.chars().next().ok_or(Error::Empty)?;\n    read(first, s)\n}","new_string":"pub fn parse(s: &str) -> Result<Ast> {\n    let Some(first) = s.chars().next() else {\n        return Ok(Ast::default());\n    };\n    read(first, s)\n}"}"#,
            Some("The file src/parse.rs has been updated."),
        ),
        (
            r##"Write {"file_path":"tests/parse_empty.rs","content":"#[test]\nfn parse_empty() {\n    assert_eq!(parse(\"\").unwrap(), Ast::default());\n    assert_eq!(parse(\"   \").unwrap(), Ast::default(), \"spaces alone read as an empty input does, whatever their number, as the grammar's first rule says\");\n}"}"##,
            Some("File created successfully at: tests/parse_empty.rs"),
        ),
        (
            r#"Write {"file_path":"C:/Users/alpa/AppData/Roaming/parse-tools/profiles/default/settings.local.json","content":"{\n  \"strict\": true\n}"}"#,
            Some("File created successfully."),
        ),
        (
            r#"Edit {"file_path":"Cargo.toml","old_string":"edition = \"2021\"","new_string":"edition = \"2024\""}"#,
            Some("error: The user doesn't want to proceed with this tool use."),
        ),
        (
            r#"Bash {"command":"cargo test -p parse"}"#,
            Some("test result: ok"),
        ),
        (
            r#"recall {"id":3}"#,
            Some("3|tool: Read {\"file_path\":\"src/lib.rs\"}"),
        ),
    ];
    let mut msgs = vec![NewMsg::new(
        Kind::User,
        "Le test `parse_empty` échoue depuis hier : tu peux regarder ?",
    )];
    for (k, (call, result)) in calls.into_iter().enumerate() {
        // What it says along the way, once it has read: a turn folded hides it.
        if k == 4 {
            msgs.push(NewMsg::new(
                Kind::Agent,
                "`parse` refuse une entrée vide : je corrige, puis j'ajoute un test.",
            ));
        }
        msgs.push(NewMsg::new(Kind::Tool, call));
        // Words written while the tests ran in the background, logged before their result.
        if k == 8 {
            msgs.push(NewMsg::new(
                Kind::Agent,
                "Les tests tournent en arrière-plan : j'attends leur fin.",
            ));
        }
        if let Some(result) = result {
            msgs.push(NewMsg::new(Kind::Echo, result));
        }
    }
    msgs.push(NewMsg::new(
        Kind::Agent,
        "Corrigé : `parse` rendait une erreur sur une entrée vide. Le test passe.",
    ));
    msgs.push(NewMsg::new(Kind::User, "Merci, lance aussi le build."));
    msgs.push(NewMsg::new(
        Kind::Tool,
        r#"Bash {"command":"cargo build --release"}"#,
    ));
    engine.seed(&meta.id, msgs);
}
