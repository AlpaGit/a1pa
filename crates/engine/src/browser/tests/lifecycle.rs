//! Controlled local peer: stalled metadata, imports, frame bursts and abrupt disconnection.
use super::*;

pub(in crate::browser) struct Peer {
    pub port: u16,
    pub sent: tokio::sync::mpsc::UnboundedSender<Value>,
    pub asked: endpoint::Asked,
    pub hold_cookie: Arc<std::sync::atomic::AtomicBool>,
    pub pending_cookie: Arc<Mutex<Option<u64>>>,
    pub ended: tokio::task::JoinHandle<()>,
}

impl Peer {
    pub async fn new() -> Self {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let port = listener.local_addr().unwrap().port();
        let (sent, mut incoming) = tokio::sync::mpsc::unbounded_channel::<Value>();
        let asked: endpoint::Asked = Arc::default();
        let seen = Arc::clone(&asked);
        let hold_cookie = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let hold = Arc::clone(&hold_cookie);
        let pending_cookie = Arc::new(Mutex::new(None));
        let pending = Arc::clone(&pending_cookie);
        let ended = tokio::spawn(async move {
            let (socket, _) = listener.accept().await.unwrap();
            let mut socket = tokio_tungstenite::accept_async(socket).await.unwrap();
            loop {
                let request = tokio::select! {
                    value = incoming.recv() => {
                        let Some(value) = value.filter(|v| !v.is_null()) else { break };
                        socket.send(Message::text(value.to_string())).await.unwrap();
                        continue;
                    }
                    message = socket.next() => {
                        let Some(Ok(Message::Text(text))) = message else { break };
                        serde_json::from_str::<Value>(&text).unwrap()
                    }
                };
                let method = request["method"].as_str().unwrap();
                seen.lock().push((
                    request["sessionId"].as_str().map(str::to_owned),
                    method.to_owned(),
                    request["params"].clone(),
                ));
                if method == "Storage.setCookies" && hold.load(std::sync::atomic::Ordering::Acquire)
                {
                    *pending.lock() = request["id"].as_u64();
                    continue;
                }
                let result = match method {
                    "Target.createTarget" => json!({"targetId":"T1"}),
                    "Target.attachToTarget" => json!({"sessionId":"S1"}),
                    "Runtime.evaluate"
                        if request["params"]["expression"]
                            .as_str()
                            .is_some_and(|e| e.contains("({title:")) =>
                    {
                        continue;
                    }
                    "Runtime.evaluate" => json!({"result":{"value":"complete"}}),
                    _ => json!({}),
                };
                if socket
                    .send(Message::text(
                        json!({"id":request["id"],"result":result}).to_string(),
                    ))
                    .await
                    .is_err()
                {
                    break;
                }
            }
        });
        Self {
            port,
            sent,
            asked,
            hold_cookie,
            pending_cookie,
            ended,
        }
    }

    pub async fn until(&self, method: &str, count: usize) {
        tokio::time::timeout(std::time::Duration::from_secs(20), async {
            while self
                .asked
                .lock()
                .iter()
                .filter(|(_, m, _)| m == method)
                .count()
                < count
            {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("the expected CDP command never arrived");
    }

    pub async fn close(self) {
        let _ = self.sent.send(Value::Null);
        self.ended.await.unwrap();
    }
}

#[tokio::test]
async fn frames_replace_the_latest_slot_even_while_metadata_waits_for_a_reply() {
    let peer = Peer::new().await;
    let dir = tempfile::tempdir().unwrap();
    let browser = Browser::new(dir.path(), Vec::new());
    browser.attach(peer.port, "/browser").await.unwrap();
    let page = browser.open("about:blank").await.unwrap();
    let shown = Arc::new(Mutex::new(interface::Presentation::default()));
    let listener = browser
        .listen(&page, Arc::default(), Arc::clone(&shown))
        .await
        .unwrap();
    let cdp = browser.cdp().await.unwrap();
    let mut metadata = cdp.events();
    peer.sent
        .send(json!({"sessionId":"S1","method":"Page.loadEventFired","params":{}}))
        .unwrap();
    peer.until("Runtime.evaluate", 1).await;
    let frame = |data| {
        json!({"sessionId":"S1","method":"Page.screencastFrame","params":{
        "sessionId":1,"data":data,"metadata":{"deviceWidth":800,"deviceHeight":600}}})
    };
    peer.sent.send(frame("YWJj")).unwrap();
    peer.until("Page.screencastFrameAck", 1).await;
    let old = Arc::downgrade(shown.lock().picture.jpeg.as_ref().unwrap());
    for _ in 0..300 {
        peer.sent.send(frame("ZGVm")).unwrap();
    }
    peer.until("Page.screencastFrameAck", 301).await;
    assert_eq!(shown.lock().picture.serial, 301);
    assert_eq!(
        shown.lock().picture.jpeg.as_ref().unwrap().as_slice(),
        b"def"
    );
    assert!(
        old.upgrade().is_none(),
        "replaced JPEG is released without waiting for title metadata"
    );
    assert_eq!(metadata.try_recv().unwrap().method, "Page.loadEventFired");
    assert!(matches!(
        metadata.try_recv(),
        Err(tokio::sync::broadcast::error::TryRecvError::Empty)
    ));
    listener.abort();
    browser.shutdown().await;
    peer.close().await;
}

#[tokio::test]
async fn a_lost_connection_clears_browser_state_without_replaying_input() {
    let peer = Peer::new().await;
    let dir = tempfile::tempdir().unwrap();
    let browser = Browser::new(dir.path(), Vec::new());
    browser.attach(peer.port, "/browser").await.unwrap();
    let tabs = answer::Tabs::default();
    browser
        .open_for(&tabs, "owner", "about:blank", None)
        .await
        .unwrap();
    let page = tabs.of("owner", 1).unwrap().page.clone();
    let cdp = browser.cdp().await.unwrap();
    peer.close().await;
    tokio::time::timeout(std::time::Duration::from_secs(20), async {
        while cdp.is_alive() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert!(matches!(
        browser.type_text(&page, "once").await,
        Err(CdpError::Gone(_))
    ));
    assert!(!browser.running().await);
    assert!(
        tabs.snapshot("owner").is_empty(),
        "lost tabs must not publish a frozen live-looking image"
    );
    assert!(tabs.of("owner", 1).is_none());
    let replacement = Peer::new().await;
    browser
        .attach(replacement.port, "/new-browser")
        .await
        .unwrap();
    browser
        .open_for(&tabs, "owner", "about:blank", None)
        .await
        .unwrap();
    assert_eq!(tabs.snapshot("owner").len(), 1);
    let next = tabs.of("owner", 2).unwrap().page.clone();
    browser.type_text(&next, "new request").await.unwrap();
    browser.close(&page).await.unwrap();
    assert!(
        !replacement
            .asked
            .lock()
            .iter()
            .any(|(_, m, _)| m == "Target.closeTarget"),
        "a page of a connection let go of acts on nothing through the next one"
    );
    let inputs: Vec<_> = replacement
        .asked
        .lock()
        .iter()
        .filter(|(_, m, _)| m == "Input.insertText")
        .map(|(_, _, p)| p["text"].clone())
        .collect();
    assert_eq!(inputs, [json!("new request")]);
    browser.shutdown().await;
    replacement.close().await;
}

#[tokio::test]
async fn shifted_keys_keep_their_modifiers_on_both_edges() {
    let asked = Arc::default();
    let port = endpoint(Arc::clone(&asked)).await;
    let dir = tempfile::tempdir().unwrap();
    let browser = Browser::new(dir.path(), Vec::new());
    browser.attach(port, "/browser").await.unwrap();
    let page = browser.open("about:blank").await.unwrap();
    for key in ["Shift+Tab", "Ctrl+Shift+ArrowLeft"] {
        browser.key(&page, key).await.unwrap();
    }
    let keys: Vec<_> = asked
        .lock()
        .iter()
        .filter(|(_, m, _)| m == "Input.dispatchKeyEvent")
        .map(|(_, _, p)| (p["key"].clone(), p["modifiers"].clone()))
        .collect();
    assert_eq!(
        keys,
        [
            (json!("Tab"), json!(8)),
            (json!("Tab"), json!(8)),
            (json!("ArrowLeft"), json!(10)),
            (json!("ArrowLeft"), json!(10))
        ]
    );
    browser.close(&page).await.unwrap();
}

#[tokio::test]
async fn failed_key_overlay_preparation_turns_click_visualization_back_off() {
    let dir = tempfile::tempdir().unwrap();
    for malformed in [false, true] {
        let peer = Peer::new().await;
        let asked = Arc::default();
        let port = if malformed {
            peer.port
        } else {
            endpoint(Arc::clone(&asked)).await
        };
        let browser = Browser::new(dir.path(), Vec::new());
        browser.attach(port, "/browser").await.unwrap();
        let tabs = answer::Tabs::default();
        browser
            .open_for(&tabs, "owner", "about:blank", None)
            .await
            .unwrap();
        browser
            .preferences
            .write()
            .set_bool("record_keys", true, false);
        browser
            .preferences
            .write()
            .set_bool("record_clicks", true, false);
        assert!(
            browser
                .command(
                    &tabs,
                    "owner",
                    interface::Command::Record {
                        page: 1,
                        active: true
                    }
                )
                .await
                .is_err()
        );
        let clicks: Vec<_> = {
            let commands = if malformed {
                peer.asked.lock()
            } else {
                asked.lock()
            };
            commands
                .iter()
                .filter(|(_, m, _)| m == "Page.setInputVisualization")
                .map(|(_, _, p)| p["clicks"].clone())
                .collect()
        };
        assert_eq!(clicks, [json!(true), json!(false)]);
        browser.shutdown().await;
        // The unused control peer was never connected in the explicit-error fixture.
        if malformed {
            peer.close().await;
        } else {
            peer.ended.abort();
            let _ = peer.ended.await;
        }
    }
}

#[tokio::test]
async fn a_disappeared_viewer_expires_without_interrupting_a_renewed_viewer() {
    use interface::Command;
    let asked = Arc::default();
    let port = endpoint(Arc::clone(&asked)).await;
    let dir = tempfile::tempdir().unwrap();
    let browser = Browser::new(dir.path(), Vec::new());
    browser.attach(port, "/browser").await.unwrap();
    let tabs = answer::Tabs::default();
    browser
        .open_for(&tabs, "owner", "about:blank", None)
        .await
        .unwrap();
    for viewer in ["window", "phone"] {
        browser
            .command(
                &tabs,
                "owner",
                Command::Show {
                    page: 1,
                    viewer: viewer.into(),
                    visible: true,
                },
            )
            .await
            .unwrap();
    }
    browser
        .command(
            &tabs,
            "owner",
            Command::Control {
                page: 1,
                take: true,
            },
        )
        .await
        .unwrap();
    tokio::time::pause();
    tokio::time::advance(std::time::Duration::from_secs(8)).await;
    tokio::time::resume();
    browser
        .command(
            &tabs,
            "owner",
            Command::Show {
                page: 1,
                viewer: "phone".into(),
                visible: true,
            },
        )
        .await
        .unwrap();
    tokio::time::pause();
    tokio::time::advance(std::time::Duration::from_secs(8)).await;
    tokio::time::resume();
    tokio::task::yield_now().await;
    assert!(tabs.snapshot("owner")[0].controlled);
    assert!(
        !asked
            .lock()
            .iter()
            .any(|(_, m, _)| m == "Page.stopScreencast")
    );
    tokio::time::pause();
    tokio::time::advance(std::time::Duration::from_secs(8)).await;
    tokio::time::resume();
    tokio::time::timeout(std::time::Duration::from_secs(20), async {
        while tabs.snapshot("owner")[0].controlled {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    browser
        .command(
            &tabs,
            "owner",
            Command::Act {
                page: 1,
                action: "close".into(),
            },
        )
        .await
        .unwrap();
    assert_eq!(
        asked
            .lock()
            .iter()
            .filter(|(_, m, _)| m == "Page.stopScreencast")
            .count(),
        1
    );
}

/// Deliberate local process probe, excluded from the fast fixture suite. No account or network
/// page is used: only a private profile, a synthetic cookie and Chromium's explicit crash hook.
#[test]
#[ignore = "manual local Chromium lifecycle measurement"]
fn local_browser_recovery_and_profile_flush_measure() {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let dir = tempfile::tempdir().unwrap();
        let browser = Browser::new(dir.path(), Vec::new());
        let page = browser.open("about:blank").await.unwrap();
        let cdp = browser.cdp().await.unwrap();
        cdp.call(None,"Storage.setCookies",json!({"cookies":[{
            "name":"synthetic_fixture","value":"one","url":"https://example.test/","expires":4102444800_f64
        }]})).await.unwrap();
        browser.close(&page).await.unwrap();
        assert!(!browser.running().await);
        let page = browser.open("about:blank").await.unwrap();
        let fresh = browser.cdp().await.unwrap();
        let cookies = fresh.call(None,"Storage.getCookies",json!({})).await.unwrap();
        assert!(cookies["cookies"].as_array().unwrap().iter().any(|c|c["name"]=="synthetic_fixture"));
        assert!(!Arc::ptr_eq(&fresh,&cdp));
        assert!(matches!(fresh.call(None,"Browser.crash",json!({})).await,Err(CdpError::Gone(_))));
        assert!(!browser.running().await);
        let next = browser.open("data:text/html,<body>recovered</body>").await.unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(20), async {
            while browser.text(&next).await.unwrap() != "recovered" { tokio::task::yield_now().await; }
        }).await.unwrap();
        browser.close(&next).await.unwrap();
        drop(page);
    });
}

/// Deliberate local measure, excluded from the fast fixture suite: a1pa's own Chromium streams
/// the frames of a moving page to the panel (a headless browser drawn with the GPU sent none
/// on Windows). No account or network page is used.
#[test]
#[ignore = "manual local Chromium frames measurement"]
fn local_browser_streams_frames_measure() {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let dir = tempfile::tempdir().unwrap();
        let browser = Browser::new(dir.path(), Vec::new());
        let tabs = answer::Tabs::default();
        let moving = "data:text/html,<p id=t>0</p><script>let n=0;setInterval(()=>{t.textContent=++n},100)</script>";
        browser
            .open_for(&tabs, "owner", moving, None)
            .await
            .unwrap();
        browser
            .command(
                &tabs,
                "owner",
                interface::Command::Show {
                    page: 1,
                    viewer: "measure".into(),
                    visible: true,
                },
            )
            .await
            .unwrap();
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        let frames = tabs.snapshot("owner")[0].picture.serial;
        eprintln!("frames in 2 s: {frames}");
        assert!(frames >= 10, "a moving page streams its frames");
        browser
            .command(
                &tabs,
                "owner",
                interface::Command::Act {
                    page: 1,
                    action: "close".into(),
                },
            )
            .await
            .unwrap();
    });
}
