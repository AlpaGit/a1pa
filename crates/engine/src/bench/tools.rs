//! Fixed tools: the conversation is implicit in its MCP endpoint, never supplied by the model.

use std::fmt::Write as _;
use std::sync::Arc;

use alpaa_core::{Img, Say, ToolSpec};
use serde_json::{Value, json};

use super::{Command, Snapshot};

pub(crate) const LIST: &str = "bench_windows";
pub(crate) const CAPTURE: &str = "bench_capture";
pub(crate) const CLICK: &str = "bench_click";
pub(crate) const TEXT: &str = "bench_type";
pub(crate) const KEY: &str = "bench_key";
pub(crate) const CLOSE: &str = "bench_close";

pub(crate) fn is_ours(name: &str) -> bool {
    matches!(name, LIST | CAPTURE | CLICK | TEXT | KEY | CLOSE)
}

pub(crate) fn specs() -> Vec<ToolSpec> {
    // Created once per fixed MCP kit; no OS state or window title changes these definitions.
    let window = json!({"type":"integer","minimum":1,"description":"A window id returned by bench_windows for this conversation."});
    let entries = [
        (
            LIST,
            "List this conversation's application bench windows. The bench is a private Windows desktop. Verified with Win32, a1pa and Electron; some GPU surfaces cannot be captured there. No window on the user's desktop is accessible.",
            json!({}),
            json!([]),
        ),
        (
            CAPTURE,
            "Capture one bench window as a PNG. Coordinates in the image are capture pixels from its top-left corner, including the window frame. A blank capture is not proof that the app rendered correctly.",
            json!({"window":window}),
            json!(["window"]),
        ),
        (
            CLICK,
            "Click a bench window at capture image pixels. Sends targeted window messages; never moves the user's pointer or activates their desktop.",
            json!({"window":window,"x":{"type":"integer","minimum":0},"y":{"type":"integer","minimum":0}}),
            json!(["window", "x", "y"]),
        ),
        (
            TEXT,
            "Type Unicode text into the focused control of a bench window. Click the control first. The user's clipboard and keyboard are unchanged.",
            json!({"window":window,"text":{"type":"string"}}),
            json!(["window", "text"]),
        ),
        (
            KEY,
            "Send a named key to a bench window: Enter, Tab, Escape, Backspace, Delete, Space, arrows, Home, End, PageUp, PageDown, letters, digits or F1 to F24. Optional modifiers use Ctrl+Alt+Shift+Key.",
            json!({"window":window,"key":{"type":"string"}}),
            json!(["window", "key"]),
        ),
        (
            CLOSE,
            "Ask a bench window to close normally. A save dialog stays on the bench and can be answered there.",
            json!({"window":window}),
            json!(["window"]),
        ),
    ];
    // Owned definitions: cached by kit for the whole process, never reconstructed per call.
    entries.into_iter().map(|(name, description, properties, required)| ToolSpec {
        name: name.to_owned(), description: description.to_owned(),
        schema: json!({"type":"object","properties":properties,"required":required,"additionalProperties":false}),
    }).collect()
}

pub(crate) fn read(name: &str, args: &Value) -> Result<Command, &'static str> {
    if name == LIST {
        return Ok(Command::List);
    }
    let window = args
        .get("window")
        .and_then(Value::as_u64)
        .filter(|n| *n > 0)
        .ok_or("error: window must be an id returned by bench_windows.")?;
    let number = |field| {
        args.get(field)
            .and_then(Value::as_u64)
            .and_then(|n| u32::try_from(n).ok())
            .ok_or("error: x and y must be nonnegative capture pixels.")
    };
    let text = |field| {
        args.get(field)
            .and_then(Value::as_str)
            .ok_or("error: text or key must be a string.")
    };
    Ok(match name {
        CAPTURE => Command::Capture { window },
        CLICK => Command::Click {
            window,
            x: number("x")?,
            y: number("y")?,
        },
        // Owned: commands move to the blocking OS operation and outlive this JSON input borrow.
        TEXT => Command::Text {
            window,
            text: text("text")?.to_owned(),
        },
        KEY => Command::Key {
            window,
            key: text("key")?.to_owned(),
        },
        CLOSE => Command::Close { window },
        _ => return Err("error: unknown bench tool."),
    })
}

pub(crate) fn answer(snapshot: Snapshot) -> Say {
    if !snapshot.available {
        return Say::text(
            "The application bench is not implemented on this platform. Apps open on the user's desktop.",
        );
    }
    // Owned tool result: built once from the snapshot, with no extra JSON copy of its list.
    let mut text = String::new();
    if snapshot.windows.is_empty() {
        text.push_str("No application window on this conversation's bench.");
    }
    for window in snapshot.windows {
        let _ = writeln!(
            text,
            "{}: {} ({} x {} capture pixels{})",
            window.id,
            window.title,
            window.width,
            window.height,
            if window.waiting { ", waiting" } else { "" }
        );
    }
    // The one image is moved out of its frame; shared with the provider's queued tool answer.
    let imgs = snapshot
        .frame
        .into_iter()
        .map(|frame| {
            let png = Arc::try_unwrap(frame.png).unwrap_or_else(|shared| {
                // A second local viewer may still hold it; an Img owns its byte slice independently.
                shared.as_ref().clone()
            });
            Img {
                mime: "image/png".to_owned(),
                data: png.into(),
            }
        })
        .collect();
    Say { text, imgs }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_coordinates_are_checked_before_reaching_a_window() {
        assert!(matches!(
            read(CLICK, &json!({"window":1,"x":3,"y":7})).unwrap(),
            Command::Click {
                window: 1,
                x: 3,
                y: 7
            }
        ));
        assert!(read(CLICK, &json!({"window":1,"x":-1,"y":7})).is_err());
        assert!(read(CAPTURE, &json!({"window":0})).is_err());
    }

    #[test]
    fn fake_bench_result_preserves_image_and_waiting_window() {
        let snapshot = Snapshot {
            available: true,
            windows: vec![super::super::Window {
                id: 14,
                title: "Save".into(),
                width: 640,
                height: 480,
                waiting: true,
            }],
            frame: Some(super::super::Frame {
                window: 14,
                width: 640,
                height: 480,
                png: Arc::new(vec![1, 2, 3]),
            }),
        };
        let said = answer(snapshot);
        assert!(
            said.text
                .contains("14: Save (640 x 480 capture pixels, waiting)")
        );
        assert_eq!(said.imgs[0].data.as_ref(), &[1, 2, 3]);
    }
}
