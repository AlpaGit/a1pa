//! A Monitor wakes a held CLI, repeats a notification, then exits with buffered usage.
use super::work::{next, record};
use super::{claude_reply, out};
use serde_json::json;
use std::io::{Lines, StdinLock};
use std::path::Path;

pub(super) fn run(dir: &Path, lines: &mut Lines<StdinLock<'static>>) -> i32 {
    out(
        json!({"type":"system","subtype":"background_tasks_changed","tasks":[{
            "task_id":"watch","run_id":"watch-run","task_type":"local_bash",
            "shell_kind":"monitor","description":"Wait for tests"
        }]}),
    );
    claude_reply("Watching");
    out(json!({"type":"result","subtype":"success","result":"Watching"}));
    let notice = json!({"type":"user","uuid":"notice-1",
        "origin":{"kind":"task-notification","runId":"watch-run"},
        "message":{"content":[{"type":"text","text":"Tests passed"}]}});
    out(notice.clone());
    out(notice);
    out(
        json!({"type":"stream_event","event":{"type":"message_start",
        "message":{"id":"wake","model":"sonnet","usage":{"input_tokens":7}}}}),
    );
    while let Some(m) = next(lines) {
        if m["type"] != "control_request" {
            continue;
        }
        out(
            json!({"type":"control_response","response":{"subtype":"success",
            "request_id":m["request_id"],"response":{}}}),
        );
        match m["request"]["subtype"].as_str().unwrap_or_default() {
            "interrupt" => {
                record(dir, "interrupted.json", &m);
                out(
                    json!({"type":"stream_event","event":{"type":"message_delta","usage":{"output_tokens":3}}}),
                );
                out(json!({"type":"stream_event","event":{"type":"message_stop"}}));
                out(json!({"type":"result","subtype":"error_during_execution","is_error":true}));
            }
            "stop_task" => {
                out(
                    json!({"type":"system","subtype":"task_notification","task_id":"watch",
                    "run_id":"watch-run","status":"stopped","summary":"Stopped"}),
                );
                out(
                    json!({"type":"stream_event","event":{"type":"message_start",
                    "message":{"id":"last","model":"sonnet","usage":{"input_tokens":8}}}}),
                );
                out(
                    json!({"type":"stream_event","event":{"type":"message_delta","usage":{"output_tokens":7}}}),
                );
                out(json!({"type":"stream_event","event":{"type":"message_stop"}}));
                return 0;
            }
            _ => {}
        }
    }
    0
}
