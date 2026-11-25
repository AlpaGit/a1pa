use super::*;
use discover::{Kind, Source};
use rusqlite::Connection;

fn source(database: std::path::PathBuf, kind: Kind) -> Source {
    Source {
        profile: Profile {
            id: "fixture".into(),
            label: "Fixture".into(),
        },
        #[cfg(windows)]
        root: database.parent().unwrap().to_path_buf(),
        database,
        kind,
        #[cfg(not(windows))]
        secret: "fixture",
    }
}

#[test]
fn chromium_preserves_scope_and_counts_protected_partitioned_expired_rows() {
    let dir = tempfile::tempdir().unwrap();
    let database = dir.path().join("Cookies");
    let connection = Connection::open(&database).unwrap();
    connection.execute_batch("CREATE TABLE meta(key TEXT,value TEXT); INSERT INTO meta VALUES('version','24'); CREATE TABLE cookies(host_key TEXT,name TEXT,value TEXT,encrypted_value BLOB,path TEXT,expires_utc INTEGER,is_secure INTEGER,is_httponly INTEGER,samesite INTEGER,top_frame_site_key TEXT); INSERT INTO cookies VALUES('only.example.test','host','one',X'','/',0,1,1,-1,''); INSERT INTO cookies VALUES('.example.test','domain','two',X'','/',0,1,0,1,''); INSERT INTO cookies VALUES('.example.test','protected','',X'763230010203','/',0,1,1,2,''); INSERT INTO cookies VALUES('.example.test','partitioned','three',X'','/',0,1,1,2,'https://first.test'); INSERT INTO cookies VALUES('.example.test','expired','four',X'','/',11644473601000000,1,1,2,'');").unwrap();
    drop(connection);
    let before = std::fs::read(&database).unwrap();
    let loaded = read::load_with(&source(database.clone(), Kind::Chromium), None).unwrap();
    assert_eq!(loaded.cookies.len(), 2);
    assert_eq!(loaded.report.protected, 1);
    assert_eq!(loaded.report.partitioned, 1);
    assert_eq!(loaded.report.expired, 1);
    let host = serde_json::to_value(&loaded.cookies[0]).unwrap();
    assert_eq!(host["url"], "https://only.example.test/");
    assert!(host.get("domain").is_none());
    assert!(host.get("sameSite").is_none());
    assert!(host.get("expires").is_none());
    assert_eq!(host["httpOnly"], true);
    let domain = serde_json::to_value(&loaded.cookies[1]).unwrap();
    assert_eq!(domain["domain"], ".example.test");
    assert_eq!(domain["sameSite"], "Lax");
    assert_eq!(std::fs::read(database).unwrap(), before);
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
fn firefox_live_wal_and_millisecond_expiry_keep_containers_separate() {
    let dir = tempfile::tempdir().unwrap();
    let database = dir.path().join("cookies.sqlite");
    let connection = Connection::open(&database).unwrap();
    connection.execute_batch("PRAGMA journal_mode=WAL; PRAGMA user_version=16; CREATE TABLE moz_cookies(host TEXT,name TEXT,value TEXT,path TEXT,expiry INTEGER,isSecure INTEGER,isHttpOnly INTEGER,sameSite INTEGER,originAttributes TEXT); INSERT INTO moz_cookies VALUES('example.test','regular','one','/',4102444800000,1,1,0,''); INSERT INTO moz_cookies VALUES('example.test','container','two','/',4102444800000,1,1,0,'^userContextId=2'); INSERT INTO moz_cookies VALUES('example.test','partition','three','/',4102444800000,1,1,0,'^partitionKey=%28https%2Cother.test%29');").unwrap();
    let loaded = read::load_with(&source(database, Kind::Firefox), None).unwrap();
    assert_eq!(loaded.cookies.len(), 1);
    assert_eq!(loaded.report.partitioned, 2);
    let cookie = serde_json::to_value(&loaded.cookies[0]).unwrap();
    assert_eq!(cookie["expires"].as_f64(), Some(4102444800.0));
    assert_eq!(cookie["sameSite"], "None");
    drop(connection);
}

#[test]
fn discovery_reads_metadata_without_opening_cookie_files() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("browser");
    std::fs::create_dir_all(root.join("Default/Network")).unwrap();
    std::fs::write(root.join("Default/Network/Cookies"), b"not a database").unwrap();
    let mut profiles = Vec::new();
    discover::chromium(&mut profiles, "Browser", &root, "fixture");
    assert_eq!(profiles.len(), 1);
    assert_eq!(profiles[0].profile.label, "Browser: Default");
    assert_eq!(profiles[0].profile.id.len(), 64);
    let firefox = dir.path().join("firefox");
    std::fs::create_dir_all(firefox.join("Profiles/user")).unwrap();
    std::fs::write(
        firefox.join("profiles.ini"),
        "[Profile0]\nName=Personal\nIsRelative=1\nPath=Profiles/user\n",
    )
    .unwrap();
    std::fs::write(
        firefox.join("Profiles/user/cookies.sqlite"),
        b"not a database",
    )
    .unwrap();
    discover::firefox(&mut profiles, &firefox);
    assert_eq!(profiles[1].profile.label, "Firefox: Personal");
}

#[test]
fn import_uses_the_shared_browser_and_keeps_valid_rows_after_a_cdp_rejection() {
    use std::sync::Arc;
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let dir = tempfile::tempdir().unwrap();
        let database = dir.path().join("Cookies");
        let connection = Connection::open(&database).unwrap();
        connection.execute_batch("CREATE TABLE meta(key TEXT,value TEXT); INSERT INTO meta VALUES('version','24'); CREATE TABLE cookies(host_key TEXT,name TEXT,value TEXT,encrypted_value BLOB,path TEXT,expires_utc INTEGER,is_secure INTEGER,is_httponly INTEGER); INSERT INTO cookies VALUES('example.test','first','one',X'','/',0,1,1); INSERT INTO cookies VALUES('example.test','invalid;name','two',X'','/',0,1,1); INSERT INTO cookies VALUES('.example.test','last','three',X'','/',0,1,1);").unwrap();
        drop(connection);
        let loaded = read::load_with(&source(database, Kind::Chromium), None).unwrap();
        let asked = Arc::new(parking_lot::Mutex::new(Vec::new()));
        let port = crate::browser::tests::endpoint::endpoint(Arc::clone(&asked)).await;
        let browser = crate::browser::Browser::new(dir.path(), Vec::new());
        browser.attach(port,"/devtools/browser/test").await.unwrap();
        let tabs = crate::browser::answer::Tabs::default();
        let report = browser.import_cookies(&tabs,"fixture",loaded).await.unwrap();
        assert_eq!((report.imported,report.rejected),(2,1));
        assert_eq!(tabs.snapshot("fixture").len(),1);
        assert!(tabs.snapshot("other").is_empty());
        let asked = asked.lock();
        let cookies:Vec<_> = asked.iter().filter(|(_,method,_)|method=="Storage.setCookies").collect();
        assert_eq!(cookies.len(),3);
        assert_eq!(cookies[0].0,None);
        assert_eq!(cookies[0].2["cookies"][0]["value"],"one");
        assert_eq!(cookies[2].2["cookies"][0]["domain"],".example.test");
    });
}

#[tokio::test]
async fn closing_the_last_page_waits_for_an_import_lease_before_closing_the_browser() {
    let peer = crate::browser::tests::lifecycle::Peer::new().await;
    peer.hold_cookie
        .store(true, std::sync::atomic::Ordering::Release);
    let dir = tempfile::tempdir().unwrap();
    let database = dir.path().join("cookies.sqlite");
    let connection = Connection::open(&database).unwrap();
    connection.execute_batch("CREATE TABLE moz_cookies(host TEXT,name TEXT,value TEXT,path TEXT,expiry INTEGER,isSecure INTEGER,isHttpOnly INTEGER); INSERT INTO moz_cookies VALUES('example.test','fixture','value','/',4102444800,1,1);").unwrap();
    drop(connection);
    let loaded = read::load_with(&source(database, Kind::Firefox), None).unwrap();
    let browser = crate::browser::Browser::new(dir.path(), Vec::new());
    browser.attach(peer.port, "/browser").await.unwrap();
    let tabs = crate::browser::answer::Tabs::default();
    let import = browser.import_cookies(&tabs, "fixture", loaded);
    tokio::pin!(import);
    tokio::select! {
        result = &mut import => panic!("import ended before cookie reply: {result:?}"),
        _ = peer.until("Storage.setCookies", 1) => {},
    }
    browser
        .command(
            &tabs,
            "fixture",
            crate::browser::interface::Command::Act {
                page: 1,
                action: "close".into(),
            },
        )
        .await
        .unwrap();
    assert!(
        browser.running().await,
        "pending import retains its process with no visible page"
    );
    assert!(
        !peer
            .asked
            .lock()
            .iter()
            .any(|(_, m, _)| m == "Browser.close")
    );
    peer.sent
        .send(serde_json::json!({"id":peer.pending_cookie.lock().unwrap(),"result":{}}))
        .unwrap();
    assert_eq!(import.await.unwrap().imported, 1);
    peer.until("Browser.close", 1).await;
    tokio::time::timeout(std::time::Duration::from_secs(20), async {
        while browser.running().await {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    peer.close().await;
}
