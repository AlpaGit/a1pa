//! Codex's app server asked for an image (`CodexCli::make_image`): its image tool the only one of
//! its tools left on, a thread that keeps nothing, one turn whose input asks for the image; the
//! item it tells as Codex 0.166's image extension does (`imageGeneration`, the file kept under
//! `CODEX_HOME/generated_images/<thread>/<call>.png`), picked by the description's words.

use std::path::Path;

use serde_json::{Value, json};

use super::out;

/// A one-pixel PNG: the image the fake makes.
pub const PNG: [u8; 70] = [
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0,
    0, 0, 31, 21, 196, 137, 0, 0, 0, 13, 73, 68, 65, 84, 120, 156, 99, 248, 207, 192, 240, 31, 0,
    5, 0, 1, 255, 137, 153, 61, 29, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];

/// When the fake's image limit lifts (seconds since the epoch, 2100-01-01).
pub const RESETS_AT: i64 = 4_102_444_800;

/// Whether the app server was started for an image: its own tools off, but its image tool and
/// the code mode that calls it, turned on in so many words.
pub fn wanted(args: &[String]) -> bool {
    let has = |flag: &str, f: &str| args.windows(2).any(|w| w[0] == flag && w[1] == f);
    has("--disable", "shell_tool")
        && ["image_generation", "code_mode_host"]
            .iter()
            .all(|f| has("--enable", f) && !has("--disable", f))
}

fn note(method: &str, params: Value) {
    out(json!({"method": method, "params": params}));
}

fn item(turn: &str, item: Value) {
    note(
        "item/completed",
        json!({"threadId": "th-img", "turnId": turn, "item": item}),
    );
}

fn reply(turn: &str, text: &str) {
    item(
        turn,
        json!({"id": "msg-1", "type": "agentMessage", "text": text}),
    );
    note(
        "turn/completed",
        json!({"threadId": "th-img", "turn": {"id": turn, "status": "completed", "items": []}}),
    );
}

pub fn app_server(dir: &Path) -> i32 {
    let mut lines = std::io::stdin().lines();
    while let Some(msg) = super::work::next(&mut lines) {
        let id = msg["id"].clone();
        let p = &msg["params"];
        match msg["method"].as_str() {
            Some("initialize") => out(json!({"id": id, "result": {"userAgent": "fake"}})),
            Some("thread/start") => {
                if p["ephemeral"] != true || p["approvalPolicy"] != "never" {
                    return 4;
                }
                out(json!({"id": id, "result": {"thread": {"id": "th-img"}}}));
            }
            Some("turn/start") => {
                super::work::record(dir, "image-turn.json", p);
                out(
                    json!({"id": id, "result": {"turn": {"id": "turn-1", "status": "inProgress"}}}),
                );
                let text = p["input"][0]["text"].as_str().unwrap_or_default();
                play(text, dir);
            }
            Some("turn/interrupt") => {
                let _ = std::fs::write(dir.join("interrupted"), "");
                out(json!({"id": id, "result": {}}));
            }
            _ => {}
        }
    }
    0
}

fn play(text: &str, dir: &Path) {
    let turn = "turn-1";
    let image = json!({"id": "ig-1", "type": "imageGeneration", "status": "failed",
        "revisedPrompt": null, "result": ""});
    if text.contains("limit") {
        let mut failed = image;
        failed["failure"] = json!({"type": "usageLimitExceeded", "limitId": "images",
            "resetsAt": RESETS_AT});
        item(turn, failed);
    } else if text.contains("refuse") {
        // The model says the tool's error, word for word, as the turn's instructions ask.
        item(turn, image);
        reply(
            turn,
            "image generation failed: Your request was rejected by the safety system.",
        );
    } else if text.contains("no tool") {
        reply(turn, "I cannot make images here.");
    } else {
        let saved = dir.join("generated_images").join("th-img").join("ig-1.png");
        let _ = std::fs::create_dir_all(saved.parent().unwrap_or(dir));
        let _ = std::fs::write(&saved, PNG);
        let mut done = image;
        done["status"] = json!("completed");
        done["savedPath"] = json!(saved.display().to_string());
        item(turn, done);
    }
}
