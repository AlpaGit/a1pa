//! The browser driven through its DevTools protocol, against a fake endpoint of the test's (a
//! WebSocket server that answers as a browser does): never a real browser.

use std::sync::Arc;

use futures::{SinkExt, StreamExt};
use parking_lot::Mutex;
use serde_json::{Value, json};
use tokio_tungstenite::tungstenite::Message;

use super::*;

pub(super) mod endpoint;
pub(super) mod lifecycle;
mod presentation;
use endpoint::endpoint;

#[test]
fn the_panel_sees_the_agents_tab_and_holds_its_actions_until_control_is_returned() {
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
        browser
            .answer(
                &tabs,
                "chat",
                tools::OPEN,
                &json!({"url":"http://localhost/"}),
            )
            .await;
        use interface::Command;
        browser
            .command(
                &tabs,
                "chat",
                Command::Show {
                    page: 1,
                    viewer: "test".into(),
                    visible: true,
                },
            )
            .await
            .unwrap();
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(20);
        loop {
            let snapshot = tabs.snapshot("chat");
            if snapshot[0].picture.serial == 1 {
                assert_eq!(
                    snapshot[0].picture.jpeg.as_deref().unwrap().as_slice(),
                    b"abc"
                );
                assert_eq!(
                    (snapshot[0].picture.width, snapshot[0].picture.height),
                    (800., 600.)
                );
                break;
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "the panel's first frame never arrived"
            );
            tokio::task::yield_now().await;
        }
        assert!(tabs.snapshot("another").is_empty());
        for viewer in ["test", "phone"] {
            browser
                .command(
                    &tabs,
                    "chat",
                    Command::Show {
                        page: 1,
                        viewer: viewer.into(),
                        visible: true,
                    },
                )
                .await
                .unwrap();
        }
        assert_eq!(
            asked
                .lock()
                .iter()
                .filter(|(_, m, _)| m == "Page.startScreencast")
                .count(),
            1,
            "an existing viewer and a second interface share the same screencast"
        );
        browser
            .command(
                &tabs,
                "chat",
                Command::Show {
                    page: 1,
                    viewer: "phone".into(),
                    visible: false,
                },
            )
            .await
            .unwrap();
        assert!(
            !asked
                .lock()
                .iter()
                .any(|(_, m, _)| m == "Page.stopScreencast"),
            "closing the phone must not interrupt the window"
        );
        browser
            .command(
                &tabs,
                "chat",
                Command::Control {
                    page: 1,
                    take: true,
                },
            )
            .await
            .unwrap();
        let input = json!({"page":1,"action":"key","text":"Enter"});
        let mut act = std::pin::pin!(browser.answer(&tabs, "chat", tools::ACT, &input));
        assert!(futures::poll!(&mut act).is_pending());
        assert!(
            !asked
                .lock()
                .iter()
                .any(|(_, m, _)| m == "Input.dispatchKeyEvent")
        );
        browser
            .command(
                &tabs,
                "chat",
                Command::Control {
                    page: 1,
                    take: false,
                },
            )
            .await
            .unwrap();
        assert!(act.await.text.starts_with("Done:"));
        assert_eq!(
            asked
                .lock()
                .iter()
                .filter(|(_, m, _)| m == "Input.dispatchKeyEvent")
                .count(),
            2
        );
        browser
            .command(
                &tabs,
                "chat",
                Command::Show {
                    page: 1,
                    viewer: "test".into(),
                    visible: false,
                },
            )
            .await
            .unwrap();
        assert!(
            asked
                .lock()
                .iter()
                .any(|(_, m, _)| m == "Page.screencastFrameAck")
        );
        browser
            .command(
                &tabs,
                "chat",
                Command::Act {
                    page: 1,
                    action: "close".into(),
                },
            )
            .await
            .unwrap();
        assert!(tabs.snapshot("chat").is_empty());
        assert!(!browser.running().await);
    });
}

#[test]
fn a_confirmed_project_port_has_one_preview_and_opens_once_when_requested() {
    let dir = tempfile::tempdir().unwrap();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let engine = crate::plans::tests::engine(dir.path());
        engine.tests_without_search_index();
        let id = engine.create().id;
        let port = endpoint(Arc::new(Mutex::new(Vec::new()))).await;
        engine
            .inner
            .browser
            .attach(port, "/devtools/browser/x")
            .await
            .unwrap();
        let service = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let url = format!("http://127.0.0.1:{}/", service.local_addr().unwrap().port());
        engine.inner.browser_discover(&id, &format!("Local: {url}"));
        engine.inner.browser_discover(&id, &url);
        engine.inner.browser_propose(&id, url.clone(), true);
        tokio::time::timeout(std::time::Duration::from_secs(20), async {
            while engine.browser_tabs(&id).is_empty() {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("the confirmed preview opens");
        assert_eq!(
            engine.browser_previews(&id),
            [previews::Preview {
                url: url.clone(),
                automatic: true
            }]
        );
        engine.inner.browser_propose(&id, url, true);
        assert_eq!(engine.browser_tabs(&id).len(), 1);
        engine.shutdown();
    });
}

#[test]
fn closing_a_recorded_tab_keeps_the_mp4_in_its_conversation_draft() {
    let dir = tempfile::tempdir().unwrap();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let engine = crate::plans::tests::engine(dir.path());
        engine.tests_without_search_index();
        engine.set_config(|config| {
            config.browser.set_frame_rate(60);
            config.browser.set_bool("record_clicks", true, false);
        });
        let id = engine.create().id;
        let asked = Arc::new(Mutex::new(Vec::new()));
        let port = endpoint(Arc::clone(&asked)).await;
        engine
            .inner
            .browser
            .attach(port, "/devtools/browser/x")
            .await
            .unwrap();
        use interface::Command;
        for command in [
            Command::Open {
                url: "http://localhost:5173/".into(),
            },
            Command::Show {
                page: 1,
                viewer: "recording-panel".into(),
                visible: true,
            },
            Command::Record {
                page: 1,
                active: true,
            },
        ] {
            engine.browser_command(&id, command).await.unwrap();
        }
        assert!(engine.browser_tabs(&id)[0].recording);
        engine
            .browser_command(
                &id,
                Command::Act {
                    page: 1,
                    action: "close".into(),
                },
            )
            .await
            .unwrap();
        let files = engine
            .conversations()
            .into_iter()
            .find(|m| m.id == id)
            .unwrap()
            .files;
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].name, "browser-recording.mp4");
        assert_eq!(&*engine.file(&files[0].id).unwrap(), b"\0\0\0$ftypisom");
        {
            let calls = asked.lock();
            let stop = calls
                .iter()
                .position(|(_, m, _)| m == "Page.stopScreenRecording")
                .unwrap();
            let close = calls
                .iter()
                .position(|(_, m, _)| m == "Target.closeTarget")
                .unwrap();
            assert!(
                stop < close,
                "the recording finishes before its target disappears"
            );
            assert!(calls.iter().any(|(_, m, _)| m == "IO.close"));
            let start = &calls
                .iter()
                .find(|(_, m, _)| m == "Page.startScreenRecording")
                .unwrap()
                .2;
            assert_eq!(start["frameRate"], 60);
            assert!(
                calls
                    .iter()
                    .any(|(_, m, p)| m == "Page.setInputVisualization" && p["clicks"] == true)
            );
        }
        assert!(!engine.inner.browser.running().await);
        engine.shutdown();
    });
}

#[test]
fn a_region_and_its_note_join_the_durable_draft_once() {
    let dir = tempfile::tempdir().unwrap();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let engine = crate::plans::tests::engine(dir.path());
        engine.tests_without_search_index();
        let id = engine.create().id;
        let asked = Arc::new(Mutex::new(Vec::new()));
        let port = endpoint(Arc::clone(&asked)).await;
        engine
            .inner
            .browser
            .attach(port, "/devtools/browser/x")
            .await
            .unwrap();
        use interface::Command;
        engine
            .inner
            .browser
            .command(
                &engine.inner.browser_tabs,
                &id,
                Command::Open {
                    url: "http://localhost:5173/".into(),
                },
            )
            .await
            .unwrap();
        for _ in 0..2 {
            engine
                .inner
                .browser_annotate(&id, 1, [10., 20., 100., 80.], "Move this button".into())
                .await
                .unwrap();
        }
        let files = engine
            .conversations()
            .into_iter()
            .find(|m| m.id == id)
            .unwrap()
            .files;
        assert_eq!(
            files.len(),
            2,
            "a repeated attachment shares the content already kept"
        );
        let note = files.iter().find(|f| f.name.ends_with(".txt")).unwrap();
        let note = engine.file(&note.id).unwrap();
        let note = std::str::from_utf8(&note).unwrap();
        assert!(note.contains("x=10, y=20, width=100, height=80"));
        assert!(note.contains("http://localhost:5173/") && note.contains("Move this button"));
        let clip = asked
            .lock()
            .iter()
            .find(|(_, m, _)| m == "Page.captureScreenshot")
            .unwrap()
            .2["clip"]
            .clone();
        assert_eq!(
            clip,
            json!({"x":10.,"y":120.,"width":100.,"height":80.,"scale":1})
        );
        assert!(
            engine
                .inner
                .browser_annotate(&id, 1, [0., 0., 0., 80.], "".into())
                .await
                .is_err()
        );
        engine.shutdown();
    });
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
                .filter(|(_, m, _)| m == "Input.dispatchMouseEvent")
                .all(|(s, _, _)| s.as_deref() == Some("S1")),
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
        let methods: Vec<String> = asked.lock().iter().map(|(_, m, _)| m.clone()).collect();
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
