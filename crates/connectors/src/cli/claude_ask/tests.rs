use super::*;

const ASK: &str = r#"{"type":"control_request","request_id":"r1","request":{"subtype":"can_use_tool","tool_name":"Bash","display_name":"Bash","input":{"command":"cargo test","description":"Run the tests"},"tool_use_id":"toolu_1","permission_suggestions":[{"type":"addRules","rules":[{"toolName":"Bash","ruleContent":"cargo test:*"}],"behavior":"allow","destination":"localSettings"}],"decision_reason":"This command requires approval"}}"#;

fn ask() -> (String, Approval, Tag) {
    let msg: Value = serde_json::from_str(ASK).unwrap();
    match read(&msg) {
        Some(Control::Ask(asked)) => (asked.id, asked.approval, asked.tag),
        other => panic!("{other:?}"),
    }
}

#[test]
fn claude_codes_own_removal_check() {
    let req = |tool: &str, reason: &str, rule: Value| json!({"subtype": "can_use_tool", "tool_name": tool, "input": {"command": "rm -rf junk"}, "decision_reason": reason, "matched_ask_rule": rule});
    let check = "Dangerous rm operation detected: rm -rf junk";
    assert!(removal("Bash", &req("Bash", check, Value::Null)));
    assert!(removal(
        "Bash",
        &req(
            "Bash",
            "This shell -c script runs rm and could not be checked",
            Value::Null
        )
    ));
    assert!(
        !removal(
            "Bash",
            &req(
                "Bash",
                check,
                json!({"source": "userSettings", "tool_name": "Bash"})
            )
        ),
        "an ask rule of the user's stands"
    );
    assert!(!removal(
        "Bash",
        &req(
            "Bash",
            "A permission rule denies a command in this shell -c script",
            Value::Null
        )
    ));
    assert!(!removal("Edit", &req("Edit", check, Value::Null)));
}

#[test]
fn a_permission_request_is_an_approval() {
    let (id, approval, _) = ask();
    assert_eq!(id, "r1");
    assert_eq!(approval.need, Need::Command);
    assert_eq!(approval.tool, "Bash");
    assert_eq!(approval.what, "cargo test", "the command itself");
    assert_eq!(
        approval.why.as_deref(),
        Some("This command requires approval")
    );
    let edit = json!({"subtype": "can_use_tool", "tool_name": "Edit", "input": {"file_path": "src/a.rs", "old_string": "a", "new_string": "b"}});
    assert_eq!(what("Edit", &edit["input"], &edit), "src/a.rs");
    assert_eq!(need("Write"), Need::Edit);
    assert_eq!(need("Grep"), Need::Read);
    assert_eq!(need("mcp__github__create_issue"), Need::Other);
    let bare = json!({"subtype": "can_use_tool", "tool_name": "Thing", "input": {"n": 1}});
    assert_eq!(what("Thing", &bare["input"], &bare), r#"Thing {"n":1}"#);
}

/// The card says what allowing for the turn covers, as the answer adds it: the shell's pattern
/// as it reads, another tool's as `Tool(pattern)`, the whole tool without a suggestion, the like
/// of it for a suggestion of another type.
#[test]
fn the_turns_leave_covers_what_claude_code_suggests() {
    let (_, approval, _) = ask();
    assert_eq!(
        approval.covers,
        Covers::Patterns(vec!["cargo test:*".into()])
    );
    let rules = |r: Value| json!([{"type": "addRules", "rules": r, "behavior": "allow"}]);
    assert_eq!(
        covers(&rules(
            json!([{"toolName": "Read", "ruleContent": "//d/work/**"}, {"toolName": "WebFetch"}])
        )),
        Covers::Patterns(vec!["Read(//d/work/**)".into(), "WebFetch".into()])
    );
    assert_eq!(covers(&Value::Null), Covers::Tool);
    assert_eq!(covers(&json!([])), Covers::Tool);
    // A mode, a rule with no tool, rules that add none: what they grant is not a1pa's to say.
    assert_eq!(
        covers(&json!([{"type": "setMode", "mode": "acceptEdits"}])),
        Covers::Unknown
    );
    assert_eq!(
        covers(&rules(json!([{"ruleContent": "x"}]))),
        Covers::Unknown
    );
    assert_eq!(covers(&rules(json!([]))), Covers::Unknown);
}

#[test]
fn answers() {
    let (id, _, tag) = ask();
    let allow: Value = serde_json::from_str(&answer(&id, &tag, Decision::Allow)).unwrap();
    assert_eq!(allow["type"], "control_response");
    let r = &allow["response"];
    assert_eq!(r["subtype"], "success");
    assert_eq!(r["request_id"], "r1");
    assert_eq!(r["response"]["behavior"], "allow");
    assert_eq!(r["response"]["updatedInput"]["command"], "cargo test");
    assert_eq!(r["response"]["toolUseID"], "toolu_1");
    assert!(r["response"].get("updatedPermissions").is_none());

    let turn: Value = serde_json::from_str(&answer(&id, &tag, Decision::AllowTurn)).unwrap();
    let rules = &turn["response"]["response"]["updatedPermissions"];
    assert_eq!(
        rules[0]["destination"], "session",
        "never written to the user's settings"
    );
    assert_eq!(rules[0]["rules"][0]["ruleContent"], "cargo test:*");

    let deny: Value = serde_json::from_str(&answer(&id, &tag, Decision::Deny)).unwrap();
    assert_eq!(deny["response"]["response"]["behavior"], "deny");
    assert_eq!(deny["response"]["response"]["message"], DECLINED);
}

#[test]
fn other_control_messages() {
    let cancel = json!({"type": "control_cancel_request", "request_id": "r1"});
    assert_eq!(read(&cancel), Some(Control::Withdrawn("r1".into())));
    let other = json!({"type": "control_request", "request_id": 7, "request": {"subtype": "request_user_dialog"}});
    assert_eq!(
        read(&other),
        Some(Control::Unknown {
            id: "7".into(),
            subtype: "request_user_dialog".into()
        })
    );
    let link = json!({"type": "control_request", "request_id": "e1", "request": {"subtype": "elicitation", "mcp_server_name": "github", "message": "Sign in", "mode": "url", "url": "https://x"}});
    assert_eq!(read(&link), Some(Control::Decline("e1".into())));
    let declined: Value = serde_json::from_str(&decline("e1")).unwrap();
    assert_eq!(
        declined["response"]["response"],
        json!({"action": "decline"})
    );
    let form = json!({"type": "control_request", "request_id": "e2", "request": {"subtype": "elicitation", "mcp_server_name": "github", "message": "Allow?", "mode": "form", "requested_schema": {"properties": {"ok": {"enum": ["approve", "deny"]}}, "required": ["ok"]}}});
    let Some(Control::Ask(asked)) = read(&form) else {
        panic!("a form a1pa can fill is asked");
    };
    assert_eq!(asked.approval.tool, "github");
    assert_eq!(asked.approval.what, "Allow?");
    let allowed: Value = serde_json::from_str(&answer("e2", &asked.tag, Decision::Allow)).unwrap();
    assert_eq!(
        allowed["response"]["response"],
        json!({"action": "accept", "content": {"ok": "approve"}})
    );
    let refused: Value = serde_json::from_str(&refuse("7", "no")).unwrap();
    assert_eq!(refused["response"]["subtype"], "error");
    let reply = json!({"type": "control_response", "response": {"subtype": "success", "request_id": "a1pa-init"}});
    assert_eq!(read(&reply), Some(Control::Answer(Vec::new())));
    let ask: Value = serde_json::from_str(ASK).unwrap();
    let held = json!({"type": "control_response", "response": {"subtype": "success", "request_id": "a1pa-init", "response": {}, "pending_permission_requests": [ask]}});
    assert!(
        matches!(read(&held), Some(Control::Answer(asks)) if matches!(&asks[..], [Control::Ask(a)] if a.id == "r1")),
        "a request made before the session opened is asked too"
    );
    assert_eq!(read(&json!({"type": "assistant"})), None);
    let tag = Tag::Tool(Tool {
        tool: "WebFetch".into(),
        input: json!({}),
        tool_use_id: Value::Null,
        suggestions: Value::Null,
    });
    let turn: Value = serde_json::from_str(&answer("x", &tag, Decision::AllowTurn)).unwrap();
    assert_eq!(
        turn["response"]["response"]["updatedPermissions"][0]["rules"][0]["toolName"],
        "WebFetch"
    );
}

/// `AskUserQuestion` comes as questions, never as an approval: its "(Recommended)" choice read
/// as the recommendation; answered, the tool runs with the answers in its input, keyed by each
/// question's text, a choice by its label as the model wrote it, several joined; no one to
/// answer, it is refused with words that let the model go on.
#[test]
fn a_question_of_claude_codes_goes_back_with_its_answers() {
    let msg = json!({"type": "control_request", "request_id": "q1", "request": {"subtype": "can_use_tool", "tool_name": "AskUserQuestion", "tool_use_id": "toolu_9", "input": {"questions": [
        {"question": "Which database?", "header": "Database", "multiSelect": false,
         "options": [{"label": "SQLite (Recommended)", "description": "One file"}, {"label": "Postgres", "description": "A server"}]},
        {"question": "Which checks?", "header": "Checks", "multiSelect": true,
         "options": [{"label": "fmt"}, {"label": " "}, {"label": "clippy"}, {"label": "test"}]}
    ]}}});
    let Some(Control::Question(asked)) = read(&msg) else {
        panic!("a question, not an approval");
    };
    let (questions, tool) = *asked;
    assert_eq!(questions.id, "q1");
    let db = &questions.questions[0];
    assert_eq!(
        (db.head.as_str(), db.text.as_str()),
        ("Database", "Which database?")
    );
    assert_eq!(db.choices[0].label, "SQLite", "shown without the mark");
    assert!(db.choices[0].recommended && !db.choices[1].recommended);
    assert_eq!(db.choices[1].detail, "A server");
    assert!(questions.questions[1].multi && db.blocks);
    let slot = question::Slot::default();
    slot.fill(vec![
        alpaa_core::Answer::Picked(vec![0]),
        alpaa_core::Answer::Picked(vec![0, 2]),
    ]);
    let tag = Tag::Question(tool.clone(), slot);
    let r: Value = serde_json::from_str(&answer("q1", &tag, Decision::Allow)).unwrap();
    let r = &r["response"]["response"];
    assert_eq!(r["behavior"], "allow");
    assert_eq!(r["toolUseID"], "toolu_9");
    assert_eq!(
        r["updatedInput"]["answers"],
        json!({"Which database?": "SQLite (Recommended)", "Which checks?": "fmt, test"}),
        "a choice counted as the card has it, one without a label left out"
    );
    assert_eq!(
        r["updatedInput"]["questions"], msg["request"]["input"]["questions"],
        "the questions as Claude Code gave them"
    );
    // Its own words; then no one to ask.
    let own = question::Slot::default();
    own.fill(vec![alpaa_core::Answer::Own("MySQL".into())]);
    let r: Value = serde_json::from_str(&answer(
        "q1",
        &Tag::Question(tool.clone(), own),
        Decision::Allow,
    ))
    .unwrap();
    assert_eq!(
        r["response"]["response"]["updatedInput"]["answers"]["Which database?"],
        "MySQL"
    );
    let none = Tag::Question(tool, question::Slot::default());
    let r: Value = serde_json::from_str(&answer("q1", &none, Decision::Deny)).unwrap();
    assert_eq!(r["response"]["response"]["behavior"], "deny");
    assert_eq!(
        r["response"]["response"]["message"],
        crate::cli::question::UNANSWERED
    );
}

/// a1pa's own tools that only read are allowed at once, in Plan too, never asked; another tool
/// of its server is asked as any (here, with no one to ask: refused).
#[test]
fn a1pas_reads_are_never_asked() {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let mut asking = super::Asking::new();
    let request = |id: &str, tool: &str| {
        json!({"type": "control_request", "request_id": id, "request": {"subtype": "can_use_tool", "tool_name": tool, "input": {"id": "c2"}, "tool_use_id": "toolu_1"}}).to_string()
    };
    for (id, tool) in [
        ("r1", "mcp__a1pa__read_chat"),
        ("r2", "mcp__a1pa__list_chats"),
        ("r3", "mcp__a1pa__start_chat"),
    ] {
        let asked = control(&request(id, tool)).expect("a control message");
        on_control(asked, None, Some(alpaa_core::Mode::Plan), &mut asking, &tx);
    }
    let answers: Vec<Value> = std::iter::from_fn(|| rx.try_recv().ok())
        .map(|l| serde_json::from_str(&l).expect("JSON"))
        .collect();
    let behavior = |k: usize| answers[k]["response"]["response"]["behavior"].clone();
    assert_eq!(answers.len(), 3);
    assert_eq!((behavior(0), behavior(1)), (json!("allow"), json!("allow")));
    assert_eq!(
        answers[2]["response"]["subtype"], "error",
        "asked, no one to ask"
    );
}
