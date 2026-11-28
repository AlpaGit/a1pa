//! Imports on synthetic sources in temporary folders: no real user data, no network.
//!
//! - `maps`: each source's lines and chats into messages.
//! - `runs`: imports through the engine, into conversations.
//! - `agy`: Antigravity's databases, read and imported.

mod agy;
mod listing;
mod maps;
mod runs;

use std::io::Write;
use std::path::Path;

use serde_json::{Value, json};

pub(super) const SESSION: &str = "0b8f4c2e-1111-4222-8333-944455556666";

pub(super) const ROLLOUT: &str = "01a189e8-eba9-7f93-8ca1-6b6b289f7b30";

pub(super) fn line(v: Value) -> String {
    format!("{v}\n")
}

pub(super) fn cc_user(text: &str, at: &str) -> String {
    line(json!({
        "type": "user", "isSidechain": false, "timestamp": at, "cwd": "D:\\work",
        "message": { "role": "user", "content": text }
    }))
}

pub(super) fn cc_lines() -> String {
    [
        line(json!({ "type": "mode", "mode": "normal" })),
        line(json!({ "type": "system", "subtype": "local_command",
            "content": "<command-name>/clear</command-name>", "timestamp": "2026-10-01T10:00:00Z" })),
        cc_user("Fix the build, please.", "2026-10-01T10:00:01Z"),
        line(json!({ "type": "user", "isMeta": true, "timestamp": "2026-10-01T10:00:02Z",
            "message": { "content": "<local-command-caveat>Caveat</local-command-caveat>" } })),
        line(json!({ "type": "assistant", "timestamp": "2026-10-01T10:00:03Z",
            "message": { "content": [{ "type": "thinking", "thinking": "secret" }] } })),
        line(json!({ "type": "assistant", "timestamp": "2026-10-01T10:00:04Z",
            "message": { "content": [{ "type": "text", "text": "I will run the tests." }] } })),
        line(json!({ "type": "assistant", "timestamp": "2026-10-01T10:00:05Z",
            "message": { "content": [{ "type": "tool_use", "name": "Bash", "id": "t1",
                "input": { "command": "cargo test" } }] } })),
        line(json!({ "type": "user", "timestamp": "2026-10-01T10:00:06Z",
            "message": { "content": [{ "type": "tool_result", "tool_use_id": "t1",
                "content": "test result: ok" }] } })),
        line(json!({ "type": "user", "isSidechain": true, "timestamp": "2026-10-01T10:00:07Z",
            "message": { "content": "a subagent's own prompt" } })),
        line(json!({ "type": "user", "timestamp": "2026-10-01T10:00:08Z",
            "message": { "content": [
                { "type": "text", "text": "Here is the screen:" },
                { "type": "image", "source": { "type": "base64", "data": "AAAA" } },
                { "type": "text", "text": "<system-reminder>be nice</system-reminder>" }
            ] } })),
        line(json!({ "type": "user", "timestamp": "2026-10-01T10:00:09Z",
            "message": { "content": [{ "type": "text", "text": "[Request interrupted by user]" }] } })),
        line(json!({ "type": "attachment", "timestamp": "2026-10-01T10:00:10Z",
            "attachment": { "type": "queued_command", "prompt": "also the docs",
                "commandMode": "prompt", "origin": { "kind": "human" } } })),
        line(json!({ "type": "attachment", "timestamp": "2026-10-01T10:00:11Z",
            "attachment": { "type": "queued_command", "prompt": "<task-notification>done</task-notification>",
                "commandMode": "task-notification" } })),
        line(json!({ "type": "assistant", "isApiErrorMessage": true, "timestamp": "2026-10-01T10:00:12Z",
            "message": { "content": [{ "type": "text", "text": "API Error: 529" }] } })),
        line(json!({ "type": "ai-title", "aiTitle": "Build fix" })),
        line(json!({ "type": "custom-title", "customTitle": "My build" })),
        line(json!({ "type": "api-request", "message": { "content": "a huge request" } })),
        "this line is no JSON\n".to_string(),
    ]
    .concat()
}

pub(super) fn codex_lines(subagent: bool) -> String {
    let source = if subagent {
        json!({ "subagent": { "parent": "x" } })
    } else {
        json!("cli")
    };
    let item = |p: Value| {
        line(json!({ "timestamp": "2026-10-30T00:05:10Z", "type": "response_item", "payload": p }))
    };
    [
        line(json!({ "timestamp": "2026-10-30T00:05:05Z", "type": "session_meta",
            "payload": { "id": ROLLOUT, "cwd": "C:\\Users\\me", "source": source } })),
        item(json!({ "type": "message", "role": "developer",
            "content": [{ "type": "input_text", "text": "<permissions>..." }] })),
        item(json!({ "type": "message", "role": "user",
            "content": [{ "type": "input_text", "text": "<environment_context>\n<cwd>C:\\</cwd>" }] })),
        item(json!({ "type": "message", "role": "user",
            "content": [{ "type": "input_text", "text": "Where is my RAM going?" }] })),
        item(json!({ "type": "reasoning", "summary": [], "encrypted_content": "gAAAA" })),
        item(json!({ "type": "message", "role": "assistant",
            "content": [{ "type": "output_text", "text": "Let me look." }] })),
        item(json!({ "type": "function_call", "name": "shell", "arguments": "{\"cmd\":\"ps\"}", "call_id": "c1" })),
        item(json!({ "type": "function_call_output", "call_id": "c1", "output": "node 22 GB" })),
        line(json!({ "timestamp": "2026-10-30T00:05:11Z", "type": "event_msg",
            "payload": { "type": "agent_message", "message": "Let me look." } })),
        item(json!({ "type": "message", "role": "assistant",
            "content": [{ "type": "output_text", "text": "Node uses 22 GB." }] })),
    ]
    .concat()
}

pub(super) fn chatgpt_chat() -> Value {
    json!({
        "id": "c-1", "conversation_id": "c-1", "title": "Trip to Lyon",
        "create_time": 1_700_000_000.0, "current_node": "a2",
        "mapping": {
            "root": { "id": "root", "message": null, "parent": null, "children": ["sys"] },
            "sys": { "id": "sys", "parent": "root", "children": ["u1"], "message": {
                "author": { "role": "system" }, "content": { "content_type": "text", "parts": [""] } } },
            "u1": { "id": "u1", "parent": "sys", "children": ["a1", "t1"], "message": {
                "author": { "role": "user" }, "create_time": 1_700_000_001.0,
                "content": { "content_type": "text", "parts": ["Plan a day in Lyon"] } } },
            "a1": { "id": "a1", "parent": "u1", "children": [], "message": {
                "author": { "role": "assistant" }, "recipient": "all", "create_time": 1_700_000_002.0,
                "content": { "content_type": "text", "parts": ["An old answer, retried"] } } },
            "t1": { "id": "t1", "parent": "u1", "children": ["th"], "message": {
                "author": { "role": "assistant" }, "recipient": "browser", "create_time": 1_700_000_003.0,
                "content": { "content_type": "code", "text": "search('Lyon')" } } },
            "th": { "id": "th", "parent": "t1", "children": ["o1"], "message": {
                "author": { "role": "assistant" }, "create_time": 1_700_000_004.0,
                "content": { "content_type": "thoughts", "thoughts": [] } } },
            "o1": { "id": "o1", "parent": "th", "children": ["a2"], "message": {
                "author": { "role": "tool" }, "create_time": 1_700_000_005.0,
                "content": { "content_type": "text", "parts": ["Lyon: museums, food"] } } },
            "a2": { "id": "a2", "parent": "o1", "children": [], "message": {
                "author": { "role": "assistant" }, "recipient": "all", "create_time": 1_700_000_006.0,
                "content": { "content_type": "text", "parts": ["Morning: Fourvière. ", { "content_type": "image_asset_pointer" }] } } }
        }
    })
}

pub(super) fn claude_chat() -> Value {
    json!({
        "uuid": "k-1", "name": "Résumé", "created_at": "2026-01-02T03:04:05Z",
        "chat_messages": [
            { "sender": "human", "created_at": "2026-01-02T03:04:06Z", "text": "Read this",
              "content": [{ "type": "text", "text": "Read this" }],
              "attachments": [{ "file_name": "cv.pdf", "extracted_content": "..." }], "files": [] },
            { "sender": "assistant", "created_at": "2026-01-02T03:04:07Z", "text": "",
              "content": [
                { "type": "thinking", "thinking": "hmm" },
                { "type": "tool_use", "name": "web_search", "input": { "q": "cv" } },
                { "type": "tool_result", "content": [{ "type": "text", "text": "results" }] },
                { "type": "text", "text": "It reads well." }
              ] }
        ]
    })
}

/// A zip holding `files`, the first stored, the others deflated.
pub(crate) fn zip(path: &Path, files: &[(&str, &[u8])]) {
    let mut out = Vec::new();
    let mut dir = Vec::new();
    for (k, (name, data)) in files.iter().enumerate() {
        let (method, packed) = if k == 0 {
            (0u16, data.to_vec())
        } else {
            let mut e =
                flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
            e.write_all(data).unwrap();
            (8u16, e.finish().unwrap())
        };
        let at = out.len() as u32;
        out.extend(0x0403_4b50u32.to_le_bytes());
        out.extend([20, 0, 0, 0]);
        out.extend(method.to_le_bytes());
        out.extend([0; 8]); // time, date, crc (not checked)
        out.extend((packed.len() as u32).to_le_bytes());
        out.extend((data.len() as u32).to_le_bytes());
        out.extend((name.len() as u16).to_le_bytes());
        out.extend(0u16.to_le_bytes());
        out.extend(name.as_bytes());
        out.extend(&packed);
        dir.extend(0x0201_4b50u32.to_le_bytes());
        dir.extend([20, 0, 20, 0, 0, 0]);
        dir.extend(method.to_le_bytes());
        dir.extend([0; 8]);
        dir.extend((packed.len() as u32).to_le_bytes());
        dir.extend((data.len() as u32).to_le_bytes());
        dir.extend((name.len() as u16).to_le_bytes());
        dir.extend([0; 12]); // extra, comment, disk, attributes
        dir.extend(at.to_le_bytes());
        dir.extend(name.as_bytes());
    }
    let dir_at = out.len() as u32;
    out.extend(&dir);
    out.extend(0x0605_4b50u32.to_le_bytes());
    out.extend([0; 4]);
    out.extend((files.len() as u16).to_le_bytes());
    out.extend((files.len() as u16).to_le_bytes());
    out.extend((dir.len() as u32).to_le_bytes());
    out.extend(dir_at.to_le_bytes());
    out.extend([0; 2]);
    std::fs::write(path, out).unwrap();
}
