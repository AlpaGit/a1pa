use super::*;
use alpaa_core::{Block, Pick};

#[test]
fn breakpoints_and_tiers() {
    let mut ask = Ask {
        pick: Pick {
            connector: "c".into(),
            model: "gpt-6-luna".into(),
            effort: Some("low".into()),
            speed: Some("fast".into()),
        },
        system: "sys".into(),
        blocks: vec![Block::new("view", true), Block::new("task", false)],
        imgs: Vec::new(),
        tools: None,
        foreground: false,
    };
    let items = [Item::User {
        parts: ask.blocks.clone(),
        imgs: Vec::new(),
    }];
    let body = OpenAi::default().body(&ask, &items, &[], 10).unwrap();
    assert_eq!(body["service_tier"], "fast");
    assert_eq!(body["prompt_cache_options"], json!({"mode": "explicit"}));
    assert_eq!(body["input"][0]["role"], "developer");
    assert_eq!(
        body["input"][1]["content"][0]["prompt_cache_breakpoint"],
        json!({"mode": "explicit"})
    );
    assert!(
        body["input"][1]["content"][1]
            .get("prompt_cache_breakpoint")
            .is_none()
    );
    assert_eq!(
        body["reasoning"],
        json!({"effort": "low", "summary": "auto", "context": "all_turns"})
    );
    ask.blocks[1].mark = true;
    assert!(
        OpenAi::default()
            .body(&ask, &items, &[], 10)
            .unwrap()
            .get("prompt_cache_options")
            .is_none()
    );
    // The long cache: twelve hours asked for the request, its marks lasting as long.
    let long = OpenAi {
        long: true,
        ..OpenAi::default()
    };
    let body = long.body(&ask, &items, &[], 10).unwrap();
    assert_eq!(body["prompt_cache_options"], json!({"ttl": "12h"}));
    assert_eq!(long.ttl("gpt-6-luna"), LONG_TTL);
    // A model the catalog does not know may be older than the value: its own default.
    assert_eq!(long.ttl("gpt-5.2"), OpenAi::TTL);
    ask.pick.speed = Some("warp".into());
    assert!(OpenAi::default().body(&ask, &items, &[], 10).is_err());
}

#[test]
fn a_pdf_goes_as_a_file_input() {
    let ask = Ask {
        pick: Pick {
            connector: "c".into(),
            model: "gpt-6-luna".into(),
            effort: None,
            speed: None,
        },
        system: "sys".into(),
        blocks: vec![Block::new("read this", true)],
        imgs: Vec::new(),
        tools: None,
        foreground: false,
    };
    let items = [Item::User {
        parts: ask.blocks.clone(),
        imgs: vec![Img {
            mime: alpaa_core::PDF.into(),
            data: b"%PDF-1.7".as_slice().into(),
        }],
    }];
    let body = OpenAi::default().body(&ask, &items, &[], 10).unwrap();
    assert_eq!(
        body["input"][1]["content"][1],
        json!({"type": "input_file", "filename": "document.pdf", "file_data": "data:application/pdf;base64,JVBERi0xLjc="})
    );
}

#[test]
fn only_the_inputs_failures_fail() {
    let halt = |code: Value| {
        let mut st = State {
            res: Some(
                json!({"status": "failed", "error": {"code": code, "message": "x"}, "output": []}),
            ),
            ..State::default()
        };
        OpenAi::default().step(&mut st).halt
    };
    assert_eq!(halt(json!("invalid_prompt")), Halt::Fail);
    assert_eq!(halt(json!("image_content_policy_violation")), Halt::Fail);
    assert_eq!(halt(json!("insufficient_quota")), Halt::Credit);
    assert_eq!(halt(json!("server_error")), Halt::Busy);
    assert_eq!(halt(json!("vector_store_timeout")), Halt::Busy);
    assert_eq!(
        halt(json!("something_new")),
        Halt::Busy,
        "unknown: may pass"
    );
    assert_eq!(halt(Value::Null), Halt::Busy);
}
