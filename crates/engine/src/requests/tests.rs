use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use super::*;
use crate::config::Paths;
use crate::{Engine, EngineEvent, Options};

struct FakeBoard {
    url: String,
    body: Arc<Mutex<String>>,
    puts: Arc<Mutex<Vec<(String, String)>>>,
    auths: Arc<Mutex<Vec<Option<String>>>>,
}

impl FakeBoard {
    async fn start(initial_json: &str) -> FakeBoard {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let body = Arc::new(Mutex::new(initial_json.to_string()));
        let puts = Arc::new(Mutex::new(Vec::new()));
        let auths = Arc::new(Mutex::new(Vec::new()));
        let (b, p, a) = (Arc::clone(&body), Arc::clone(&puts), Arc::clone(&auths));
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let (b, p, a) = (Arc::clone(&b), Arc::clone(&p), Arc::clone(&a));
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 8192];
                    let n = stream.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let first = req.lines().next().unwrap_or("");
                    let mut parts = first.split_whitespace();
                    let method = parts.next().unwrap_or("GET");
                    let path = parts.next().unwrap_or("/");
                    let auth = req
                        .lines()
                        .find(|l| l.to_ascii_lowercase().starts_with("authorization:"))
                        .map(|l| l.split_once(':').map_or("", |x| x.1).trim().to_string());
                    a.lock().unwrap().push(auth);
                    let resp_body = if method == "PUT" {
                        let req_body = req.split("\r\n\r\n").nth(1).unwrap_or("").to_string();
                        p.lock().unwrap().push((path.to_string(), req_body));
                        r#"{"ok":true}"#.to_string()
                    } else {
                        b.lock().unwrap().clone()
                    };
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        resp_body.len(),
                        resp_body
                    );
                    let _ = stream.write_all(resp.as_bytes()).await;
                });
            }
        });
        FakeBoard {
            url: format!("http://{addr}/v1/staff/projects/stasis/tasks"),
            body,
            puts,
            auths,
        }
    }
}

fn test_engine(dir: &Path) -> (Engine, tokio::sync::mpsc::UnboundedReceiver<EngineEvent>) {
    let options = Options {
        paths: Paths::in_dir(dir),
        factory: Arc::new(|_, _| None),
        pricer: Arc::new(|_, _| 0),
    };
    Engine::start_on(tokio::runtime::Handle::current(), options)
}

#[test]
fn resolve_source_reads_worktree_toml_and_token_file_with_state_override() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::create_dir_all(root.join(".a1pa")).unwrap();
    std::fs::create_dir_all(root.join(".secrets")).unwrap();
    std::fs::write(
        root.join(".a1pa/worktree.toml"),
        "setup = [\"echo ok\"]\n\n[requests]\nurl = \"https://play-bubble.net/api/v1/staff/projects/stasis/tasks\"\ntoken_file = \".secrets/staff-inbox.token\"\n",
    )
    .unwrap();
    std::fs::write(
        root.join(".secrets/staff-inbox.token"),
        "# local token\nsecret-token-from-file\n",
    )
    .unwrap();

    let src = resolve_source(root, &ProjectState::default()).unwrap();
    assert_eq!(
        src.url,
        "https://play-bubble.net/api/v1/staff/projects/stasis/tasks"
    );
    assert_eq!(src.token.as_deref(), Some("secret-token-from-file"));
    assert!(src.from_file);
    assert!(src.token_from_file);

    let overridden = ProjectState {
        requests_url: Some("https://mustam.net/api/v1/staff/tasks".to_string()),
        requests_token: Some("manual-override".to_string()),
        ..Default::default()
    };
    let src2 = resolve_source(root, &overridden).unwrap();
    assert_eq!(src2.url, "https://mustam.net/api/v1/staff/tasks");
    assert_eq!(src2.token.as_deref(), Some("manual-override"));
    assert!(!src2.from_file);
    assert!(!src2.token_from_file);
}

#[test]
fn format_prompt_includes_f11_metadata_model_hint_and_trailer() {
    let item = RequestItem {
        id: 42,
        title: "Cumul de deux Dofus Sylvestre".to_string(),
        details: "Reproduit en combat sur Stasis.".to_string(),
        author: "F11 (Zenpatsu)".to_string(),
        state: "todo".to_string(),
        fixed: false,
        created_at: "2026-12-01T10:00:00Z".to_string(),
        started_at: None,
        f11: Some(TaskF11 {
            report_id: 9201,
            last_report_id: 9205,
            occurrences: 3,
            reason: "f11".to_string(),
            discord_url: Some("https://discord.com/channels/1/2/3".to_string()),
        }),
    };
    let text = format_prompt("Stasis", &item, Some("Claude Opus 4.6"));
    assert!(text.contains("Demande #42 (Stasis) : Cumul de deux Dofus Sylvestre"));
    assert!(text.contains("rapport F11 #9201 (3 occurrences, dernier #9205)"));
    assert!(text.contains("Discord : https://discord.com/channels/1/2/3"));
    assert!(text.contains("Modele conseille pour la delegation : Claude Opus 4.6"));
    assert!(text.contains("Suivi: 42"));
}

#[tokio::test]
async fn poll_seeds_initial_tasks_then_notifies_and_auto_relays_new_arrivals() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path().join("stasis-repo");
    std::fs::create_dir_all(&project_dir).unwrap();
    let board = FakeBoard::start(
        r#"{"tasks":[{"id":10,"title":"Ancienne demande","details":"","author":"Zen","state":"todo","fixed":false,"created_at":"2026-12-01T09:00:00Z"}]}"#,
    )
    .await;

    let (engine, mut rx) = test_engine(&dir.path().join("data"));
    let orch = engine.create_in(vec![project_dir.clone()]);
    engine.set_project(
        &project_dir,
        ProjectState {
            orchestrator: Some(orch.id.clone()),
            requests_url: Some(board.url.clone()),
            requests_token: Some("tok-secret-123".to_string()),
            ..Default::default()
        },
    );

    // First poll: seeds #10 without notification or auto-relay.
    engine.inner.poll_project_requests(&project_dir).await;
    let snap = engine.requests();
    assert_eq!(snap.len(), 1);
    assert_eq!(snap[0].pending_count(), 1);
    assert_eq!(
        board
            .auths
            .lock()
            .unwrap()
            .last()
            .cloned()
            .flatten()
            .as_deref(),
        Some("Bearer tok-secret-123")
    );
    let mut arrived_first = false;
    while let Ok(ev) = rx.try_recv() {
        if matches!(ev, EngineEvent::RequestsArrived(_)) {
            arrived_first = true;
        }
    }
    assert!(!arrived_first, "initial seed must not notify");
    assert!(
        engine
            .inner
            .convs
            .lock()
            .get(&orch.id)
            .unwrap()
            .mail
            .is_empty(),
        "initial seed must not auto-relay"
    );

    // Second poll: #11 arrives -> emits RequestsArrived and auto-relays once to orchestrator.
    *board.body.lock().unwrap() = r#"{"tasks":[
        {"id":10,"title":"Ancienne demande","details":"","author":"Zen","state":"todo","fixed":false,"created_at":"2026-12-01T09:00:00Z"},
        {"id":11,"title":"Crash HDV","details":"Pile client","author":"F11 (Alpa)","state":"todo","fixed":false,"created_at":"2026-12-01T10:00:00Z"}
    ]}"#
    .to_string();
    engine.inner.poll_project_requests(&project_dir).await;

    let mut notice = None;
    while let Ok(ev) = rx.try_recv() {
        if let EngineEvent::RequestsArrived(n) = ev {
            notice = Some(n);
        }
    }
    let notice = notice.expect("new arrival must emit RequestsArrived");
    assert_eq!(notice.count, 1);
    assert_eq!(notice.first_id, 11);
    assert_eq!(notice.first_title, "Crash HDV");

    let mail = engine
        .inner
        .convs
        .lock()
        .get(&orch.id)
        .unwrap()
        .mail
        .clone();
    assert_eq!(mail.len(), 1);
    assert!(mail[0].text.contains("Demande #11"));
    assert!(mail[0].text.contains("Suivi: 11"));

    // Third poll with same tasks: no duplicate relay.
    engine.inner.poll_project_requests(&project_dir).await;
    assert_eq!(
        engine.inner.convs.lock().get(&orch.id).unwrap().mail.len(),
        1
    );

    // start_request sends PUT /{id} {"action":"start"}.
    engine.start_request(project_dir.clone(), 11);
    tokio::time::sleep(Duration::from_millis(80)).await;
    let puts = board.puts.lock().unwrap().clone();
    assert!(
        puts.iter()
            .any(|(path, body)| path.ends_with("/11") && body.contains("\"start\"")),
        "expected PUT start for #11, got {puts:?}"
    );
}

#[tokio::test]
async fn auto_relay_off_suppresses_orchestrator_mail_but_keeps_notice() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path().join("mustam-repo");
    std::fs::create_dir_all(&project_dir).unwrap();
    let board = FakeBoard::start(r#"{"tasks":[]}"#).await;

    let (engine, mut rx) = test_engine(&dir.path().join("data"));
    let orch = engine.create_in(vec![project_dir.clone()]);
    engine.set_project(
        &project_dir,
        ProjectState {
            orchestrator: Some(orch.id.clone()),
            requests_url: Some(board.url.clone()),
            requests_auto_relay_off: true,
            ..Default::default()
        },
    );
    engine.inner.poll_project_requests(&project_dir).await;
    while rx.try_recv().is_ok() {}

    *board.body.lock().unwrap() = r#"{"tasks":[{"id":7,"title":"Bug zaap","details":"","author":"Mod","state":"todo","fixed":false,"created_at":"2026-12-01T10:00:00Z"}]}"#.to_string();
    engine.inner.poll_project_requests(&project_dir).await;

    let mut notified = false;
    while let Ok(ev) = rx.try_recv() {
        if matches!(ev, EngineEvent::RequestsArrived(_)) {
            notified = true;
        }
    }
    assert!(notified);
    assert!(
        engine
            .inner
            .convs
            .lock()
            .get(&orch.id)
            .unwrap()
            .mail
            .is_empty()
    );
    let _ = PathBuf::from(&project_dir);
}
