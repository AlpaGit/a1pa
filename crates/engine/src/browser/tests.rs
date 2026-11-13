//! The browser driven through its DevTools protocol, against a fake endpoint of the test's (a
//! WebSocket server that answers as a browser does): never a real browser.

use std::sync::Arc;

use futures::{SinkExt, StreamExt};
use parking_lot::Mutex;
use serde_json::{Value, json};
use tokio_tungstenite::tungstenite::Message;

use super::*;

/// What the endpoint was asked: each call's session and method.
type Asked = Arc<Mutex<Vec<(Option<String>, String)>>>;

/// A browser's endpoint that answers each call as Chromium does, and keeps what it was asked.
async fn endpoint(asked: Asked) -> u16 {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let mut ws = tokio_tungstenite::accept_async(stream).await.unwrap();
        while let Some(Ok(Message::Text(text))) = ws.next().await {
            let v: Value = serde_json::from_str(&text).unwrap();
            let (id, method) = (v["id"].clone(), v["method"].as_str().unwrap().to_string());
            let session = v["sessionId"].as_str().map(str::to_string);
            asked.lock().push((session.clone(), method.clone()));
            let answer = match method.as_str() {
                "Target.createTarget" => json!({ "targetId": "T1" }),
                "Target.attachToTarget" => json!({ "sessionId": "S1" }),
                "Runtime.evaluate" => json!({ "result": { "type": "string", "value": "Hello" } }),
                "Page.captureScreenshot" => json!({ "data": "iVBORw0K" }),
                "Page.enable"
                | "Runtime.enable"
                | "Input.dispatchMouseEvent"
                | "Target.closeTarget" => json!({}),
                _ => {
                    let error = json!({ "id": id, "error": { "code": -32601, "message": format!("'{method}' wasn't found") } });
                    ws.send(Message::text(error.to_string())).await.unwrap();
                    continue;
                }
            };
            if method == "Page.enable" {
                let event = json!({ "method": "Page.loadEventFired", "sessionId": "S1", "params": { "timestamp": 1.0 } });
                ws.send(Message::text(event.to_string())).await.unwrap();
            }
            let reply = json!({ "id": id, "result": answer });
            ws.send(Message::text(reply.to_string())).await.unwrap();
        }
    });
    port
}

/// A page opened on its own session, read, clicked, captured and closed; an event of the page
/// heard with its session; a method the browser does not know answers its words; the last page
/// closed, nothing runs.
#[test]
fn a_page_is_opened_read_clicked_captured_and_closed() {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let asked = Arc::new(Mutex::new(Vec::new()));
        let port = endpoint(Arc::clone(&asked)).await;
        let dir = tempfile::tempdir().unwrap();
        let browser = Browser::new(dir.path());
        browser.attach(port, "/devtools/browser/x").await.unwrap();
        let mut events = browser.state.lock().await.as_ref().unwrap().cdp.events();

        let page = browser.open("http://127.0.0.1:5173/").await.unwrap();
        assert_eq!(
            page,
            Page {
                target: "T1".into(),
                session: "S1".into()
            }
        );
        let heard = events.recv().await.unwrap();
        assert_eq!(
            (heard.session.as_deref(), heard.method.as_str()),
            (Some("S1"), "Page.loadEventFired")
        );
        assert_eq!(browser.text(&page).await.unwrap(), "Hello");
        browser.click(&page, 10.0, 20.0).await.unwrap();
        assert_eq!(browser.capture(&page).await.unwrap(), b"\x89PNG\r\n");
        assert_eq!(
            browser.navigate(&page, "x").await,
            Err(CdpError::Said("'Page.navigate' wasn't found".into()))
        );
        assert!(
            asked
                .lock()
                .iter()
                .filter(|(_, m)| m == "Input.dispatchMouseEvent")
                .all(|(s, _)| s.as_deref() == Some("S1")),
            "the page's calls go on its session"
        );
        browser.close(&page).await.unwrap();
        assert!(
            !browser.running().await,
            "the last page closed, nothing runs"
        );
    });
}

#[test]
fn the_endpoint_is_read_once_its_file_is_whole() {
    assert_eq!(
        launch::active_port("9222\n/devtools/browser/abc\n"),
        Some((9222, "/devtools/browser/abc".into()))
    );
    assert_eq!(
        launch::active_port("9222\n"),
        None,
        "its path not written yet"
    );
    assert_eq!(launch::active_port("0\n/x\n"), None);
}
