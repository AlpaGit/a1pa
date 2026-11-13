//! A command a client sent (`bang`), asked again of the next host after its host went before
//! answering (a crash): the trace it left (`Meta::ran` while the command ran, its call with its
//! end in the mail) is found by the call, and the command never runs twice.

use std::sync::Arc;
use std::time::{Duration, Instant};

use alpaa_core::Kind;

use super::WAIT;
use crate::config::Paths;
use crate::conversations::Mail;
use crate::{Engine, Options};

/// The `[Shell]` reports the conversation's journal holds.
fn reports(engine: &Engine, id: &str) -> Vec<String> {
    let chat = engine.inner.chats.lock().get(id).cloned();
    chat.iter()
        .flat_map(|c| (0..c.mem.count()).filter_map(|i| c.mem.message(i)))
        .filter(|r| r.kind == Kind::Work && r.text.starts_with("[Shell]"))
        .map(|r| r.text)
        .collect()
}

/// A command at work when its host crashed (its call in `ran`), and one whose end was in the
/// mail, not logged yet: asked again of the next host, neither runs; the end in the mail is
/// logged once; a new call runs. Every one of them is known by its call afterwards.
#[test]
fn a_command_sent_again_after_its_host_went_runs_once() {
    use super::super::commands::{At, Command};
    let dir = tempfile::tempdir().unwrap();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let start = || {
        Engine::start_on(
            rt.handle().clone(),
            Options {
                paths: Paths::in_dir(dir.path()),
                factory: Arc::new(|_, _| None),
                pricer: Arc::new(|_, _| 0),
                features: Default::default(),
            },
        )
    };
    let send = |engine: &Engine, id: &str, text: &str, n: u64, again: Option<i64>| {
        Command::send {
            id: id.into(),
            text: text.into(),
            files: Vec::new(),
        }
        .run(&At {
            engine,
            writer: 7,
            again,
            from: Some((7, n)),
            conn: 0,
        });
    };
    let since = crate::conversations::now_ms();
    let (first, _events) = start();
    let id = first.create_in(vec![dir.path().to_path_buf()]).id;
    // Gone with call 1's command at work and call 2's end not logged yet.
    let ended = "[Shell] The user ran a command in x; it exited with code 0.".to_string();
    first.inner.convs.lock().update(&id, |m| {
        m.ran = vec![(7, 1)];
        m.mail = vec![Mail {
            at: None,
            text: ended.clone(),
            from: Some((7, 2)),
        }];
    });
    first.hand_over();
    drop(first);
    let (next, _events) = start();
    send(&next, &id, "!echo ran-once-1", 1, Some(since));
    send(&next, &id, "!echo ran-once-2", 2, Some(since));
    send(&next, &id, "!echo ran-once-3", 3, None);
    let began = Instant::now();
    loop {
        let got = reports(&next, &id);
        if got.iter().any(|r| r.contains("ran-once-3")) && got.contains(&ended) {
            break;
        }
        assert!(began.elapsed() < WAIT, "{got:?}");
        std::thread::sleep(Duration::from_millis(10));
    }
    let got = reports(&next, &id);
    assert_eq!(got.len(), 2, "{got:?}");
    assert!(
        !got.iter()
            .any(|r| r.contains("ran-once-1") || r.contains("ran-once-2"))
    );
    for n in 1..=3 {
        assert!(next.inner.reached(&id, (7, n)), "call {n}");
    }
    next.shutdown();
}
