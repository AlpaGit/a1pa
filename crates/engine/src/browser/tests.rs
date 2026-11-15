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
            let expression = v["params"]["expression"].as_str().unwrap_or("");
            let value = match expression {
                "document.readyState" => json!("complete"),
                "document.title" => json!("Shop"),
                e if e.contains("querySelectorAll") => json!([["button", "Pay", 10.0, 20.0]]),
                _ => json!("Hello"),
            };
            let answer = match method.as_str() {
                "Target.createTarget" => json!({ "targetId": "T1" }),
                "Target.attachToTarget" => json!({ "sessionId": "S1" }),
                "Runtime.evaluate" => json!({ "result": { "type": "string", "value": value } }),
                "Page.captureScreenshot" => json!({ "data": "iVBORw0K" }),
                "Page.getNavigationHistory" => {
                    json!({ "currentIndex": 0, "entries": [{ "id": 1, "url": "x" }] })
                }
                // What a page says as it loads: heard only by a listener there before it goes.
                "Page.navigate" => {
                    for event in [
                        json!({ "method": "Runtime.consoleAPICalled", "sessionId": "S1", "params": { "type": "log", "args": [{ "type": "string", "value": "ready" }] } }),
                        json!({ "method": "Network.requestWillBeSent", "sessionId": "S1", "params": { "request": { "method": "GET", "url": "http://127.0.0.1:5173/" } } }),
                        json!({ "method": "Runtime.consoleAPICalled", "sessionId": "S9", "params": { "type": "log", "args": [{ "type": "string", "value": "another page" }] } }),
                    ] {
                        ws.send(Message::text(event.to_string())).await.unwrap();
                    }
                    json!({})
                }
                "Page.enable"
                | "Network.enable"
                | "Runtime.enable"
                | "Input.dispatchMouseEvent"
                | "Input.dispatchKeyEvent"
                | "Input.insertText"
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
        let mut events = browser.cdp().await.unwrap().events();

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
            browser.on(&page, "Page.unknown", json!({})).await,
            Err(CdpError::Said("'Page.unknown' wasn't found".into()))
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

/// An agent opens a page of its own, reads its elements, console and requests, clicks and types
/// into an element by its number, and closes it; another conversation's agent never reaches it,
/// and a number read before an act is read again before the next.
#[test]
fn an_agent_opens_reads_and_acts_on_its_own_pages() {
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
        let tabs = answer::Tabs::default();
        let say = |who: &'static str, name: &'static str, input: Value| {
            let (browser, tabs) = (&browser, &tabs);
            async move { browser.answer(tabs, who, name, &input).await.text }
        };
        use tools::{ACT, OPEN, READ};
        let opened = say("chat", OPEN, json!({ "url": "http://127.0.0.1:5173/" })).await;
        assert!(opened.starts_with("Page 1: Shop\nHello"), "{opened}");
        assert!(
            say("other", READ, json!({ "page": 1, "what": "text" }))
                .await
                .starts_with("No page 1")
        );
        assert_eq!(
            say("chat", READ, json!({ "page": 1, "what": "elements" })).await,
            "1 button Pay"
        );
        let typed =
            json!({ "page": 1, "action": "type", "element": 1, "text": "4242", "submit": true });
        assert_eq!(
            say("chat", ACT, typed.clone()).await,
            "Done: type on page 1."
        );
        assert!(
            say("chat", ACT, typed).await.starts_with("No such element"),
            "read again first"
        );
        let methods: Vec<String> = asked.lock().iter().map(|(_, m)| m.clone()).collect();
        for m in [
            "Input.dispatchMouseEvent",
            "Input.insertText",
            "Input.dispatchKeyEvent",
        ] {
            assert!(methods.iter().any(|x| x == m), "{m}");
        }
        assert_eq!(
            say("chat", READ, json!({ "page": 1, "what": "console" })).await,
            "log: ready"
        );
        assert_eq!(
            say("chat", READ, json!({ "page": 1, "what": "requests" })).await,
            "GET http://127.0.0.1:5173/"
        );
        assert_eq!(
            say("chat", ACT, json!({ "page": 1, "action": "back" })).await,
            "Page 1 has nothing to go back to."
        );
        assert_eq!(
            say("chat", ACT, json!({ "page": 1, "action": "close" })).await,
            "Page 1 closed."
        );
        assert!(
            !browser.running().await,
            "the last page closed, nothing runs"
        );
    });
}
