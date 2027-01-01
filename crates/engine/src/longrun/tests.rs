//! Real commands, each kept by this test program itself, played as a1pa's own is
//! (`plays_the_keeper`).

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::*;
use crate::config::Paths;
use crate::{Engine, Options};

/// In a process started to be one, the keeper of the folder it is given; nothing otherwise.
#[test]
fn plays_the_keeper() {
    let dir = std::env::args_os().nth(3).map(PathBuf::from);
    if let Some(dir) = dir.filter(|d| d.join(keeper::SPEC).is_file()) {
        std::process::exit(keeper::keep(&dir, 4 << 20));
    }
}

fn engine(rt: &tokio::runtime::Runtime, dir: &Path) -> Engine {
    serve_with(|| {
        let args = vec!["longrun::tests::plays_the_keeper", "--exact"];
        Ok((std::env::current_exe()?, args))
    });
    crate::subchats::mail::tests_quiet(Duration::from_millis(1));
    let (engine, _rx) = Engine::start_on(
        rt.handle().clone(),
        Options {
            paths: Paths::in_dir(dir),
            factory: Arc::new(|_, _| None),
            pricer: Arc::new(|_, _| 0),
        },
    );
    engine
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap()
}

/// `is` true within 20 s, looked at often.
fn wait(what: &str, mut is: impl FnMut() -> bool) {
    let start = Instant::now();
    while !is() {
        assert!(start.elapsed() < Duration::from_secs(20), "waited: {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// What the local MCP server answers when the agent of `chat` calls the tool.
fn tool(rt: &tokio::runtime::Runtime, e: &Engine, chat: &str, name: &str, input: Value) -> String {
    let call = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": { "name": name, "arguments": input } });
    let said = rt.block_on(crate::mcp::one(&Arc::downgrade(&e.inner), chat, call));
    let content = &said.expect("an answer")["result"]["content"];
    content[0]["text"].as_str().unwrap().to_string()
}

/// The reports conversation `chat` got, on their way or logged.
fn reports(rt: &tokio::runtime::Runtime, e: &Engine, chat: &str) -> Vec<String> {
    // Read first: one logged meanwhile is in both, never in none.
    let mail = |m: &Meta| -> Vec<String> { m.mail.iter().map(|x| x.text.clone()).collect() };
    let mut mail = e.inner.convs.lock().get(chat).map(mail).unwrap_or_default();
    let mem = rt
        .block_on(e.inner.chat(chat))
        .expect("the chat")
        .mem
        .clone();
    let mut all: Vec<String> = (0..mem.count()).map(|i| mem.say(i, i + 1).0).collect();
    mail.retain(|t| !all.contains(t));
    all.extend(mail);
    all.retain(|t| alpaa_core::is_job_report(t));
    all
}

/// A command that waits for the file `gate` of its folder, a minute at most (a test that failed
/// leaves nothing), then does `then`.
fn once(gate: &str, then: &str) -> String {
    format!("until [ -f {gate} ] || [ $SECONDS -gt 40 ]; do sleep 0.02; done; {then}")
}

/// Ends the keeper of folder `dir` alone, as the system does when the machine stops.
fn kill_keeper(dir: &Path) {
    let ready: keeper::Ready = read(dir, keeper::READY).unwrap();
    let pid = ready.name.split('-').nth(2).unwrap();
    let (kill, args) = match cfg!(windows) {
        true => ("taskkill", ["/F", "/PID"]),
        false => ("kill", ["-s", "KILL"]),
    };
    let killed = std::process::Command::new(kill)
        .args(args)
        .arg(pid)
        .output();
    assert!(killed.unwrap().status.success());
}

fn started(answer: &str) -> String {
    let id = answer.strip_prefix("Running as ").expect(answer);
    id.split_once('.').expect(answer).0.to_string()
}

/// What an agent leaves running shows until it ends, tells the line asked about, then its end
/// with its exit code, its output and what it had left running: each once. The conversation keeps
/// the logs of its last commands only.
#[test]
fn a_command_left_running_says_its_line_then_its_end() {
    let _heavy = tempfile::heavy();
    let (rt, dir) = (runtime(), tempfile::tempdir().unwrap());
    let e = engine(&rt, dir.path());
    let chat = e.create_in(vec![dir.path().into()]).id;
    let old = |n: usize| Run {
        id: format!("old{n}"),
        what: "old".into(),
        command: "true".into(),
        since: 0,
        watched: false,
        stopped: false,
        ended: Some(Ended {
            at: 1,
            code: Some(0),
            cut: false,
            windows: false,
        }),
    };
    std::fs::create_dir_all(e.inner.run_dir("old0")).unwrap();
    std::fs::create_dir_all(e.inner.run_dir("old1")).unwrap();
    e.inner
        .convs
        .lock()
        .update(&chat, |m| m.background = (0..KEPT).map(old).collect());

    let then = "echo Ready now; sleep 60 >/dev/null 2>&1 & echo wrong >&2; exit 3";
    let asked =
        json!({ "command": once("go", then), "what": "The server", "tell_when": "never|ready" });
    let id = started(&tool(&rt, &e, &chat, prompt::RUN, asked));
    let jobs = e.jobs(&chat);
    assert_eq!((jobs.len(), jobs[0].what.as_str()), (1, "The server"));
    assert_eq!(e.background().jobs, 1);
    let working = e.working();
    assert!(
        working.left_running.iter().all(|l| l.goes_on),
        "{working:?}"
    );
    assert!(
        tool(&rt, &e, &chat, prompt::LIST, json!({}))
            .contains(&format!("- {id} (The server), running for"))
    );
    assert_eq!(reports(&rt, &e, &chat), [""; 0]);

    std::fs::write(dir.path().join("go"), "").unwrap();
    wait("its end", || e.jobs(&chat).is_empty());
    wait("its reports", || reports(&rt, &e, &chat).len() == 2);
    let said = reports(&rt, &e, &chat);
    assert!(
        said[0].contains("The server") && said[0].contains("\nReady now\n"),
        "{said:?}"
    );
    assert!(
        said[1].contains("ended with exit code 3: The server"),
        "{said:?}"
    );
    assert!(said[1].contains("\nReady now\nwrong\n"), "{said:?}");
    if cfg!(windows) {
        assert!(
            said[1].contains("What it had left running ended with it: "),
            "{said:?}"
        );
    }
    let log = said[1].rsplit_once("Its whole output: ").unwrap().1;
    assert_eq!(std::fs::read_to_string(log).unwrap(), "Ready now\nwrong\n");
    wait("the oldest log", || !e.inner.run_dir("old0").exists());
    assert!(e.inner.run_dir("old1").exists());
    e.shutdown();
}

/// a1pa quits: the commands go on. The next one shows what still runs and says each end once,
/// what ended meanwhile too, a keeper gone without a word (the machine restarted), a folder gone.
#[test]
fn a_command_outlives_a1pa_and_the_next_one_says_its_end() {
    let _heavy = tempfile::heavy();
    let (rt, dir) = (runtime(), tempfile::tempdir().unwrap());
    let first = engine(&rt, dir.path());
    let chat = first.create_in(vec![dir.path().into()]).id;
    let run = |name: &str| {
        let asked = json!({ "command": once(name, &format!("echo done {name}")), "what": name });
        started(&tool(&rt, &first, &chat, prompt::RUN, asked))
    };
    let (meanwhile, after, killed) = (run("meanwhile"), run("after"), run("killed"));
    let gone = |m: &mut Meta| {
        let lost = Run {
            id: "lost".into(),
            what: "lost".into(),
            ..m.background[0].clone()
        };
        m.background.push(lost);
    };
    first.inner.convs.lock().update(&chat, gone);
    first.shutdown();
    kill_keeper(&first.inner.run_dir(&killed));
    let ends = first.inner.run_dir(&meanwhile).join(keeper::END);
    drop(first);
    std::fs::write(dir.path().join("meanwhile"), "").unwrap();
    wait("the end with no a1pa", || ends.exists());

    let next = engine(&rt, dir.path());
    wait("the ends", || reports(&rt, &next, &chat).len() == 3);
    let said = reports(&rt, &next, &chat).join("\n");
    assert!(
        said.contains("exit code 0: meanwhile") && said.contains("\ndone meanwhile\n"),
        "{said}"
    );
    assert!(said.contains("cut before its end: lost"), "{said}");
    assert!(said.contains("cut before its end: killed"), "{said}");
    wait("one left", || next.jobs(&chat).len() == 1);
    assert_eq!(next.jobs(&chat)[0].what, "after");
    std::fs::write(dir.path().join("after"), "").unwrap();
    wait("its end", || reports(&rt, &next, &chat).len() == 4);
    wait("its log alone", || {
        std::fs::read_dir(next.inner.run_dir(&after))
            .unwrap()
            .count()
            == 1
    });
    next.shutdown();
    drop(next);

    let last = engine(&rt, dir.path());
    assert_eq!(last.jobs(&chat), []);
    assert_eq!(reports(&rt, &last, &chat).len(), 4);
    last.shutdown();
}

/// Stopped, a command ends with all it started and says nothing. In a branch the user goes on
/// in, its end is said there. Deleted for good, a conversation takes its commands and their logs.
#[test]
fn a_stop_a_branch_and_a_deletion_take_the_commands_with_them() {
    let _heavy = tempfile::heavy();
    let (rt, dir) = (runtime(), tempfile::tempdir().unwrap());
    let e = engine(&rt, dir.path());
    let (chat, branch) = (e.create_in(vec![dir.path().into()]).id, e.create().id);
    let run = |what: &str, command: String| {
        started(&tool(
            &rt,
            &e,
            &chat,
            prompt::RUN,
            json!({ "command": command, "what": what }),
        ))
    };
    let stopped = run("stopped", "sleep 60 & sleep 60".into());
    let moved = run("moved", once("go", "true"));
    e.stop_jobs(&chat, Some(&format!("{SOURCE}:{stopped}")));
    wait("the stop", || e.jobs(&chat).len() == 1);
    // Its agent's stop answers once it is over.
    let by_agent = run("by its agent", "sleep 60".into());
    let stop = json!({ "id": by_agent, "stop": true });
    let said = tool(&rt, &e, &chat, prompt::LIST, stop.clone());
    assert_eq!(said, format!("{by_agent} is stopped, with all it started."));
    wait("its place", || e.jobs(&chat).len() == 1);
    let again = tool(&rt, &e, &chat, prompt::LIST, stop);
    assert_eq!(again, format!("{by_agent} had ended already."));

    e.inner.runs_moved(&chat, &branch, 0);
    assert_eq!(e.jobs(&branch), [], "it began after what the branch keeps");
    e.inner.runs_moved(&chat, &branch, i64::MAX);
    assert_eq!((e.jobs(&chat).len(), e.jobs(&branch).len()), (0, 1));
    std::fs::write(dir.path().join("go"), "").unwrap();
    wait("its end", || reports(&rt, &e, &branch).len() == 1);
    assert_eq!(reports(&rt, &e, &chat), [""; 0]);

    let (left, log) = (run("left", "sleep 60".into()), e.inner.run_dir(&stopped));
    assert!(log.join(keeper::LOG).exists());
    let gone = e.inner.convs.lock().remove(&chat).unwrap();
    e.inner.runs_deleted(&gone);
    assert!(!log.exists());
    wait("its folder", || !e.inner.run_dir(&left).exists());
    assert!(e.inner.run_dir(&moved).exists(), "the branch keeps its own");
    e.shutdown();
}

/// A keeper that is not reached: nothing is ended, no other process either, and it is said. The
/// command goes on, and so does the wait for its end.
#[test]
fn a_stop_that_reaches_no_keeper_ends_nothing() {
    let _heavy = tempfile::heavy();
    let (rt, dir) = (runtime(), tempfile::tempdir().unwrap());
    let e = engine(&rt, dir.path());
    let chat = e.create_in(vec![dir.path().into()]).id;
    let asked = json!({ "command": once("go", "echo whole"), "what": "x" });
    let id = started(&tool(&rt, &e, &chat, prompt::RUN, asked));
    let run = e.inner.run_dir(&id);
    let lost = keeper::Ready {
        name: "a1pa-run-none".into(),
        desktop: None,
    };
    keeper::place(&run, keeper::READY, &lost).unwrap();
    let _ = std::fs::remove_file(run.join(keeper::ASK));
    let stop = json!({ "id": id, "stop": true });
    let said = tool(&rt, &e, &chat, prompt::LIST, stop);
    assert!(said.contains("nothing was ended"), "{said}");
    std::fs::write(dir.path().join("go"), "").unwrap();
    wait("its end", || reports(&rt, &e, &chat).len() == 1);
    assert!(reports(&rt, &e, &chat)[0].contains("\nwhole\n"));
    e.shutdown();
}

/// The one run of `chat`, as its meta says it.
fn the_run(e: &Engine, chat: &str) -> Run {
    let convs = e.inner.convs.lock();
    let runs = &convs.get(chat).expect("the chat").background;
    assert_eq!(runs.len(), 1, "{runs:?}");
    runs[0].clone()
}

/// The minute of the trash is counted from there, across a restart, and is that putting's only.
#[test]
fn a_command_of_the_trash_has_its_whole_minute() {
    let _heavy = tempfile::heavy();
    let (rt, dir) = (runtime(), tempfile::tempdir().unwrap());
    let first = engine(&rt, dir.path());
    let went = now_ms() - 5_000;
    let chats = [went, went - 60_000].map(|at| {
        let chat = first.create_in(vec![dir.path().into()]).id;
        let asked = json!({ "command": once("go", "true"), "what": "x" });
        started(&tool(&rt, &first, &chat, prompt::RUN, asked));
        let bin = |m: &mut Meta| m.trashed = Some(at);
        first.inner.convs.lock().update(&chat, bin);
        chat
    });
    first.shutdown();
    drop(first);

    let e = engine(&rt, dir.path());
    assert!(!the_run(&e, &chats[0]).stopped, "five seconds after");
    wait("the one whose minute is over", || {
        the_run(&e, &chats[1]).ended.is_some()
    });
    // An alarm of an earlier time there, the conversation back since.
    e.inner.binned(&chats[0], went - 1_000);
    assert!(!the_run(&e, &chats[0]).stopped);
    e.inner.binned(&chats[0], went);
    wait("the other", || the_run(&e, &chats[0]).ended.is_some());
    e.shutdown();
}

/// What stands in the way of conversation `chat`'s meta being written.
fn unwritable(e: &Engine, chat: &str) {
    e.inner.saver.flush();
    let meta = e.inner.convs.lock().dir(chat).join("meta.json");
    std::fs::remove_file(&meta).unwrap();
    std::fs::create_dir(&meta).unwrap();
}

/// A command the disk does not know of never starts.
#[test]
fn a_command_that_cannot_be_recorded_does_not_run() {
    let _heavy = tempfile::heavy();
    let (rt, dir) = (runtime(), tempfile::tempdir().unwrap());
    let e = engine(&rt, dir.path());
    let chat = e.create_in(vec![dir.path().into()]).id;
    unwritable(&e, &chat);
    let asked = json!({ "command": "echo ran > ran", "what": "x" });
    let said = tool(&rt, &e, &chat, prompt::RUN, asked);
    assert!(said.contains("could not be saved"), "{said}");
    assert_eq!(e.jobs(&chat), []);
    let left = std::fs::read_dir(dir.path().join("data").join("background"));
    assert_eq!(left.unwrap().count(), 0);
    e.shutdown();
}

/// On its way to a branch, a command is named by one of the two at least on the disk, whatever
/// stops in between; named by both, the next start keeps the branch's.
#[test]
fn a_command_that_moves_always_has_one_owner() {
    let _heavy = tempfile::heavy();
    let (rt, dir) = (runtime(), tempfile::tempdir().unwrap());
    let first = engine(&rt, dir.path());
    let chat = first.create_in(vec![dir.path().into()]).id;
    let asked = json!({ "command": once("go", "true"), "what": "x" });
    let id = started(&tool(&rt, &first, &chat, prompt::RUN, asked));
    let [lost, branch] = ["lost", "branch"].map(|_| first.create().id);
    unwritable(&first, &lost);
    first.inner.runs_moved(&chat, &lost, i64::MAX);
    assert_eq!(the_run(&first, &chat).id, id, "the target is not written");
    first
        .inner
        .convs
        .lock()
        .update(&lost, |m| m.background.clear());

    // The target written, the source not yet: a1pa stops there.
    let run = the_run(&first, &chat);
    let later = |m: &mut Meta| {
        m.created += 10;
        m.background.push(run);
    };
    first.inner.convs.lock().update(&branch, later);
    first.shutdown();
    drop(first);

    let e = engine(&rt, dir.path());
    assert_eq!(the_run(&e, &branch).id, id);
    let of = |chat: &str| e.inner.convs.lock().get(chat).unwrap().background.len();
    assert_eq!(of(&chat), 0);
    std::fs::write(dir.path().join("go"), "").unwrap();
    wait("its end", || reports(&rt, &e, &branch).len() == 1);
    assert_eq!(reports(&rt, &e, &chat), [""; 0]);
    e.shutdown();
}

/// Deleted for good, a conversation leaves no command behind, wherever a1pa stops on the way:
/// each is marked to end first, and one that no conversation names any more ends at the start.
#[test]
fn a_deleted_conversation_leaves_no_command_running() {
    let _heavy = tempfile::heavy();
    let (rt, dir) = (runtime(), tempfile::tempdir().unwrap());
    let first = engine(&rt, dir.path());
    let ran = ["marked", "gone", "refused"].map(|what| {
        let chat = first.create_in(vec![dir.path().into()]).id;
        let asked = json!({ "command": "sleep 60", "what": what });
        let id = started(&tool(&rt, &first, &chat, prompt::RUN, asked));
        let bin = |m: &mut Meta| m.trashed = Some(now_ms());
        first.inner.convs.lock().update(&chat, bin);
        (chat, first.inner.run_dir(&id))
    });
    let [marked, gone, refused] = &ran;
    // Its command cannot be marked: it stays where it is, for a later pass.
    std::fs::create_dir(refused.1.join(keeper::STOP)).unwrap();
    first
        .inner
        .delete_for_good(std::slice::from_ref(&refused.0));
    assert!(!the_run(&first, &refused.0).stopped);
    std::fs::remove_dir(refused.1.join(keeper::STOP)).unwrap();
    first
        .inner
        .delete_for_good(std::slice::from_ref(&refused.0));
    assert!(first.inner.convs.lock().get(&refused.0).is_none());
    wait("its folder", || !refused.1.exists());

    assert!(first.inner.runs_condemned(&marked.0));
    first.shutdown();
    let folder = first.inner.convs.lock().dir(&gone.0);
    drop(first);
    std::fs::remove_dir_all(folder).unwrap();

    let e = engine(&rt, dir.path());
    wait("the one marked", || the_run(&e, &marked.0).ended.is_some());
    wait("the one no one names", || !gone.1.exists());
    e.shutdown();
}

/// A window the command left stays its conversation's until it closes, after a restart too: what
/// names it is kept as long.
#[test]
fn what_names_a_window_left_open_stays_as_long_as_it() {
    let (rt, dir) = (runtime(), tempfile::tempdir().unwrap());
    let first = engine(&rt, dir.path());
    let chat = first.create().id;
    let run = Run {
        id: "b1".into(),
        what: "x".into(),
        command: "x".into(),
        since: 0,
        watched: false,
        stopped: false,
        ended: Some(Ended {
            at: 1,
            code: Some(0),
            cut: false,
            windows: true,
        }),
    };
    first
        .inner
        .convs
        .lock()
        .update(&chat, |m| m.background.push(run));
    let folder = first.inner.run_dir("b1");
    first.shutdown();
    drop(first);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join(keeper::LOG), "").unwrap();
    let named = keeper::Ready {
        name: "a1pa-run-window".into(),
        desktop: None,
    };
    keeper::place(&folder, keeper::READY, &named).unwrap();
    let window = keeper::lock(&folder.join(keeper::WINDOWS)).unwrap();

    let e = engine(&rt, dir.path());
    assert!(alpaa_connectors::bench_holds(&chat, &named.name));
    assert!(the_run(&e, &chat).ended.unwrap().windows);
    drop(window);
    wait("it is let go", || !folder.join(keeper::READY).exists());
    assert!(!alpaa_connectors::bench_holds(&chat, &named.name) || cfg!(unix));
    assert!(!the_run(&e, &chat).ended.unwrap().windows);
    e.shutdown();
}

/// A keeper that ended is no process of the system's list any more, while a1pa runs on.
#[cfg(target_os = "linux")]
#[test]
fn an_ended_keeper_is_reaped() {
    let _heavy = tempfile::heavy();
    let (rt, dir) = (runtime(), tempfile::tempdir().unwrap());
    let e = engine(&rt, dir.path());
    let chat = e.create_in(vec![dir.path().into()]).id;
    let asked = json!({ "command": once("go", "true"), "what": "x" });
    let id = started(&tool(&rt, &e, &chat, prompt::RUN, asked));
    let ready: keeper::Ready = read(&e.inner.run_dir(&id), keeper::READY).unwrap();
    let pid = ready.name.split('-').nth(2).unwrap().to_string();
    let listed = Path::new("/proc").join(pid);
    assert!(listed.exists());
    std::fs::write(dir.path().join("go"), "").unwrap();
    wait("its place in the list", || !listed.exists());
    e.shutdown();
}

/// What cannot run says so at once, and leaves nothing.
#[test]
fn a_command_that_cannot_run_is_refused() {
    let (rt, dir) = (runtime(), tempfile::tempdir().unwrap());
    let e = engine(&rt, dir.path());
    let chat = e.create_in(vec![dir.path().into()]).id;
    let asked = json!({ "command": "true", "what": "x", "folder": "nowhere" });
    let said = tool(&rt, &e, &chat, prompt::RUN, asked);
    assert!(
        said.contains("there is no folder") && said.ends_with("nowhere."),
        "{said}"
    );
    assert_eq!(e.jobs(&chat), []);
    assert_eq!(
        tool(&rt, &e, &chat, prompt::LIST, json!({})),
        "This chat left no command running."
    );
    e.shutdown();
}

/// A conversation begun before the tools keeps its list, byte for byte, as long as its request
/// may wait in a cache; its next cold call adds them at its end, for good.
#[test]
fn a_conversation_begun_before_takes_the_tools_when_nothing_is_cached() {
    let (rt, dir) = (runtime(), tempfile::tempdir().unwrap());
    let e = engine(&rt, dir.path());
    let chat = e.create().id;
    let before = crate::conversations::BACKGROUND_TOOLS - 1;
    e.inner.convs.lock().update(&chat, |m| m.prompt = before);
    let list = || {
        let ask = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" });
        let said = rt.block_on(crate::mcp::one(&Arc::downgrade(&e.inner), &chat, ask));
        said.expect("an answer")["result"]["tools"]
            .as_array()
            .unwrap()
            .clone()
    };
    let had = list();
    e.inner.offer_late(&chat, false);
    assert_eq!(list(), had);
    e.inner.offer_late(&chat, true);
    e.inner.offer_late(&chat, false);
    let has = list();
    assert_eq!(has[..had.len()], had);
    let added: Vec<&str> = has[had.len()..]
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    let rename = crate::subchats::prompt::RENAME;
    assert_eq!(added, [prompt::RUN, prompt::LIST, rename]);
    e.shutdown();
}
