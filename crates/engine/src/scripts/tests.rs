use std::time::{Duration, Instant};

use super::{State, declared, neighbour_var, run};

/// The file's scripts in their names' order, a service with its health, one with nothing to run,
/// one written wrong and a name no line could show left out; a file that does not read says the
/// reader's reason and its line. A run stands failed as every interface says it.
#[test]
fn the_file_declares_scripts_and_services() {
    let text = r#"
setup = ["npm install"]

[scripts.web]
run = "npm run dev"
service = true
health = "/healthz"

[scripts.test]
run = "cargo test"

[scripts.empty]
run = "  "

[scripts.wrong]
service = true

[scripts."a\tb"]
run = "x"
"#;
    let scripts = declared(text).unwrap();
    let names: Vec<(&str, bool, Option<&str>)> = scripts
        .iter()
        .map(|s| (s.name.as_str(), s.service, s.health.as_deref()))
        .collect();
    assert_eq!(
        names,
        [("test", false, None), ("web", true, Some("/healthz"))]
    );
    let why = declared("[scripts.x]\nrun = 1\n[scripts.x\n").unwrap_err();
    assert!(why.ends_with("(line 3)"), "{why}");
    assert_eq!(declared("setup = []").unwrap(), Vec::new());
    assert!(State::Exited(Some(2)).failed() && State::Unhealthy.failed());
    assert!(!State::Exited(Some(0)).failed() && !State::NoAnswer.failed());
}

/// An output keeps its end, from a line's start; a neighbour's variable is its name in capitals;
/// a health answer reads by its status line.
#[test]
fn outputs_keep_their_end_and_answers_read() {
    let mut out = Vec::new();
    run::keep(&mut out, &vec![b'a'; super::KEEP - 2]);
    run::keep(&mut out, b"\nlast line\n");
    assert_eq!(out, b"last line\n");
    assert_eq!(neighbour_var("api-v2"), "A1PA_SERVICE_API_V2_URL");
    assert_eq!(run::status(b"HTTP/1.1 204 No Content\r\n"), Some(204));
    assert_eq!(run::status(b"SSH-2.0"), None);
}

/// A script runs in its repository and ends with its output kept; a service gets its port and
/// is stopped with what it started; an unknown name or a folder-less conversation says why.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_project_runs_its_scripts_and_services() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("shop");
    std::fs::create_dir_all(repo.join(".a1pa")).unwrap();
    std::fs::write(
        repo.join(".a1pa/worktree.toml"),
        "[scripts.hello]\nrun = \"echo hello from $A1PA_SOURCE\"\n\n\
         [scripts.web]\nrun = \"echo port $A1PA_PORT && sleep 30\"\nservice = true\n",
    )
    .unwrap();
    let ok = std::process::Command::new("git")
        .args(["init", "-q"])
        .current_dir(&repo)
        .status()
        .is_ok_and(|s| s.success());
    if !ok || crate::copies::setup::shell(dir.path()).is_none() && cfg!(windows) {
        return;
    }
    let e = crate::plans::tests::engine(&dir.path().join("data"));
    let id = e.create_in(vec![repo.clone()]).id;
    let listed = e.scripts(&id).await.unwrap();
    assert_eq!(listed.scripts.len(), 2);
    let end = Instant::now() + Duration::from_secs(20);
    let started = e.start_script(&id, "hello").await.unwrap();
    assert_eq!(started.state, State::Running);
    let run_of = |name: &str| {
        e.script_runs()
            .into_iter()
            .find(|r| r.name == name)
            .map(|r| r.state)
    };
    while run_of("hello") != Some(State::Exited(Some(0))) {
        assert!(Instant::now() < end, "ended in time: {:?}", run_of("hello"));
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let said = e.script_output(&id, "hello", 0).expect("it ran there");
    assert!(said.text.unwrap_or_default().contains("hello from"));
    // Read again from the change it gave, it sends no text: nothing changed.
    assert_eq!(e.script_output(&id, "hello", said.seq).unwrap().text, None);
    let web = e.start_script(&id, "web").await.unwrap();
    let port = web.port.expect("a service has its port");
    let again = e.start_script(&id, "web").await.unwrap();
    assert_eq!(again.started, web.started, "one at work is the answer");
    while !e
        .script_output(&id, "web", 0)
        .and_then(|o| o.text)
        .unwrap_or_default()
        .contains(&format!("port {port}"))
    {
        assert!(Instant::now() < end, "told its port in time");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    e.stop_script(&id, "web");
    while run_of("web") != Some(State::Stopped) {
        assert!(Instant::now() < end, "stopped in time: {:?}", run_of("web"));
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(
        e.start_script(&id, "nope").await,
        Err(super::Unoffered::NoScript("nope".into()))
    );
    let bare = e.create_in(Vec::new()).id;
    assert_eq!(e.scripts(&bare).await, Err(super::Unoffered::NoFolder));
    tokio::task::spawn_blocking(move || e.shutdown())
        .await
        .unwrap();
}
