//! The user's own browser, as a fake: a `DevToolsActivePort` in a folder of the test's naming an
//! endpoint of the test's. Never a real browser, never the user's folders.

use super::*;
use crate::browser::user::Root;

/// A browser data folder of the test's whose `DevToolsActivePort` names `port`.
fn exposing(dir: &std::path::Path, port: u16) -> Vec<Root> {
    std::fs::write(
        dir.join("DevToolsActivePort"),
        format!("{port}\n/devtools/browser/fake\n"),
    )
    .unwrap();
    vec![Root {
        browser: Installed::Brave,
        dir: dir.to_path_buf(),
    }]
}

fn asked_for<'a>(asked: &'a endpoint::Asked, method: &'a str) -> Vec<(Option<String>, Value)> {
    asked
        .lock()
        .iter()
        .filter(|(_, m, _)| m == method)
        .map(|(s, _, p)| (s.clone(), p.clone()))
        .collect()
}

#[tokio::test]
async fn the_users_browser_serves_behind_their_tabs_on_one_connection_and_is_never_closed() {
    let asked: endpoint::Asked = Arc::default();
    // The fake takes one connection only: a second one would wait for its leave.
    let port = endpoint(Arc::clone(&asked)).await;
    let dir = tempfile::tempdir().unwrap();
    let browser = Browser::new(dir.path(), exposing(dir.path(), port));
    let tabs = answer::Tabs::default();
    browser
        .open_for(&tabs, "chat", "about:blank", None)
        .await
        .unwrap();
    assert_eq!(browser.serving(), Serving::User(Installed::Brave));
    assert!(browser.joins_user().await, "no cookie is imported there");
    let made = asked_for(&asked, "Target.createTarget");
    assert_eq!(
        made[0].1["background"],
        json!(true),
        "behind the user's tab"
    );
    assert_eq!(
        asked_for(&asked, "Emulation.setFocusEmulationEnabled"),
        [(Some("S1".to_owned()), json!({"enabled": true}))],
        "a tab behind another keeps drawing"
    );
    browser
        .command(
            &tabs,
            "chat",
            interface::Command::Act {
                page: 1,
                action: "close".into(),
            },
        )
        .await
        .unwrap();
    assert!(tabs.snapshot("chat").is_empty());
    assert!(
        browser.running().await,
        "the connection outlives a1pa's last tab"
    );
    browser
        .open_for(&tabs, "chat", "about:blank", None)
        .await
        .unwrap();
    assert_eq!(asked_for(&asked, "Target.createTarget").len(), 2);
    browser.shutdown().await;
    assert!(!browser.running().await);
    assert!(
        asked_for(&asked, "Browser.close").is_empty(),
        "a1pa never closes the user's browser"
    );
    assert_eq!(
        asked_for(&asked, "Target.closeTarget"),
        [(None, json!({"targetId": "T1"}))]
    );
}

#[tokio::test]
async fn the_last_page_of_the_users_browser_is_left_blank_rather_than_closed() {
    // This peer lists no other page: a1pa's tab is all the browser shows.
    let peer = lifecycle::Peer::new().await;
    let dir = tempfile::tempdir().unwrap();
    let browser = Browser::new(dir.path(), exposing(dir.path(), peer.port));
    let tabs = answer::Tabs::default();
    browser
        .open_for(&tabs, "chat", "about:blank", None)
        .await
        .unwrap();
    browser
        .command(
            &tabs,
            "chat",
            interface::Command::Act {
                page: 1,
                action: "close".into(),
            },
        )
        .await
        .unwrap();
    assert!(asked_for(&peer.asked, "Target.closeTarget").is_empty());
    assert_eq!(
        asked_for(&peer.asked, "Page.navigate").last(),
        Some(&(Some("S1".to_owned()), json!({"url": "about:blank"})))
    );
    assert_eq!(
        asked_for(&peer.asked, "Target.detachFromTarget"),
        [(None, json!({"sessionId": "S1"}))]
    );
    browser.shutdown().await;
    peer.close().await;
}

/// A browser of the user's that takes each connection; `refuse`: it answers the request to
/// join with 403, as Chromium does when its user refuses, else it drops the connection. Counts
/// the requests.
async fn asked_browser(refuse: bool) -> (u16, Arc<std::sync::atomic::AtomicUsize>) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap();
    let port = listener.local_addr().unwrap().port();
    let asks = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counted = Arc::clone(&asks);
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut request = [0_u8; 1024];
            if stream.read(&mut request).await.is_ok_and(|n| n > 0) {
                counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                if refuse {
                    let _ = stream
                        .write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n")
                        .await;
                }
            }
        }
    });
    (port, asks)
}

#[tokio::test]
async fn a_refusal_is_not_asked_again_until_the_user_asks_and_a_cut_connection_is() {
    use std::sync::atomic::Ordering;
    let tabs = answer::Tabs::default();
    let (port, asks) = asked_browser(true).await;
    let dir = tempfile::tempdir().unwrap();
    let browser = Browser::new(dir.path(), exposing(dir.path(), port));
    assert!(browser.join_user(Join::Any).await.is_none());
    assert_eq!(browser.serving(), Serving::Own(Some(Installed::Brave)));
    assert!(browser.join_user(Join::Any).await.is_none());
    assert!(
        !browser.joins_user().await,
        "a1pa's own serves, cookies go there"
    );
    assert_eq!(
        asks.load(Ordering::SeqCst),
        1,
        "a refusal is not asked again"
    );
    browser.choose(&tabs, true).await.unwrap();
    assert_eq!(browser.serving(), Serving::User(Installed::Brave));
    assert!(browser.join_user(Join::Any).await.is_none());
    assert_eq!(
        asks.load(Ordering::SeqCst),
        2,
        "asked again on the user's word"
    );

    let (port, asks) = asked_browser(false).await;
    let dir = tempfile::tempdir().unwrap();
    let browser = Browser::new(dir.path(), exposing(dir.path(), port));
    for _ in 0..2 {
        assert!(browser.join_user(Join::Any).await.is_none());
    }
    assert_eq!(
        asks.load(Ordering::SeqCst),
        2,
        "a cut connection is asked again"
    );
}

#[tokio::test]
async fn setting_the_users_browser_aside_ends_the_wait_for_its_leave() {
    // A browser that takes the request and never answers, as one whose user has not looked.
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap();
    let port = listener.local_addr().unwrap().port();
    let held = tokio::spawn(async move {
        let mut kept = Vec::new();
        while let Ok((stream, _)) = listener.accept().await {
            kept.push(stream);
        }
    });
    let dir = tempfile::tempdir().unwrap();
    let browser = Browser::new(dir.path(), exposing(dir.path(), port));
    let tabs = answer::Tabs::default();
    let (joined, ()) = tokio::time::timeout(std::time::Duration::from_secs(20), async {
        tokio::join!(browser.join_user(Join::Any), async {
            while browser.serving() != Serving::Asking(Installed::Brave) {
                tokio::task::yield_now().await;
            }
            browser.choose(&tabs, false).await.unwrap();
        })
    })
    .await
    .expect("the wait for the user's leave never ended");
    assert!(joined.is_none());
    assert_eq!(browser.serving(), Serving::Own(Some(Installed::Brave)));
    held.abort();
}

#[tokio::test]
async fn a_port_file_nobody_listens_on_is_no_browser_of_the_users() {
    let closed = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap();
    let port = closed.local_addr().unwrap().port();
    drop(closed);
    let dir = tempfile::tempdir().unwrap();
    let browser = Browser::new(dir.path(), exposing(dir.path(), port));
    assert!(browser.join_user(Join::Any).await.is_none());
    assert_eq!(browser.serving(), Serving::Own(None));
    assert!(!browser.joins_user().await);
}

#[tokio::test]
async fn a_tab_the_user_closes_in_their_browser_leaves_a1pa() {
    let peer = lifecycle::Peer::new().await;
    let dir = tempfile::tempdir().unwrap();
    let browser = Browser::new(dir.path(), Vec::new());
    browser.attach(peer.port, "/browser").await.unwrap();
    let tabs = answer::Tabs::default();
    browser
        .open_for(&tabs, "owner", "about:blank", None)
        .await
        .unwrap();
    assert_eq!(tabs.snapshot("owner").len(), 1);
    peer.sent
        .send(json!({"method":"Target.detachedFromTarget","params":{"sessionId":"S1","targetId":"T1"}}))
        .unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(20), async {
        while !tabs.snapshot("owner").is_empty() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the closed tab never left the list");
    assert!(tabs.of("owner", 1).is_none());
    browser.shutdown().await;
    peer.close().await;
}

#[tokio::test]
async fn a_switch_of_browser_waits_for_an_import_in_flight() {
    let peer = lifecycle::Peer::new().await;
    let dir = tempfile::tempdir().unwrap();
    let browser = Browser::new(dir.path(), Vec::new());
    browser.attach(peer.port, "/browser").await.unwrap();
    let tabs = answer::Tabs::default();
    browser
        .open_for(&tabs, "owner", "about:blank", None)
        .await
        .unwrap();
    let import = browser.lease().await.unwrap();
    let mut switching = std::pin::pin!(browser.choose(&tabs, true));
    assert!(futures::poll!(&mut switching).is_pending());
    assert!(asked_for(&peer.asked, "Browser.close").is_empty());
    drop(import);
    switching.await.unwrap();
    assert_eq!(asked_for(&peer.asked, "Browser.close").len(), 1);
    peer.close().await;
}
