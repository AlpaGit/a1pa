use serde_json::json;

use super::*;

/// What a held process reads of the stream, in order.
fn held(lines: &[Value]) -> Jobs {
    let mut jobs = Jobs {
        holding: true,
        ..Jobs::default()
    };
    for l in lines {
        jobs.read(l, 1_000);
    }
    jobs
}

fn set(ids: &[(&str, &str)]) -> Value {
    let tasks: Vec<Value> = ids
        .iter()
        .map(|(id, what)| json!({"task_id": id, "task_type": "local_bash", "description": what}))
        .collect();
    json!({"type": "system", "subtype": "background_tasks_changed", "tasks": tasks})
}

fn ended(id: &str, status: &str) -> Value {
    json!({"type": "system", "subtype": "task_notification", "task_id": id, "status": status, "summary": "Done"})
}

/// A live Monitor's observations must reach the conversation before its unseen follow-up is
/// interrupted. Replays are silent; human input and peer/scheduled messages are not observations.
#[test]
fn a_live_monitors_observations_are_delivered_once() {
    let mut jobs = held(&[json!({"subtype":"background_tasks_changed","tasks":[{
        "task_id":"watch","run_id":"watch-run","task_type":"local_bash","shell_kind":"monitor","description":"Wait for tests"
    }]})]);
    let mut notice = json!({"type":"user","uuid":"notice-1","origin":{"kind":"task-notification","runId":"watch-run"},
        "message":{"content":[{"type":"text","text":"Tests passed"}]}});
    let report = jobs.observation(&notice).unwrap();
    assert!(
        report.contains("Tests passed")
            && report.contains("not a message or approval from the user")
    );
    assert_eq!(jobs.observation(&notice), None);
    assert_eq!(jobs.live().len(), 1); // An observation is not a job's completion.
    let mut other = notice.clone();
    other["uuid"] = json!("other-run-notice");
    other["origin"]["runId"] = json!("command-run");
    assert_eq!(jobs.observation(&other), None);
    notice["uuid"] = json!("notice-2");
    notice["origin"]["kind"] = json!("human");
    assert_eq!(jobs.observation(&notice), None);
    notice["origin"] = json!({"kind":"task-notification","subkind":"peer-send-message"});
    assert_eq!(jobs.observation(&notice), None);
    jobs.read(&ended("watch", "completed"), 2000);
    jobs.read(&ended("watch", "completed"), 2001);
    assert_eq!(jobs.ended.len(), 1);
}

/// A notification that comes after the set that no longer has its job still knows the job's
/// words; one of work never told in the background is the turn's own; a stop by Claude Code
/// itself is reported, one by the user never; a stop's output file is kept to end what it left
/// running.
#[test]
fn an_end_is_reported_in_either_order_and_never_for_the_users_stop() {
    let mut jobs = held(&[
        set(&[
            ("b1", "npm run dev"),
            ("b2", "cargo test"),
            ("b3", "npm run lint"),
        ]),
        set(&[("b1", "npm run dev"), ("b3", "npm run lint")]),
    ]);
    assert!(jobs.unsaid.contains("b2"));
    jobs.read(&ended("b2", "completed"), 2_000);
    assert!(jobs.unsaid.is_empty());
    lock(&jobs.stopped).insert("b1".into());
    let mut stopped = ended("b1", "stopped");
    stopped["output_file"] = json!("C:/tmp/b1.output");
    jobs.read(&stopped, 2_000);
    let mut by_itself = ended("b3", "stopped");
    by_itself["output_file"] = json!("C:/tmp/b3.output");
    jobs.read(&by_itself, 2_000);
    let mut done = ended("b4", "completed");
    done["output_file"] = json!("C:/tmp/b4.output");
    jobs.read(&done, 2_000);
    // What a stop left running (the user's, Claude Code's own) is looked for in its output file,
    // never in that of work that ended by itself.
    assert_eq!(jobs.left, ["C:/tmp/b1.output", "C:/tmp/b3.output"]);
    jobs.read(&ended("t9", "completed"), 2_000);
    let said: Vec<(&str, &str, Ending)> = jobs
        .ended
        .iter()
        .map(|e| (e.id.as_str(), e.what.as_str(), e.ending))
        .collect();
    assert_eq!(
        said,
        [
            ("b2", "cargo test", Ending::Finished),
            ("b3", "npm run lint", Ending::Stopped)
        ]
    );
    assert!(jobs.live().is_empty());
}

/// A process that exits takes its work with it: each piece the user did not stop is reported
/// cut, a job gone from the set without its notification too.
#[test]
fn work_gone_with_the_process_is_reported_cut() {
    let mut jobs = held(&[
        set(&[("b1", "npm run dev"), ("b2", "cargo watch")]),
        set(&[("b1", "npm run dev")]),
    ]);
    jobs.cut();
    let cut: Vec<(&str, Ending)> = jobs
        .ended
        .iter()
        .map(|e| (e.id.as_str(), e.ending))
        .collect();
    assert_eq!(cut, [("b1", Ending::Cut), ("b2", Ending::Cut)]);
    assert_eq!(jobs.take_changed(), Some(Vec::new()));
}

/// An output reads as its terminal shows it: colors, titles and character sets gone, control
/// characters gone but new lines and tabs, a progress line at its last state.
#[test]
fn an_output_reads_as_its_terminal_shows_it() {
    let raw = "\u{1b}[32mok\u{1b}[0m\u{1b}(B\tdone\u{7}\n\u{1b}]0;title\u{7}50%\r100%\r\nend\u{8}";
    assert_eq!(plain(raw), "ok\tdone\n100%\nend");
}

/// A report says the work's words and how it ended, and fences its output's end with more
/// backticks than the output holds.
#[test]
fn a_report_fences_its_output_whole() {
    let e = Ended {
        id: "b1".into(),
        kind: JobKind::Command,
        what: "cargo test".into(),
        ending: Ending::Failed,
        summary: "2 failed".into(),
        output_file: Some("C:/tmp/b1.output".into()),
    };
    let r = report(&e, Some("see ```rust\nfn x() {}\n```\n"));
    assert!(r.starts_with("[Background] A command you left running in the background when your turn ended failed: cargo test. Claude Code's summary: 2 failed"), "{r}");
    assert!(r.contains("\n````\nsee ```rust"), "{r}");
    assert!(r.ends_with("Its whole output: C:/tmp/b1.output"), "{r}");
    let blank = Ended {
        what: String::new(),
        output_file: None,
        summary: String::new(),
        ..e
    };
    assert!(report(&blank, None).ends_with("ended failed."));
}

struct NoTools;

impl alpaa_core::ToolHost for NoTools {
    fn specs(&self) -> Arc<[alpaa_core::ToolSpec]> {
        Default::default()
    }

    fn call(&self, _: String, _: Value) -> BoxFuture<'static, alpaa_core::Say> {
        Box::pin(async { alpaa_core::Say::default() })
    }
}

/// A process that exits at once, leaving a command that holds its output open until the input
/// they share closes.
fn left_holding() -> tokio::process::Child {
    #[cfg(windows)]
    let mut command = {
        let mut c = tokio::process::Command::new("cmd");
        c.args(["/c", "start", "/b", "findstr", "x"]);
        c.creation_flags(0x0800_0000);
        c
    };
    #[cfg(not(windows))]
    let mut command = {
        let mut c = tokio::process::Command::new("sh");
        c.args(["-c", "exec 3<&0; cat <&3 &"]);
        c
    };
    command
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap()
}

/// A held process gone, a command of its work that still holds its output open never keeps the
/// held turn: it ends a moment later, and its folder goes with it.
#[tokio::test]
async fn a_command_holding_the_output_never_keeps_a_held_turn() {
    use tokio::io::AsyncBufReadExt;
    let mut child = left_holding();
    // Kept to the end: the command left running reads it, and ends once it closes.
    let _input = child.stdin.take();
    let lines = tokio::io::BufReader::new(child.stdout.take().unwrap()).lines();
    let scratch = crate::cli::Scratch::new(crate::cli::ScratchFor::Claude)
        .await
        .unwrap();
    let folder = scratch.path().to_path_buf();
    let jobs = Jobs::default();
    let (input, _) = tokio::sync::mpsc::unbounded_channel();
    let control = Control::new(input, &jobs);
    hold(Held {
        child,
        lines,
        writing: tokio::spawn(async {}),
        jobs,
        subagents: Default::default(),
        control,
        tools: Arc::new(NoTools),
        mode: None,
        scratch,
    });
    let started = std::time::Instant::now();
    while folder.exists() {
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "the held turn still waits on the output"
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}
